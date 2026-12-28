//! 模型管理（M3）：供应商与模型的增删改查、预设、连通性测试。
//! 密钥 AES-256-GCM 落库，接口只回掩码；权限码 `kb:model:list/add/edit/remove/test`。

mod connectivity;
mod models;
mod presets;
mod providers;

pub use connectivity::*;
pub use models::*;
pub use providers::*;

use crate::error::ApiError;
use crate::hid;
use crate::llm_gate;
use crate::state::AppState;
use ai_llm::ModelKind;
use ai_store::models::{LlmModel, LlmProvider};
use axum::http::StatusCode;
use serde_json::{Map, Value, json};

pub(super) const PROVIDER_KINDS: [&str; 3] = ["openai_compatible", "anthropic", "ollama"];
const KEY_PLAIN_MAX: usize = 512;
const KEY_CIPHER_MAX: usize = 1024;

pub(super) fn coded(status: StatusCode, err: &'static str, msg: &str) -> ApiError {
    ApiError::Coded {
        status,
        err,
        msg: msg.into(),
        args: Value::Null,
    }
}

pub(super) fn coded_args(
    status: StatusCode,
    err: &'static str,
    msg: &str,
    args: Value,
) -> ApiError {
    ApiError::Coded {
        status,
        err,
        msg: msg.into(),
        args,
    }
}

/// 供应商地址 SSRF 校验：保存与连通性测试前解析主机，放行回环/局域网，拦截链路本地/云元数据等。
pub(super) async fn validate_provider_url(base_url: &str) -> Result<(), ApiError> {
    crate::url_fetch::validate_llm_base_url(base_url)
        .await
        .map_err(|reason| {
            coded(
                StatusCode::BAD_REQUEST,
                "llm.invalid_url",
                &format!("接口地址不合法: {reason}"),
            )
        })
}

pub(super) fn row_str<'a>(row: &'a bee_orm::Row, key: &str) -> &'a str {
    row.get(key).and_then(|v| v.as_str()).unwrap_or("")
}

pub(super) fn row_i64(row: &bee_orm::Row, key: &str) -> i64 {
    row.get(key).and_then(|v| v.as_i64()).unwrap_or(0)
}

pub(super) fn fmt_dt(raw: &str) -> String {
    // MySQL DATETIME 可能带小数秒或 T 分隔：统一裁成秒级展示。
    raw.chars().take(19).collect()
}

pub(super) fn parse_model_kind(kind: &str) -> Result<ModelKind, ApiError> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "chat" => Ok(ModelKind::Chat),
        "embedding" => Ok(ModelKind::Embedding),
        "rerank" => Ok(ModelKind::Rerank),
        other => Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.invalid_model_kind",
            &format!("不支持的模型类型: {other}（可选 chat / embedding / rerank）"),
        )),
    }
}

pub(super) fn parse_extra(config: &str) -> (u32, u32, Map<String, Value>) {
    let map = serde_json::from_str::<Value>(config)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let get = |key: &str| {
        map.get(key)
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32
    };
    (get("rate_limit_rps"), get("max_concurrency"), map)
}

pub(super) fn build_config(
    existing: &str,
    rate_limit_rps: u32,
    max_concurrency: u32,
) -> Result<String, ApiError> {
    let (_, _, mut map) = parse_extra(existing);
    for (key, value) in [
        ("rate_limit_rps", rate_limit_rps),
        ("max_concurrency", max_concurrency),
    ] {
        if value > 0 {
            map.insert(key.to_string(), json!(value));
        } else {
            map.remove(key);
        }
    }
    serde_json::to_string(&Value::Object(map))
        .map_err(|e| ApiError::internal(format!("序列化供应商配置失败: {e}")))
}

pub(super) fn encrypt_api_key(state: &AppState, raw: &str) -> Result<String, ApiError> {
    let plain = raw.trim();
    if plain.is_empty() {
        return Ok(String::new());
    }
    if plain.chars().count() > KEY_PLAIN_MAX {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.api_key_too_long",
            "API Key 最长 512 个字符",
        ));
    }
    if plain.chars().any(char::is_control) {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.api_key_invalid",
            "API Key 不能包含控制字符",
        ));
    }
    let cipher = state
        .crypto
        .encrypt(plain)
        .map_err(|e| ApiError::internal(format!("加密模型供应商密钥失败: {e}")))?;
    if cipher.len() > KEY_CIPHER_MAX {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.api_key_too_long",
            "API Key 过长，加密后超出存储上限",
        ));
    }
    Ok(cipher)
}

fn mask_stored_key(state: &AppState, cipher: &str) -> (bool, String) {
    if cipher.is_empty() {
        return (false, String::new());
    }
    match crate::crypto::plain(&state.crypto, cipher) {
        Ok(plain) => (true, llm_gate::mask_key(&plain)),
        Err(e) => {
            tracing::warn!("解密模型供应商密钥失败（仍展示掩码）: {e}");
            (true, "****".into())
        }
    }
}

pub(super) fn provider_json(state: &AppState, p: &LlmProvider, model_count: i64) -> Value {
    let (has_key, api_key_masked) = mask_stored_key(state, &p.api_key_enc);
    let (rate_limit_rps, max_concurrency, _) = parse_extra(&p.config);
    json!({
        "id": hid::enc(p.id),
        "name": p.name,
        "kind": p.kind,
        "base_url": p.base_url,
        "enabled": p.enabled,
        "has_key": has_key,
        "api_key_masked": api_key_masked,
        "rate_limit_rps": rate_limit_rps,
        "max_concurrency": max_concurrency,
        "model_count": model_count,
        "created_at": p.created_at.format("%Y-%m-%d %H:%M:%S").to_string(),
        "updated_at": p.updated_at.format("%Y-%m-%d %H:%M:%S").to_string(),
    })
}

pub(super) async fn model_counts(
    state: &AppState,
) -> Result<std::collections::HashMap<i64, i64>, ApiError> {
    let rows = state
        .db
        .query(
            "SELECT provider_id, COUNT(*) AS cnt FROM erik_llm_model GROUP BY provider_id",
            &[],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(rows
        .iter()
        .map(|r| (row_i64(r, "provider_id"), row_i64(r, "cnt")))
        .collect())
}

pub(super) async fn load_provider(state: &AppState, id: i64) -> Result<LlmProvider, ApiError> {
    LlmProvider::query()
        .filter_eq("id", id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            coded(
                StatusCode::NOT_FOUND,
                "llm.provider_not_found",
                "模型供应商不存在",
            )
        })
}

pub(super) async fn load_model(state: &AppState, id: i64) -> Result<LlmModel, ApiError> {
    LlmModel::query()
        .filter_eq("id", id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| coded(StatusCode::NOT_FOUND, "llm.model_not_found", "模型不存在"))
}

pub(super) async fn run_connectivity(
    state: &AppState,
    provider: &LlmProvider,
    model: &LlmModel,
) -> Result<(bool, i64, String), ApiError> {
    validate_provider_url(&provider.base_url).await?;
    let cfg = llm_gate::provider_config_from(state, provider)?;
    let kind = parse_model_kind(&model.kind)?;
    let gateway = llm_gate::gateway_for_test(state, &cfg).await;
    let started = std::time::Instant::now();
    let res = gateway
        .test_connectivity(&cfg, &model.model_name, kind)
        .await;
    let latency_ms = started.elapsed().as_millis().min(i64::MAX as u128) as i64;
    Ok(match res {
        Ok(()) => (true, latency_ms, "连接成功".into()),
        Err(e) => (false, latency_ms, e.to_string()),
    })
}
