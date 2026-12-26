// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! LLM 模型加载门（M2 最小版）：解析检索用嵌入模型 / 供应商并解密密钥。

use crate::error::ApiError;
use crate::state::AppState;
use ai_llm::{ProviderConfig, ProviderKind};
use ai_store::models::{LlmModel, LlmProvider};
use axum::http::StatusCode;
use serde_json::Value;

fn embedding_model_invalid() -> ApiError {
    ApiError::Coded {
        status: StatusCode::BAD_REQUEST,
        err: "kb.embedding_model_invalid",
        msg: "嵌入模型不存在或不可用".into(),
        args: Value::Null,
    }
}

/// 读已启用的嵌入模型 / 供应商，解密 api_key 并组装 [`ProviderConfig`]。
/// 模型或供应商缺失 / 停用 / 类型不符 → 400 `kb.embedding_model_invalid`。
pub async fn load_embedding_model(
    state: &AppState,
    model_id: i64,
) -> Result<(LlmModel, LlmProvider, ProviderConfig), ApiError> {
    let model = LlmModel::query()
        .filter_eq("id", model_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .filter(|m| m.kind == "embedding" && m.enabled == 1)
        .ok_or_else(embedding_model_invalid)?;
    let provider = LlmProvider::query()
        .filter_eq("id", model.provider_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .filter(|p| p.enabled == 1)
        .ok_or_else(embedding_model_invalid)?;
    let kind = match provider.kind.trim().to_ascii_lowercase().as_str() {
        "openai_compatible" => ProviderKind::OpenAiCompatible,
        "anthropic" => ProviderKind::Anthropic,
        "ollama" => ProviderKind::Ollama,
        other => {
            return Err(ApiError::BadRequest(format!("不支持的模型供应商标识: {other}")));
        }
    };
    let api_key = crate::crypto::plain(&state.crypto, &provider.api_key_enc)
        .map_err(|e| ApiError::internal(format!("解密模型供应商密钥失败: {e}")))?;
    let cfg = ProviderConfig {
        id: provider.id,
        kind,
        base_url: provider.base_url.clone(),
        api_key,
        rate_limit_rps: 0,
        max_concurrency: 0,
    };
    Ok((model, provider, cfg))
}
