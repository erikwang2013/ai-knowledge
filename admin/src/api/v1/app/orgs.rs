//! 平台组织接口：组织创建/列表、邀请码、成员与组织设置。
//!
//! 权限口径：读操作要求成员（`require_member`），管理操作要求 owner/admin
//! （`require_admin`）；只有 `owner` 能授予/收回 `admin` 角色。不支持所有权转让。

use crate::api::auth::{client_ip, ip_key, user_key};
use crate::app_auth::AppAuth;
use crate::audit::AuditDetail;
use crate::error::{ApiError, AppJson, AppPath, ok};
use crate::hid;
use crate::state::AppState;
use crate::util::now;
use ai_store::models::{Org, OrgInvite, OrgMember};
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use bee_orm::Value as DbValue;
use rand_core::RngCore;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// 邀请码长度与字符表：去掉易混淆的 I / O / 0 / 1，共 32 个字符（`b & 31` 无偏）。
const INVITE_CODE_LEN: usize = 8;
const INVITE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const INVITE_CODE_ATTEMPTS: usize = 3;
const INVITE_DEFAULT_HOURS: i64 = 168;

fn coded(status: StatusCode, err: &'static str, msg: &str) -> ApiError {
    ApiError::Coded {
        status,
        err,
        msg: msg.into(),
        args: Value::Null,
    }
}

fn role_denied() -> ApiError {
    coded(StatusCode::FORBIDDEN, "org.role_denied", "无权执行此操作")
}

fn invalid_role() -> ApiError {
    coded(
        StatusCode::BAD_REQUEST,
        "org.role_denied",
        "角色只能是 admin 或 member",
    )
}

fn owner_transfer_unsupported() -> ApiError {
    coded(
        StatusCode::BAD_REQUEST,
        "org.role_denied",
        "不支持转让组织所有权，角色只能是 admin 或 member",
    )
}

fn invalid_org_name(msg: &str) -> ApiError {
    coded(StatusCode::BAD_REQUEST, "org.invalid_name", msg)
}

fn invalid_invite_param(msg: &str) -> ApiError {
    coded(StatusCode::BAD_REQUEST, "org.invite_invalid", msg)
}

fn last_owner() -> ApiError {
    coded(
        StatusCode::CONFLICT,
        "org.last_owner",
        "组织至少保留一个所有者",
    )
}

fn invite_invalid() -> ApiError {
    coded(StatusCode::BAD_REQUEST, "org.invite_invalid", "邀请码无效")
}

fn invite_expired() -> ApiError {
    coded(
        StatusCode::BAD_REQUEST,
        "org.invite_expired",
        "邀请码已过期",
    )
}

fn is_duplicate(e: &ApiError) -> bool {
    matches!(e, ApiError::BadRequest(m) if m.contains("唯一约束冲突"))
}

#[derive(Deserialize)]
pub struct CreateOrgBody {
    #[serde(default)]
    pub name: String,
}

#[derive(Deserialize)]
pub struct JoinBody {
    #[serde(default)]
    pub code: String,
}

#[derive(Deserialize)]
pub struct CreateInviteBody {
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub expires_in_hours: Option<i64>,
    #[serde(default)]
    pub max_uses: Option<i32>,
}

#[derive(Deserialize)]
pub struct MemberRoleBody {
    #[serde(default)]
    pub role: String,
}

#[derive(Deserialize)]
pub struct OrgSettingsBody {
    #[serde(default, deserialize_with = "crate::hid::de_opt_id")]
    pub default_chat_model_id: Option<i64>,
    #[serde(default)]
    pub default_retrieval_config: Option<Map<String, Value>>,
}

fn invite_code() -> String {
    let mut bytes = [0u8; INVITE_CODE_LEN];
    rand_core::OsRng.fill_bytes(&mut bytes);
    bytes
        .iter()
        .map(|b| INVITE_ALPHABET[(b & 31) as usize] as char)
        .collect()
}

/// 合并检索配置：`[rag]` 默认值 ← 库里存的（可能残缺/非法）← 本次请求的局部覆盖。
fn merge_retrieval_config(
    default: &Value,
    stored: &str,
    patch: Option<&Map<String, Value>>,
) -> Value {
    let mut out = default.as_object().cloned().unwrap_or_default();
    let overlay = |out: &mut Map<String, Value>, v: &Value| {
        if let Some(obj) = v.as_object() {
            for (k, val) in obj {
                out.insert(k.clone(), val.clone());
            }
        }
    };
    if let Ok(v) = serde_json::from_str::<Value>(stored) {
        overlay(&mut out, &v);
    }
    if let Some(p) = patch {
        for (k, val) in p {
            out.insert(k.clone(), val.clone());
        }
    }
    Value::Object(out)
}

fn org_json(org: &Org, role: &str) -> Value {
    json!({
        "id": hid::enc(org.id),
        "name": org.name,
        "kind": org.kind,
        "role": role,
    })
}

fn joined_ok(org: &Org, role: &str) -> (AuditDetail, Json<Value>) {
    (
        AuditDetail(json!({ "joined_org": hid::enc(org.id), "role": role })),
        ok(org_json(org, role)),
    )
}

fn invite_json(i: &OrgInvite) -> Value {
    json!({
        "id": hid::enc(i.id),
        "code": i.code,
        "role": i.role,
        "expires_at": i.expires_at.map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()),
        "used_count": i.used_count,
        "max_uses": i.max_uses,
        "status": i.status,
    })
}

async fn load_org(state: &AppState, org_id: i64) -> Result<Org, ApiError> {
    Org::query()
        .filter_eq("id", org_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::NotFound)
}

async fn load_member(
    state: &AppState,
    org_id: i64,
    user_id: i64,
) -> Result<Option<OrgMember>, ApiError> {
    OrgMember::query()
        .filter_eq("org_id", org_id)
        .map_err(ApiError::from)?
        .filter_eq("user_id", user_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)
}

async fn record_join_failure(state: &AppState, username: &str, ip: &str) {
    let uk = format!("join:{}", user_key(username));
    super::auth::record_failure_key(state, &uk).await;
    if let Some(ik) = ip_key(ip) {
        super::auth::record_failure_key(state, &format!("join:{ik}")).await;
    }
}

/// 我加入的组织列表。
#[apidoc::title("我的组织列表")]
#[apidoc::desc("返回当前平台用户加入的所有组织（含角色）")]
#[apidoc::url("/api/v1/app/orgs")]
#[apidoc::method("GET")]
#[apidoc::tag("平台组织")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("401")]
pub async fn list_orgs(
    State(state): State<AppState>,
    auth: AppAuth,
) -> Result<Json<Value>, ApiError> {
    let members = OrgMember::query()
        .filter_eq("user_id", auth.user_id)
        .map_err(ApiError::from)?
        .order_by("id ASC")
        .all(&state.db)
        .await
        .map_err(ApiError::from)?;
    let mut orgs = Vec::with_capacity(members.len());
    for m in members {
        if let Some(org) = Org::query()
            .filter_eq("id", m.org_id)
            .map_err(ApiError::from)?
            .one(&state.db)
            .await
            .map_err(ApiError::from)?
        {
            orgs.push(org_json(&org, &m.role));
        }
    }
    Ok(ok(orgs))
}

/// 创建企业组织。
#[apidoc::title("创建组织")]
#[apidoc::desc("创建企业组织（kind=1），当前用户自动成为 owner")]
#[apidoc::url("/api/v1/app/orgs")]
#[apidoc::method("POST")]
#[apidoc::tag("平台组织")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("401")]
pub async fn create_org(
    State(state): State<AppState>,
    auth: AppAuth,
    AppJson(body): AppJson<CreateOrgBody>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_org_create(auth.user_id).await?;
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(invalid_org_name("组织名称不能为空"));
    }
    if name.chars().count() > 100 {
        return Err(invalid_org_name("组织名称不能超过 100 个字符"));
    }

    let org_id = state.next_id()?;
    let member_id = state.next_id()?;
    let ts = now();
    let retrieval = serde_json::to_string(state.cfg.rag())
        .map_err(|e| ApiError::internal(format!("序列化默认检索配置失败: {e}")))?;

    let mut conn = state.db.get().await.map_err(ApiError::from)?;
    conn.begin().await.map_err(ApiError::from)?;
    let result: Result<(), ApiError> = async {
        conn.execute(
            "INSERT INTO erik_org (id, kind, name, owner_user_id, status, monthly_token_quota, \
             default_chat_model_id, default_retrieval_config, created_at, updated_at) \
             VALUES (?, 1, ?, ?, 1, 0, 0, ?, ?, ?)",
            &[
                DbValue::from(org_id),
                DbValue::from(name.clone()),
                DbValue::from(auth.0.user_id),
                DbValue::from(retrieval),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await?;
        conn.execute(
            "INSERT INTO erik_org_member (id, org_id, user_id, role, created_at) \
             VALUES (?, ?, ?, 'owner', ?)",
            &[
                DbValue::from(member_id),
                DbValue::from(org_id),
                DbValue::from(auth.0.user_id),
                DbValue::from(ts),
            ],
        )
        .await?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => conn.commit().await.map_err(ApiError::from)?,
        Err(e) => {
            let _ = conn.rollback().await;
            return Err(e);
        }
    }
    Ok(ok(json!({
        "id": hid::enc(org_id),
        "name": name,
        "kind": 1,
        "role": "owner",
    })))
}

/// 生成邀请码。
#[apidoc::title("生成邀请码")]
#[apidoc::desc(
    "owner/admin 可生成；role=admin 的邀请码只有 owner 能生成；默认 168 小时有效、单次使用（max_uses=0 不限次）"
)]
#[apidoc::url("/api/v1/app/orgs/{org_id}/invites")]
#[apidoc::method("POST")]
#[apidoc::tag("平台组织")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("403")]
#[apidoc::response_status("404")]
pub async fn create_invite(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(org_id): AppPath<String>,
    AppJson(body): AppJson<CreateInviteBody>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let org_id = hid::dec(&org_id)?;
    let caller_role = super::require_admin(&state, &auth.0, org_id).await?;
    let role = body.role.trim();
    if !matches!(role, "admin" | "member") {
        return Err(if role == "owner" {
            owner_transfer_unsupported()
        } else {
            invalid_role()
        });
    }
    if role == "admin" && caller_role != "owner" {
        return Err(role_denied());
    }
    let hours = body.expires_in_hours.unwrap_or(INVITE_DEFAULT_HOURS);
    if hours <= 0 {
        return Err(invalid_invite_param("有效期必须大于 0 小时"));
    }
    let expires_at = chrono::Duration::try_hours(hours)
        .and_then(|d| now().checked_add_signed(d))
        .ok_or_else(|| invalid_invite_param("有效期超出范围"))?;
    let max_uses = body.max_uses.unwrap_or(1);
    if max_uses < 0 {
        return Err(invalid_invite_param("max_uses 不能为负数"));
    }

    let invite_id = state.next_id()?;
    let ts = now();
    for _ in 0..INVITE_CODE_ATTEMPTS {
        let code = invite_code();
        let res = state
            .db
            .execute(
                "INSERT INTO erik_org_invite (id, org_id, code, role, created_by, expires_at, \
                 used_count, max_uses, status, created_at) VALUES (?, ?, ?, ?, ?, ?, 0, ?, 1, ?)",
                &[
                    DbValue::from(invite_id),
                    DbValue::from(org_id),
                    DbValue::from(code.clone()),
                    DbValue::from(role.to_string()),
                    DbValue::from(auth.0.user_id),
                    DbValue::from(expires_at),
                    DbValue::from(max_uses),
                    DbValue::from(ts),
                ],
            )
            .await;
        match res {
            Ok(_) => {
                let inv = OrgInvite {
                    id: invite_id,
                    org_id,
                    code,
                    role: role.to_string(),
                    created_by: auth.0.user_id,
                    expires_at: Some(expires_at),
                    used_count: 0,
                    max_uses,
                    status: 1,
                    created_at: ts,
                };
                return Ok(ok(invite_json(&inv)));
            }
            Err(e) => {
                let mapped = ApiError::from(e);
                if is_duplicate(&mapped) {
                    continue;
                }
                return Err(mapped);
            }
        }
    }
    Err(ApiError::internal("生成邀请码失败：唯一键冲突重试耗尽"))
}

/// 邀请码列表（仅 owner/admin：邀请码是入组凭据，不能给普通成员看）。
#[apidoc::title("邀请码列表")]
#[apidoc::desc("仅 owner/admin 可查看本组织邀请码")]
#[apidoc::url("/api/v1/app/orgs/{org_id}/invites")]
#[apidoc::method("GET")]
#[apidoc::tag("平台组织")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("403")]
#[apidoc::response_status("404")]
pub async fn list_invites(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(org_id): AppPath<String>,
) -> Result<Json<Value>, ApiError> {
    let org_id = hid::dec(&org_id)?;
    super::require_admin(&state, &auth.0, org_id).await?;
    let invites = OrgInvite::query()
        .filter_eq("org_id", org_id)
        .map_err(ApiError::from)?
        .order_by("id DESC")
        .all(&state.db)
        .await
        .map_err(ApiError::from)?;
    let out: Vec<Value> = invites.iter().map(invite_json).collect();
    Ok(ok(out))
}

/// 撤销邀请码（status=0）。
#[apidoc::title("撤销邀请码")]
#[apidoc::desc("owner/admin 可撤销；role=admin 的邀请码只有 owner 能撤销")]
#[apidoc::url("/api/v1/app/orgs/{org_id}/invites/{invite_id}")]
#[apidoc::method("DELETE")]
#[apidoc::tag("平台组织")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("403")]
#[apidoc::response_status("404")]
pub async fn revoke_invite(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath((org_id, invite_id)): AppPath<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let org_id = hid::dec(&org_id)?;
    let invite_id = hid::dec(&invite_id)?;
    let caller_role = super::require_admin(&state, &auth.0, org_id).await?;
    let invite = OrgInvite::query()
        .filter_eq("id", invite_id)
        .map_err(ApiError::from)?
        .filter_eq("org_id", org_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::NotFound)?;
    if invite.role == "admin" && caller_role != "owner" {
        return Err(role_denied());
    }
    state
        .db
        .execute(
            "UPDATE erik_org_invite SET status = 0 WHERE id = ? AND org_id = ?",
            &[DbValue::from(invite_id), DbValue::from(org_id)],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(ok(Value::Null))
}

/// 用邀请码加入组织。
#[apidoc::title("加入组织")]
#[apidoc::desc(
    "凭邀请码加入组织；无效/撤销 → 400 org.invite_invalid，过期 → 400 org.invite_expired；已是成员幂等返回 200"
)]
#[apidoc::url("/api/v1/app/orgs/join")]
#[apidoc::method("POST")]
#[apidoc::tag("平台组织")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("401")]
pub async fn join_org(
    State(state): State<AppState>,
    auth: AppAuth,
    headers: HeaderMap,
    AppJson(body): AppJson<JoinBody>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    let ip = client_ip(&headers);
    state.app_rates.check_join(auth.user_id).await?;
    {
        let mut keys = vec![format!("join:{}", user_key(&auth.username))];
        if let Some(ik) = ip_key(&ip) {
            keys.push(format!("join:{ik}"));
        }
        super::auth::check_throttle(&state, &keys).await?;
    }
    let code = body.code.trim().to_ascii_uppercase();
    let invite = OrgInvite::query()
        .filter_eq("code", code.as_str())
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?;
    let Some(invite) = invite.filter(|i| i.status == 1) else {
        record_join_failure(&state, &auth.username, &ip).await;
        return Err(invite_invalid());
    };
    // 已是成员：幂等返回，不再消耗邀请码
    if let Some(m) = load_member(&state, invite.org_id, auth.0.user_id).await? {
        let org = load_org(&state, invite.org_id).await?;
        return Ok(joined_ok(&org, &m.role));
    }
    let org = load_org(&state, invite.org_id).await?;
    let join_role = if invite.role == "admin" {
        "admin"
    } else {
        "member"
    };
    let now_ts = now();
    let member_id = state.next_id()?;

    let mut conn = state.db.get().await.map_err(ApiError::from)?;
    conn.begin().await.map_err(ApiError::from)?;
    let result: Result<bool, ApiError> = async {
        let affected = conn
            .execute(
                "UPDATE erik_org_invite SET used_count = used_count + 1 \
                 WHERE id = ? AND status = 1 \
                 AND (expires_at IS NULL OR expires_at > ?) \
                 AND (max_uses = 0 OR used_count < max_uses)",
                &[DbValue::from(invite.id), DbValue::from(now_ts)],
            )
            .await?;
        if affected == 0 {
            return Ok(false);
        }
        conn.execute(
            "INSERT INTO erik_org_member (id, org_id, user_id, role, created_at) \
             VALUES (?, ?, ?, ?, ?)",
            &[
                DbValue::from(member_id),
                DbValue::from(invite.org_id),
                DbValue::from(auth.0.user_id),
                DbValue::from(join_role),
                DbValue::from(now_ts),
            ],
        )
        .await?;
        Ok(true)
    }
    .await;
    match result {
        Ok(true) => {
            conn.commit().await.map_err(ApiError::from)?;
            Ok(joined_ok(&org, join_role))
        }
        Ok(false) => {
            let _ = conn.rollback().await;
            drop(conn);
            let latest = OrgInvite::query()
                .filter_eq("id", invite.id)
                .map_err(ApiError::from)?
                .one(&state.db)
                .await
                .map_err(ApiError::from)?;
            let expired = latest
                .and_then(|i| i.expires_at)
                .is_some_and(|e| e <= now_ts);
            record_join_failure(&state, &auth.username, &ip).await;
            Err(if expired {
                invite_expired()
            } else {
                invite_invalid()
            })
        }
        Err(e) => {
            let _ = conn.rollback().await;
            drop(conn);
            // 同一用户并发加入两次撞唯一键：按已加入幂等返回
            if is_duplicate(&e)
                && let Some(m) = load_member(&state, invite.org_id, auth.0.user_id).await?
            {
                return Ok(joined_ok(&org, &m.role));
            }
            Err(e)
        }
    }
}

/// 组织成员列表。
#[apidoc::title("组织成员列表")]
#[apidoc::desc("组织成员可查看成员（id 为用户 hashid）")]
#[apidoc::url("/api/v1/app/orgs/{org_id}/members")]
#[apidoc::method("GET")]
#[apidoc::tag("平台组织")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("404")]
pub async fn list_members(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(org_id): AppPath<String>,
) -> Result<Json<Value>, ApiError> {
    let org_id = hid::dec(&org_id)?;
    super::require_member(&state, &auth.0, org_id).await?;
    let rows = state
        .db
        .query(
            "SELECT m.user_id AS id, m.role AS role, u.username AS username, \
             u.nickname AS nickname FROM erik_org_member m \
             LEFT JOIN erik_user_account u ON u.id = m.user_id \
             WHERE m.org_id = ? ORDER BY m.id ASC",
            &[DbValue::from(org_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let out: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let uid = r.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            json!({
                "id": hid::enc(uid),
                "username": r.get("username").and_then(|v| v.as_str()).unwrap_or(""),
                "nickname": r.get("nickname").and_then(|v| v.as_str()).unwrap_or(""),
                "role": r.get("role").and_then(|v| v.as_str()).unwrap_or(""),
            })
        })
        .collect();
    Ok(ok(out))
}

/// 修改成员角色（admin ↔ member）。不支持设为 owner。
#[apidoc::title("修改成员角色")]
#[apidoc::desc(
    "owner/admin 可改；只有 owner 能授予/收回 admin；不能降级最后一个 owner（409 org.last_owner）"
)]
#[apidoc::url("/api/v1/app/orgs/{org_id}/members/{user_id}")]
#[apidoc::method("PUT")]
#[apidoc::tag("平台组织")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("403")]
#[apidoc::response_status("404")]
#[apidoc::response_status("409")]
pub async fn update_member(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath((org_id, user_id)): AppPath<(String, String)>,
    AppJson(body): AppJson<MemberRoleBody>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let org_id = hid::dec(&org_id)?;
    let target_user_id = hid::dec(&user_id)?;
    let caller_role = super::require_admin(&state, &auth.0, org_id).await?;
    let new_role = body.role.trim();
    if !matches!(new_role, "admin" | "member") {
        return Err(if new_role == "owner" {
            owner_transfer_unsupported()
        } else {
            invalid_role()
        });
    }

    let mut conn = state.db.get().await.map_err(ApiError::from)?;
    conn.begin().await.map_err(ApiError::from)?;
    let outcome: Result<String, ApiError> = async {
        // 锁组织行串行化同组织的成员变更，防止并发把最后一个 owner 降级
        conn.query(
            "SELECT id FROM erik_org WHERE id = ? FOR UPDATE",
            &[DbValue::from(org_id)],
        )
        .await?;
        let rows = conn
            .query(
                "SELECT role FROM erik_org_member WHERE org_id = ? AND user_id = ?",
                &[DbValue::from(org_id), DbValue::from(target_user_id)],
            )
            .await?;
        let Some(row) = rows.first() else {
            return Err(ApiError::NotFound);
        };
        let old_role = row
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if caller_role != "owner"
            && (old_role == "admin" || old_role == "owner" || new_role == "admin")
        {
            return Err(role_denied());
        }
        if old_role == "owner" {
            let owners = conn
                .query(
                    "SELECT COUNT(*) AS c FROM erik_org_member WHERE org_id = ? AND role = 'owner'",
                    &[DbValue::from(org_id)],
                )
                .await?
                .first()
                .and_then(|r| r.get("c"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            if owners <= 1 {
                return Err(last_owner());
            }
        }
        conn.execute(
            "UPDATE erik_org_member SET role = ? WHERE org_id = ? AND user_id = ?",
            &[
                DbValue::from(new_role.to_string()),
                DbValue::from(org_id),
                DbValue::from(target_user_id),
            ],
        )
        .await?;
        Ok(old_role)
    }
    .await;
    let old_role = match outcome {
        Ok(r) => {
            conn.commit().await.map_err(ApiError::from)?;
            r
        }
        Err(e) => {
            let _ = conn.rollback().await;
            return Err(e);
        }
    };
    Ok((
        AuditDetail(json!({ "role": { "old": old_role, "new": new_role } })),
        ok(Value::Null),
    ))
}

/// 移除成员。
#[apidoc::title("移除成员")]
#[apidoc::desc(
    "owner/admin 可移除；admin 不能移除 admin/owner；不能移除最后一个 owner（409 org.last_owner）"
)]
#[apidoc::url("/api/v1/app/orgs/{org_id}/members/{user_id}")]
#[apidoc::method("DELETE")]
#[apidoc::tag("平台组织")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("403")]
#[apidoc::response_status("404")]
#[apidoc::response_status("409")]
pub async fn remove_member(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath((org_id, user_id)): AppPath<(String, String)>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let org_id = hid::dec(&org_id)?;
    let target_user_id = hid::dec(&user_id)?;
    let caller_role = super::require_admin(&state, &auth.0, org_id).await?;

    let mut conn = state.db.get().await.map_err(ApiError::from)?;
    conn.begin().await.map_err(ApiError::from)?;
    let outcome: Result<String, ApiError> = async {
        conn.query(
            "SELECT id FROM erik_org WHERE id = ? FOR UPDATE",
            &[DbValue::from(org_id)],
        )
        .await?;
        let rows = conn
            .query(
                "SELECT role FROM erik_org_member WHERE org_id = ? AND user_id = ?",
                &[DbValue::from(org_id), DbValue::from(target_user_id)],
            )
            .await?;
        let Some(row) = rows.first() else {
            return Err(ApiError::NotFound);
        };
        let old_role = row
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if caller_role != "owner" && (old_role == "admin" || old_role == "owner") {
            return Err(role_denied());
        }
        if old_role == "owner" {
            let owners = conn
                .query(
                    "SELECT COUNT(*) AS c FROM erik_org_member WHERE org_id = ? AND role = 'owner'",
                    &[DbValue::from(org_id)],
                )
                .await?
                .first()
                .and_then(|r| r.get("c"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            if owners <= 1 {
                return Err(last_owner());
            }
        }
        conn.execute(
            "DELETE FROM erik_org_member WHERE org_id = ? AND user_id = ?",
            &[DbValue::from(org_id), DbValue::from(target_user_id)],
        )
        .await?;
        Ok(old_role)
    }
    .await;
    let old_role = match outcome {
        Ok(r) => {
            conn.commit().await.map_err(ApiError::from)?;
            r
        }
        Err(e) => {
            let _ = conn.rollback().await;
            return Err(e);
        }
    };
    Ok((
        AuditDetail(json!({ "removed": hid::enc(target_user_id), "role": old_role })),
        ok(Value::Null),
    ))
}

/// 组织设置。
#[apidoc::title("组织设置")]
#[apidoc::desc("成员可读：返回默认对话模型（hashid）与合并了 [rag] 默认值的检索配置")]
#[apidoc::url("/api/v1/app/orgs/{org_id}/settings")]
#[apidoc::method("GET")]
#[apidoc::tag("平台组织")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("404")]
pub async fn get_settings(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(org_id): AppPath<String>,
) -> Result<Json<Value>, ApiError> {
    let org_id = hid::dec(&org_id)?;
    super::require_member(&state, &auth.0, org_id).await?;
    let org = load_org(&state, org_id).await?;
    let default = serde_json::to_value(state.cfg.rag())
        .map_err(|e| ApiError::internal(format!("序列化默认检索配置失败: {e}")))?;
    let merged = merge_retrieval_config(&default, &org.default_retrieval_config, None);
    Ok(ok(json!({
        "default_chat_model_id": hid::enc(org.default_chat_model_id),
        "default_retrieval_config": merged,
    })))
}

/// 修改组织设置。
#[apidoc::title("修改组织设置")]
#[apidoc::desc(
    "owner/admin 可改；default_retrieval_config 局部合并后整对象落库；default_chat_model_id 接受 hashid 或 0"
)]
#[apidoc::url("/api/v1/app/orgs/{org_id}/settings")]
#[apidoc::method("PUT")]
#[apidoc::tag("平台组织")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("403")]
#[apidoc::response_status("404")]
pub async fn update_settings(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(org_id): AppPath<String>,
    AppJson(body): AppJson<OrgSettingsBody>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let org_id = hid::dec(&org_id)?;
    super::require_admin(&state, &auth.0, org_id).await?;
    let org = load_org(&state, org_id).await?;
    if let Some(id) = body.default_chat_model_id
        && id < 0
    {
        return Err(ApiError::BadRequest("无效的 id".into()));
    }
    let default = serde_json::to_value(state.cfg.rag())
        .map_err(|e| ApiError::internal(format!("序列化默认检索配置失败: {e}")))?;
    let merged = merge_retrieval_config(
        &default,
        &org.default_retrieval_config,
        body.default_retrieval_config.as_ref(),
    );
    let cfg: ai_core::retrieval::RetrievalConfig = serde_json::from_value(merged.clone())
        .map_err(|e| ApiError::BadRequest(format!("default_retrieval_config 非法: {e}")))?;
    cfg.validate()
        .map_err(|e| ApiError::BadRequest(format!("default_retrieval_config 非法: {e}")))?;
    let merged_str = serde_json::to_string(&merged)
        .map_err(|e| ApiError::internal(format!("序列化检索配置失败: {e}")))?;
    let model_id = body
        .default_chat_model_id
        .unwrap_or(org.default_chat_model_id);
    state
        .db
        .execute(
            "UPDATE erik_org SET default_chat_model_id = ?, default_retrieval_config = ?, \
             updated_at = ? WHERE id = ?",
            &[
                DbValue::from(model_id),
                DbValue::from(merged_str),
                DbValue::from(now()),
                DbValue::from(org_id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(ok(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn invite_code_shape_and_charset() {
        let alphabet: HashSet<char> = INVITE_ALPHABET.iter().map(|b| *b as char).collect();
        assert_eq!(alphabet.len(), 32);
        for bad in ['I', 'O', '0', '1'] {
            assert!(!alphabet.contains(&bad), "易混淆字符 {bad} 不应在字母表");
        }
        let mut seen = HashSet::new();
        for _ in 0..200 {
            let c = invite_code();
            assert_eq!(c.chars().count(), INVITE_CODE_LEN);
            assert!(c.chars().all(|ch| alphabet.contains(&ch)), "非法字符: {c}");
            seen.insert(c);
        }
        assert!(seen.len() > 1, "邀请码应随机");
    }

    #[test]
    fn retrieval_config_merges_over_defaults() {
        let default = json!({ "top_k": 6, "recall_k": 50, "chunk_target_tokens": 500 });
        // 库里的残缺对象覆盖部分键，其余保持默认
        let merged = merge_retrieval_config(&default, r#"{"top_k":3}"#, None);
        assert_eq!(merged["top_k"], 3);
        assert_eq!(merged["recall_k"], 50);
        assert_eq!(merged["chunk_target_tokens"], 500);
        // 非法/空 stored 回落默认
        let merged = merge_retrieval_config(&default, "not-json", None);
        assert_eq!(merged["top_k"], 6);
        let merged = merge_retrieval_config(&default, "", None);
        assert_eq!(merged["recall_k"], 50);
        // 本次 patch 再覆盖，保留未知键
        let patch = json!({ "top_k": 9, "extra": true });
        let merged = merge_retrieval_config(&default, r#"{"recall_k":10}"#, patch.as_object());
        assert_eq!(merged["top_k"], 9);
        assert_eq!(merged["recall_k"], 10);
        assert_eq!(merged["extra"], true);
        assert_eq!(merged["chunk_target_tokens"], 500);
    }

    #[test]
    fn org_error_codes_are_stable() {
        let check = |e: ApiError, status: StatusCode, err: &str| {
            assert!(matches!(
                e,
                ApiError::Coded { status: s, err: e, .. } if s == status && e == err
            ));
        };
        check(role_denied(), StatusCode::FORBIDDEN, "org.role_denied");
        check(
            owner_transfer_unsupported(),
            StatusCode::BAD_REQUEST,
            "org.role_denied",
        );
        check(invalid_role(), StatusCode::BAD_REQUEST, "org.role_denied");
        check(
            invalid_org_name("组织名称不能为空"),
            StatusCode::BAD_REQUEST,
            "org.invalid_name",
        );
        check(last_owner(), StatusCode::CONFLICT, "org.last_owner");
        check(
            invite_invalid(),
            StatusCode::BAD_REQUEST,
            "org.invite_invalid",
        );
        check(
            invite_expired(),
            StatusCode::BAD_REQUEST,
            "org.invite_expired",
        );
    }
}
