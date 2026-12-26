//! M1-9：平台隔离与负向回归（真实进程 + 真库 bee_admin_test）。
mod common;
use common::{dsn, reset_db, start_server};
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

fn register_body(username: &str) -> Value {
    json!({
        "username": username,
        "password": "password123",
        "captcha_id": "",
        "captcha": ""
    })
}

async fn register(c: &reqwest::Client, base: &str, username: &str) -> (String, String) {
    let (st, v) = call(
        c,
        Method::POST,
        format!("{base}/api/v1/app/auth/register"),
        None,
        Some(register_body(username)),
    )
    .await;
    assert_eq!(st, 200, "注册 {username}: {v}");
    (
        v["data"]["token"].as_str().unwrap().to_string(),
        v["data"]["user"]["id"].as_str().unwrap().to_string(),
    )
}

async fn app_login(
    c: &reqwest::Client,
    base: &str,
    username: &str,
    password: &str,
) -> (u16, Value) {
    call(
        c,
        Method::POST,
        format!("{base}/api/v1/app/auth/login"),
        None,
        Some(json!({
            "username": username,
            "password": password,
            "captcha_id": "",
            "captcha": ""
        })),
    )
    .await
}

async fn app_me(c: &reqwest::Client, base: &str, token: &str) -> (u16, Value) {
    call(
        c,
        Method::GET,
        format!("{base}/api/v1/app/me"),
        Some(token),
        None,
    )
    .await
}

#[tokio::test]
async fn platform_isolation_and_negative_checks() {
    let Some(dsn) = dsn() else { return };
    reset_db(&dsn).await;
    let (_s, base) = start_server().await;
    let c = reqwest::Client::new();
    let api = |p: &str| format!("{base}/api/v1/app{p}");
    let admin_api = |p: &str| format!("{base}/api/v1{p}");

    // 4. 唯一键：同名注册 → 409 auth.username_taken
    let (tok_a, uid_a) = register(&c, &base, "alice").await;
    let (st, v) = call(
        &c,
        Method::POST,
        format!("{base}/api/v1/app/auth/register"),
        None,
        Some(register_body("alice")),
    )
    .await;
    assert_eq!(st, 409, "{v}");
    assert_eq!(v["err"], "auth.username_taken");
    let (tok_b, _uid_b) = register(&c, &base, "bob").await;

    // 1. 跨组织隔离：A 建 org1，B 建 org2；B 访问 org1 一律 404（不泄露存在性）
    let (st, v) = call(
        &c,
        Method::POST,
        api("/orgs"),
        Some(&tok_a),
        Some(json!({ "name": "Org One" })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let org1 = v["data"]["id"].as_str().unwrap().to_string();
    let (st, v) = call(
        &c,
        Method::POST,
        api("/orgs"),
        Some(&tok_b),
        Some(json!({ "name": "Org Two" })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let org2 = v["data"]["id"].as_str().unwrap().to_string();
    assert_ne!(org1, org2);

    for (method, path, body) in [
        (Method::GET, format!("/orgs/{org1}/members"), None),
        (
            Method::PUT,
            format!("/orgs/{org1}/settings"),
            Some(json!({ "default_retrieval_config": { "top_k": 1 } })),
        ),
        (
            Method::POST,
            format!("/orgs/{org1}/invites"),
            Some(json!({ "role": "member" })),
        ),
        (Method::GET, format!("/orgs/{org1}/invites"), None),
        (Method::GET, format!("/orgs/{org1}/settings"), None),
    ] {
        let (st, v) = call(&c, method.clone(), api(&path), Some(&tok_b), body).await;
        assert_eq!(st, 404, "B 访问 org1 {method} {path} 应 404: {v}");
        assert_eq!(v["err"], "common.not_found", "{v}");
    }
    // 自有组织仍可用（排除「一律 404」的假通过）
    let (st, v) = call(
        &c,
        Method::GET,
        api(&format!("/orgs/{org2}/members")),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");

    // 5. 非法 id → 400
    let (st, v) = call(
        &c,
        Method::GET,
        api("/orgs/not-a-hashid/members"),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(st, 400, "{v}");

    // 2. 禁用用户：超管封禁 → 既有 token 立即 401；重新启用 → 恢复
    let admin = common::login(&base, "admin", "admin123")
        .await
        .expect("超管登录失败");
    let status_path = admin_api(&format!("/app-users/{uid_a}/status"));
    let (st, v) = call(
        &c,
        Method::PUT,
        status_path.clone(),
        Some(&admin),
        Some(json!({ "status": 0 })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = app_me(&c, &base, &tok_a).await;
    assert_eq!(st, 401, "禁用后既有 token 必须 401: {v}");
    let (st, v) = call(
        &c,
        Method::PUT,
        status_path,
        Some(&admin),
        Some(json!({ "status": 1 })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = app_me(&c, &base, &tok_a).await;
    assert_eq!(st, 200, "重新启用后旧 token 应恢复: {v}");

    // 3. token_version：管理后台重置密码 → 旧 token 401；新密码可登录
    let (st, v) = call(
        &c,
        Method::PUT,
        admin_api(&format!("/app-users/{uid_a}/password")),
        Some(&admin),
        Some(json!({ "new_password": "resetpass123", "confirm_username": "alice" })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = app_me(&c, &base, &tok_a).await;
    assert_eq!(st, 401, "重置密码后旧 token 必须 401: {v}");
    let (st, v) = app_login(&c, &base, "alice", "password123").await;
    assert_eq!(st, 400, "旧密码不可登录: {v}");
    assert_eq!(v["err"], "auth.invalid_credentials");
    let (st, v) = app_login(&c, &base, "alice", "resetpass123").await;
    assert_eq!(st, 200, "新密码应可登录: {v}");
    let tok_new = v["data"]["token"].as_str().unwrap().to_string();
    let (st, v) = app_me(&c, &base, &tok_new).await;
    assert_eq!(st, 200, "新 token 应可用: {v}");
}
