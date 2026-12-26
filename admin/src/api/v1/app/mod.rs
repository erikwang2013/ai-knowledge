//! 平台用户接口（`/api/v1/app/...`）：注册 / 登录 / 个人资料 / 组织成员校验。
//! 与后台 `/api/v1` 是两套账号体系（`user_account` vs `admin`），鉴权用 [`crate::app_auth::AppAuth`]。

use crate::app_auth::AppUser;
use crate::config::AppConfig;
use crate::error::ApiError;
use crate::redis_ext::RedisThrottleStore;
use crate::state::AppState;
use crate::util::now_unix;
use ai_store::models::{Org, OrgMember};
use axum::http::StatusCode;
use security_rust::throttle::{Throttle, ThrottleConfig, ThrottleDecision};
use serde_json::Value;
use std::sync::Arc;
use tokio::task::spawn_blocking;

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
mod kb_submit;
pub mod upload;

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

/// 平台业务接口的每分钟限流桶（Redis 共享，固定窗口 60s）。
/// `limit == 0` 表示该桶关闭（不检查，也不写 Redis）。
#[derive(Clone)]
pub struct RateLimit {
    throttle: Option<Arc<Throttle<RedisThrottleStore>>>,
}

impl RateLimit {
    pub fn new(
        cfg: &AppConfig,
        per_min: u32,
        window_secs: u64,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        if per_min == 0 {
            return Ok(Self { throttle: None });
        }
        let store = RedisThrottleStore::new(cfg.redis_url(), cfg.redis_key_prefix())
            .map_err(|e| format!("初始化平台业务限流 Redis 客户端失败: {e}"))?;
        Ok(Self {
            throttle: Some(Arc::new(Throttle::new(
                store,
                ThrottleConfig {
                    threshold: per_min,
                    window_secs,
                    ban_secs: 0,
                },
            ))),
        })
    }

    /// 检查并消耗一次配额：额度耗尽 → 429 `auth.throttled`（args.minutes=1）。
    /// Redis 不可用时放行并告警（与登录限流同一降级口径）。
    pub async fn check(&self, key: String) -> Result<(), ApiError> {
        let Some(throttle) = self.throttle.clone() else {
            return Ok(());
        };
        let key_for_log = key.clone();
        let decision = spawn_blocking(move || {
            let now = now_unix();
            let decision = throttle.check_any(&[key.as_str()], now);
            if matches!(decision, ThrottleDecision::Allow { remaining } if remaining > 0) {
                // 本请求消耗一次配额；计数失败只告警（限流是纵深防御）
                if let Err(e) = throttle.record_failure(&key, now) {
                    tracing::warn!("平台业务限流计数失败 ({key}): {e}");
                }
            }
            decision
        })
        .await
        .map_err(|e| ApiError::internal(format!("限流检查任务失败: {e}")))?;
        match decision {
            ThrottleDecision::Banned { .. } | ThrottleDecision::Allow { remaining: 0 } => {
                Err(ApiError::throttled(1))
            }
            ThrottleDecision::Unavailable => {
                tracing::warn!("平台业务限流存储不可用，本次放行: {key_for_log}");
                Ok(())
            }
            ThrottleDecision::Allow { .. } => Ok(()),
        }
    }
}

/// 平台业务接口限流集合（`[app_auth] rate_*` 配置，默认值见 `AppAuthConf`）。
#[derive(Clone)]
pub struct AppRateLimits {
    register: RateLimit,
    upload: RateLimit,
    write: RateLimit,
    join: RateLimit,
    org_create: RateLimit,
    retrieve: RateLimit,
}

impl AppRateLimits {
    pub fn new(cfg: &AppConfig) -> Result<Self, Box<dyn std::error::Error>> {
        let a = cfg.app_auth();
        Ok(Self {
            register: RateLimit::new(cfg, a.rate_register_per_min, 60)?,
            upload: RateLimit::new(cfg, a.rate_upload_per_min, 60)?,
            write: RateLimit::new(cfg, a.rate_write_per_min, 60)?,
            join: RateLimit::new(cfg, a.rate_join_per_min, 60)?,
            org_create: RateLimit::new(cfg, a.rate_org_create_per_min, 60)?,
            retrieve: RateLimit::new(cfg, a.rate_retrieve_per_min, 60)?,
        })
    }

    pub async fn check_register(&self, ip: &str) -> Result<(), ApiError> {
        if ip == "unknown" {
            return Ok(());
        }
        self.register.check(format!("rate:register:ip:{ip}")).await
    }

    pub async fn check_upload(&self, user_id: i64) -> Result<(), ApiError> {
        self.upload
            .check(format!("rate:upload:user:{user_id}"))
            .await
    }

    pub async fn check_write(&self, user_id: i64) -> Result<(), ApiError> {
        self.write.check(format!("rate:write:user:{user_id}")).await
    }

    pub async fn check_join(&self, user_id: i64) -> Result<(), ApiError> {
        self.join.check(format!("rate:join:user:{user_id}")).await
    }

    pub async fn check_org_create(&self, user_id: i64) -> Result<(), ApiError> {
        self.org_create
            .check(format!("rate:org-create:user:{user_id}"))
            .await
    }

    pub async fn check_retrieve(&self, user_id: i64) -> Result<(), ApiError> {
        self.retrieve
            .check(format!("rate:retrieve:user:{user_id}"))
            .await
    }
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
