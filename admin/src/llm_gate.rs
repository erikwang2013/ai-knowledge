//! LLM 模型加载门：解析嵌入模型 / 供应商并解密密钥，构造调用网关。

use crate::error::ApiError;
use crate::state::AppState;
use ai_llm::{GatewayOptions, ProviderConfig, ProviderKind};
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

/// 供应商标识 → 枚举；未知值 400 `llm.invalid_kind`。
pub fn parse_provider_kind(kind: &str) -> Result<ProviderKind, ApiError> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "openai_compatible" => Ok(ProviderKind::OpenAiCompatible),
        "anthropic" => Ok(ProviderKind::Anthropic),
        "ollama" => Ok(ProviderKind::Ollama),
        other => Err(ApiError::Coded {
            status: StatusCode::BAD_REQUEST,
            err: "llm.invalid_kind",
            msg: format!("不支持的模型供应商标识: {other}"),
            args: Value::Null,
        }),
    }
}

/// 解密供应商密钥并组装 [`ProviderConfig`]（不检查 enabled，调用方自行决定）。
pub fn provider_config_from(
    state: &AppState,
    provider: &LlmProvider,
) -> Result<ProviderConfig, ApiError> {
    let kind = parse_provider_kind(&provider.kind)?;
    let api_key = crate::crypto::plain(&state.crypto, &provider.api_key_enc)
        .map_err(|e| ApiError::internal(format!("解密模型供应商密钥失败: {e}")))?;
    let extra: Value = serde_json::from_str(&provider.config).unwrap_or_default();
    let rate_limit_rps = extra
        .get("rate_limit_rps")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        .min(u32::MAX as u64) as u32;
    let max_concurrency = extra
        .get("max_concurrency")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        .min(u32::MAX as u64) as u32;
    Ok(ProviderConfig {
        id: provider.id,
        kind,
        base_url: provider.base_url.clone(),
        api_key,
        rate_limit_rps,
        max_concurrency,
    })
}

/// 密钥脱敏（只露末 4 位，不出口完整密钥）。
pub fn mask_key(plain: &str) -> String {
    let len = plain.chars().count();
    if len == 0 {
        return String::new();
    }
    if len <= 8 {
        return "****".into();
    }
    let tail: String = plain.chars().skip(len - 4).collect();
    format!("****{tail}")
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
    let cfg = provider_config_from(state, &provider)?;
    Ok((model, provider, cfg))
}

/// 组装调用网关：配置了供应商 RPS 时挂 Redis 令牌桶；Redis 不可用则告警并退化为进程内限流。
pub async fn gateway_for_with_options(
    state: &AppState,
    provider: &ProviderConfig,
    options: GatewayOptions,
) -> ai_llm::Gateway {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("初始化 LLM HTTP 客户端失败");
    let mut gateway = ai_llm::Gateway::with_options(client, options);
    if provider.rate_limit_rps == 0 {
        return gateway;
    }
    match state.redis().await {
        Ok(conn) => {
            gateway = gateway.with_limiter(ai_llm::Limiter::new(
                conn,
                state.cfg.redis_key_prefix().to_string(),
            ));
            gateway
        }
        Err(e) => {
            tracing::warn!("Redis 不可用，跳过模型供应商限流器: {e:?}");
            gateway
        }
    }
}

pub async fn gateway_for(state: &AppState, provider: &ProviderConfig) -> ai_llm::Gateway {
    gateway_for_with_options(state, provider, GatewayOptions::default()).await
}

/// 连通性测试用网关：短超时（15s）且不重试，避免后台页面等太久。
pub async fn gateway_for_test(state: &AppState, provider: &ProviderConfig) -> ai_llm::Gateway {
    gateway_for_with_options(
        state,
        provider,
        GatewayOptions {
            timeout_ms: 15_000,
            max_retries: 0,
            retry_base_ms: 0,
        },
    )
    .await
}
