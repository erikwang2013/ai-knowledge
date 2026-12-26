//! 平台用户 JWT 与 [`AppAuth`] 提取器。
//!
//! 与后台管理员的 `crate::auth` 完全隔离：不同密钥（`[app_auth] jwt_secret`）、
//! 不同 issuer/audience、claims 里带 `typ = "app"`，两边 token 互不相认。

use crate::config::AppConfig;
use crate::error::ApiError;
use crate::state::AppState;
use ai_store::models::UserAccount;
use axum::extract::FromRequestParts;
use axum::http::header;
use axum::http::request::Parts;
use jwt_rust::config::JwtConfig;
use jwt_rust::{Jwt, JwtError};
use serde::{Deserialize, Serialize};
use std::ops::Deref;
use std::sync::Arc;

/// 平台 token 的 issuer/audience；与后台 `bee-rust-admin` 不同是类型隔离的一层。
const APP_JWT_ISSUER: &str = "ai-knowledge-app";
/// claims 里的类型标记：即使密钥配错也不认 admin token。
const APP_JWT_TYP: &str = "app";

/// payload：`iss/aud/iat/nbf/exp/jti` 由 jwt-rust 写入并校验。
#[derive(Debug, Serialize, Deserialize)]
pub struct AppJwtClaims {
    /// user_account.id（字符串形式，与后台 `sub: i64` 天然区分）
    pub sub: String,
    /// token_version：登出 / 改密 / 禁用后旧 token 失效
    pub ver: i64,
    /// 固定 `"app"`
    pub typ: String,
    /// jwt-rust `encode` 会覆盖成真实过期时间；`default` 让构造时不必填
    #[serde(default)]
    pub exp: i64,
}

/// 按 `[app_auth]` 组装平台 Jwt（启动时建一次放进 `AppState::app_jwt`）。
pub fn build_app_jwt(cfg: &AppConfig) -> Result<Jwt, JwtError> {
    let a = cfg.app_auth();
    let config = JwtConfig {
        secret_key: a.jwt_secret.clone(),
        algorithm: "HS256".into(),
        issuer: APP_JWT_ISSUER.into(),
        audience: APP_JWT_ISSUER.into(),
        default_expire: app_expire_secs(cfg).max(0) as u64,
        ..JwtConfig::default()
    };
    Jwt::new(config, Arc::new(crate::auth::NoBlacklist))
}

/// `[app_auth] jwt_expire_hours` → 秒。
pub fn app_expire_secs(cfg: &AppConfig) -> i64 {
    cfg.app_auth().jwt_expire_hours * 3600
}

/// 签发平台 token；用了当前 `user_account.token_version` 作为 `ver`。
pub fn sign_app_token(state: &AppState, user_id: i64, ver: i64) -> Result<String, ApiError> {
    let claims = AppJwtClaims {
        sub: user_id.to_string(),
        ver,
        typ: APP_JWT_TYP.into(),
        exp: 0,
    };
    state
        .app_jwt
        .encode(&claims, Some(app_expire_secs(&state.cfg).max(0) as u64))
        .map_err(|e| ApiError::internal(format!("签发平台 token 失败: {e}")))
}

/// 校验平台 token：签名 / exp / iss / aud 由 jwt-rust 校验，这里再要求 `typ == "app"`。
pub fn verify_app_token(jwt: &Jwt, token: &str) -> Result<AppJwtClaims, ApiError> {
    let claims = jwt
        .decode_as::<AppJwtClaims>(token)
        .map_err(|_| ApiError::Unauthorized)?;
    if claims.typ != APP_JWT_TYP {
        return Err(ApiError::Unauthorized);
    }
    Ok(claims)
}

/// 已认证的平台用户（`FromRequestParts` 验收后才能拿到）。
#[derive(Debug, Clone)]
pub struct AppUser {
    pub user_id: i64,
    pub username: String,
    #[allow(dead_code)]
    pub token_version: i64,
}

/// 平台接口的鉴权提取器：`Authorization: Bearer <app token>`。
/// 校验失败 / 用户不存在 / 被禁用 / token_version 不匹配一律 401。
#[derive(Debug, Clone)]
pub struct AppAuth(pub AppUser);

impl Deref for AppAuth {
    type Target = AppUser;
    fn deref(&self) -> &AppUser {
        &self.0
    }
}

impl FromRequestParts<AppState> for AppAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        crate::feature::ensure(
            state.cfg.features.platform_users_enabled,
            "platform_users_enabled",
        )?;
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(ApiError::Unauthorized)?;

        let claims = verify_app_token(&state.app_jwt, token)?;
        let user_id: i64 = claims.sub.parse().map_err(|_| ApiError::Unauthorized)?;

        let user = UserAccount::query()
            .filter_eq("id", user_id)
            .map_err(ApiError::from)?
            .one(&state.db)
            .await
            .map_err(ApiError::from)?
            .ok_or(ApiError::Unauthorized)?;

        if user.status != 1 || user.token_version != claims.ver {
            return Err(ApiError::Unauthorized);
        }

        Ok(AppAuth(AppUser {
            user_id: user.id,
            username: user.username,
            token_version: user.token_version,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> AppConfig {
        AppConfig::from_str_for_test("").expect("conf/app.conf.test 可解析")
    }

    #[test]
    fn app_token_roundtrip_and_claims() {
        let c = cfg();
        let jwt = build_app_jwt(&c).unwrap();
        let claims = AppJwtClaims {
            sub: "42".into(),
            ver: 7,
            typ: APP_JWT_TYP.into(),
            exp: 0,
        };
        let token = jwt
            .encode(&claims, Some(app_expire_secs(&c) as u64))
            .unwrap();
        let got = verify_app_token(&jwt, &token).unwrap();
        assert_eq!(got.sub, "42");
        assert_eq!(got.ver, 7);
        assert_eq!(got.typ, "app");
        assert!(got.exp > 0, "exp 由 jwt-rust 写入");
    }

    /// 类型隔离：admin token 进不来平台接口，平台 token 也进不去后台接口；
    /// 同密钥下 `typ` 不符同样拒绝（纵深防御）；换密钥/篡改则校验失败。
    #[test]
    fn admin_and_app_tokens_are_isolated() {
        let c = cfg();
        let app_jwt = build_app_jwt(&c).unwrap();
        let admin_jwt = crate::auth::build_jwt(&c).unwrap();
        let (admin_token, _) = crate::auth::sign_token(&admin_jwt, 1, 1, 0, 3600).unwrap();
        assert!(
            verify_app_token(&app_jwt, &admin_token).is_err(),
            "admin token 不得通过 AppAuth"
        );

        let claims = AppJwtClaims {
            sub: "42".into(),
            ver: 1,
            typ: "app".into(),
            exp: 0,
        };
        let app_token = app_jwt.encode(&claims, Some(3600)).unwrap();
        assert!(
            crate::auth::verify_token(&admin_jwt, &app_token).is_err(),
            "平台 token 不得通过后台鉴权"
        );

        let wrong_typ = AppJwtClaims {
            typ: "admin".into(),
            ..claims
        };
        let bad = app_jwt.encode(&wrong_typ, Some(3600)).unwrap();
        assert!(
            verify_app_token(&app_jwt, &bad).is_err(),
            "typ 不符必须拒绝"
        );

        let mut other = cfg();
        other.app_auth.jwt_secret = "another-app-secret-0123456789abcdef".into();
        let other_jwt = build_app_jwt(&other).unwrap();
        assert!(
            verify_app_token(&other_jwt, &app_token).is_err(),
            "换密钥不认"
        );
        assert!(verify_app_token(&app_jwt, "garbage").is_err());
    }
}
