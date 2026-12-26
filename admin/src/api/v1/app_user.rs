//! 管理后台平台用户管理：列表 / 状态 / 重置密码。
//! 权限码 `kb:user:list` / `kb:user:edit`；绝不返回 `password_hash`。

use crate::api::page_size;
use crate::audit::{AuditDetail, Diff};
use crate::auth::Auth;
use crate::error::{ApiError, AppJson, AppPath, AppQuery, ok};
use crate::hid;
use crate::state::AppState;
use crate::util::{hash_password_async, now};
use ai_store::models::UserAccount;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use bee_orm::{OrmError, Row, Value as DbValue, decode};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// 与平台注册 / 改密一致：8-1024 个字符。
const PASSWORD_MIN: usize = 8;
const PASSWORD_MAX: usize = 1024;

#[derive(Deserialize)]
pub struct AppUserListQuery {
    pub page: Option<u32>,
    pub size: Option<u32>,
    pub keyword: Option<String>,
}

#[derive(Deserialize)]
pub struct AppUserStatusBody {
    pub status: i8,
}

#[derive(Deserialize)]
pub struct ResetPasswordBody {
    pub new_password: String,
    pub confirm_username: String,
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
            "app_user.invalid_status",
            "用户状态只能是 0 或 1",
        ));
    }
    Ok(())
}

fn check_password(p: &str) -> Result<(), ApiError> {
    let len = p.chars().count();
    if !(PASSWORD_MIN..=PASSWORD_MAX).contains(&len) {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "auth.invalid_password",
            "新密码长度需 8-1024 个字符",
        ));
    }
    Ok(())
}

/// 列表行：不含 `password_hash`，出参只查需要的列。
#[derive(Serialize)]
struct AppUserRow {
    #[serde(serialize_with = "crate::hid::ser_id")]
    id: i64,
    username: String,
    nickname: String,
    status: i8,
    #[serde(serialize_with = "crate::util::ser_opt_dt")]
    last_login_at: Option<NaiveDateTime>,
    #[serde(serialize_with = "crate::util::ser_dt")]
    created_at: NaiveDateTime,
}

impl AppUserRow {
    fn from_row(row: &Row) -> Result<Self, OrmError> {
        Ok(Self {
            id: decode(row, "id")?,
            username: decode(row, "username")?,
            nickname: decode(row, "nickname")?,
            status: decode(row, "status")?,
            last_login_at: decode(row, "last_login_at")?,
            created_at: decode(row, "created_at")?,
        })
    }
}

/// 关键字同时模糊匹配 username / nickname（两列 OR；值走绑定参数）。
fn app_user_filter(q: &AppUserListQuery) -> (String, Vec<DbValue>) {
    let mut conds: Vec<&str> = Vec::new();
    let mut params: Vec<DbValue> = Vec::new();
    if let Some(kw) = q
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        conds.push("(username LIKE ? OR nickname LIKE ?)");
        let pat = format!("%{kw}%");
        params.push(pat.clone().into());
        params.push(pat.into());
    }
    let where_sql = if conds.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conds.join(" AND "))
    };
    (where_sql, params)
}

#[apidoc::title("平台用户列表")]
#[apidoc::desc("关键字模糊匹配用户名 / 昵称 + 分页；不返回密码哈希")]
#[apidoc::url("/api/v1/app-users")]
#[apidoc::method("GET")]
#[apidoc::tag("平台用户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::query(name = "page", ty = "int", desc = "页码，从 1 开始，默认 1")]
#[apidoc::query(name = "size", ty = "int", desc = "每页条数，默认 10，上限 100")]
#[apidoc::query(name = "keyword", ty = "string", desc = "用户名 / 昵称模糊匹配")]
#[apidoc::response_status("200")]
#[apidoc::returned(name = "data", ty = "object", desc = "分页结果", children = [
            {name = "list", ty = "array", desc = "用户行：id / username / nickname / status / last_login_at / created_at"},
            {name = "total", ty = "int", desc = "总数"},
        ])]
pub async fn list(
    State(state): State<AppState>,
    auth: Auth,
    AppQuery(q): AppQuery<AppUserListQuery>,
) -> Result<Json<Value>, ApiError> {
    auth.require("kb:user:list")?;
    let (page, size) = page_size(q.page, q.size);
    let (where_sql, mut params) = app_user_filter(&q);
    let total = state
        .db
        .query(
            &format!("SELECT COUNT(*) AS n FROM erik_user_account{where_sql}"),
            &params,
        )
        .await
        .map_err(ApiError::from)?
        .first()
        .and_then(|r| r.get("n"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let offset = page.saturating_sub(1).saturating_mul(size);
    params.push(DbValue::from(size as i64));
    params.push(DbValue::from(offset as i64));
    let sql = format!(
        "SELECT id, username, nickname, status, last_login_at, created_at FROM erik_user_account\
         {where_sql} ORDER BY id DESC LIMIT ? OFFSET ?"
    );
    let rows = state
        .db
        .query(&sql, &params)
        .await
        .map_err(ApiError::from)?;
    let list: Vec<AppUserRow> = rows
        .iter()
        .map(AppUserRow::from_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(ApiError::from)?;
    Ok(ok(json!({ "list": list, "total": total })))
}

#[apidoc::title("启用 / 禁用平台用户")]
#[apidoc::desc(
    "status 只接受 0/1，否则 400 app_user.invalid_status；禁用后现有平台 JWT 立即 401，启用即恢复（不改 token_version）"
)]
#[apidoc::url("/api/v1/app-users/{id}/status")]
#[apidoc::method("PUT")]
#[apidoc::tag("平台用户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::route_param(
    name = "id",
    ty = "string",
    required,
    desc = "平台用户对外 id（hashids 短串）"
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
    AppJson(body): AppJson<AppUserStatusBody>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:user:edit")?;
    let id = hid::dec(&id)?;
    check_status(body.status)?;
    let user = UserAccount::query()
        .filter_eq("id", id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::NotFound)?;
    state
        .db
        .execute(
            "UPDATE erik_user_account SET status = ?, updated_at = ? WHERE id = ?",
            &[
                DbValue::from(body.status),
                DbValue::from(now()),
                DbValue::from(id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let changes = Diff::default()
        .field("status", user.status, body.status)
        .done();
    Ok((changes, ok(Value::Null)))
}

#[apidoc::title("管理员重置平台用户密码")]
#[apidoc::desc(
    "防呆：confirm_username 必须与目标用户名完全一致（否则 400 app_user.confirm_mismatch 且不改动）；新密码 8-1024 字符（否则 400 auth.invalid_password）；argon2id 重哈希并 token_version+1；不记录明文密码"
)]
#[apidoc::url("/api/v1/app-users/{id}/password")]
#[apidoc::method("PUT")]
#[apidoc::tag("平台用户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::route_param(
    name = "id",
    ty = "string",
    required,
    desc = "平台用户对外 id（hashids 短串）"
)]
#[apidoc::param(
    name = "new_password",
    ty = "string",
    required,
    desc = "新密码，8-1024 个字符"
)]
#[apidoc::param(
    name = "confirm_username",
    ty = "string",
    required,
    desc = "目标用户名（必须完全一致）"
)]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("404")]
#[apidoc::returned(name = "data", ty = "null", desc = "无数据（成功时固定为 null）")]
pub async fn reset_password(
    State(state): State<AppState>,
    auth: Auth,
    AppPath(id): AppPath<String>,
    AppJson(body): AppJson<ResetPasswordBody>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:user:edit")?;
    let id = hid::dec(&id)?;
    let user = UserAccount::query()
        .filter_eq("id", id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::NotFound)?;
    if body.confirm_username != user.username {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "app_user.confirm_mismatch",
            "确认用户名与目标用户不一致",
        ));
    }
    check_password(&body.new_password)?;
    let password_hash = hash_password_async(body.new_password)
        .await
        .map_err(ApiError::internal)?;
    state
        .db
        .execute(
            "UPDATE erik_user_account SET password_hash = ?, token_version = token_version + 1, \
             updated_at = ? WHERE id = ?",
            &[
                DbValue::from(password_hash),
                DbValue::from(now()),
                DbValue::from(id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let changes = Diff::default().masked("password", true).done();
    Ok((changes, ok(Value::Null)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_matches_username_or_nickname_with_bound_params() {
        let q = AppUserListQuery {
            page: None,
            size: None,
            keyword: Some("  ali ".into()),
        };
        let (sql, params) = app_user_filter(&q);
        assert_eq!(sql, " WHERE (username LIKE ? OR nickname LIKE ?)");
        assert_eq!(
            params,
            vec![DbValue::Text("%ali%".into()), DbValue::Text("%ali%".into())]
        );

        let q = AppUserListQuery {
            page: None,
            size: None,
            keyword: Some("   ".into()),
        };
        let (sql, params) = app_user_filter(&q);
        assert_eq!(sql, "");
        assert!(params.is_empty());
    }

    #[test]
    fn status_and_password_validation_codes_are_stable() {
        for ok in [0, 1] {
            assert!(check_status(ok).is_ok());
        }
        let ApiError::Coded { status, err, .. } = check_status(9).unwrap_err() else {
            panic!("应是 Coded")
        };
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(err, "app_user.invalid_status");

        let ApiError::Coded { status, err, .. } = check_password("short").unwrap_err() else {
            panic!("应是 Coded")
        };
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(err, "auth.invalid_password");
        assert!(check_password("12345678").is_ok());
        assert!(check_password(&"x".repeat(PASSWORD_MAX)).is_ok());
        assert!(check_password(&"x".repeat(PASSWORD_MAX + 1)).is_err());
    }
}
