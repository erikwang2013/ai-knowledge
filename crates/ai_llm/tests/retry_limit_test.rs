use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ai_llm::error::LlmError;
use ai_llm::gateway::{Gateway, GatewayOptions};
use ai_llm::limiter::Limiter;
use ai_llm::types::{ProviderConfig, ProviderKind};
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

#[derive(Default)]
struct MockState {
    calls: AtomicUsize,
    fail_times: usize,
    current: AtomicUsize,
    max_seen: AtomicUsize,
    delay_ms: u64,
}

async fn embed_handler(
    State(state): State<Arc<MockState>>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let call = state.calls.fetch_add(1, Ordering::SeqCst) + 1;
    let cur = state.current.fetch_add(1, Ordering::SeqCst) + 1;
    state.max_seen.fetch_max(cur, Ordering::SeqCst);
    if state.delay_ms > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(state.delay_ms)).await;
    }
    state.current.fetch_sub(1, Ordering::SeqCst);
    if call <= state.fail_times {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "boom"})),
        );
    }
    let n = body["input"].as_array().map(|a| a.len()).unwrap_or(0);
    let mut data: Vec<Value> = (0..n)
        .map(|i| json!({"index": i, "embedding": [i as f32, 1.0]}))
        .collect();
    data.reverse();
    (StatusCode::OK, Json(json!({"data": data})))
}

async fn spawn_mock(fail_times: usize, delay_ms: u64) -> (String, Arc<MockState>) {
    let state = Arc::new(MockState {
        fail_times,
        delay_ms,
        ..Default::default()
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

fn provider(base_url: &str) -> ProviderConfig {
    ProviderConfig {
        id: 1,
        kind: ProviderKind::OpenAiCompatible,
        base_url: format!("{base_url}/v1/"),
        api_key: String::new(),
        rate_limit_rps: 0,
        max_concurrency: 0,
    }
}

fn fast_options() -> GatewayOptions {
    GatewayOptions {
        timeout_ms: 2000,
        max_retries: 2,
        retry_base_ms: 1,
    }
}

#[tokio::test]
async fn retries_transient_500_until_success() {
    let (base, state) = spawn_mock(2, 0).await;
    let gateway = Gateway::with_options(reqwest::Client::new(), fast_options());
    let out = gateway
        .embed(&provider(&base), "m", &["a".to_string()])
        .await
        .unwrap();
    assert_eq!(out, vec![vec![0.0, 1.0]]);
    assert_eq!(state.calls.load(Ordering::SeqCst), 3, "1 次原始 + 2 次重试");
}

#[tokio::test]
async fn gives_up_after_max_retries() {
    let (base, state) = spawn_mock(usize::MAX, 0).await;
    let gateway = Gateway::with_options(reqwest::Client::new(), fast_options());
    let err = gateway
        .embed(&provider(&base), "m", &["a".to_string()])
        .await
        .unwrap_err();
    assert!(matches!(err, LlmError::Upstream(_)), "got {err:?}");
    assert_eq!(state.calls.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn config_errors_are_not_retried() {
    let gateway = Gateway::with_options(reqwest::Client::new(), fast_options());
    let mut p = provider("http://127.0.0.1:1");
    p.kind = ProviderKind::Anthropic;
    let err = gateway
        .embed(&p, "m", &["a".to_string()])
        .await
        .unwrap_err();
    assert!(matches!(err, LlmError::Config(_)), "got {err:?}");
}

#[tokio::test]
async fn concurrency_is_capped_per_provider() {
    let (base, state) = spawn_mock(0, 150).await;
    let gateway = Gateway::with_options(reqwest::Client::new(), fast_options());
    let mut p = provider(&base);
    p.max_concurrency = 1;
    let in_a = vec!["a".to_string()];
    let in_b = vec!["b".to_string()];
    let (a, b) = tokio::join!(gateway.embed(&p, "m", &in_a), gateway.embed(&p, "m", &in_b));
    a.unwrap();
    b.unwrap();
    assert_eq!(state.max_seen.load(Ordering::SeqCst), 1, "并发上限必须生效");
}

#[tokio::test]
async fn redis_rate_limiter_caps_per_second() {
    let url = std::env::var("AK_TEST_REDIS_URL")
        .ok()
        .filter(|s| !s.is_empty());
    let Some(url) = url else {
        if std::env::var("CI").is_ok() || std::env::var("AK_TEST_STRICT").is_ok() {
            panic!("CI / AK_TEST_STRICT 下必须设置 AK_TEST_REDIS_URL，测试不允许静默跳过");
        }
        eprintln!("跳过：未设置 AK_TEST_REDIS_URL");
        return;
    };
    let client = redis::Client::open(url.as_str()).unwrap();
    let conn = redis::aio::ConnectionManager::new(client.clone())
        .await
        .unwrap();
    let prefix = format!("aktest{}:", std::process::id());
    let limiter = Limiter::new(conn.clone(), prefix.clone());
    let now = 1_700_000_000u64;
    assert!(limiter.try_acquire_at(7, 2, now).await.is_ok());
    assert!(limiter.try_acquire_at(7, 2, now).await.is_ok());
    let err = limiter.try_acquire_at(7, 2, now).await.unwrap_err();
    assert!(matches!(err, LlmError::RateLimited), "got {err:?}");
    assert!(limiter.try_acquire_at(7, 2, now + 1).await.is_ok());
    let mut c = conn;
    let _: Result<i64, _> = redis::cmd("DEL")
        .arg(format!("{prefix}rl:7:{now}"))
        .arg(format!("{prefix}rl:7:{}", now + 1))
        .query_async(&mut c)
        .await;
}
