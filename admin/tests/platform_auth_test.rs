mod common;
use common::{dsn, reset_db, start_server};

fn app_client() -> reqwest::Client {
    reqwest::Client::new()
}

#[tokio::test]
async fn register_login_me_logout_and_revocation() {
    let Some(dsn) = dsn() else { return };
    reset_db(&dsn).await;
    let (_s, base) = start_server().await;
    let c = app_client();

    // 测试配置 [app_auth] captcha = false → 验证码接口返回 enabled:false
    let v: serde_json::Value = c
        .get(format!("{base}/api/v1/app/captcha/new"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["data"]["enabled"], false);

    // 注册：自动建个人组织
    let v: serde_json::Value = c.post(format!("{base}/api/v1/app/auth/register"))
        .json(&serde_json::json!({"username":"alice","password":"password123","captcha_id":"","captcha":""}))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(v["code"], 0, "{v}");
    let token = v["data"]["token"].as_str().unwrap().to_string();

    // 重复用户名 → 409 auth.username_taken
    let r = c.post(format!("{base}/api/v1/app/auth/register"))
        .json(&serde_json::json!({"username":"alice","password":"password123","captcha_id":"","captcha":""}))
        .send().await.unwrap();
    assert_eq!(r.status(), 409);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["err"], "auth.username_taken");

    // 非法用户名 / 密码 → 稳定错误码（不落到 ERR_TABLE 的 admin.* 键）
    let r = c.post(format!("{base}/api/v1/app/auth/register"))
        .json(&serde_json::json!({"username":"ab","password":"password123","captcha_id":"","captcha":""}))
        .send().await.unwrap();
    assert_eq!(r.status(), 400);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["err"], "auth.invalid_username");
    let r = c
        .post(format!("{base}/api/v1/app/auth/register"))
        .json(
            &serde_json::json!({"username":"bob","password":"short","captcha_id":"","captcha":""}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["err"], "auth.invalid_password");

    // 非 ASCII 变体不能绕过用户名规则（也不查库）
    let r = c.post(format!("{base}/api/v1/app/auth/login"))
        .json(&serde_json::json!({"username":"álice","password":"password123","captcha_id":"","captcha":""}))
        .send().await.unwrap();
    assert_eq!(r.status(), 400);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["err"], "auth.invalid_credentials");

    // me：带个人组织
    let v: serde_json::Value = c
        .get(format!("{base}/api/v1/app/me"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["data"]["orgs"].as_array().unwrap().len(), 1);
    assert_eq!(v["data"]["orgs"][0]["kind"], 0);
    assert_eq!(v["data"]["orgs"][0]["role"], "owner");

    // 无 token → 401
    let r = c.get(format!("{base}/api/v1/app/me")).send().await.unwrap();
    assert_eq!(r.status(), 401);

    // 错密码 → 400 auth.invalid_credentials
    let r = c.post(format!("{base}/api/v1/app/auth/login"))
        .json(&serde_json::json!({"username":"alice","password":"wrongpass1","captcha_id":"","captcha":""}))
        .send().await.unwrap();
    assert_eq!(r.status(), 400);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["err"], "auth.invalid_credentials");

    // 登出 → 旧 token 立即失效
    let r = c
        .post(format!("{base}/api/v1/app/auth/logout"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let r = c
        .get(format!("{base}/api/v1/app/me"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);

    // 重新登录 + 改密 → 旧 token 失效、新密码可登录
    let v: serde_json::Value = c.post(format!("{base}/api/v1/app/auth/login"))
        .json(&serde_json::json!({"username":"alice","password":"password123","captcha_id":"","captcha":""}))
        .send().await.unwrap().json().await.unwrap();
    let token2 = v["data"]["token"].as_str().unwrap().to_string();
    let r = c
        .put(format!("{base}/api/v1/app/me/password"))
        .bearer_auth(&token2)
        .json(&serde_json::json!({"old_password":"password123","new_password":"short"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["err"], "auth.invalid_password");
    let r = c
        .put(format!("{base}/api/v1/app/me/password"))
        .bearer_auth(&token2)
        .json(&serde_json::json!({"old_password":"password123","new_password":"newpassword456"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let r = c
        .get(format!("{base}/api/v1/app/me"))
        .bearer_auth(&token2)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);

    // 登录日志：成功与失败都要留痕
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();
    let ok: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM erik_app_login_log WHERE username='alice' AND status=1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let fail: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erik_app_login_log WHERE username='alice' AND status=0 AND reason='wrong_password'")
        .fetch_one(&pool).await.unwrap();
    assert!(ok >= 2 && fail >= 1, "ok={ok} fail={fail}");

    // 类型隔离：拿 admin 的 JWT 调平台接口必须 401
    let admin_token = common::login(&base, "admin", "admin123").await.unwrap(); // 复用 common 既有登录辅助
    let r = c
        .get(format!("{base}/api/v1/app/me"))
        .bearer_auth(&admin_token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401, "admin 令牌不得通过 AppAuth");
}
