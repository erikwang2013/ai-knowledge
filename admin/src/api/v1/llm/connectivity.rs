//! 模型连通性测试接口。

use super::{load_model, load_provider, run_connectivity};
use crate::audit::AuditDetail;
use crate::auth::Auth;
use crate::error::{ApiError, AppPath, ok};
use crate::hid;
use crate::state::AppState;
use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};

#[apidoc::title("测试模型连通性")]
#[apidoc::desc("始终 200 返回 {ok, latency_ms, message, model_name, kind}")]
#[apidoc::url("/api/v1/llm-models/{id}/test")]
#[apidoc::method("POST")]
#[apidoc::tag("模型管理")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::route_param(name = "id", ty = "string", required, desc = "模型对外 id")]
#[apidoc::response_status("200")]
#[apidoc::response_status("404")]
pub async fn test_model(
    State(state): State<AppState>,
    auth: Auth,
    AppPath(id): AppPath<String>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:model:test")?;
    crate::feature::ensure(state.cfg.features.model_test_enabled, "model_test_enabled")?;
    let id = hid::dec(&id)?;
    let model = load_model(&state, id).await?;
    let provider = load_provider(&state, model.provider_id).await?;
    let (ok_flag, latency_ms, message) = run_connectivity(&state, &provider, &model).await?;
    let data = json!({
        "ok": ok_flag,
        "latency_ms": latency_ms,
        "message": message,
        "provider_id": hid::enc(provider.id),
        "provider_name": provider.name,
        "model_id": hid::enc(model.id),
        "model_name": model.model_name,
        "kind": model.kind,
    });
    let changes = AuditDetail(json!({
        "provider": provider.name,
        "model": model.model_name,
        "ok": ok_flag,
        "latency_ms": latency_ms,
    }));
    Ok((changes, ok(data)))
}
