//! Anthropic Messages 协议：流式对话解析。

use std::time::Duration;

use serde_json::{Value, json};

use crate::error::LlmError;
use crate::sse::{ChatStream, SseEvent, SseHandler, stream_from_response};
use crate::types::{ChatDelta, ChatMessage, ChatParams, ChatRole, ProviderConfig, TokenUsage};

fn excerpt(body: &str) -> String {
    body.chars().take(300).collect()
}

fn map_transport(e: reqwest::Error) -> LlmError {
    if e.is_timeout() {
        LlmError::Timeout
    } else {
        LlmError::Upstream(e.to_string())
    }
}

fn map_status(status: reqwest::StatusCode, body: &str) -> LlmError {
    match status.as_u16() {
        429 => LlmError::RateLimited,
        408 => LlmError::Timeout,
        _ => LlmError::Upstream(format!("status {status}: {}", excerpt(body))),
    }
}

#[derive(Default)]
struct AnthropicSse {
    prompt_tokens: Option<u32>,
    completion_tokens: Option<u32>,
    usage_emitted: bool,
    finished: bool,
}

impl SseHandler for AnthropicSse {
    fn on_event(&mut self, ev: SseEvent) -> Vec<Result<ChatDelta, LlmError>> {
        if self.finished {
            return vec![];
        }
        let data = ev.data.trim();
        if data.is_empty() {
            return vec![];
        }
        let v: Value = match serde_json::from_str(data) {
            Ok(v) => v,
            Err(e) => {
                return vec![Err(LlmError::Upstream(format!(
                    "invalid anthropic stream chunk: {e}"
                )))];
            }
        };
        let typ = v["type"].as_str().or(ev.event.as_deref()).unwrap_or("");
        match typ {
            "message_start" => {
                self.prompt_tokens = v["message"]["usage"]["input_tokens"]
                    .as_u64()
                    .map(|n| n as u32);
                vec![]
            }
            "content_block_delta" => {
                let text = v["delta"]["text"].as_str().unwrap_or("");
                if text.is_empty() {
                    vec![]
                } else {
                    vec![Ok(ChatDelta {
                        delta: text.to_string(),
                        usage: None,
                    })]
                }
            }
            "message_delta" => {
                if let Some(n) = v["usage"]["output_tokens"].as_u64() {
                    self.completion_tokens = Some(n as u32);
                }
                if self.usage_emitted {
                    return vec![];
                }
                self.usage_emitted = true;
                vec![Ok(ChatDelta {
                    delta: String::new(),
                    usage: Some(TokenUsage {
                        prompt_tokens: self.prompt_tokens.unwrap_or(0),
                        completion_tokens: self.completion_tokens.unwrap_or(0),
                    }),
                })]
            }
            "message_stop" => {
                self.finished = true;
                vec![]
            }
            "error" => {
                let msg = v["error"]["message"].as_str().unwrap_or(data);
                vec![Err(LlmError::Upstream(format!("anthropic error: {msg}")))]
            }
            _ => vec![],
        }
    }

    fn on_eof(&mut self) -> Vec<Result<ChatDelta, LlmError>> {
        if self.finished {
            vec![]
        } else {
            vec![Err(LlmError::Upstream("上游流提前结束".into()))]
        }
    }
}

pub async fn chat_stream(
    client: &reqwest::Client,
    provider: &ProviderConfig,
    model: &str,
    messages: &[ChatMessage],
    params: &ChatParams,
    timeout: Duration,
) -> Result<ChatStream, LlmError> {
    let system: Vec<&str> = messages
        .iter()
        .filter(|m| m.role == ChatRole::System)
        .map(|m| m.content.as_str())
        .collect();
    let msgs: Vec<Value> = messages
        .iter()
        .filter(|m| m.role != ChatRole::System)
        .map(|m| {
            let role = match m.role {
                ChatRole::User => "user",
                ChatRole::Assistant => "assistant",
                ChatRole::System => "user",
            };
            json!({"role": role, "content": m.content})
        })
        .collect();
    let mut body = json!({
        "model": model,
        "messages": msgs,
        "max_tokens": params.max_tokens.unwrap_or(1024),
        "stream": true,
    });
    if !system.is_empty() {
        body["system"] = json!(system.join("\n"));
    }
    if let Some(t) = params.temperature {
        body["temperature"] = json!(t);
    }
    let url = format!("{}/messages", provider.base_url.trim_end_matches('/'));
    let req = client
        .post(url)
        .timeout(timeout)
        .header("x-api-key", provider.api_key.as_str())
        .header("anthropic-version", "2023-06-01")
        .json(&body);
    let resp = req.send().await.map_err(map_transport)?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(map_status(status, &text));
    }
    Ok(stream_from_response(resp, AnthropicSse::default()))
}
