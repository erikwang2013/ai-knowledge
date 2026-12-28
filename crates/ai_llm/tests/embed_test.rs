use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ai_llm::error::LlmError;
use ai_llm::gateway::Gateway;
use ai_llm::types::{ProviderConfig, ProviderKind};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header::AUTHORIZATION};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

struct MockState {
    calls: AtomicUsize,
    fail: bool,
    last_auth: Mutex<Option<String>>,
    last_model: Mutex<Option<String>>,
    input_lens: Mutex<Vec<usize>>,
}

async fn embed_handler(
    State(state): State<Arc<MockState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    state.calls.fetch_add(1, Ordering::SeqCst);
    *state.last_auth.lock().unwrap() = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    *state.last_model.lock().unwrap() = body["model"].as_str().map(str::to_string);
    let n = body["input"].as_array().map(|a| a.len()).unwrap_or(0);
    state.input_lens.lock().unwrap().push(n);
    if state.fail {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "boom"})),
        );
    }
    // 故意倒序返回，验证按 index 对齐。
    let mut data: Vec<Value> = (0..n)
        .map(|i| json!({"index": i, "embedding": [(i % 32) as f32, 1.0]}))
        .collect();
    data.reverse();
    (StatusCode::OK, Json(json!({"data": data})))
}

async fn spawn_mock(fail: bool) -> (String, Arc<MockState>) {
    let state = Arc::new(MockState {
        calls: AtomicUsize::new(0),
        fail,
        last_auth: Mutex::new(None),
        last_model: Mutex::new(None),
        input_lens: Mutex::new(Vec::new()),
    });
    let app = Router::new()
        .route("/v1/embeddings", post(embed_handler))
        .with_state(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), state)
}

fn provider(base_url: &str, api_key: &str) -> ProviderConfig {
    ProviderConfig {
        id: 1,
        kind: ProviderKind::OpenAiCompatible,
        base_url: format!("{base_url}/v1/"),
        api_key: api_key.to_string(),
        rate_limit_rps: 0,
        max_concurrency: 0,
    }
}

#[tokio::test]
async fn embed_aligns_by_index_with_reversed_response() {
    let (base_url, state) = spawn_mock(false).await;
    let gateway = Gateway::new(reqwest::Client::new());
    let inputs = vec!["a".to_string(), "b".to_string()];

    let vectors = gateway
        .embed(&provider(&base_url, "test-key"), "emb-model", &inputs)
        .await
        .unwrap();

    assert_eq!(vectors, vec![vec![0.0, 1.0], vec![1.0, 1.0]]);
    assert_eq!(state.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn embed_batches_33_inputs_into_two_requests() {
    let (base_url, state) = spawn_mock(false).await;
    let gateway = Gateway::new(reqwest::Client::new());
    let inputs: Vec<String> = (0..33).map(|i| format!("in-{i}")).collect();

    let vectors = gateway
        .embed(&provider(&base_url, "test-key"), "emb-model", &inputs)
        .await
        .unwrap();

    assert_eq!(state.calls.load(Ordering::SeqCst), 2);
    assert_eq!(*state.input_lens.lock().unwrap(), vec![32, 1]);
    assert_eq!(vectors.len(), 33);
    for (i, v) in vectors.iter().enumerate() {
        assert_eq!(v, &vec![(i % 32) as f32, 1.0], "vector {i}");
    }
}

#[tokio::test]
async fn embed_maps_500_to_upstream_error() {
    let (base_url, _state) = spawn_mock(true).await;
    let gateway = Gateway::new(reqwest::Client::new());

    let err = gateway
        .embed(
            &provider(&base_url, "test-key"),
            "emb-model",
            &["a".to_string()],
        )
        .await
        .unwrap_err();

    assert!(matches!(err, LlmError::Upstream(_)), "got {err:?}");
    assert!(
        !err.to_string().contains("boom"),
        "不应回显上游响应体: {err:?}"
    );
}

#[tokio::test]
async fn embed_sends_auth_header_and_model() {
    let (base_url, state) = spawn_mock(false).await;
    let gateway = Gateway::new(reqwest::Client::new());

    gateway
        .embed(
            &provider(&base_url, "test-key"),
            "emb-model",
            &["a".to_string()],
        )
        .await
        .unwrap();

    assert_eq!(
        state.last_auth.lock().unwrap().as_deref(),
        Some("Bearer test-key")
    );
    assert_eq!(
        state.last_model.lock().unwrap().as_deref(),
        Some("emb-model")
    );
}

#[tokio::test]
async fn embed_omits_auth_header_when_api_key_empty() {
    let (base_url, state) = spawn_mock(false).await;
    let gateway = Gateway::new(reqwest::Client::new());

    gateway
        .embed(&provider(&base_url, ""), "emb-model", &["a".to_string()])
        .await
        .unwrap();

    assert_eq!(*state.last_auth.lock().unwrap(), None);
}

#[test]
fn provider_kind_serde_round_trips_contract_values() {
    for (kind, raw) in [
        (ProviderKind::OpenAiCompatible, "\"openai_compatible\""),
        (ProviderKind::Anthropic, "\"anthropic\""),
        (ProviderKind::Ollama, "\"ollama\""),
    ] {
        assert_eq!(serde_json::to_string(&kind).unwrap(), raw);
        let parsed: ProviderKind = serde_json::from_str(raw).unwrap();
        assert_eq!(parsed, kind);
    }
}

#[tokio::test]
async fn embed_rejects_anthropic_provider() {
    let gateway = Gateway::new(reqwest::Client::new());
    let mut p = provider("http://127.0.0.1:1", "test-key");
    p.kind = ProviderKind::Anthropic;

    let err = gateway
        .embed(&p, "emb-model", &["a".to_string()])
        .await
        .unwrap_err();

    assert!(matches!(err, LlmError::Config(_)), "got {err:?}");
}
