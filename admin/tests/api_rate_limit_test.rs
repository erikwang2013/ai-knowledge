//! 平台业务接口限流与管理员登录 Redis 共享限流集成测试。

mod common;

use reqwest::Method;
use serde_json::{Value, json};

/// 同一测试二进制内两个用例共用 DB 与 Redis：串行执行，避免 reset_db 互相踩踏。
static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn api(base: &str, p: &str) -> String {
    format!("{base}/api/v1/app{p}")
}

async fn call(
    c: &reqwest::Client,
    method: Method,
    url: &str,
    token: Option<&str>,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (u16, Value) {
    let mut req = c.request(method, url.to_string());
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    if let Some(b) = body {
        req = req.json(&b);
    }
    let resp = req.send().await.expect("请求失败");
    let status = resp.status().as_u16();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    (status, v)
}

async fn fork_server() -> Option<(common::Server, String)> {
    let dsn = common::dsn()?;
    if std::env::var("AK_TEST_REDIS_URL")
        .ok()
        .filter(|v| !v.is_empty())
        .is_none()
    {
        if common::strict_tests() {
            panic!("CI / AK_TEST_STRICT 下必须设置 AK_TEST_REDIS_URL，集成测试不允许静默跳过");
        }
        eprintln!("跳过：未设置 AK_TEST_REDIS_URL");
        return None;
    }
    common::reset_db(&dsn).await;
    let (server, base) = common::start_server_conf(|conf| {
        conf.replace("rate_join_per_min = 0", "rate_join_per_min = 1")
            .replace("rate_org_create_per_min = 0", "rate_org_create_per_min = 1")
            .replace("rate_write_per_min = 0", "rate_write_per_min = 1")
            .replace("rate_register_per_min = 0", "rate_register_per_min = 1")
            .replace("rate_upload_per_min = 0", "rate_upload_per_min = 1")
            .replace("rate_retrieve_per_min = 0", "rate_retrieve_per_min = 1")
    })
    .await;
    Some((server, base))
}

#[tokio::test]
async fn business_rate_limits_return_429() {
    let _guard = TEST_LOCK.lock().await;
    let Some((_server, base)) = fork_server().await else {
        return;
    };
    let c = reqwest::Client::new();

    // 注册（无 X-Real-IP → unknown，不触发按 IP 注册限流）
    let (st, v) = call(
        &c,
        Method::POST,
        &api(&base, "/auth/register"),
        None,
        &[],
        Some(json!({"username": "rl_user", "password": "password123"})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let token = v["data"]["token"].as_str().unwrap().to_string();

    // write：第一次请求进入业务校验（400），第二次被限流（429）
    for (i, expect) in [(1, 400u16), (2, 429u16)] {
        let (st, v) = call(
            &c,
            Method::POST,
            &api(&base, "/kbs"),
            Some(&token),
            &[],
            Some(json!({})),
        )
        .await;
        assert_eq!(st, expect, "write 第 {i} 次: {v}");
        if expect == 429 {
            assert_eq!(v["err"], "auth.throttled", "{v}");
        }
    }

    // org create：第一次 200，第二次 429
    let (st, v) = call(
        &c,
        Method::POST,
        &api(&base, "/orgs"),
        Some(&token),
        &[],
        Some(json!({"name": "rl org"})),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = call(
        &c,
        Method::POST,
        &api(&base, "/orgs"),
        Some(&token),
        &[],
        Some(json!({"name": "rl org 2"})),
    )
    .await;
    assert_eq!(st, 429, "{v}");
    assert_eq!(v["err"], "auth.throttled", "{v}");

    // join：第一次无效邀请码 400，第二次 429
    for (i, expect) in [(1, 400u16), (2, 429u16)] {
        let (st, v) = call(
            &c,
            Method::POST,
            &api(&base, "/orgs/join"),
            Some(&token),
            &[],
            Some(json!({"code": "BADCODE"})),
        )
        .await;
        assert_eq!(st, expect, "join 第 {i} 次: {v}");
    }

    // retrieve-test：限流在 KB 解码之前，第一次 400，第二次 429
    for (i, expect) in [(1, 400u16), (2, 429u16)] {
        let (st, v) = call(
            &c,
            Method::POST,
            &api(&base, "/kbs/not-a-kb/retrieve-test"),
            Some(&token),
            &[],
            Some(json!({"query": "hello"})),
        )
        .await;
        assert_eq!(st, expect, "retrieve 第 {i} 次: {v}");
    }

    // upload preprocess：multipart 无效表单第一次 400，第二次 429
    for (i, expect) in [(1, 400u16), (2, 429u16)] {
        let form = reqwest::multipart::Form::new().text("kb_id", "");
        let resp = c
            .post(api(&base, "/kb-upload/preprocess"))
            .bearer_auth(&token)
            .multipart(form)
            .send()
            .await
            .unwrap();
        let st = resp.status().as_u16();
        let v: Value = resp.json().await.unwrap_or(Value::Null);
        assert_eq!(st, expect, "upload 第 {i} 次: {v}");
    }

    // register：按 X-Real-IP 限流（用无效用户名避免落库）
    let ip = format!("10.77.{}.{}", std::process::id() % 200 + 1, 7);
    for (i, expect) in [(1, 400u16), (2, 429u16)] {
        let (st, v) = call(
            &c,
            Method::POST,
            &api(&base, "/auth/register"),
            None,
            &[("x-real-ip", &ip)],
            Some(json!({"username": "x", "password": "short"})),
        )
        .await;
        assert_eq!(st, expect, "register 第 {i} 次: {v}");
    }
}

#[tokio::test]
async fn admin_login_throttle_shared_via_redis() {
    let _guard = TEST_LOCK.lock().await;
    let dsn = match common::dsn() {
        Some(v) => v,
        None => return,
    };
    if std::env::var("AK_TEST_REDIS_URL")
        .ok()
        .filter(|v| !v.is_empty())
        .is_none()
    {
        return;
    }
    common::reset_db(&dsn).await;
    let (server, base) = common::start_server_conf(|conf| {
        conf.replace("throttle_store = memory", "throttle_store = redis")
    })
    .await;
    let _ = server;
    let c = reqwest::Client::new();
    // 唯一用户名/IP，避免共享 Redis 在重复运行时互相影响
    let uniq = format!(
        "rl{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let ip = format!("10.88.{}.{}", std::process::id() % 200 + 1, 8);
    for i in 1..=5 {
        let (st, v) = call(
            &c,
            Method::POST,
            &format!("{base}/api/v1/auth/login"),
            None,
            &[("x-real-ip", &ip)],
            Some(json!({"username": uniq, "password": "wrongpass"})),
        )
        .await;
        assert_eq!(st, 400, "第 {i} 次错密码: {v}");
    }
    let (st, v) = call(
        &c,
        Method::POST,
        &format!("{base}/api/v1/auth/login"),
        None,
        &[("x-real-ip", &ip)],
        Some(json!({"username": uniq, "password": "wrongpass"})),
    )
    .await;
    assert_eq!(st, 429, "Redis 共享桶第 6 次应 429: {v}");
    assert_eq!(v["err"], "auth.throttled", "{v}");
}
