//! M3 模型管理：供应商/模型 CRUD、预设、密钥加密掩码、连通性测试与引用保护。
mod common;
use axum::Router;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use reqwest::Method;
use serde_json::{Value, json};

async fn call(
    c: &reqwest::Client,
    method: Method,
    url: String,
    token: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let mut rb = c.request(method, url);
    if let Some(t) = token {
        rb = rb.bearer_auth(t);
    }
    if let Some(b) = body {
        rb = rb.json(&b);
    }
    let r = rb.send().await.expect("请求发送失败");
    let status = r.status().as_u16();
    let v = r.json().await.unwrap_or(Value::Null);
    (status, v)
}

async fn mock_chat() -> Response {
    (
        [(header::CONTENT_TYPE, "text/event-stream")],
        "data: {\"choices\":[{\"delta\":{\"content\":\"pong\"}}]}\n\ndata: [DONE]\n\n",
    )
        .into_response()
}

async fn mock_anthropic() -> Response {
    (
        [(header::CONTENT_TYPE, "text/event-stream")],
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"pong\"}}\n\n\
         event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":1}}\n\n\
         event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    )
        .into_response()
}

async fn mock_embed() -> axum::Json<Value> {
    axum::Json(json!({"data": [{"index": 0, "embedding": [0.1, 0.2]}]}))
}

async fn mock_rerank() -> axum::Json<Value> {
    axum::Json(json!({"results": [{"index": 0, "relevance_score": 0.9}]}))
}

fn provider_body(name: &str, kind: &str, base_url: &str, key: Option<&str>) -> Value {
    let mut v = json!({
        "name": name,
        "kind": kind,
        "base_url": base_url,
        "enabled": 1,
        "rate_limit_rps": 5,
        "max_concurrency": 2,
    });
    if let Some(k) = key {
        v["api_key"] = json!(k);
    }
    v
}

#[tokio::test]
async fn llm_provider_and_model_admin_apis() {
    let Some(dsn) = common::dsn() else { return };
    common::reset_db(&dsn).await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_base = format!("http://{}/v1", listener.local_addr().unwrap());
    let mock = Router::new()
        .route("/v1/chat/completions", post(mock_chat))
        .route("/v1/messages", post(mock_anthropic))
        .route("/v1/embeddings", post(mock_embed))
        .route("/v1/rerank", post(mock_rerank));
    tokio::spawn(async move {
        axum::serve(listener, mock).await.unwrap();
    });

    let (_server, base) = common::start_server().await;
    let c = reqwest::Client::new();
    let api = |p: &str| format!("{base}/api/v1{p}");
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();
    let admin = common::login(&base, "admin", "admin123")
        .await
        .expect("超管登录");

    // ── 未登录 401 + 预设覆盖国内外主流供应商 ──
    let (st, _) = call(&c, Method::GET, api("/llm-providers"), None, None).await;
    assert_eq!(st, 401);
    let (st, v) = call(
        &c,
        Method::GET,
        api("/llm-providers/presets"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let presets = v["data"].as_array().unwrap();
    assert!(presets.len() >= 15, "预设数量: {}", presets.len());
    for key in [
        "openai",
        "anthropic",
        "gemini",
        "deepseek",
        "qwen",
        "zhipu",
        "ollama",
    ] {
        assert!(presets.iter().any(|p| p["key"] == key), "缺预设 {key}: {v}");
    }
    assert!(presets.iter().any(|p| p["region"] == "domestic"));
    assert!(presets.iter().any(|p| p["region"] == "international"));

    // ── 供应商 CRUD：密钥加密落库、接口只回掩码 ──
    let secret = "sk-test-secret-123456";
    let (st, v) = call(
        &c,
        Method::POST,
        api("/llm-providers"),
        Some(&admin),
        Some(provider_body(
            "Mock OpenAI",
            "openai_compatible",
            &mock_base,
            Some(secret),
        )),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["has_key"], true);
    assert_eq!(v["data"]["api_key_masked"], "****3456");
    assert!(!v.to_string().contains(secret), "响应不能出现完整密钥: {v}");
    assert_eq!(v["data"]["rate_limit_rps"], 5);
    assert_eq!(v["data"]["max_concurrency"], 2);
    let openai_provider = common::as_id(&v["data"]["id"]);
    let openai_provider_num = common::dec_id(&openai_provider);
    let enc: String = sqlx::query_scalar("SELECT api_key_enc FROM erik_llm_provider WHERE id = ?")
        .bind(openai_provider_num)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_ne!(enc, secret);
    assert!(!enc.contains("sk-test"), "库里必须是密文: {enc}");

    let (st, v) = call(
        &c,
        Method::POST,
        api("/llm-providers"),
        Some(&admin),
        Some(provider_body(
            "Mock Anthropic",
            "anthropic",
            &mock_base,
            Some("sk-ant-secret"),
        )),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let anth_provider = common::as_id(&v["data"]["id"]);

    // 校验错误
    for (body, err) in [
        (
            provider_body("bad", "openai_compatible", "ftp://x/v1", None),
            "llm.invalid_url",
        ),
        (
            provider_body(
                "bad",
                "openai_compatible",
                "http://169.254.169.254/latest/meta-data",
                None,
            ),
            "llm.invalid_url",
        ),
        (
            provider_body("bad", "nope", &mock_base, None),
            "llm.invalid_kind",
        ),
        (
            provider_body("", "openai_compatible", &mock_base, None),
            "llm.name_required",
        ),
    ] {
        let (st, v) = call(
            &c,
            Method::POST,
            api("/llm-providers"),
            Some(&admin),
            Some(body),
        )
        .await;
        assert_eq!(st, 400, "{v}");
        assert_eq!(v["err"], err, "{v}");
    }

    // 编辑：缺省 api_key 不改，空串清空，非空换新
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&format!("/llm-providers/{openai_provider}")),
        Some(&admin),
        Some(provider_body(
            "Mock OpenAI Renamed",
            "openai_compatible",
            &mock_base,
            None,
        )),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["has_key"], true);
    assert_eq!(v["data"]["api_key_masked"], "****3456");
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&format!("/llm-providers/{openai_provider}")),
        Some(&admin),
        Some(provider_body(
            "Mock OpenAI Renamed",
            "openai_compatible",
            &mock_base,
            Some(""),
        )),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["has_key"], false);
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&format!("/llm-providers/{openai_provider}")),
        Some(&admin),
        Some(provider_body(
            "Mock OpenAI Renamed",
            "openai_compatible",
            &mock_base,
            Some("sk-new-key-9876"),
        )),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["api_key_masked"], "****9876");

    // ── 模型创建与默认唯一 ──
    let (st, v) = call(
        &c,
        Method::POST,
        api("/llm-models"),
        Some(&admin),
        Some(json!({"provider_id": openai_provider, "model_name": "mock-chat", "kind": "chat", "context_length": 128000, "max_output": 4096})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let chat_model = common::as_id(&v["data"]["id"]);
    assert_eq!(v["data"]["dimension"], 0);
    assert_eq!(v["data"]["enabled"], 1);
    let (st, v) = call(
        &c,
        Method::POST,
        api("/llm-models"),
        Some(&admin),
        Some(json!({"provider_id": openai_provider, "model_name": "mock-chat-2", "kind": "chat", "is_default": 1})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let chat_model2 = common::as_id(&v["data"]["id"]);
    let (st, v) = call(
        &c,
        Method::GET,
        api(&format!("/llm-models?provider_id={openai_provider}")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let list = v["data"]["list"].as_array().unwrap();
    assert_eq!(list.len(), 2, "{v}");
    assert_eq!(list[0]["is_default"], 0, "同类型默认只能一个: {v}");
    assert_eq!(list[1]["is_default"], 1, "{v}");

    // 嵌入维度校验
    let (st, v) = call(
        &c,
        Method::POST,
        api("/llm-models"),
        Some(&admin),
        Some(
            json!({"provider_id": openai_provider, "model_name": "bad-embed", "kind": "embedding"}),
        ),
    )
    .await;
    assert_eq!(st, 400, "{v}");
    assert_eq!(v["err"], "llm.invalid_dimension");
    let (st, v) = call(
        &c,
        Method::POST,
        api("/llm-models"),
        Some(&admin),
        Some(json!({"provider_id": openai_provider, "model_name": "mock-embed", "kind": "embedding", "dimension": 1024})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let embed_model = common::as_id(&v["data"]["id"]);
    let (st, v) = call(
        &c,
        Method::POST,
        api("/llm-models"),
        Some(&admin),
        Some(
            json!({"provider_id": openai_provider, "model_name": "mock-rerank", "kind": "rerank"}),
        ),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let rerank_model = common::as_id(&v["data"]["id"]);

    // Anthropic 只支持 chat
    let (st, v) = call(
        &c,
        Method::POST,
        api("/llm-models"),
        Some(&admin),
        Some(
            json!({"provider_id": anth_provider, "model_name": "claude-sonnet-5", "kind": "chat"}),
        ),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let anthropic_chat = common::as_id(&v["data"]["id"]);
    let (st, v) = call(
        &c,
        Method::POST,
        api("/llm-models"),
        Some(&admin),
        Some(json!({"provider_id": anth_provider, "model_name": "bad", "kind": "embedding", "dimension": 1024})),
    )
    .await;
    assert_eq!(st, 400, "{v}");
    assert_eq!(v["err"], "llm.kind_unsupported");

    // ── 连通性测试：OpenAI 兼容 chat / embed / rerank + Anthropic ──
    for model in [&chat_model, &embed_model, &rerank_model, &anthropic_chat] {
        let (st, v) = call(
            &c,
            Method::POST,
            api(&format!("/llm-models/{model}/test")),
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(st, 200, "{model}: {v}");
        assert_eq!(v["data"]["ok"], true, "连通性测试应成功 {model}: {v}");
        assert!(v["data"]["latency_ms"].as_i64().is_some(), "{v}");
    }
    let (st, v) = call(
        &c,
        Method::POST,
        api(&format!("/llm-providers/{openai_provider}/test")),
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["ok"], true, "{v}");
    let (st, v) = call(
        &c,
        Method::POST,
        api(&format!("/llm-providers/{openai_provider}/test")),
        Some(&admin),
        Some(json!({"model_id": anthropic_chat})),
    )
    .await;
    assert_eq!(st, 400, "{v}");
    assert_eq!(v["err"], "llm.provider_mismatch");

    // ── 引用保护：知识库绑定嵌入模型；组织默认 chat 模型 ──
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/auth/register"),
        None,
        Some(json!({"username": "llmuser", "password": "password123", "captcha_id": "", "captcha": ""})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let app_token = v["data"]["token"].as_str().unwrap().to_string();
    let (st, v) = call(
        &c,
        Method::GET,
        format!("{base}/api/v1/app/orgs"),
        Some(&app_token),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let org_id = common::as_id(&v["data"][0]["id"]);
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/kbs"),
        Some(&app_token),
        Some(json!({"org_id": org_id, "name": "model-kb", "embedding_model_id": embed_model})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let kb_id = common::as_id(&v["data"]["id"]);

    for (body, field) in [
        (
            json!({"provider_id": openai_provider, "model_name": "mock-embed", "kind": "embedding", "dimension": 1024, "enabled": 0}),
            "enabled",
        ),
        (
            json!({"provider_id": openai_provider, "model_name": "mock-embed", "kind": "embedding", "dimension": 768}),
            "dimension",
        ),
        (
            json!({"provider_id": openai_provider, "model_name": "mock-embed-new", "kind": "embedding", "dimension": 1024}),
            "model_name",
        ),
    ] {
        let (st, v) = call(
            &c,
            Method::PUT,
            api(&format!("/llm-models/{embed_model}")),
            Some(&admin),
            Some(body),
        )
        .await;
        assert_eq!(st, 409, "{field}: {v}");
        assert_eq!(v["err"], "llm.model_in_use", "{field}: {v}");
        assert_eq!(v["args"]["kb_count"], 1, "{v}");
    }
    let (st, v) = call(
        &c,
        Method::DELETE,
        api(&format!("/llm-models/{embed_model}")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 409, "{v}");
    assert_eq!(v["err"], "llm.model_in_use");
    // 非关键字段允许更新
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&format!("/llm-models/{embed_model}")),
        Some(&admin),
        Some(json!({"provider_id": openai_provider, "model_name": "mock-embed", "kind": "embedding", "dimension": 1024, "context_length": 8192})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["context_length"], 8192);
    // 清掉知识库引用，后续供应商清理才能删除该嵌入模型
    let (st, v) = call(
        &c,
        Method::DELETE,
        format!("{base}/api/v1/app/kbs/{kb_id}"),
        Some(&app_token),
        Some(json!({"confirm_name": "model-kb"})),
    )
    .await;
    assert_eq!(st, 200, "{v}");

    // 组织默认 chat 模型不可删/停用
    let (st, v) = call(
        &c,
        Method::PUT,
        format!("{base}/api/v1/app/orgs/{org_id}/settings"),
        Some(&app_token),
        Some(json!({"default_chat_model_id": chat_model})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = call(
        &c,
        Method::DELETE,
        api(&format!("/llm-models/{chat_model}")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 409, "{v}");
    assert_eq!(v["err"], "llm.model_in_use");
    assert_eq!(v["args"]["org_count"], 1, "{v}");
    // 解除引用后可删
    let (st, v) = call(
        &c,
        Method::PUT,
        format!("{base}/api/v1/app/orgs/{org_id}/settings"),
        Some(&app_token),
        Some(json!({"default_chat_model_id": 0})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = call(
        &c,
        Method::DELETE,
        api(&format!("/llm-models/{chat_model}")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");

    // 未引用嵌入模型可改维度（旧 Qdrant 集合不存在视作 0 点）
    let (st, v) = call(
        &c,
        Method::POST,
        api("/llm-models"),
        Some(&admin),
        Some(json!({"provider_id": openai_provider, "model_name": "free-embed", "kind": "embedding", "dimension": 1024})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let free_embed = common::as_id(&v["data"]["id"]);
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&format!("/llm-models/{free_embed}")),
        Some(&admin),
        Some(json!({"provider_id": openai_provider, "model_name": "free-embed", "kind": "embedding", "dimension": 768})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["dimension"], 768);

    // 供应商仍有模型不可删；清空后可删
    let (st, v) = call(
        &c,
        Method::DELETE,
        api(&format!("/llm-providers/{openai_provider}")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 409, "{v}");
    assert_eq!(v["err"], "llm.provider_in_use");
    let (_, v) = call(
        &c,
        Method::GET,
        api(&format!("/llm-models?provider_id={openai_provider}")),
        Some(&admin),
        None,
    )
    .await;
    for m in v["data"]["list"].as_array().unwrap() {
        let id = common::as_id(&m["id"]);
        let (st, v) = call(
            &c,
            Method::DELETE,
            api(&format!("/llm-models/{id}")),
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(st, 200, "删除模型 {id}: {v}");
    }
    let (st, v) = call(
        &c,
        Method::DELETE,
        api(&format!("/llm-providers/{openai_provider}")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");

    // 审计动作落库
    let (module, action): (String, String) = sqlx::query_as(
        "SELECT module, action FROM erik_audit_log WHERE path = ? AND method = 'POST' AND status = 1 ORDER BY id DESC LIMIT 1",
    )
    .bind(format!("/api/v1/llm-providers/{openai_provider}/test"))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (module.as_str(), action.as_str()),
        ("llm", "测试模型供应商连通性")
    );
    let _ = chat_model2;
}
