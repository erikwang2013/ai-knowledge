//! M1-6：管理后台租户与平台用户 API + 菜单种子（真实进程 + 真库 bee_admin_test）。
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

async fn register(c: &reqwest::Client, base: &str, username: &str) -> (String, String) {
    let (st, v) = call(
        c,
        Method::POST,
        format!("{base}/api/v1/app/auth/register"),
        None,
        Some(json!({
            "username": username,
            "password": "password123",
            "captcha_id": "",
            "captcha": ""
        })),
    )
    .await;
    assert_eq!(st, 200, "注册 {username}: {v}");
    assert_eq!(v["code"], 0, "注册 {username}: {v}");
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

fn collect_perms(v: &Value, out: &mut Vec<String>) {
    if let Some(arr) = v.as_array() {
        for node in arr {
            collect_perms(node, out);
        }
        return;
    }
    if let Some(p) = v["perm"].as_str().filter(|s| !s.is_empty()) {
        out.push(p.to_string());
    }
    if let Some(children) = v["children"].as_array() {
        for ch in children {
            collect_perms(ch, out);
        }
    }
}

/// 取某路径最近一条成功审计行的 (username, changes JSON)。
async fn last_success_audit(pool: &sqlx::MySqlPool, path: &str, method: &str) -> (String, Value) {
    let (username, changes): (String, String) = sqlx::query_as(
        "SELECT username, changes FROM erik_audit_log \
         WHERE path = ? AND method = ? AND status = 1 ORDER BY id DESC LIMIT 1",
    )
    .bind(path)
    .bind(method)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|e| panic!("审计里没有成功记录 {method} {path}: {e}"));
    let parsed = serde_json::from_str(&changes)
        .unwrap_or_else(|e| panic!("changes 不是合法 JSON（{e}）: {changes}"));
    (username, parsed)
}

#[tokio::test]
async fn tenant_and_app_user_admin_apis() {
    let Some(dsn) = dsn() else { return };
    reset_db(&dsn).await;
    let (_server, base) = start_server().await;
    let c = reqwest::Client::new();
    let api = |p: &str| format!("{base}/api/v1{p}");
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();
    let admin = common::login(&base, "admin", "admin123")
        .await
        .expect("超管登录失败");

    // ── 1. 菜单种子：/auth/menus 有 16 个菜单；菜单树（含按钮）含平台与模型管理权限码 ──
    let (st, v) = call(&c, Method::GET, api("/auth/menus"), Some(&admin), None).await;
    assert_eq!(st, 200, "{v}");
    let root = &v["data"][0];
    assert_eq!(root["path"], "/system");
    let children = root["children"].as_array().unwrap();
    assert_eq!(
        children.len(),
        16,
        "原有 13 + 租户管理 + 平台用户 + 模型管理: {v}"
    );
    assert!(
        children
            .iter()
            .any(|m| m["name"] == "租户管理" && m["path"] == "/kb/tenant"),
        "缺「租户管理」菜单: {v}"
    );
    assert!(
        children
            .iter()
            .any(|m| m["name"] == "平台用户" && m["path"] == "/kb/user"),
        "缺「平台用户」菜单: {v}"
    );
    assert!(
        children
            .iter()
            .any(|m| m["name"] == "模型管理" && m["path"] == "/kb/model"),
        "缺「模型管理」菜单: {v}"
    );

    let (st, v) = call(&c, Method::GET, api("/menus/tree"), Some(&admin), None).await;
    assert_eq!(st, 200, "{v}");
    let mut perms = Vec::new();
    collect_perms(&v["data"], &mut perms);
    for code in [
        "kb:tenant:list",
        "kb:tenant:edit",
        "kb:user:list",
        "kb:user:edit",
        "kb:model:list",
        "kb:model:add",
        "kb:model:edit",
        "kb:model:remove",
        "kb:model:test",
    ] {
        assert!(
            perms.iter().any(|p| p == code),
            "菜单/按钮权限码缺 {code}: {perms:?}"
        );
    }

    // ── 7a. 未登录 → 401（各路由统一） ──
    let bogus_id = common::enc_id(common::new_row_id() as u64);
    for (method, path, body) in [
        (Method::GET, "/tenants".to_string(), None),
        (Method::GET, format!("/tenants/{bogus_id}"), None),
        (
            Method::PUT,
            format!("/tenants/{bogus_id}/status"),
            Some(json!({ "status": 0 })),
        ),
        (
            Method::PUT,
            format!("/tenants/{bogus_id}/quota"),
            Some(json!({ "monthly_token_quota": 1 })),
        ),
        (Method::GET, "/app-users".to_string(), None),
        (
            Method::PUT,
            format!("/app-users/{bogus_id}/status"),
            Some(json!({ "status": 0 })),
        ),
        (
            Method::PUT,
            format!("/app-users/{bogus_id}/password"),
            Some(json!({ "new_password": "resetpass123", "confirm_username": "x" })),
        ),
    ] {
        let (st, v) = call(&c, method.clone(), api(&path), None, body).await;
        assert_eq!(st, 401, "未登录 {method} {path}: {v}");
    }

    // ── 2. 注册两个平台用户（各带个人组织）→ 租户列表 2 条 ──
    let (tok_a, uid_a) = register(&c, &base, "alice").await;
    let (tok_b, uid_b) = register(&c, &base, "bob").await;

    let (st, v) = call(&c, Method::GET, api("/tenants"), Some(&admin), None).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["total"], 2, "{v}");
    let list = v["data"]["list"].as_array().unwrap();
    assert_eq!(list.len(), 2, "{v}");
    for row in list {
        assert!(row["id"].is_string(), "id 应为 hashid 短串: {row}");
        assert_eq!(row["kind"], 0);
        assert_eq!(row["status"], 1);
        assert_eq!(row["monthly_token_quota"], 0);
        assert!(row["name"].as_str().is_some());
        assert!(row["owner"]["id"].is_string());
        assert!(row["owner"]["username"].is_string());
        assert!(row["owner"]["nickname"].is_string());
        // hashid 可解码
        assert!(common::dec_id(row["id"].as_str().unwrap()) > 0);
    }
    let org_a = list
        .iter()
        .find(|r| r["owner"]["username"] == "alice")
        .expect("应有 alice 的个人组织");
    let org_b = list
        .iter()
        .find(|r| r["owner"]["username"] == "bob")
        .expect("应有 bob 的个人组织");
    let org_a_id = org_a["id"].as_str().unwrap().to_string();
    assert_eq!(org_a["owner"]["id"], uid_a.as_str());
    assert_eq!(org_b["owner"]["id"], uid_b.as_str());
    assert_eq!(org_a["name"], "alice 的个人空间");

    // 详情：同字段
    let (st, v) = call(
        &c,
        Method::GET,
        api(&format!("/tenants/{org_a_id}")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["id"], org_a_id.as_str());
    assert_eq!(v["data"]["kind"], 0);
    assert_eq!(v["data"]["name"], "alice 的个人空间");
    assert_eq!(v["data"]["status"], 1);
    assert_eq!(v["data"]["monthly_token_quota"], 0);
    assert_eq!(v["data"]["owner"]["id"], uid_a.as_str());
    assert_eq!(v["data"]["owner"]["username"], "alice");

    // 租户关键字 + 分页
    let (st, v) = call(
        &c,
        Method::GET,
        api("/tenants?keyword=alice"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["total"], 1, "关键字按名称筛选: {v}");
    assert_eq!(v["data"]["list"][0]["id"], org_a_id.as_str());
    let (st, v) = call(
        &c,
        Method::GET,
        api("/tenants?page=1&size=1"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["total"], 2);
    assert_eq!(v["data"]["list"].as_array().unwrap().len(), 1);
    let (st, v) = call(
        &c,
        Method::GET,
        api("/tenants?keyword=nobody-xyz"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["total"], 0);
    assert!(v["data"]["list"].as_array().unwrap().is_empty());

    // 非法 / 不存在 id
    let (st, v) = call(&c, Method::GET, api("/tenants/!!!"), Some(&admin), None).await;
    assert_eq!(st, 400, "非法 hashid: {v}");
    let (st, v) = call(
        &c,
        Method::GET,
        api(&format!("/tenants/{bogus_id}")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 404, "不存在的租户: {v}");
    assert_eq!(v["err"], "common.not_found");

    // ── 3. 配额：PUT 1000 → 详情回读 1000；0 = 不限可用；负数 / 超 i64 拒绝 ──
    let quota_path = format!("/tenants/{org_a_id}/quota");
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&quota_path),
        Some(&admin),
        Some(json!({ "monthly_token_quota": 1000 })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = call(
        &c,
        Method::GET,
        api(&format!("/tenants/{org_a_id}")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["monthly_token_quota"], 1000);
    let (actor, ch) = last_success_audit(&pool, &format!("/api/v1{quota_path}"), "PUT").await;
    assert_eq!(actor, "admin");
    assert_eq!(ch["monthly_token_quota"]["old"], 0);
    assert_eq!(ch["monthly_token_quota"]["new"], 1000);

    // 0 = 不限（允许），再改回 1000
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&quota_path),
        Some(&admin),
        Some(json!({ "monthly_token_quota": 0 })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&quota_path),
        Some(&admin),
        Some(json!({ "monthly_token_quota": 1000 })),
    )
    .await;
    assert_eq!(st, 200, "{v}");

    // 6b: 负配额 → 400 tenant.invalid_quota，值不变
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&quota_path),
        Some(&admin),
        Some(json!({ "monthly_token_quota": -1 })),
    )
    .await;
    assert_eq!(st, 400, "{v}");
    assert_eq!(v["err"], "tenant.invalid_quota");
    // 超过 i64 上限 → JSON 提取阶段 400
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&quota_path),
        Some(&admin),
        Some(json!({ "monthly_token_quota": 9223372036854775808u64 })),
    )
    .await;
    assert_eq!(st, 400, "{v}");
    let (st, v) = call(
        &c,
        Method::GET,
        api(&format!("/tenants/{org_a_id}")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(
        v["data"]["monthly_token_quota"], 1000,
        "失败的配额请求不得改值"
    );

    // 非法 / 不存在 id
    let (st, _) = call(
        &c,
        Method::PUT,
        api("/tenants/!!!/quota"),
        Some(&admin),
        Some(json!({ "monthly_token_quota": 1 })),
    )
    .await;
    assert_eq!(st, 400);
    let (st, _) = call(
        &c,
        Method::PUT,
        api(&format!("/tenants/{bogus_id}/quota")),
        Some(&admin),
        Some(json!({ "monthly_token_quota": 1 })),
    )
    .await;
    assert_eq!(st, 404);

    // ── 4. 租户状态：禁用组织不影响 owner 的 /app/me ──
    // 6b: status 非 0/1 → 400 tenant.invalid_status
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&format!("/tenants/{org_a_id}/status")),
        Some(&admin),
        Some(json!({ "status": 9 })),
    )
    .await;
    assert_eq!(st, 400, "{v}");
    assert_eq!(v["err"], "tenant.invalid_status");

    let (st, v) = call(
        &c,
        Method::PUT,
        api(&format!("/tenants/{org_a_id}/status")),
        Some(&admin),
        Some(json!({ "status": 0 })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = call(
        &c,
        Method::GET,
        api(&format!("/tenants/{org_a_id}")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["status"], 0);
    let (actor, ch) =
        last_success_audit(&pool, &format!("/api/v1/tenants/{org_a_id}/status"), "PUT").await;
    assert_eq!(actor, "admin");
    assert_eq!(ch["status"]["old"], 1);
    assert_eq!(ch["status"]["new"], 0);
    // 用户级禁用独立：组织禁用不影响 owner 访问 /app/me
    let (st, v) = app_me(&c, &base, &tok_a).await;
    assert_eq!(st, 200, "禁用组织不应影响 owner 的 /app/me: {v}");
    // 重新启用
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&format!("/tenants/{org_a_id}/status")),
        Some(&admin),
        Some(json!({ "status": 1 })),
    )
    .await;
    assert_eq!(st, 200, "{v}");

    let (st, _) = call(
        &c,
        Method::PUT,
        api("/tenants/!!!/status"),
        Some(&admin),
        Some(json!({ "status": 0 })),
    )
    .await;
    assert_eq!(st, 400);
    let (st, _) = call(
        &c,
        Method::PUT,
        api(&format!("/tenants/{bogus_id}/status")),
        Some(&admin),
        Some(json!({ "status": 0 })),
    )
    .await;
    assert_eq!(st, 404);

    // 平台用户状态：禁用 → 现有 JWT 立即 401；启用 → 恢复（token_version 不变）
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&format!("/app-users/{uid_b}/status")),
        Some(&admin),
        Some(json!({ "status": 9 })),
    )
    .await;
    assert_eq!(st, 400, "{v}");
    assert_eq!(v["err"], "app_user.invalid_status");

    let (ver_before,): (i64,) =
        sqlx::query_as("SELECT token_version FROM erik_user_account WHERE username = 'bob'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&format!("/app-users/{uid_b}/status")),
        Some(&admin),
        Some(json!({ "status": 0 })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = app_me(&c, &base, &tok_b).await;
    assert_eq!(st, 401, "禁用平台用户后旧 JWT 必须失效: {v}");
    let (actor, ch) =
        last_success_audit(&pool, &format!("/api/v1/app-users/{uid_b}/status"), "PUT").await;
    assert_eq!(actor, "admin");
    assert_eq!(ch["status"]["old"], 1);
    assert_eq!(ch["status"]["new"], 0);

    let (st, v) = call(
        &c,
        Method::PUT,
        api(&format!("/app-users/{uid_b}/status")),
        Some(&admin),
        Some(json!({ "status": 1 })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = app_me(&c, &base, &tok_b).await;
    assert_eq!(st, 200, "重新启用后旧 JWT 应恢复可用: {v}");
    let (ver_after,): (i64,) =
        sqlx::query_as("SELECT token_version FROM erik_user_account WHERE username = 'bob'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ver_before, ver_after, "启停不改 token_version");

    let (st, _) = call(
        &c,
        Method::PUT,
        api("/app-users/!!!/status"),
        Some(&admin),
        Some(json!({ "status": 0 })),
    )
    .await;
    assert_eq!(st, 400);
    let (st, _) = call(
        &c,
        Method::PUT,
        api(&format!("/app-users/{bogus_id}/status")),
        Some(&admin),
        Some(json!({ "status": 0 })),
    )
    .await;
    assert_eq!(st, 404);

    // ── 5. 平台用户列表：分页 + 关键字（用户名 / 昵称），绝不带密码字段 ──
    let (st, v) = call(
        &c,
        Method::GET,
        api("/app-users?page=1&size=1"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["total"], 2, "{v}");
    let page1 = v["data"]["list"].as_array().unwrap();
    assert_eq!(page1.len(), 1);
    let (st, v) = call(
        &c,
        Method::GET,
        api("/app-users?page=2&size=1"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let page2 = v["data"]["list"].as_array().unwrap();
    assert_eq!(page2.len(), 1);
    assert_ne!(page1[0]["id"], page2[0]["id"], "分页不应重复");
    for row in [&page1[0], &page2[0]] {
        assert!(row["id"].is_string());
        assert!(row["username"].is_string());
        assert!(row["nickname"].is_string());
        assert!(row["status"].is_number());
        assert!(row["created_at"].is_string());
        assert!(
            row.get("last_login_at").is_some(),
            "应有 last_login_at 键: {row}"
        );
        assert!(
            row.get("password_hash").is_none(),
            "不得返回密码哈希: {row}"
        );
        assert!(row.get("password").is_none(), "不得返回密码: {row}");
    }

    let (st, v) = call(
        &c,
        Method::GET,
        api("/app-users?keyword=ali"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["total"], 1, "按用户名筛选: {v}");
    assert_eq!(v["data"]["list"][0]["username"], "alice");
    assert_eq!(v["data"]["list"][0]["id"], uid_a.as_str());

    // 昵称筛选：先改 alice 的昵称，再用昵称片段反查
    let (st, v) = call(
        &c,
        Method::PUT,
        api("/app/me"),
        Some(&tok_a),
        Some(json!({ "nickname": "AliNick" })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = call(
        &c,
        Method::GET,
        api("/app-users?keyword=Nick"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["total"], 1, "按昵称筛选: {v}");
    assert_eq!(v["data"]["list"][0]["username"], "alice");
    let (st, v) = call(
        &c,
        Method::GET,
        api("/app-users?keyword=zzz-none"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["total"], 0);

    // ── 6b. 重置密码防呆：确认用户名不一致 / 密码过短 → 400 且什么都不改 ──
    let reset_path = format!("/app-users/{uid_b}/password");
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&reset_path),
        Some(&admin),
        Some(json!({ "new_password": "resetpass123", "confirm_username": "bobx" })),
    )
    .await;
    assert_eq!(st, 400, "{v}");
    assert_eq!(v["err"], "app_user.confirm_mismatch");
    // 大小写不一致也不算「完全一致」
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&reset_path),
        Some(&admin),
        Some(json!({ "new_password": "resetpass123", "confirm_username": "Bob" })),
    )
    .await;
    assert_eq!(st, 400, "{v}");
    assert_eq!(v["err"], "app_user.confirm_mismatch");
    // 密码过短
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&reset_path),
        Some(&admin),
        Some(json!({ "new_password": "short", "confirm_username": "bob" })),
    )
    .await;
    assert_eq!(st, 400, "{v}");
    assert_eq!(v["err"], "auth.invalid_password");
    // 密码超长
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&reset_path),
        Some(&admin),
        Some(json!({ "new_password": "x".repeat(1025), "confirm_username": "bob" })),
    )
    .await;
    assert_eq!(st, 400, "{v}");
    assert_eq!(v["err"], "auth.invalid_password");
    // 以上失败均未改动：旧 token 仍有效、旧密码仍可登录
    let (st, v) = app_me(&c, &base, &tok_b).await;
    assert_eq!(st, 200, "失败的防呆请求不得改动账号: {v}");
    let (st, v) = app_login(&c, &base, "bob", "password123").await;
    assert_eq!(st, 200, "旧密码应仍可登录: {v}");

    // 非法 / 不存在 id → 400 / 404
    let (st, _) = call(
        &c,
        Method::PUT,
        api("/app-users/!!!/password"),
        Some(&admin),
        Some(json!({ "new_password": "resetpass123", "confirm_username": "bob" })),
    )
    .await;
    assert_eq!(st, 400);
    let (st, _) = call(
        &c,
        Method::PUT,
        api(&format!("/app-users/{bogus_id}/password")),
        Some(&admin),
        Some(json!({ "new_password": "resetpass123", "confirm_username": "bob" })),
    )
    .await;
    assert_eq!(st, 404);

    // ── 6. 管理员重置密码：旧 token 失效、新密码可登录、审计无明文 ──
    let (st, v) = call(
        &c,
        Method::PUT,
        api(&reset_path),
        Some(&admin),
        Some(json!({ "new_password": "resetpass123", "confirm_username": "bob" })),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["code"], 0);
    assert!(v["data"].is_null(), "响应不得带数据（更不得回显密码）: {v}");
    assert!(
        !v.to_string().contains("resetpass123"),
        "响应不得含明文密码: {v}"
    );

    // 旧 token 立即失效
    let (st, v) = app_me(&c, &base, &tok_b).await;
    assert_eq!(st, 401, "重置密码后旧 token 必须失效: {v}");
    // 旧密码不可登录；新密码可登录
    let (st, v) = app_login(&c, &base, "bob", "password123").await;
    assert_eq!(st, 400, "旧密码不应再能登录: {v}");
    assert_eq!(v["err"], "auth.invalid_credentials");
    let (st, v) = app_login(&c, &base, "bob", "resetpass123").await;
    assert_eq!(st, 200, "新密码应可登录: {v}");
    let new_tok = v["data"]["token"].as_str().unwrap().to_string();
    let (st, v) = app_me(&c, &base, &new_tok).await;
    assert_eq!(st, 200, "新 token 应可用: {v}");

    // 库里：argon2id 重哈希、token_version +1、不含明文
    let (hash, ver): (String, i64) = sqlx::query_as(
        "SELECT password_hash, token_version FROM erik_user_account WHERE username = 'bob'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(hash.starts_with("$argon2id$"), "应是 argon2id 哈希: {hash}");
    assert!(!hash.contains("resetpass123"));
    assert_eq!(ver, ver_before + 1, "重置密码要 token_version + 1");

    // 审计：有成功记录，changes 只记 masked，且全部该路径审计行都不含明文密码
    let audit_rows: Vec<(i8, String, String, String)> = sqlx::query_as(
        "SELECT status, username, msg, changes FROM erik_audit_log \
         WHERE path = ? AND method = 'PUT' ORDER BY id",
    )
    .bind(format!("/api/v1{reset_path}"))
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        audit_rows.iter().any(|(s, ..)| *s == 1),
        "应有成功的重置密码审计行"
    );
    assert!(
        audit_rows.iter().any(|(s, ..)| *s == 0),
        "失败的重置尝试也应留痕"
    );
    for (_, username, msg, changes) in &audit_rows {
        assert_eq!(username, "admin", "审计应归因到操作管理员");
        assert!(
            !msg.contains("resetpass123"),
            "审计 msg 泄露明文密码: {msg}"
        );
        assert!(
            !changes.contains("resetpass123"),
            "审计 changes 泄露明文密码: {changes}"
        );
    }
    let (_, _, _, success_changes) = audit_rows.iter().find(|(s, ..)| *s == 1).unwrap();
    let ch: Value = serde_json::from_str(success_changes).unwrap();
    assert_eq!(ch["password"]["changed"], true, "审计应记密码已变更: {ch}");
    assert!(
        ch["password"].get("old").is_none() && ch["password"].get("new").is_none(),
        "密码值不得进摘要: {ch}"
    );
}
