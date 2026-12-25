// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! 平台账号接口：验证码、注册、登录、登出、个人资料、改密。
//!
//! 与后台登录（`api::v1::auth`）同口径但独立：账号表是 `user_account`，token 是
//! `state.app_jwt`，限流是 Redis（多实例共享），验证码存储是 poster 的 RedisStorage。

use crate::api::auth::{
    DUMMY_PASSWORD_HASH, client_ip, ip_key, lock_secs, user_agent, user_key,
};
use crate::api::check_len;
use crate::app_auth::{AppAuth, sign_app_token};
use crate::config::AppConfig;
use crate::error::{ApiError, AppJson, ok};
use crate::hid;
use crate::redis_ext::RedisThrottleStore;
use crate::state::AppState;
use crate::util::{hash_password_async, now, now_unix, verify_password_async};
use ai_store::models::{AppLoginLog, Org, OrgMember, UserAccount};
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use bee_orm::{Model, OrmError, Value as DbValue};
use poster::captcha::Answer;
use security_rust::throttle::{Throttle, ThrottleConfig, ThrottleDecision};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// 平台密码长度上下限（与注册/改密一致）。
const PASSWORD_MIN: usize = 8;
const PASSWORD_MAX: usize = 1024;
/// 平台用户名长度上下限（与注册一致）。
const USERNAME_MIN: usize = 3;
const USERNAME_MAX: usize = 64;

#[derive(Deserialize)]
pub struct AuthBody {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    /// `[app_auth] captcha = true` 时必填：`/api/v1/app/captcha/new` 返回的 `captcha_id`
    #[serde(default)]
    pub captcha_id: Option<String>,
    /// 答案：poster `Answer` 的 serde 表示（`{"Slider": 123.0}` 等）
    #[serde(default)]
    pub captcha: Option<Value>,
}

#[derive(Deserialize)]
pub struct UpdateMeBody {
    #[serde(default)]
    pub nickname: String,
}

#[derive(Deserialize)]
pub struct ChangePasswordBody {
    pub old_password: String,
    pub new_password: String,
}

fn coded(status: StatusCode, err: &'static str, msg: &str) -> ApiError {
    ApiError::Coded {
        status,
        err,
        msg: msg.into(),
        args: Value::Null,
    }
}

fn invalid_credentials() -> ApiError {
    coded(StatusCode::BAD_REQUEST, "auth.invalid_credentials", "用户名或密码错误")
}

fn captcha_invalid() -> ApiError {
    coded(StatusCode::BAD_REQUEST, "auth.captcha_invalid", "验证码错误")
}

fn account_disabled() -> ApiError {
    coded(StatusCode::FORBIDDEN, "auth.forbidden", "账号已被禁用")
}

/// 事务里任意唯一键冲突（实际只有 `username`）→ 409 `auth.username_taken`；
/// 其它错误保持原映射（500）。
fn username_taken(e: OrmError) -> ApiError {
    match ApiError::from(e) {
        ApiError::BadRequest(_) => {
            coded(StatusCode::CONFLICT, "auth.username_taken", "用户名已存在")
        }
        other => other,
    }
}

/// 注册 IP 限流桶；直连（`unknown`）不按 IP 限流（全员共桶会误伤）。
fn register_ip_key(ip: &str) -> Option<String> {
    (ip != "unknown").then(|| format!("register:ip:{ip}"))
}

/// 平台验证码守卫：`[app_auth] captcha = false` → `None`（启动不碰 Redis）。
pub fn build_captcha(cfg: &AppConfig) -> Result<Option<poster::Guard>, Box<dyn std::error::Error>> {
    if !cfg.app_auth().captcha {
        return Ok(None);
    }
    let prefix = format!("{}captcha:", cfg.redis_key_prefix());
    let storage = poster::storage::RedisStorage::new(cfg.redis_url(), &prefix)?;
    let manager = poster::captcha::CaptchaManager::with_config_and_storage(
        Arc::new(poster::PosterConfig::default()),
        Arc::new(storage),
    );
    let guard = poster::Guard::from_manager(Arc::new(manager))
        .map_err(|e| format!("初始化平台验证码存储失败: {e}"))?;
    Ok(Some(guard))
}

/// 平台限流闸门（登录账号/IP 与注册 IP 共用一套阈值，键前缀不同）。
/// `[app_auth] max_fail <= 0` 或 `lock_minutes <= 0` = 关闭。
pub fn app_throttle(
    cfg: &AppConfig,
) -> Result<Option<Arc<Throttle<RedisThrottleStore>>>, Box<dyn std::error::Error>> {
    let a = cfg.app_auth();
    if a.max_fail <= 0 || a.lock_minutes <= 0 {
        return Ok(None);
    }
    let store = RedisThrottleStore::new(cfg.redis_url(), cfg.redis_key_prefix())
        .map_err(|e| format!("初始化平台限流 Redis 客户端失败: {e}"))?;
    let secs = lock_secs(a.lock_minutes);
    Ok(Some(Arc::new(Throttle::new(
        store,
        ThrottleConfig {
            threshold: a.max_fail.min(u32::MAX as i64) as u32,
            window_secs: secs,
            ban_secs: secs,
        },
    ))))
}

/// 限流检查：Banned / 额度耗尽 → 429 `auth.throttled`；存储不可用失败开放（只告警）。
fn check_throttle(state: &AppState, keys: &[String]) -> Result<(), ApiError> {
    let Some(throttle) = &state.app_throttle else {
        return Ok(());
    };
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    match throttle.check_any(&refs, now_unix()) {
        ThrottleDecision::Banned { .. } | ThrottleDecision::Allow { remaining: 0 } => {
            Err(ApiError::throttled(state.cfg.app_auth().lock_minutes))
        }
        ThrottleDecision::Unavailable => {
            tracing::warn!("平台限流存储不可用，本次放行: {keys:?}");
            Ok(())
        }
        ThrottleDecision::Allow { .. } => Ok(()),
    }
}

/// 记一次失败；写失败只告警 —— 限流是纵深防御，不是主认证闸门。
fn record_failure_key(state: &AppState, key: &str) {
    let Some(throttle) = &state.app_throttle else {
        return;
    };
    if let Err(e) = throttle.record_failure(key, now_unix()) {
        tracing::warn!("平台限流计数失败 ({key}): {e}");
    }
}

/// 登录失败计两个维度：账号（谁被猜）+ IP（从哪猜的）。
fn record_login_failure(state: &AppState, username: &str, ip: &str) {
    record_failure_key(state, &user_key(username));
    if let Some(ik) = ip_key(ip) {
        record_failure_key(state, &ik);
    }
}

/// 验证码校验（启用时）：未带 / 答错 / 过期一律 400 `auth.captcha_invalid`。
fn verify_app_captcha(
    state: &AppState,
    captcha_id: Option<&str>,
    captcha: &Option<Value>,
    identity: &str,
) -> Result<(), ApiError> {
    let Some(guard) = &state.app_captcha else {
        return Ok(());
    };
    let key = captcha_id.map(str::trim).filter(|s| !s.is_empty());
    let answer = captcha
        .as_ref()
        .and_then(|v| serde_json::from_value::<Answer>(v.clone()).ok());
    let (Some(key), Some(answer)) = (key, answer) else {
        return Err(captcha_invalid());
    };
    match guard.verify_as(key, answer, identity) {
        Ok(true) => Ok(()),
        Ok(false) => Err(captcha_invalid()),
        // 存储故障是服务端问题（500），不是「你答错了」
        Err(e) => Err(ApiError::internal(format!("验证码存储故障: {e}"))),
    }
}

/// 写平台登录日志；失败只告警，不阻断登录 / 登出本身。
async fn write_app_login_log(
    state: &AppState,
    user_id: i64,
    username: &str,
    headers: &HeaderMap,
    status: i8,
    reason: &str,
) {
    let Ok(id) = state.next_id() else {
        tracing::warn!("生成平台登录日志 id 失败，跳过留档");
        return;
    };
    let log = AppLoginLog {
        id,
        user_id,
        username: username.chars().take(64).collect(),
        status,
        reason: reason.chars().take(64).collect(),
        ip: client_ip(headers),
        user_agent: user_agent(headers),
        created_at: now(),
    };
    if let Err(e) = log.insert(&state.db).await {
        tracing::warn!("写平台登录日志失败: {e}");
    }
}

/// 默认组织：个人组织优先，否则第一个；都不存在 → None。
fn pick_default_org(orgs: &[(i64, i8)]) -> Option<i64> {
    orgs.iter()
        .find(|(_, kind)| *kind == 0)
        .or_else(|| orgs.first())
        .map(|(id, _)| *id)
}

/// 平台验证码（公开）。
#[apidoc::title("平台验证码")]
#[apidoc::desc("**公开接口**。`[app_auth] captcha = false` 时返回 `{enabled:false}`；开启时返回 captcha_id + 图形数据")]
#[apidoc::url("/api/v1/app/captcha/new")]
#[apidoc::method("GET")]
#[apidoc::tag("平台认证")]
#[apidoc::response_status("200")]
pub async fn captcha_new(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let Some(guard) = &state.app_captcha else {
        return Ok(ok(json!({ "enabled": false })));
    };
    let v = guard
        .create_json(None)
        .map_err(|e| ApiError::internal(format!("生成验证码失败: {e}")))?;
    Ok(ok(json!({
        "enabled": true,
        "captcha_id": v.get("key").cloned().unwrap_or(Value::Null),
        "image": v.get("image").cloned().unwrap_or(Value::Null),
        "type": v.get("type").cloned().unwrap_or(Value::Null),
        "extra": v.get("extra").cloned().unwrap_or(Value::Null),
    })))
}

/// 平台注册：注册成功即建个人组织并返回 token。
#[apidoc::title("平台注册")]
#[apidoc::desc("用户名 3-64 字符、密码 8-1024 字符；同事务创建 `user_account` + 个人组织 `org` + `org_member(owner)`；按 IP 限流")]
#[apidoc::url("/api/v1/app/auth/register")]
#[apidoc::method("POST")]
#[apidoc::tag("平台认证")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("409")]
#[apidoc::response_status("429")]
pub async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    AppJson(body): AppJson<AuthBody>,
) -> Result<Json<Value>, ApiError> {
    let username = body.username.trim().to_string();
    let ip = client_ip(&headers);
    let reg_key = register_ip_key(&ip);
    if let Some(k) = &reg_key {
        check_throttle(&state, std::slice::from_ref(k))?;
    }
    // 验证码失败不计入注册限流
    verify_app_captcha(&state, body.captcha_id.as_deref(), &body.captcha, &ip)?;

    if username.chars().count() < USERNAME_MIN {
        return Err(ApiError::BadRequest("用户名长度需 3-64 个字符".into()));
    }
    check_len("username", &username, USERNAME_MAX)?;
    if body.password.chars().count() < PASSWORD_MIN {
        return Err(ApiError::BadRequest("密码长度需 8-1024 个字符".into()));
    }
    check_len("password", &body.password, PASSWORD_MAX)?;

    if let Some(k) = &reg_key {
        record_failure_key(&state, k);
    }

    let password_hash = hash_password_async(body.password)
        .await
        .map_err(ApiError::internal)?;
    let user_id = state.next_id()?;
    let org_id = state.next_id()?;
    let member_id = state.next_id()?;
    let ts = now();
    let org_name = format!("{username} 的个人空间");
    let retrieval = serde_json::to_string(state.cfg.rag())
        .map_err(|e| ApiError::internal(format!("序列化默认检索配置失败: {e}")))?;

    let mut conn = state.db.get().await.map_err(ApiError::from)?;
    conn.begin().await.map_err(ApiError::from)?;
    let result: Result<(), OrmError> = async {
        conn.execute(
            "INSERT INTO user_account (id, username, password_hash, nickname, status, \
             token_version, created_at, updated_at) VALUES (?, ?, ?, ?, 1, 1, ?, ?)",
            &[
                DbValue::from(user_id),
                DbValue::from(username.clone()),
                DbValue::from(password_hash),
                DbValue::from(username.clone()),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await?;
        conn.execute(
            "INSERT INTO org (id, kind, name, owner_user_id, status, monthly_token_quota, \
             default_chat_model_id, default_retrieval_config, created_at, updated_at) \
             VALUES (?, 0, ?, ?, 1, 0, 0, ?, ?, ?)",
            &[
                DbValue::from(org_id),
                DbValue::from(org_name),
                DbValue::from(user_id),
                DbValue::from(retrieval),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await?;
        conn.execute(
            "INSERT INTO org_member (id, org_id, user_id, role, created_at) \
             VALUES (?, ?, ?, 'owner', ?)",
            &[
                DbValue::from(member_id),
                DbValue::from(org_id),
                DbValue::from(user_id),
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
            return Err(username_taken(e));
        }
    }

    let token = sign_app_token(&state, user_id, 1)?;
    Ok(ok(json!({
        "token": token,
        "user": { "id": hid::enc(user_id), "username": username, "nickname": username }
    })))
}

/// 平台登录。
#[apidoc::title("平台登录")]
#[apidoc::desc("用户名 + 密码登录；受失败锁定（[app_auth] max_fail / lock_minutes，Redis）与图形验证码保护")]
#[apidoc::url("/api/v1/app/auth/login")]
#[apidoc::method("POST")]
#[apidoc::tag("平台认证")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("403")]
#[apidoc::response_status("429")]
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    AppJson(body): AppJson<AuthBody>,
) -> Result<Json<Value>, ApiError> {
    let username = body.username.trim().to_string();
    if username.is_empty() || body.password.is_empty() {
        return Err(ApiError::BadRequest("用户名和密码不能为空".into()));
    }
    // 超长输入在限流 / 查库 / argon2 之前截停（与普通错密码同一响应）
    if username.chars().count() > USERNAME_MAX || body.password.chars().count() > PASSWORD_MAX {
        return Err(invalid_credentials());
    }
    let ip = client_ip(&headers);
    let uk = user_key(&username);
    let mut keys = vec![uk.clone()];
    if let Some(ik) = ip_key(&ip) {
        keys.push(ik);
    }
    if let Err(e) = check_throttle(&state, &keys) {
        write_app_login_log(&state, 0, &username, &headers, 0, "locked").await;
        return Err(e);
    }
    if let Err(e) = verify_app_captcha(&state, body.captcha_id.as_deref(), &body.captcha, &ip) {
        // 验证码没过等于密码还没提交：不计入密码失败限流
        write_app_login_log(&state, 0, &username, &headers, 0, "captcha_invalid").await;
        return Err(e);
    }

    let user = UserAccount::query()
        .filter_eq("username", username.as_str())
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?;
    let Some(user) = user else {
        // 与「密码错误」付同样的 argon2 代价，抹平用户名枚举时差
        let _ = verify_password_async(body.password.clone(), DUMMY_PASSWORD_HASH.to_string()).await;
        write_app_login_log(&state, 0, &username, &headers, 0, "wrong_password").await;
        record_login_failure(&state, &username, &ip);
        return Err(invalid_credentials());
    };
    if !verify_password_async(body.password.clone(), user.password_hash.clone()).await {
        write_app_login_log(&state, user.id, &user.username, &headers, 0, "wrong_password").await;
        record_login_failure(&state, &username, &ip);
        return Err(invalid_credentials());
    }
    if user.status != 1 {
        write_app_login_log(&state, user.id, &user.username, &headers, 0, "disabled").await;
        record_login_failure(&state, &username, &ip);
        return Err(account_disabled());
    }

    let ts = now();
    state
        .db
        .execute(
            "UPDATE user_account SET last_login_at = ?, updated_at = ? WHERE id = ?",
            &[
                DbValue::from(ts),
                DbValue::from(ts),
                DbValue::from(user.id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let token = sign_app_token(&state, user.id, user.token_version)?;

    // 成功只清账号桶，IP 桶不清（共享桶不能被一次成功登录洗干净）
    if let Some(throttle) = &state.app_throttle {
        if let Err(e) = throttle.record_success(&uk) {
            tracing::warn!("平台登录成功后清零限流计数失败: {e}");
        }
    }
    write_app_login_log(&state, user.id, &user.username, &headers, 1, "ok").await;

    Ok(ok(json!({
        "token": token,
        "user": { "id": hid::enc(user.id), "username": user.username, "nickname": user.nickname }
    })))
}

/// 平台登出：`token_version + 1`，旧 token 立即失效。
#[apidoc::title("平台登出")]
#[apidoc::desc("token_version 自增，当前 token 立即失效")]
#[apidoc::url("/api/v1/app/auth/logout")]
#[apidoc::method("POST")]
#[apidoc::tag("平台认证")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("401")]
pub async fn logout(
    State(state): State<AppState>,
    auth: AppAuth,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    state
        .db
        .execute(
            "UPDATE user_account SET token_version = token_version + 1, updated_at = ? WHERE id = ?",
            &[DbValue::from(now()), DbValue::from(auth.user_id)],
        )
        .await
        .map_err(ApiError::from)?;
    write_app_login_log(&state, auth.user_id, &auth.username, &headers, 1, "logout").await;
    Ok(ok(Value::Null))
}

/// 当前用户 + 所属组织。
#[apidoc::title("平台个人信息")]
#[apidoc::desc("返回当前用户与所属组织列表（个人组织优先作为 default_org_id）")]
#[apidoc::url("/api/v1/app/me")]
#[apidoc::method("GET")]
#[apidoc::tag("平台用户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("401")]
pub async fn me(State(state): State<AppState>, auth: AppAuth) -> Result<Json<Value>, ApiError> {
    let user = UserAccount::query()
        .filter_eq("id", auth.user_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::Unauthorized)?;
    let members = OrgMember::query()
        .filter_eq("user_id", auth.user_id)
        .map_err(ApiError::from)?
        .order_by("id ASC")
        .all(&state.db)
        .await
        .map_err(ApiError::from)?;
    let mut orgs: Vec<(Org, String)> = Vec::new();
    for m in members {
        let org = Org::query()
            .filter_eq("id", m.org_id)
            .map_err(ApiError::from)?
            .one(&state.db)
            .await
            .map_err(ApiError::from)?;
        if let Some(org) = org {
            orgs.push((org, m.role));
        }
    }
    let default_org = pick_default_org(
        &orgs
            .iter()
            .map(|(o, _)| (o.id, o.kind))
            .collect::<Vec<_>>(),
    );
    let orgs_json: Vec<Value> = orgs
        .iter()
        .map(|(o, role)| {
            json!({
                "id": hid::enc(o.id),
                "name": o.name,
                "kind": o.kind,
                "role": role,
            })
        })
        .collect();
    Ok(ok(json!({
        "user": { "id": hid::enc(user.id), "username": user.username, "nickname": user.nickname },
        "orgs": orgs_json,
        "default_org_id": default_org.map(|id| json!(hid::enc(id))).unwrap_or(Value::Null),
    })))
}

/// 修改昵称。
#[apidoc::title("修改平台昵称")]
#[apidoc::desc("仅更新昵称")]
#[apidoc::url("/api/v1/app/me")]
#[apidoc::method("PUT")]
#[apidoc::tag("平台用户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("401")]
pub async fn update_me(
    State(state): State<AppState>,
    auth: AppAuth,
    AppJson(body): AppJson<UpdateMeBody>,
) -> Result<Json<Value>, ApiError> {
    check_len("nickname", &body.nickname, 64)?;
    state
        .db
        .execute(
            "UPDATE user_account SET nickname = ?, updated_at = ? WHERE id = ?",
            &[
                DbValue::from(body.nickname),
                DbValue::from(now()),
                DbValue::from(auth.user_id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(ok(Value::Null))
}

/// 修改密码：校验原密码 → argon2id 重哈希 → `token_version + 1`（旧 token 全失效）。
#[apidoc::title("修改平台密码")]
#[apidoc::desc("校验原密码后换成新密码（argon2id）；token_version 自增，旧 token 立即失效")]
#[apidoc::url("/api/v1/app/me/password")]
#[apidoc::method("PUT")]
#[apidoc::tag("平台用户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("401")]
pub async fn change_password(
    State(state): State<AppState>,
    auth: AppAuth,
    AppJson(body): AppJson<ChangePasswordBody>,
) -> Result<Json<Value>, ApiError> {
    if body.old_password.chars().count() > PASSWORD_MAX {
        return Err(ApiError::BadRequest("原密码错误".into()));
    }
    if body.new_password.chars().count() < PASSWORD_MIN {
        return Err(ApiError::BadRequest("新密码长度需 8-1024 个字符".into()));
    }
    check_len("new_password", &body.new_password, PASSWORD_MAX)?;
    let user = UserAccount::query()
        .filter_eq("id", auth.user_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::Unauthorized)?;
    if !verify_password_async(body.old_password, user.password_hash).await {
        return Err(ApiError::BadRequest("原密码错误".into()));
    }
    let password = hash_password_async(body.new_password)
        .await
        .map_err(ApiError::internal)?;
    state
        .db
        .execute(
            "UPDATE user_account SET password_hash = ?, token_version = token_version + 1, \
             updated_at = ? WHERE id = ?",
            &[
                DbValue::from(password),
                DbValue::from(now()),
                DbValue::from(auth.user_id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(ok(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_ip_key_skips_unknown() {
        assert_eq!(register_ip_key("unknown"), None);
        assert_eq!(
            register_ip_key("1.2.3.4").as_deref(),
            Some("register:ip:1.2.3.4")
        );
    }

    #[test]
    fn default_org_prefers_personal_then_first() {
        assert_eq!(pick_default_org(&[]), None);
        assert_eq!(pick_default_org(&[(10, 1), (11, 0), (12, 1)]), Some(11), "个人组织优先");
        assert_eq!(pick_default_org(&[(10, 1), (12, 1)]), Some(10), "没有个人组织取第一个");
    }
}
