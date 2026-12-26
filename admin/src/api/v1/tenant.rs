//! 管理后台租户（组织）管理：列表 / 详情 / 状态 / 月 token 配额。
//! 权限码 `kb:tenant:list` / `kb:tenant:edit`；id 对外为 hashids 短串。

use crate::api::{PagingExt, ids_to_values, page_size};
use crate::audit::{AuditDetail, Diff};
use crate::auth::Auth;
use crate::error::{ApiError, AppJson, AppPath, AppQuery, ok};
use crate::hid;
use crate::state::AppState;
use crate::util::now;
use ai_store::models::{Org, UserAccount};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use bee_orm::Value as DbValue;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct TenantListQuery {
    pub page: Option<u32>,
    pub size: Option<u32>,
    pub keyword: Option<String>,
}

#[derive(Deserialize)]
pub struct TenantStatusBody {
    pub status: i8,
}

#[derive(Deserialize)]
pub struct TenantQuotaBody {
    pub monthly_token_quota: i64,
}

fn coded(status: StatusCode, err: &'static str, msg: &str) -> ApiError {
    ApiError::Coded {
        status,
        err,
        msg: msg.into(),
        args: Value::Null,
    }
}

fn check_status(status: i8) -> Result<(), ApiError> {
    if !matches!(status, 0 | 1) {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "tenant.invalid_status",
            "租户状态只能是 0 或 1",
        ));
    }
    Ok(())
}

/// `0` = 不限；负数拒绝（`i64` 上限由 JSON 提取层兜底）。
fn check_quota(q: i64) -> Result<(), ApiError> {
    if q < 0 {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "tenant.invalid_quota",
            "月 token 配额不能为负数（0 表示不限）",
        ));
    }
    Ok(())
}

fn tenant_json(o: &Org, owner: Option<&UserAccount>) -> Value {
    json!({
        "id": hid::enc(o.id),
        "kind": o.kind,
        "name": o.name,
        "status": o.status,
        "monthly_token_quota": o.monthly_token_quota,
        "owner": owner.map(|u| json!({
            "id": hid::enc(u.id),
            "username": u.username,
            "nickname": u.nickname,
        })),
    })
}

/// 一批 organization 的 owner 一次查回（避免列表逐行查库）。
async fn owners(state: &AppState, orgs: &[Org]) -> Result<HashMap<i64, UserAccount>, ApiError> {
    let mut ids: Vec<i64> = orgs
        .iter()
        .map(|o| o.owner_user_id)
        .filter(|id| *id > 0)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let vals = ids_to_values(&ids);
    let users = UserAccount::query()
        .filter_in("id", &vals)
        .map_err(ApiError::from)?
        .all(&state.db)
        .await
        .map_err(ApiError::from)?;
    Ok(users.into_iter().map(|u| (u.id, u)).collect())
}

#[apidoc::title("租户列表")]
#[apidoc::desc("关键字按租户名称模糊匹配 + 分页；id 为 hashid 短串，owner 为所属用户摘要")]
#[apidoc::url("/api/v1/tenants")]
#[apidoc::method("GET")]
#[apidoc::tag("租户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::query(name = "page", ty = "int", desc = "页码，从 1 开始，默认 1")]
#[apidoc::query(name = "size", ty = "int", desc = "每页条数，默认 10，上限 100")]
#[apidoc::query(name = "keyword", ty = "string", desc = "租户名称模糊匹配")]
#[apidoc::response_status("200")]
#[apidoc::returned(name = "data", ty = "object", desc = "分页结果", children = [
            {name = "list", ty = "array", desc = "租户行：id / kind / name / status / monthly_token_quota / owner{id,username,nickname}"},
            {name = "total", ty = "int", desc = "总数"},
        ])]
pub async fn list(
    State(state): State<AppState>,
    auth: Auth,
    AppQuery(q): AppQuery<TenantListQuery>,
) -> Result<Json<Value>, ApiError> {
    auth.require("kb:tenant:list")?;
    let (page, size) = page_size(q.page, q.size);
    let mut qs = Org::query();
    if let Some(kw) = q
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        qs = qs.filter_contains("name", kw).map_err(ApiError::from)?;
    }
    let (rows, total) = qs
        .order_by("id DESC")
        .fetch_page(&state.db, page, size)
        .await
        .map_err(ApiError::from)?;
    let owners = owners(&state, &rows).await?;
    let list: Vec<Value> = rows
        .iter()
        .map(|o| tenant_json(o, owners.get(&o.owner_user_id)))
        .collect();
    Ok(ok(json!({ "list": list, "total": total })))
}

#[apidoc::title("租户详情")]
#[apidoc::desc("租户字段 + owner 摘要；id 非法 400，不存在 404")]
#[apidoc::url("/api/v1/tenants/{id}")]
#[apidoc::method("GET")]
#[apidoc::tag("租户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::route_param(
    name = "id",
    ty = "string",
    required,
    desc = "租户对外 id（hashids 短串）"
)]
#[apidoc::response_status("200")]
#[apidoc::response_status("404")]
#[apidoc::returned(name = "data", ty = "object", desc = "租户对象", children = [
            {name = "id", ty = "string", required, desc = "对外 id（hashids 短串）"},
            {name = "kind", ty = "int", desc = "0 个人 / 1 企业"},
            {name = "name", ty = "string", desc = "租户名称"},
            {name = "status", ty = "int", desc = "1 启用 / 0 禁用"},
            {name = "monthly_token_quota", ty = "int", desc = "月 token 配额（0 = 不限）"},
            {name = "owner", ty = "object", desc = "所属用户摘要 {id, username, nickname}"},
        ])]
pub async fn detail(
    State(state): State<AppState>,
    auth: Auth,
    AppPath(id): AppPath<String>,
) -> Result<Json<Value>, ApiError> {
    auth.require("kb:tenant:list")?;
    let id = hid::dec(&id)?;
    let o = Org::query()
        .filter_eq("id", id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::NotFound)?;
    let owner = UserAccount::query()
        .filter_eq("id", o.owner_user_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?;
    Ok(ok(tenant_json(&o, owner.as_ref())))
}

#[apidoc::title("启用 / 禁用租户")]
#[apidoc::desc(
    "status 只接受 0/1，否则 400 tenant.invalid_status；只改租户状态，不影响 owner 的平台登录"
)]
#[apidoc::url("/api/v1/tenants/{id}/status")]
#[apidoc::method("PUT")]
#[apidoc::tag("租户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::route_param(
    name = "id",
    ty = "string",
    required,
    desc = "租户对外 id（hashids 短串）"
)]
#[apidoc::param(name = "status", ty = "int", required, desc = "状态：1 启用 / 0 禁用")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("404")]
#[apidoc::returned(name = "data", ty = "null", desc = "无数据（成功时固定为 null）")]
pub async fn set_status(
    State(state): State<AppState>,
    auth: Auth,
    AppPath(id): AppPath<String>,
    AppJson(body): AppJson<TenantStatusBody>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:tenant:edit")?;
    let id = hid::dec(&id)?;
    check_status(body.status)?;
    let o = Org::query()
        .filter_eq("id", id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::NotFound)?;
    state
        .db
        .execute(
            "UPDATE erik_org SET status = ?, updated_at = ? WHERE id = ?",
            &[
                DbValue::from(body.status),
                DbValue::from(now()),
                DbValue::from(id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let changes = Diff::default()
        .field("status", o.status, body.status)
        .done();
    Ok((changes, ok(Value::Null)))
}

#[apidoc::title("设置租户月 token 配额")]
#[apidoc::desc(
    "monthly_token_quota 必须 >= 0（0 = 不限）；负数 400 tenant.invalid_quota，超过 i64 上限由 JSON 提取拒绝"
)]
#[apidoc::url("/api/v1/tenants/{id}/quota")]
#[apidoc::method("PUT")]
#[apidoc::tag("租户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::route_param(
    name = "id",
    ty = "string",
    required,
    desc = "租户对外 id（hashids 短串）"
)]
#[apidoc::param(
    name = "monthly_token_quota",
    ty = "int",
    required,
    desc = "月 token 配额（>= 0，0 = 不限）"
)]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("404")]
#[apidoc::returned(name = "data", ty = "null", desc = "无数据（成功时固定为 null）")]
pub async fn set_quota(
    State(state): State<AppState>,
    auth: Auth,
    AppPath(id): AppPath<String>,
    AppJson(body): AppJson<TenantQuotaBody>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:tenant:edit")?;
    let id = hid::dec(&id)?;
    check_quota(body.monthly_token_quota)?;
    let o = Org::query()
        .filter_eq("id", id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::NotFound)?;
    state
        .db
        .execute(
            "UPDATE erik_org SET monthly_token_quota = ?, updated_at = ? WHERE id = ?",
            &[
                DbValue::from(body.monthly_token_quota),
                DbValue::from(now()),
                DbValue::from(id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let changes = Diff::default()
        .field(
            "monthly_token_quota",
            o.monthly_token_quota,
            body.monthly_token_quota,
        )
        .done();
    Ok((changes, ok(Value::Null)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_and_quota_validation_codes_are_stable() {
        for ok in [0, 1] {
            assert!(check_status(ok).is_ok());
        }
        let ApiError::Coded { status, err, .. } = check_status(9).unwrap_err() else {
            panic!("应是 Coded")
        };
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(err, "tenant.invalid_status");

        assert!(check_quota(0).is_ok());
        assert!(check_quota(1000).is_ok());
        let ApiError::Coded { status, err, .. } = check_quota(-1).unwrap_err() else {
            panic!("应是 Coded")
        };
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(err, "tenant.invalid_quota");
    }
}
