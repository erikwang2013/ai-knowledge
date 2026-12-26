//! 业务关停开关（`[features]`）：按路径与请求方法在入口统一拦截，返回 503 `feature.disabled`。
//! 默认全部开启；关停只影响对应入口，读接口与已存数据保留。

use crate::config::FeaturesConf;
use crate::error::ApiError;
use crate::state::AppState;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

pub fn disabled(feature: &'static str) -> ApiError {
    ApiError::Coded {
        status: StatusCode::SERVICE_UNAVAILABLE,
        err: "feature.disabled",
        msg: format!("功能已暂时关闭：{feature}"),
        args: json!({ "feature": feature }),
    }
}

pub fn ensure(enabled: bool, feature: &'static str) -> Result<(), ApiError> {
    if enabled {
        Ok(())
    } else {
        Err(disabled(feature))
    }
}

/// 纯函数判定：返回被关停的开关名（`None` = 放行）。
pub fn blocked_feature(f: &FeaturesConf, method: &Method, path: &str) -> Option<&'static str> {
    let seg: Vec<&str> = path.trim_matches('/').split('/').collect();
    if seg.first() != Some(&"api") || seg.get(1) != Some(&"v1") {
        return None;
    }
    let rest = &seg[2..];
    if rest == ["auth", "login"] && *method == Method::POST && !f.admin_login_enabled {
        return Some("admin_login_enabled");
    }
    if rest.first() == Some(&"app") {
        if !f.platform_api_enabled {
            return Some("platform_api_enabled");
        }
        let sub = &rest[1..];
        if *method == Method::POST && sub == ["auth", "login"] {
            if !f.platform_users_enabled {
                return Some("platform_users_enabled");
            }
            if !f.platform_login_enabled {
                return Some("platform_login_enabled");
            }
        }
        if *method == Method::POST && sub == ["auth", "register"] {
            if !f.platform_users_enabled {
                return Some("platform_users_enabled");
            }
            if !f.platform_register_enabled {
                return Some("platform_register_enabled");
            }
        }
        if *method == Method::POST {
            if sub == ["orgs"] && !f.platform_org_create_enabled {
                return Some("platform_org_create_enabled");
            }
            if sub == ["orgs", "join"] && !f.platform_org_join_enabled {
                return Some("platform_org_join_enabled");
            }
            if sub.len() == 2
                && sub[0] == "kb-upload"
                && matches!(sub[1], "preprocess" | "chunk")
                && !f.platform_file_upload_enabled
            {
                return Some("platform_file_upload_enabled");
            }
            if sub.len() == 3
                && sub[0] == "kbs"
                && sub[2] == "documents"
                && !f.platform_document_submit_enabled
            {
                return Some("platform_document_submit_enabled");
            }
            if sub.len() == 3
                && sub[0] == "kbs"
                && sub[2] == "retrieve-test"
                && !f.platform_retrieval_test_enabled
            {
                return Some("platform_retrieval_test_enabled");
            }
        }
        let kb_write = *method != Method::GET
            && matches!(
                sub.first(),
                Some(&"kbs" | &"documents" | &"chunks" | &"kb-upload")
            )
            && !(sub.len() == 3
                && sub[0] == "kbs"
                && sub[2] == "retrieve-test"
                && *method == Method::POST);
        if kb_write && !f.platform_kb_write_enabled {
            return Some("platform_kb_write_enabled");
        }
        let org_manage = *method != Method::GET
            && sub.first() == Some(&"orgs")
            && sub.len() >= 3
            && matches!(sub[2], "invites" | "members" | "settings");
        if org_manage && !f.platform_org_manage_enabled {
            return Some("platform_org_manage_enabled");
        }
    }
    if matches!(rest.first(), Some(&"llm-providers" | &"llm-models"))
        && *method != Method::GET
        && !f.model_manage_enabled
    {
        return Some("model_manage_enabled");
    }
    None
}

pub async fn gate_mw(State(state): State<AppState>, req: Request, next: Next) -> Response {
    if let Some(feature) = blocked_feature(&state.cfg.features, req.method(), req.uri().path()) {
        return disabled(feature).into_response();
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_expected_paths_only() {
        let mut f = FeaturesConf::default();
        assert_eq!(
            blocked_feature(&f, &Method::GET, "/api/v1/app/kbs?org_id=1"),
            None
        );
        f.platform_api_enabled = false;
        assert_eq!(
            blocked_feature(&f, &Method::GET, "/api/v1/app/models"),
            Some("platform_api_enabled")
        );
        assert_eq!(blocked_feature(&f, &Method::GET, "/api/v1/health"), None);
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/llm-providers"),
            None,
            "总开关只管平台 API，不影响管理后台"
        );
        f.platform_api_enabled = true;
        f.platform_kb_write_enabled = false;
        f.platform_document_submit_enabled = false;
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/kbs/abc1/documents"),
            Some("platform_document_submit_enabled"),
            "先命中更具体的提交开关"
        );
        f.platform_document_submit_enabled = true;
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/kbs/abc1/documents"),
            Some("platform_kb_write_enabled")
        );
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/kbs/abc1/retrieve-test"),
            None,
            "检索测试是只读，不受 KB 写开关影响"
        );
        assert_eq!(blocked_feature(&f, &Method::GET, "/api/v1/app/kbs"), None);
        f.platform_retrieval_test_enabled = false;
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/kbs/abc1/retrieve-test"),
            Some("platform_retrieval_test_enabled")
        );
        f.platform_file_upload_enabled = false;
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/kb-upload/preprocess"),
            Some("platform_file_upload_enabled")
        );
        f.platform_org_create_enabled = false;
        f.platform_org_join_enabled = false;
        f.platform_org_manage_enabled = false;
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/orgs"),
            Some("platform_org_create_enabled")
        );
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/orgs/join"),
            Some("platform_org_join_enabled")
        );
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/orgs/o1/invites"),
            Some("platform_org_manage_enabled")
        );
        assert_eq!(
            blocked_feature(&f, &Method::PUT, "/api/v1/app/orgs/o1/settings"),
            Some("platform_org_manage_enabled")
        );
        assert_eq!(
            blocked_feature(&f, &Method::GET, "/api/v1/app/orgs/o1/members"),
            None
        );
        f.model_manage_enabled = false;
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/llm-providers"),
            Some("model_manage_enabled")
        );
        assert_eq!(
            blocked_feature(&f, &Method::GET, "/api/v1/llm-providers/presets"),
            None
        );
        f.admin_login_enabled = false;
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/auth/login"),
            Some("admin_login_enabled")
        );
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/auth/login"),
            None,
            "总开关已恢复为 true 时只看平台开关"
        );
        f.platform_users_enabled = false;
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/auth/login"),
            Some("platform_users_enabled")
        );
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/auth/register"),
            Some("platform_users_enabled")
        );
        f.platform_users_enabled = true;
        f.platform_login_enabled = false;
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/auth/login"),
            Some("platform_login_enabled")
        );
        f.platform_login_enabled = true;
        f.platform_register_enabled = false;
        assert_eq!(
            blocked_feature(&f, &Method::POST, "/api/v1/app/auth/register"),
            Some("platform_register_enabled")
        );
    }
}
