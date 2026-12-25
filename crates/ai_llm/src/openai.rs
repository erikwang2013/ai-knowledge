//! OpenAI 兼容协议（OpenAI / Ollama）的嵌入请求与响应解析。

use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use crate::error::LlmError;
use crate::types::ProviderConfig;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Deserialize)]
struct EmbedResponse {
    data: Vec<EmbedItem>,
}

#[derive(Deserialize)]
struct EmbedItem {
    index: usize,
    embedding: Vec<f32>,
}

fn map_transport(e: reqwest::Error) -> LlmError {
    if e.is_timeout() {
        LlmError::Timeout
    } else {
        LlmError::Upstream(e.to_string())
    }
}

fn excerpt(body: &str) -> String {
    body.chars().take(300).collect()
}

/// 请求单批嵌入，调用方负责分批；返回顺序与 `input` 一致。
pub async fn embed_batch(
    client: &reqwest::Client,
    provider: &ProviderConfig,
    model: &str,
    input: &[String],
) -> Result<Vec<Vec<f32>>, LlmError> {
    let url = format!("{}/embeddings", provider.base_url.trim_end_matches('/'));
    let mut req = client
        .post(url)
        .timeout(REQUEST_TIMEOUT)
        .json(&json!({"model": model, "input": input}));
    if !provider.api_key.is_empty() {
        req = req.bearer_auth(&provider.api_key);
    }

    let resp = req.send().await.map_err(map_transport)?;
    let status = resp.status();
    let body = resp.text().await.map_err(map_transport)?;
    if !status.is_success() {
        return Err(LlmError::Upstream(format!(
            "status {status}: {}",
            excerpt(&body)
        )));
    }

    let parsed: EmbedResponse = serde_json::from_str(&body)
        .map_err(|e| LlmError::Upstream(format!("invalid embedding response: {e}")))?;
    let mut items = parsed.data;
    if items.len() != input.len() {
        return Err(LlmError::Upstream(format!(
            "embedding count mismatch: expected {}, got {}",
            input.len(),
            items.len()
        )));
    }
    items.sort_by_key(|it| it.index);
    let mut out = Vec::with_capacity(items.len());
    for (pos, item) in items.into_iter().enumerate() {
        if item.index != pos {
            return Err(LlmError::Upstream(format!(
                "invalid embedding index: expected {pos}, got {}",
                item.index
            )));
        }
        out.push(item.embedding);
    }
    Ok(out)
}
