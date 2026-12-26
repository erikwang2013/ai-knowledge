//! OpenAI 兼容协议（OpenAI / Ollama）的嵌入请求与响应解析。

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::LlmError;
use crate::sse::{ChatStream, SseEvent, SseHandler, stream_from_response};
use crate::types::{ChatDelta, ChatMessage, ChatParams, ProviderConfig, TokenUsage};

#[derive(Deserialize)]
struct RawUsage {
    #[serde(default)]
    prompt_tokens: u32,
    #[serde(default)]
    completion_tokens: u32,
}

fn parse_usage(v: &Value) -> Option<TokenUsage> {
    if !v.is_object() {
        return None;
    }
    serde_json::from_value::<RawUsage>(v.clone())
        .ok()
        .map(|u| TokenUsage {
            prompt_tokens: u.prompt_tokens,
            completion_tokens: u.completion_tokens,
        })
}

fn map_status(status: reqwest::StatusCode, body: &str) -> LlmError {
    match status.as_u16() {
        429 => LlmError::RateLimited,
        408 => LlmError::Timeout,
        _ => LlmError::Upstream(format!("status {status}: {}", excerpt(body))),
    }
}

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
    timeout: Duration,
) -> Result<Vec<Vec<f32>>, LlmError> {
    let url = format!("{}/embeddings", provider.base_url.trim_end_matches('/'));
    let mut req = client
        .post(url)
        .timeout(timeout)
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

/// OpenAI 兼容协议（含 Ollama / 国内主流兼容端点）流式对话。
pub async fn chat_stream(
    client: &reqwest::Client,
    provider: &ProviderConfig,
    model: &str,
    messages: &[ChatMessage],
    params: &ChatParams,
    timeout: Duration,
) -> Result<ChatStream, LlmError> {
    let msgs: Vec<Value> = messages
        .iter()
        .map(|m| {
            let role = match m.role {
                crate::types::ChatRole::System => "system",
                crate::types::ChatRole::User => "user",
                crate::types::ChatRole::Assistant => "assistant",
            };
            json!({"role": role, "content": m.content})
        })
        .collect();
    let mut body = json!({
        "model": model,
        "messages": msgs,
        "stream": true,
        "stream_options": {"include_usage": true},
    });
    if let Some(t) = params.temperature {
        body["temperature"] = json!(t);
    }
    if let Some(max) = params.max_tokens {
        body["max_tokens"] = json!(max);
    }
    let url = format!("{}/chat/completions", provider.base_url.trim_end_matches('/'));
    let mut req = client.post(url).timeout(timeout).json(&body);
    if !provider.api_key.is_empty() {
        req = req.bearer_auth(&provider.api_key);
    }
    let resp = req.send().await.map_err(map_transport)?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(map_status(status, &text));
    }
    Ok(stream_from_response(resp, OpenAiSse::default()))
}

#[derive(Default)]
struct OpenAiSse {
    finished: bool,
}

impl SseHandler for OpenAiSse {
    fn on_event(&mut self, ev: SseEvent) -> Vec<Result<ChatDelta, LlmError>> {
        if self.finished {
            return vec![];
        }
        let data = ev.data.trim();
        if data.is_empty() {
            return vec![];
        }
        if data == "[DONE]" {
            self.finished = true;
            return vec![];
        }
        let v: Value = match serde_json::from_str(data) {
            Ok(v) => v,
            Err(e) => {
                return vec![Err(LlmError::Upstream(format!(
                    "invalid stream chunk: {e}"
                )))]
            }
        };
        let mut out = Vec::new();
        if let Some(text) = v["choices"][0]["delta"]["content"].as_str() {
            if !text.is_empty() {
                out.push(Ok(ChatDelta {
                    delta: text.to_string(),
                    usage: None,
                }));
            }
        }
        if let Some(usage) = parse_usage(&v["usage"]) {
            out.push(Ok(ChatDelta {
                delta: String::new(),
                usage: Some(usage),
            }));
        }
        out
    }

    fn on_eof(&mut self) -> Vec<Result<ChatDelta, LlmError>> {
        if self.finished {
            vec![]
        } else {
            vec![Err(LlmError::Upstream("上游流提前结束".into()))]
        }
    }
}

#[derive(Deserialize)]
struct RerankResponse {
    results: Vec<RerankItem>,
}

#[derive(Deserialize)]
struct RerankItem {
    index: usize,
    relevance_score: f64,
}

/// OpenAI 兼容重排接口（{base_url}/rerank）：返回与 documents 对齐的分数数组。
pub async fn rerank(
    client: &reqwest::Client,
    provider: &ProviderConfig,
    model: &str,
    query: &str,
    documents: &[String],
    timeout: Duration,
) -> Result<Vec<f32>, LlmError> {
    if documents.is_empty() {
        return Ok(vec![]);
    }
    let url = format!("{}/rerank", provider.base_url.trim_end_matches('/'));
    let body = json!({
        "model": model,
        "query": query,
        "documents": documents,
        "top_n": documents.len(),
    });
    let mut req = client.post(url).timeout(timeout).json(&body);
    if !provider.api_key.is_empty() {
        req = req.bearer_auth(&provider.api_key);
    }
    let resp = req.send().await.map_err(map_transport)?;
    let status = resp.status();
    let text = resp.text().await.map_err(map_transport)?;
    if !status.is_success() {
        return Err(map_status(status, &text));
    }
    let parsed: RerankResponse = serde_json::from_str(&text)
        .map_err(|e| LlmError::Upstream(format!("invalid rerank response: {e}")))?;
    let mut scores = vec![0.0f32; documents.len()];
    for item in parsed.results {
        if item.index >= scores.len() {
            return Err(LlmError::Upstream(format!(
                "invalid rerank index: {}",
                item.index
            )));
        }
        scores[item.index] = item.relevance_score as f32;
    }
    Ok(scores)
}
