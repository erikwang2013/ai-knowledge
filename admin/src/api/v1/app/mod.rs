// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! 平台用户接口（`/api/v1/app/...`）：注册 / 登录 / 个人资料 / 组织成员校验。
//! 与后台 `/api/v1` 是两套账号体系（`user_account` vs `admin`），鉴权用 [`crate::app_auth::AppAuth`]。

use crate::app_auth::AppUser;
use crate::error::ApiError;
use crate::state::AppState;
use ai_store::models::{Org, OrgMember};
use axum::http::StatusCode;
use serde_json::Value;

pub mod auth;
pub use self::auth::*;
pub mod orgs;
pub use self::orgs::*;
pub mod models;
pub use self::models::*;
mod kb_shared;
pub mod kbs;
pub use self::kbs::*;
pub mod documents;
pub use self::documents::*;
pub mod chunks;
pub use self::chunks::*;
pub mod upload;
mod kb_submit;

/// 组织成员校验（后续组织/知识库接口共用）：必须是组织成员，返回其角色。
pub async fn require_member(
    state: &AppState,
    user: &AppUser,
    org_id: i64,
) -> Result<String, ApiError> {
    let org = Org::query()
        .filter_eq("id", org_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?;
    if org.is_none() {
        return Err(ApiError::NotFound);
    }
    let member = OrgMember::query()
        .filter_eq("org_id", org_id)
        .map_err(ApiError::from)?
        .filter_eq("user_id", user.user_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?;
    match member {
        Some(m) => Ok(m.role),
        None => Err(ApiError::NotFound),
    }
}

/// 组织管理员校验（owner / admin），否则 403 `org.role_denied`。
pub async fn require_admin(
    state: &AppState,
    user: &AppUser,
    org_id: i64,
) -> Result<String, ApiError> {
    let role = require_member(state, user, org_id).await?;
    if can_admin(&role) {
        return Ok(role);
    }
    Err(ApiError::Coded {
        status: StatusCode::FORBIDDEN,
        err: "org.role_denied",
        msg: "无权执行此操作".into(),
        args: Value::Null,
    })
}

fn can_admin(role: &str) -> bool {
    matches!(role, "owner" | "admin")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn org_admin_roles() {
        assert!(can_admin("owner"));
        assert!(can_admin("admin"));
        assert!(!can_admin("member"));
        assert!(!can_admin(""));
    }
}
