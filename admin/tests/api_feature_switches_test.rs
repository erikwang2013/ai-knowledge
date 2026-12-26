//! 业务关停开关（[features] / registration_mode）：503 feature.disabled 与 403 注册关闭。
mod common;
use reqwest::Method;
use serde_json::{Value, json};

static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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

async fn register_app(c: &reqwest::Client, base: &str) -> String {
    let (st, v) = call(
        c,
        Method::POST,
        format!("{base}/api/v1/app/auth/register"),
        None,
        Some(json!({"username": "switchuser", "password": "password123", "captcha_id": "", "captcha": ""})),
    )
    .await;
    assert_eq!(st, 200, "注册测试用户: {v}");
    v["data"]["token"].as_str().unwrap().to_string()
}

fn assert_feature(v: &Value, name: &str, status: u16) {
    assert_eq!(status, 503, "应 503: {v}");
    assert_eq!(v["code"], 503, "{v}");
    assert_eq!(v["err"], "feature.disabled", "{v}");
    assert_eq!(v["args"]["feature"], name, "{v}");
}

#[tokio::test]
async fn feature_switches_and_registration_mode() {
    let Some(dsn) = common::dsn() else { return };
    let _guard = TEST_LOCK.lock().await;
    let c = reqwest::Client::new();

    // ── 1. 平台 API 总开关 ──
    common::reset_db(&dsn).await;
    let (server, base) =
        common::start_server_conf(|s| format!("{s}\n[features]\nplatform_api_enabled = false\n"))
            .await;
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/auth/register"),
        None,
        Some(json!({"username": "nobody", "password": "password123"})),
    )
    .await;
    assert_feature(&v, "platform_api_enabled", st);
    let (st, _) = call(&c, Method::GET, format!("{base}/api/v1/health"), None, None).await;
    assert_eq!(st, 200, "管理端健康检查不受平台 API 开关影响");
    drop(server);

    // ── 2. 子开关：组织 / KB 写 / 上传 / 检索测试 / 模型管理 ──
    common::reset_db(&dsn).await;
    let (server, base) = common::start_server_conf(|s| {
        format!(
            "{s}\n[features]\n\
             platform_org_create_enabled = false\n\
             platform_org_join_enabled = false\n\
             platform_org_manage_enabled = false\n\
             platform_file_upload_enabled = false\n\
             platform_url_submit_enabled = false\n\
             platform_qa_note_submit_enabled = false\n\
             platform_retrieval_test_enabled = false\n\
             model_manage_enabled = false\n"
        )
    })
    .await;
    let admin = common::login(&base, "admin", "admin123")
        .await
        .expect("超管登录");
    let token = register_app(&c, &base).await;

    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/orgs"),
        Some(&token),
        Some(json!({"name": "x"})),
    )
    .await;
    assert_feature(&v, "platform_org_create_enabled", st);
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/orgs/join"),
        Some(&token),
        Some(json!({"code": "x"})),
    )
    .await;
    assert_feature(&v, "platform_org_join_enabled", st);
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/orgs/o1/invites"),
        Some(&token),
        Some(json!({"role": "member"})),
    )
    .await;
    assert_feature(&v, "platform_org_manage_enabled", st);
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/kb-upload/preprocess"),
        Some(&token),
        None,
    )
    .await;
    assert_feature(&v, "platform_file_upload_enabled", st);
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/kbs/o1/retrieve-test"),
        Some(&token),
        Some(json!({"query": "x"})),
    )
    .await;
    assert_feature(&v, "platform_retrieval_test_enabled", st);

    for (source, feature) in [
        ("file", "platform_file_upload_enabled"),
        ("url", "platform_url_submit_enabled"),
        ("qa", "platform_qa_note_submit_enabled"),
        ("note", "platform_qa_note_submit_enabled"),
    ] {
        let (st, v) = call(
            &c,
            Method::POST,
            format!("{base}/api/v1/app/kbs/o1/documents"),
            Some(&token),
            Some(json!({"source_type": source})),
        )
        .await;
        assert_feature(&v, feature, st);
    }
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/llm-providers"),
        Some(&admin),
        Some(json!({"name": "x", "kind": "openai_compatible", "base_url": "https://x/v1"})),
    )
    .await;
    assert_feature(&v, "model_manage_enabled", st);
    drop(server);

    // ── 3. KB 写总开关（检索测试仍放行到下一层校验） ──
    common::reset_db(&dsn).await;
    let (server, base) = common::start_server_conf(|s| {
        format!("{s}\n[features]\nplatform_kb_write_enabled = false\n")
    })
    .await;
    let token = register_app(&c, &base).await;
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/kbs"),
        Some(&token),
        Some(json!({"org_id": "x", "name": "k", "embedding_model_id": "m"})),
    )
    .await;
    assert_feature(&v, "platform_kb_write_enabled", st);
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/kbs/o1/documents"),
        Some(&token),
        Some(json!({"source_type": "file"})),
    )
    .await;
    assert_feature(&v, "platform_kb_write_enabled", st);
    // 检索测试只读：不被 KB 写开关拦截（假 KB id 会在 handler 里 400/404，而非 503 feature.disabled）
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/kbs/o1/retrieve-test"),
        Some(&token),
        Some(json!({"query": "x"})),
    )
    .await;
    assert_ne!(st, 503, "检索测试不受 KB 写开关影响: {v}");
    drop(server);

    // ── 4. 模型连通性测试单独开关（model_manage 保持开启） ──
    common::reset_db(&dsn).await;
    let (server, base) =
        common::start_server_conf(|s| format!("{s}\n[features]\nmodel_test_enabled = false\n"))
            .await;
    let admin = common::login(&base, "admin", "admin123")
        .await
        .expect("超管登录");
    let fake = common::enc_id(common::new_row_id() as u64);
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/llm-models/{fake}/test"),
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_feature(&v, "model_test_enabled", st);
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/llm-providers/{fake}/test"),
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_feature(&v, "model_test_enabled", st);
    drop(server);

    // ── 5. 注册控制：closed / invite_only ──
    for (mode, err) in [
        ("closed", "auth.registration_closed"),
        ("invite_only", "auth.registration_invite_only"),
    ] {
        common::reset_db(&dsn).await;
        let server = common::start_server_conf(move |s| {
            s.replace(
                "[app_auth]",
                &format!("[app_auth]\nregistration_mode = {mode}"),
            )
        })
        .await;
        let (st, v) = call(
            &c, Method::POST, format!("{}/api/v1/app/auth/register", server.1), None,
            Some(json!({"username": "closeduser", "password": "password123", "captcha_id": "", "captcha": ""})),
        ).await;
        assert_eq!(st, 403, "关闭注册应 403: {v}");
        assert_eq!(v["err"], err, "{v}");
        drop(server);
    }
}

#[tokio::test]
async fn login_registration_user_and_non_super_admin_switches() {
    let Some(dsn) = common::dsn() else { return };
    let _guard = TEST_LOCK.lock().await;
    let c = reqwest::Client::new();

    // 1. 管理后台登录关停（含超管）
    common::reset_db(&dsn).await;
    let (server, base) =
        common::start_server_conf(|s| format!("{s}\n[features]\nadmin_login_enabled = false\n"))
            .await;
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/auth/login"),
        None,
        Some(json!({"username": "admin", "password": "admin123"})),
    )
    .await;
    assert_feature(&v, "admin_login_enabled", st);
    drop(server);

    // 2. 平台登录 / 注册开关
    common::reset_db(&dsn).await;
    let (server, base) = common::start_server_conf(|s| {
        format!(
            "{s}\n[features]\nplatform_login_enabled = false\nplatform_register_enabled = false\n"
        )
    })
    .await;
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/auth/login"),
        None,
        Some(json!({"username": "x", "password": "password123"})),
    )
    .await;
    assert_feature(&v, "platform_login_enabled", st);
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/auth/register"),
        None,
        Some(json!({"username": "x", "password": "password123", "captcha_id": "", "captcha": ""})),
    )
    .await;
    assert_feature(&v, "platform_register_enabled", st);
    drop(server);

    // 3. 平台用户总关停：登录 / 注册 503，已有 token 也立即 503
    common::reset_db(&dsn).await;
    let (server, base) = common::start_server().await;
    let app_token = register_app(&c, &base).await;
    drop(server);
    let (server, base) =
        common::start_server_conf(|s| format!("{s}\n[features]\nplatform_users_enabled = false\n"))
            .await;
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/auth/login"),
        None,
        Some(json!({"username": "switchuser", "password": "password123"})),
    )
    .await;
    assert_feature(&v, "platform_users_enabled", st);
    let (st, v) = call(
        &c, Method::POST, format!("{base}/api/v1/app/auth/register"), None,
        Some(json!({"username": "other", "password": "password123", "captcha_id": "", "captcha": ""})),
    ).await;
    assert_feature(&v, "platform_users_enabled", st);
    let (st, v) = call(
        &c,
        Method::GET,
        format!("{base}/api/v1/app/me"),
        Some(&app_token),
        None,
    )
    .await;
    assert_feature(&v, "platform_users_enabled", st);
    drop(server);

    // 4. 非超级管理员关停：超管可登录/已有 token 可用；非超管登录与已有 token 均 503
    common::reset_db(&dsn).await;
    let (server, base) = common::start_server().await;
    let super_token = common::login(&base, "admin", "admin123")
        .await
        .expect("超管登录");
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/admins"),
        Some(&super_token),
        Some(json!({"username": "ops", "password": "ops123456", "nickname": "运营"})),
    )
    .await;
    assert_eq!(st, 200, "创建普通管理员: {v}");
    let ops_token = common::login(&base, "ops", "ops123456")
        .await
        .expect("普通管理员登录");
    drop(server);

    let (server, base) = common::start_server_conf(|s| {
        format!("{s}\n[features]\nadmin_non_super_enabled = false\n")
    })
    .await;
    let new_super = common::login(&base, "admin", "admin123")
        .await
        .expect("关停非超管后超管仍可登录");
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/auth/login"),
        None,
        Some(json!({"username": "ops", "password": "ops123456"})),
    )
    .await;
    assert_feature(&v, "admin_non_super_enabled", st);
    let (st, v) = call(
        &c,
        Method::GET,
        format!("{base}/api/v1/auth/profile"),
        Some(&ops_token),
        None,
    )
    .await;
    assert_feature(&v, "admin_non_super_enabled", st);
    let (st, v) = call(
        &c,
        Method::GET,
        format!("{base}/api/v1/auth/profile"),
        Some(&new_super),
        None,
    )
    .await;
    assert_eq!(st, 200, "超管会话不受非超管关停影响: {v}");
    drop(server);
}
