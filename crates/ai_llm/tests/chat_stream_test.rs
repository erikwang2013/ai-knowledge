use std::sync::{Arc, Mutex};

use ai_llm::error::LlmError;
use ai_llm::gateway::Gateway;
use ai_llm::types::{
    ChatMessage, ChatParams, ChatRole, ModelKind, ProviderConfig, ProviderKind, TokenUsage,
};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::net::TcpListener;

#[derive(Clone, Default)]
struct MockState {
    headers: Arc<Mutex<Vec<(String, String)>>>,
}

fn sse(body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

async fn openai_chat(State(st): State<MockState>, headers: HeaderMap) -> Response {
    st.headers.lock().unwrap().push((
        "authorization".into(),
        headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string(),
    ));
    sse(concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"你\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"好\"}}]}\n\n",
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2}}\n\n",
        "data: [DONE]\n\n"
    ))
}

async fn openai_early_close() -> Response {
    sse("data: {\"choices\":[{\"delta\":{\"content\":\"你\"}}]}\n\n")
}

async fn openai_429() -> Response {
    (StatusCode::TOO_MANY_REQUESTS, "rate limited").into_response()
}

async fn openai_500() -> Response {
    (StatusCode::INTERNAL_SERVER_ERROR, "boom").into_response()
}

async fn anthropic_chat(State(st): State<MockState>, headers: HeaderMap) -> Response {
    let mut h = st.headers.lock().unwrap();
    for name in ["x-api-key", "anthropic-version"] {
        h.push((
            name.into(),
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string(),
        ));
    }
    sse(concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":5}}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"你\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"好\"}}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":2}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
    ))
}

async fn embeddings() -> Json<Value> {
    Json(json!({"data": [{"index": 0, "embedding": [0.1, 0.2, 0.3, 0.4]}]}))
}

async fn rerank(Json(body): Json<Value>) -> Json<Value> {
    let n = body["documents"].as_array().map(|a| a.len()).unwrap_or(0);
    let results: Vec<Value> = (0..n)
        .rev()
        .map(|i| {
            json!({
                "index": i,
                "relevance_score": if i == n.saturating_sub(1) { 0.9 } else { 0.1 }
            })
        })
        .collect();
    Json(json!({"results": results}))
}

async fn spawn_mock(mode: &'static str) -> (String, MockState) {
    let state = MockState::default();
    let app = Router::new()
        .route(
            "/v1/chat/completions",
            match mode {
                "early" => post(openai_early_close),
                "429" => post(openai_429),
                "500" => post(openai_500),
                _ => post(openai_chat),
            },
        )
        .route("/messages", post(anthropic_chat))
        .route("/v1/embeddings", post(embeddings))
        .route("/v1/rerank", post(rerank))
        .with_state(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mode = mode.to_string();
    tokio::spawn(async move {
        let _ = mode;
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), state)
}

fn provider(base_url: &str, kind: ProviderKind, key: &str) -> ProviderConfig {
    ProviderConfig {
        id: 1,
        kind,
        base_url: base_url.to_string(),
        api_key: key.to_string(),
        rate_limit_rps: 0,
        max_concurrency: 0,
    }
}

fn ping_messages() -> Vec<ChatMessage> {
    vec![ChatMessage {
        role: ChatRole::User,
        content: "hi".into(),
    }]
}

async fn collect(stream: ai_llm::ChatStream) -> (String, Option<TokenUsage>, Vec<LlmError>) {
    let mut stream = stream;
    let mut text = String::new();
    let mut usage = None;
    let mut errors = Vec::new();
    while let Some(item) = stream.next().await {
        match item {
            Ok(d) => {
                text.push_str(&d.delta);
                if d.usage.is_some() {
                    usage = d.usage;
                }
            }
            Err(e) => errors.push(e),
        }
    }
    (text, usage, errors)
}

#[tokio::test]
async fn openai_stream_collects_text_and_usage() {
    let (base, _) = spawn_mock("ok").await;
    let gw = Gateway::new(reqwest::Client::new());
    let prov = provider(
        &format!("{base}/v1"),
        ProviderKind::OpenAiCompatible,
        "sk-key",
    );
    let stream = gw
        .chat_stream(&prov, "m", &ping_messages(), &ChatParams::default())
        .await
        .unwrap();
    let (text, usage, errors) = collect(stream).await;
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(text, "你好");
    assert_eq!(
        usage,
        Some(TokenUsage {
            prompt_tokens: 5,
            completion_tokens: 2
        })
    );
}

#[tokio::test]
async fn openai_stream_early_close_yields_error() {
    let (base, _) = spawn_mock("early").await;
    let gw = Gateway::new(reqwest::Client::new());
    let prov = provider(&format!("{base}/v1"), ProviderKind::OpenAiCompatible, "");
    let stream = gw
        .chat_stream(&prov, "m", &ping_messages(), &ChatParams::default())
        .await
        .unwrap();
    let (text, _, errors) = collect(stream).await;
    assert_eq!(text, "你");
    assert!(
        errors.iter().any(|e| matches!(e, LlmError::Upstream(_))),
        "{errors:?}"
    );
}

#[tokio::test]
async fn openai_status_errors_map_before_stream() {
    let (base429, _) = spawn_mock("429").await;
    let (base500, _) = spawn_mock("500").await;
    let gw = Gateway::new(reqwest::Client::new());
    let p429 = provider(&format!("{base429}/v1"), ProviderKind::OpenAiCompatible, "");
    let err = gw
        .chat_stream(&p429, "m", &ping_messages(), &ChatParams::default())
        .await
        .err()
        .unwrap();
    assert!(matches!(err, LlmError::RateLimited), "{err:?}");
    let p500 = provider(&format!("{base500}/v1"), ProviderKind::OpenAiCompatible, "");
    let err = gw
        .chat_stream(&p500, "m", &ping_messages(), &ChatParams::default())
        .await
        .err()
        .unwrap();
    assert!(matches!(err, LlmError::Upstream(_)), "{err:?}");
    assert!(
        !err.to_string().contains("boom"),
        "不应回显上游响应体: {err:?}"
    );
}

#[tokio::test]
async fn anthropic_stream_text_usage_and_headers() {
    let (base, state) = spawn_mock("ok").await;
    let gw = Gateway::new(reqwest::Client::new());
    let prov = provider(&base, ProviderKind::Anthropic, "sk-ant-test");
    let stream = gw
        .chat_stream(&prov, "claude", &ping_messages(), &ChatParams::default())
        .await
        .unwrap();
    let (text, usage, errors) = collect(stream).await;
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(text, "你好");
    assert_eq!(
        usage,
        Some(TokenUsage {
            prompt_tokens: 5,
            completion_tokens: 2
        })
    );
    let headers = state.headers.lock().unwrap().clone();
    assert!(
        headers.contains(&("x-api-key".to_string(), "sk-ant-test".to_string())),
        "{headers:?}"
    );
    assert!(headers.contains(&("anthropic-version".to_string(), "2023-06-01".to_string())));
}

#[tokio::test]
async fn rerank_aligns_scores_and_connectivity_probes() {
    let (base, _) = spawn_mock("ok").await;
    let gw = Gateway::new(reqwest::Client::new());
    let prov = provider(&format!("{base}/v1"), ProviderKind::OpenAiCompatible, "");
    let docs = vec!["a".to_string(), "b".to_string()];
    let scores = gw.rerank(&prov, "rr", "q", &docs).await.unwrap();
    assert_eq!(scores, vec![0.1, 0.9]);

    for kind in [ModelKind::Chat, ModelKind::Embedding, ModelKind::Rerank] {
        gw.test_connectivity(&prov, "m", kind)
            .await
            .unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    }
    assert_eq!(gw.embedding_probe(&prov, "emb").await.unwrap(), 4);

    let dead = provider("http://127.0.0.1:1", ProviderKind::OpenAiCompatible, "");
    assert!(gw.embedding_probe(&dead, "emb").await.is_err());
}
