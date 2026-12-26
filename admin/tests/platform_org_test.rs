mod common;
use common::{dsn, reset_db, start_server};
use reqwest::Method;
use serde_json::{Value, json};

fn client() -> reqwest::Client {
    reqwest::Client::new()
}

async fn register(c: &reqwest::Client, base: &str, username: &str) -> (String, String) {
    let v: Value = c
        .post(format!("{base}/api/v1/app/auth/register"))
        .json(&json!({
            "username": username,
            "password": "password123",
            "captcha_id": "",
            "captcha": ""
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["code"], 0, "register {username}: {v}");
    (
        v["data"]["token"].as_str().unwrap().to_string(),
        v["data"]["user"]["id"].as_str().unwrap().to_string(),
    )
}

async fn call(
    c: &reqwest::Client,
    method: Method,
    url: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let mut req = c.request(method, url.to_string());
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    if let Some(b) = body {
        req = req.json(&b);
    }
    let resp = req
        .send()
        .await
        .unwrap_or_else(|e| panic!("请求失败 {url}: {e}"));
    let status = resp.status().as_u16();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    (status, v)
}

async fn join(c: &reqwest::Client, base: &str, token: &str, code: &str) -> (u16, Value) {
    call(
        c,
        Method::POST,
        &format!("{base}/api/v1/app/orgs/join"),
        Some(token),
        Some(json!({ "code": code })),
    )
    .await
}

#[tokio::test]
async fn org_members_invites_settings_and_roles() {
    let Some(dsn) = dsn() else { return };
    reset_db(&dsn).await;
    let (_s, base) = start_server().await;
    let c = client();
    let api = |p: &str| format!("{base}/api/v1/app{p}");
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();

    let (tok_a, id_a) = register(&c, &base, "alice").await;
    let (tok_b, id_b) = register(&c, &base, "bob").await;
    let (tok_c, _id_c) = register(&c, &base, "carol").await;
    let (tok_d, _id_d) = register(&c, &base, "dave").await;
    let (tok_e, _id_e) = register(&c, &base, "erin").await;
    let (tok_f, _id_f) = register(&c, &base, "frank").await;

    // 1. A 创建企业组织 → kind=1，A 为 owner；A 的 orgs 列表有 2 个组织（个人 + 企业）
    let (s, v) = call(
        &c,
        Method::POST,
        &api("/orgs"),
        Some(&tok_a),
        Some(json!({ "name": "Acme" })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let org_id = v["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(v["data"]["name"], "Acme");
    assert_eq!(v["data"]["kind"], 1);
    assert_eq!(v["data"]["role"], "owner");
    let org_num = common::dec_id(&org_id);

    let (s, v) = call(&c, Method::GET, &api("/orgs"), Some(&tok_a), None).await;
    assert_eq!(s, 200, "{v}");
    let orgs = v["data"].as_array().unwrap();
    assert_eq!(orgs.len(), 2, "个人组织 + 企业组织: {v}");
    assert_eq!(orgs.iter().filter(|o| o["kind"] == 0).count(), 1);
    assert_eq!(
        orgs.iter()
            .filter(|o| o["kind"] == 1 && o["id"] == org_id.as_str())
            .count(),
        1
    );

    // 非法组织名（空 / 超长）→ 400 org.invalid_name
    let (s, v) = call(
        &c,
        Method::POST,
        &api("/orgs"),
        Some(&tok_a),
        Some(json!({ "name": "  " })),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "org.invalid_name");
    let (s, v) = call(
        &c,
        Method::POST,
        &api("/orgs"),
        Some(&tok_a),
        Some(json!({ "name": "x".repeat(101) })),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "org.invalid_name");

    // 2. A 生成邀请码（member, 1h）→ B 加入 → 成员 2 人
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_a),
        Some(json!({ "role": "member", "expires_in_hours": 1 })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let code = v["data"]["code"].as_str().unwrap().to_string();
    assert_eq!(code.len(), 8, "8 位邀请码: {code}");
    assert_eq!(v["data"]["role"], "member");
    assert_eq!(v["data"]["used_count"], 0);
    assert_eq!(v["data"]["max_uses"], 1, "默认单次使用");
    assert_eq!(v["data"]["status"], 1);
    assert!(v["data"]["expires_at"].is_string(), "过期时间必填: {v}");

    let (s, v) = join(&c, &base, &tok_b, &code).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["id"], org_id);
    assert_eq!(v["data"]["name"], "Acme");
    assert_eq!(v["data"]["kind"], 1);
    assert_eq!(v["data"]["role"], "member");

    // 已是成员再次加入 → 幂等 200，不重复消费/插行
    let (s, v) = join(&c, &base, &tok_b, &code).await;
    assert_eq!(s, 200, "已成员重复加入应幂等: {v}");

    let (s, v) = call(
        &c,
        Method::GET,
        &api(&format!("/orgs/{org_id}/members")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let members = v["data"].as_array().unwrap();
    assert_eq!(members.len(), 2, "{v}");
    let a = members.iter().find(|m| m["username"] == "alice").unwrap();
    let b = members.iter().find(|m| m["username"] == "bob").unwrap();
    assert_eq!(a["id"], id_a.as_str());
    assert_eq!(a["role"], "owner");
    assert_eq!(b["id"], id_b.as_str());
    assert_eq!(b["role"], "member");
    assert!(b["nickname"].is_string());

    // 3. B（member）看不到邀请码列表（含 admin 邀请码）也不能生成 → 403 org.role_denied
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(s, 403, "普通成员不得读取邀请码: {v}");
    assert_eq!(v["err"], "org.role_denied");
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_b),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied");

    // 4. A 把 B 设为 admin → B 可读邀请码 + 再生成邀请码 → 200
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/members/{id_b}")),
        Some(&tok_a),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    // 审计：平台用户写操作记 app:<username>（admin_id=0），不被匿名采样丢弃
    let (actor, admin_id, changes): (String, i64, String) = sqlx::query_as(
        "SELECT username, admin_id, changes FROM erik_audit_log \
         WHERE method = 'PUT' AND path = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(format!("/api/v1/app/orgs/{org_id}/members/{id_b}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(actor, "app:alice", "审计操作者应可归因");
    assert_eq!(admin_id, 0);
    let change_v: Value = serde_json::from_str(&changes).unwrap();
    assert_eq!(change_v["role"]["old"], "member");
    assert_eq!(change_v["role"]["new"], "admin");
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(s, 200, "admin 应可读邀请码列表: {v}");
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_b),
        Some(json!({ "role": "member", "expires_in_hours": 1 })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let admin_code = v["data"]["code"].as_str().unwrap().to_string();

    // 5. 无效邀请码 → 400 org.invite_invalid（0 不在邀请码字母表，不会撞真码）
    let (s, v) = join(&c, &base, &tok_c, "00000000").await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "org.invite_invalid");

    // 撤销的邀请码 → 400 org.invite_invalid；DELETE 非法/不存在 id → 400/404
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_a),
        Some(json!({ "role": "member", "expires_in_hours": 1 })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let revoked_code = v["data"]["code"].as_str().unwrap().to_string();
    let revoked_id = v["data"]["id"].as_str().unwrap().to_string();
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&format!("/orgs/{org_id}/invites/{revoked_id}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = join(&c, &base, &tok_c, &revoked_code).await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "org.invite_invalid");
    let (s, _) = call(
        &c,
        Method::DELETE,
        &api(&format!("/orgs/{org_id}/invites/!!!")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 400);
    let missing_invite = common::enc_id(987_654_321_123);
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&format!("/orgs/{org_id}/invites/{missing_invite}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 404, "{v}");

    // 过期邀请码：sqlx 把 expires_at 改到过去 → 400 org.invite_expired
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_a),
        Some(json!({ "role": "member", "expires_in_hours": 1 })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let expired_code = v["data"]["code"].as_str().unwrap().to_string();
    let past = chrono::Local::now().naive_local() - chrono::Duration::hours(1);
    sqlx::query("UPDATE erik_org_invite SET expires_at = ? WHERE code = ?")
        .bind(past)
        .bind(&expired_code)
        .execute(&pool)
        .await
        .unwrap();
    let (s, v) = join(&c, &base, &tok_c, &expired_code).await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "org.invite_expired");

    // 7. 非成员 C 访问成员列表 → 404；非法 hashid → 400
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&format!("/orgs/{org_id}/members")),
        Some(&tok_c),
        None,
    )
    .await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(v["err"], "common.not_found");
    let (s, v) = call(
        &c,
        Method::GET,
        &api("/orgs/!!!invalid!!!/members"),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 400, "{v}");
    let (s, _) = call(
        &c,
        Method::GET,
        &api(&format!("/orgs/{org_id}/members")),
        Some(&tok_c),
        None,
    )
    .await;
    assert_eq!(s, 404, "非成员不能借路径探测");

    // 5b. 单次邀请码并发加入两次 → 只有一次成功，另一次 400 org.invite_invalid
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_a),
        Some(json!({ "role": "member", "expires_in_hours": 1 })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let race_code = v["data"]["code"].as_str().unwrap().to_string();
    let (r1, r2) = tokio::join!(
        join(&c, &base, &tok_c, &race_code),
        join(&c, &base, &tok_d, &race_code)
    );
    let successes = [&r1, &r2].iter().filter(|(s, _)| *s == 200).count();
    assert_eq!(
        successes, 1,
        "并发单次邀请码只允许一次成功: {r1:?} / {r2:?}"
    );
    let (fail_status, fail_v) = if r1.0 == 200 { &r2 } else { &r1 };
    assert_eq!(*fail_status, 400, "{fail_v}");
    assert_eq!(fail_v["err"], "org.invite_invalid");

    // max_uses=0 不限次：E、F 均可加入
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_a),
        Some(json!({ "role": "member", "expires_in_hours": 1, "max_uses": 0 })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["max_uses"], 0);
    let multi_code = v["data"]["code"].as_str().unwrap().to_string();
    let (s, v) = join(&c, &base, &tok_e, &multi_code).await;
    assert_eq!(s, 200, "max_uses=0 第一次: {v}");
    let (s, v) = join(&c, &base, &tok_f, &multi_code).await;
    assert_eq!(s, 200, "max_uses=0 第二次: {v}");
    // 审计：join 摘要带 joined_org/role，且此时同 IP 已超 20 次写操作仍未被匿名采样丢弃
    let (actor, changes): (String, String) = sqlx::query_as(
        "SELECT username, changes FROM erik_audit_log \
         WHERE path = '/api/v1/app/orgs/join' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(actor, "app:frank", "join 审计操作者应可归因");
    let join_ch: Value = serde_json::from_str(&changes).unwrap();
    assert_eq!(join_ch["joined_org"], org_id.as_str());
    assert_eq!(join_ch["role"], "member");
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let invites = v["data"].as_array().unwrap();
    let multi = invites
        .iter()
        .find(|i| i["code"] == multi_code.as_str())
        .unwrap();
    assert_eq!(multi["used_count"], 2);
    assert_eq!(multi["max_uses"], 0);
    assert_eq!(multi["status"], 1);
    assert!(invites.iter().any(|i| i["code"] == admin_code.as_str()));

    // 6. A 是唯一 owner：不能降级/移除自己 → 409 org.last_owner
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/members/{id_a}")),
        Some(&tok_a),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["err"], "org.last_owner");
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&format!("/orgs/{org_id}/members/{id_a}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["err"], "org.last_owner");

    // 8. 组织设置：PUT 局部配置 → GET 回读与 [rag] 默认合并；member 改 → 403
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_a),
        Some(json!({ "default_retrieval_config": { "top_k": 3 } })),
    )
    .await;
    assert_eq!(s, 200, "{v}");

    let (s, v) = call(
        &c,
        Method::GET,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let cfg = &v["data"]["default_retrieval_config"];
    assert_eq!(cfg["top_k"], 3, "覆盖的键生效: {v}");
    assert_eq!(
        cfg["chunk_target_tokens"], 500,
        "未提供的字段保持 [rag] 默认: {v}"
    );
    assert_eq!(cfg["recall_k"], 50, "未提供的字段保持 [rag] 默认: {v}");
    assert_eq!(
        common::dec_id(v["data"]["default_chat_model_id"].as_str().unwrap()),
        0,
        "未设置模型回 hashid(0)"
    );

    // 落库的是合并后的完整对象
    let stored: String =
        sqlx::query_scalar("SELECT default_retrieval_config FROM erik_org WHERE id = ?")
            .bind(org_num)
            .fetch_one(&pool)
            .await
            .unwrap();
    let stored_v: Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(stored_v["top_k"], 3, "{stored}");
    assert_eq!(stored_v["chunk_target_tokens"], 500, "{stored}");

    // 非法字段类型 / 非法取值 → 400，且不覆盖已存配置
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_a),
        Some(json!({ "default_retrieval_config": { "top_k": "abc" } })),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_a),
        Some(json!({ "default_retrieval_config": { "top_k": 0 } })),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        v["data"]["default_retrieval_config"]["top_k"], 3,
        "非法配置不得覆盖已存值: {v}"
    );
    let stored_after: String =
        sqlx::query_scalar("SELECT default_retrieval_config FROM erik_org WHERE id = ?")
            .bind(org_num)
            .fetch_one(&pool)
            .await
            .unwrap();
    let stored_after_v: Value = serde_json::from_str(&stored_after).unwrap();
    assert_eq!(
        stored_after_v["top_k"], 3,
        "非法配置不得落库: {stored_after}"
    );

    // member 可读设置，不可改设置
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_e),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["default_retrieval_config"]["top_k"], 3);
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_e),
        Some(json!({ "default_retrieval_config": { "top_k": 9 } })),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied");

    // 非对象配置 / 非法模型 id → 400；hashid 与 0 均可设置
    let (s, _) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_a),
        Some(json!({ "default_retrieval_config": [1, 2, 3] })),
    )
    .await;
    assert_eq!(s, 400);
    let (s, _) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_a),
        Some(json!({ "default_chat_model_id": "!!!bad!!!" })),
    )
    .await;
    assert_eq!(s, 400);
    let model_hash = common::enc_id(12_345);
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_a),
        Some(json!({ "default_chat_model_id": model_hash })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["default_chat_model_id"], model_hash.as_str());
    assert_eq!(
        v["data"]["default_retrieval_config"]["top_k"], 3,
        "仅改模型不丢配置"
    );
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_a),
        Some(json!({ "default_chat_model_id": 0 })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let (_, v) = call(
        &c,
        Method::GET,
        &api(&format!("/orgs/{org_id}/settings")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(
        common::dec_id(v["data"]["default_chat_model_id"].as_str().unwrap()),
        0
    );

    // 9. 角色防呆
    // 创建邀请码 role="owner" → 400
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_a),
        Some(json!({ "role": "owner" })),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "org.role_denied");
    // 非法角色值与非法邀请参数均返回稳定 err
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_a),
        Some(json!({ "role": "superadmin" })),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "org.role_denied");
    for body in [
        json!({ "role": "member", "expires_in_hours": 0 }),
        json!({ "role": "member", "expires_in_hours": 9_000_000_000_000_000_000i64 }),
        json!({ "role": "member", "max_uses": -1 }),
    ] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&format!("/orgs/{org_id}/invites")),
            Some(&tok_a),
            Some(body),
        )
        .await;
        assert_eq!(s, 400, "{v}");
        assert_eq!(v["err"], "org.invite_invalid", "{v}");
    }
    // admin 不能创建 role=admin 的邀请码，owner 可以
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_b),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied");
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&format!("/orgs/{org_id}/invites")),
        Some(&tok_a),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(s, 200, "{v}");

    // 成员角色改为 owner → 400（所有权转让不支持）
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/members/{id_b}")),
        Some(&tok_a),
        Some(json!({ "role": "owner" })),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "org.role_denied");
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/members/{id_b}")),
        Some(&tok_a),
        Some(json!({ "role": "superadmin" })),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "org.role_denied");

    // admin 将成员设为 admin → 403；owner 操作 → 200
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/members/{_id_e}")),
        Some(&tok_b),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied");
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/members/{_id_e}")),
        Some(&tok_a),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    // admin 仍不能收回其他 admin 或移除 admin/owner
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/members/{_id_e}")),
        Some(&tok_b),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied");
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&format!("/orgs/{org_id}/members/{_id_e}")),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(s, 403, "{v}");
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&format!("/orgs/{org_id}/members/{id_a}")),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(s, 403, "{v}");
    // owner 可降级 admin，可移除普通成员；非成员重复移除 → 404
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&format!("/orgs/{org_id}/members/{_id_e}")),
        Some(&tok_a),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    // 审计：后续（晚于 20 次写入）的角色变更仍落库且带 old/new 摘要
    let (actor, changes): (String, String) = sqlx::query_as(
        "SELECT username, changes FROM erik_audit_log \
         WHERE method = 'PUT' AND path = ? AND status = 1 ORDER BY id DESC LIMIT 1",
    )
    .bind(format!("/api/v1/app/orgs/{org_id}/members/{_id_e}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(actor, "app:alice");
    let role_ch: Value = serde_json::from_str(&changes).unwrap();
    assert_eq!(role_ch["role"]["old"], "admin");
    assert_eq!(role_ch["role"]["new"], "member");
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&format!("/orgs/{org_id}/members/{_id_f}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&format!("/orgs/{org_id}/members/{_id_f}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 404, "{v}");
}
