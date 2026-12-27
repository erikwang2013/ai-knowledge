//! 平台知识库 / 文档 / QA / 笔记 API 集成测试共用夹具。
//! 每个测试二进制用固定高位模型 id + 起止都清 Qdrant collection / stream / uploads，
//! 避免中途失败给下次运行留下脏数据。
#![allow(dead_code)]

use crate::common::{self, Server, reset_db, start_server_conf};
pub use crate::common::{dec_id, enc_id, new_row_id};
use ai_core::sparse::SparseVector;
use ai_index::qdrant::{Point, QdrantIndex};
use md5::{Digest, Md5};
use reqwest::Method;
use serde_json::{Value, json};
use std::path::Path;

pub const STREAM: &str = "kb:jobs";
pub const PREFIX: &str = "ak:";
/// 固定高位模型 id：Qdrant collection 名 `emb_{id}` 跨运行稳定，失败后也能清干净。
pub const EMB1: i64 = 9_000_000_000_000_000_001;
pub const EMB2: i64 = 9_000_000_000_000_000_002;
pub const CHAT: i64 = 9_000_000_000_000_000_003;
pub const EMB_OFF: i64 = 9_000_000_000_000_000_004;

pub struct Env {
    pub c: reqwest::Client,
    pub pool: sqlx::MySqlPool,
    pub rconn: redis::aio::ConnectionManager,
    pub qurl: String,
    pub q: QdrantIndex,
    pub tok_a: String,
    pub tok_b: String,
    pub org_a: String,
    pub org_a_num: i64,
    pub emb1_id: String,
    pub emb2_id: String,
    pub chat_id: String,
    pub emb_off_id: String,
}

pub fn api(base: &str, p: &str) -> String {
    format!("{base}/api/v1/app{p}")
}

pub async fn call(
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

pub async fn register(c: &reqwest::Client, base: &str, username: &str) -> (String, String) {
    let (s, v) = call(
        c,
        Method::POST,
        &api(base, "/auth/register"),
        None,
        Some(json!({"username": username, "password": "password123", "captcha_id": "", "captcha": ""})),
    )
    .await;
    assert_eq!(s, 200, "register {username}: {v}");
    (
        v["data"]["token"].as_str().unwrap().to_string(),
        v["data"]["user"]["id"].as_str().unwrap().to_string(),
    )
}

pub async fn personal_org(c: &reqwest::Client, base: &str, token: &str) -> (String, i64) {
    let (s, v) = call(c, Method::GET, &api(base, "/orgs"), Some(token), None).await;
    assert_eq!(s, 200, "{v}");
    let o = v["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["kind"] == 0)
        .expect("应有个人组织");
    let id = o["id"].as_str().unwrap().to_string();
    let num = dec_id(&id);
    (id, num)
}

pub async fn invite_member(
    c: &reqwest::Client,
    base: &str,
    owner: &str,
    org_id: &str,
    member: &str,
) {
    let (s, v) = call(
        c,
        Method::POST,
        &api(base, &format!("/orgs/{org_id}/invites")),
        Some(owner),
        Some(json!({"role": "member", "expires_in_hours": 1})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let code = v["data"]["code"].as_str().unwrap();
    let (s, v) = call(
        c,
        Method::POST,
        &api(base, "/orgs/join"),
        Some(member),
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
}

pub async fn create_kb(
    c: &reqwest::Client,
    base: &str,
    token: &str,
    org_id: &str,
    name: &str,
    model_id: &str,
) -> (String, i64) {
    let (s, v) = call(
        c,
        Method::POST,
        &api(base, "/kbs"),
        Some(token),
        Some(json!({"org_id": org_id, "name": name, "embedding_model_id": model_id})),
    )
    .await;
    assert_eq!(s, 200, "创建 KB {name}: {v}");
    let id = v["data"]["id"].as_str().unwrap().to_string();
    let num = dec_id(&id);
    (id, num)
}

pub fn md5_hex(s: &str) -> String {
    format!("{:x}", Md5::digest(s.as_bytes()))
}

pub fn qdrant_url() -> String {
    std::env::var("AK_TEST_QDRANT_URL").unwrap_or_else(|_| "http://127.0.0.1:6333".into())
}

pub fn patch_qdrant(conf: String, url: &str) -> String {
    conf.replace("http://127.0.0.1:6333", url)
}

pub async fn redis_conn(url: &str) -> redis::aio::ConnectionManager {
    let client = redis::Client::open(url).expect("redis url");
    redis::aio::ConnectionManager::new(client)
        .await
        .expect("redis 连接")
}

pub async fn xlen(conn: &mut redis::aio::ConnectionManager) -> i64 {
    redis::cmd("XLEN")
        .arg(STREAM)
        .query_async(conn)
        .await
        .unwrap()
}

pub async fn r_exists(conn: &mut redis::aio::ConnectionManager, key: &str) -> i64 {
    redis::cmd("EXISTS")
        .arg(key)
        .query_async(conn)
        .await
        .unwrap()
}

pub async fn xmember(conn: &mut redis::aio::ConnectionManager, entry_id: &str) -> bool {
    let reply: redis::Value = redis::cmd("XRANGE")
        .arg(STREAM)
        .arg(entry_id)
        .arg(entry_id)
        .query_async(conn)
        .await
        .unwrap();
    matches!(reply, redis::Value::Array(ref a) if !a.is_empty())
}

pub async fn qdrant_count(
    c: &reqwest::Client,
    url: &str,
    model_id: i64,
    org_id: i64,
    kb_id: i64,
) -> i64 {
    let v: Value = c
        .post(format!("{url}/collections/emb_{model_id}/points/scroll"))
        .json(&json!({
            "filter": {"must": [
                {"key": "org_id", "match": {"value": org_id}},
                {"key": "kb_id", "match": {"value": kb_id}}
            ]},
            "limit": 100,
            "with_payload": false
        }))
        .send()
        .await
        .expect("qdrant scroll 请求失败")
        .json()
        .await
        .expect("qdrant scroll 非 JSON");
    v["result"]["points"]
        .as_array()
        .map(|a| a.len() as i64)
        .unwrap_or(-1)
}

pub async fn put_point(
    q: &QdrantIndex,
    model_id: i64,
    org_id: i64,
    kb_id: i64,
    doc_id: i64,
    chunk_id: i64,
) {
    let payload = json!({
        "org_id": org_id, "kb_id": kb_id, "doc_id": doc_id, "chunk_id": chunk_id, "enabled": true
    });
    q.upsert(
        model_id,
        &[Point {
            id: new_row_id(),
            dense: vec![0.1f32; 4],
            sparse: SparseVector {
                indices: vec![0],
                values: vec![1.0],
            },
            payload,
        }],
    )
    .await
    .expect("qdrant upsert");
}

pub fn object_path(key: &str) -> std::path::PathBuf {
    Path::new("uploads/kb").join(key)
}

pub fn write_object(key: &str, bytes: &[u8]) {
    let p = object_path(key);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

pub async fn insert_chunk(
    pool: &sqlx::MySqlPool,
    org: i64,
    kb: i64,
    doc: i64,
    ordinal: i32,
    hash: &str,
) {
    sqlx::query(
        "INSERT INTO erik_kb_chunk (id, org_id, kb_id, doc_id, ordinal, content, token_count, \
         heading_path, enabled, content_hash, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, 'chunk', 1, '', 1, ?, NOW(), NOW())",
    )
    .bind(new_row_id())
    .bind(org)
    .bind(kb)
    .bind(doc)
    .bind(ordinal)
    .bind(hash)
    .execute(pool)
    .await
    .expect("插 kb_chunk");
}

pub async fn insert_parse_cache(pool: &sqlx::MySqlPool, org: i64, md5: &str, parsed_key: &str) {
    sqlx::query(
        "INSERT INTO erik_parse_cache (id, org_id, content_md5, parsed_object_key, status, \
         parser_version, error, created_at, updated_at) VALUES (?, ?, ?, ?, 1, 1, '', NOW(), NOW())",
    )
    .bind(new_row_id())
    .bind(org)
    .bind(md5)
    .bind(parsed_key)
    .execute(pool)
    .await
    .expect("插 parse_cache");
}

pub async fn doc_state(pool: &sqlx::MySqlPool, id: i64) -> (i8, i64, String) {
    sqlx::query_as("SELECT status, version, error FROM erik_kb_document WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

pub async fn latest_job(
    pool: &sqlx::MySqlPool,
    ref_id: i64,
    kind: &str,
) -> (i8, String, String, Option<String>) {
    sqlx::query_as(
        "SELECT status, idempotency_key, payload, stream_entry_id FROM erik_kb_job \
         WHERE ref_id = ? AND kind = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(ref_id)
    .bind(kind)
    .fetch_one(pool)
    .await
    .unwrap()
}

pub async fn total_jobs(pool: &sqlx::MySqlPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM erik_kb_job")
        .fetch_one(pool)
        .await
        .unwrap()
}

pub async fn db_count(pool: &sqlx::MySqlPool, sql: &str, binds: &[i64]) -> i64 {
    let mut q = sqlx::query_scalar::<_, i64>(sql);
    for b in binds {
        q = q.bind(*b);
    }
    q.fetch_one(pool).await.unwrap()
}

pub async fn parse_cache_count(pool: &sqlx::MySqlPool, org_id: i64, md5: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM erik_parse_cache WHERE org_id = ? AND content_md5 = ?")
        .bind(org_id)
        .bind(md5)
        .fetch_one(pool)
        .await
        .unwrap()
}

pub async fn source_key_refs(pool: &sqlx::MySqlPool, org_id: i64, key: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM erik_kb_document WHERE org_id = ? AND source_key = ?")
        .bind(org_id)
        .bind(key)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// 清掉本套测试的两个固定 Qdrant collection（起止都调，防上次中断残留）。
pub async fn clear_collections(c: &reqwest::Client, qurl: &str) {
    for m in [EMB1, EMB2] {
        let _ = c.delete(format!("{qurl}/collections/emb_{m}")).send().await;
    }
}

/// 结束清理：Qdrant collection / stream / uploads；调用前先 drop 额外 server。
pub async fn finish(c: &reqwest::Client, qurl: &str, rconn: &mut redis::aio::ConnectionManager) {
    clear_collections(c, qurl).await;
    let _: Result<i64, _> = redis::cmd("DEL").arg(STREAM).query_async(rconn).await;
    let _ = std::fs::remove_dir_all("uploads/kb");
}

/// 起基础环境：reset_db + 清残留 + 起服务 + 注册 alice/bob/carol + 个人组织 + 模型夹具 + 建 collection。
pub async fn setup() -> Option<(Env, Server, String)> {
    let dsn = common::dsn()?;
    let redis_url = match std::env::var("AK_TEST_REDIS_URL") {
        Ok(v) if !v.is_empty() => v,
        _ => {
            if common::strict_tests() {
                panic!("CI / AK_TEST_STRICT 下必须设置 AK_TEST_REDIS_URL，集成测试不允许静默跳过");
            }
            eprintln!("跳过：未设置 AK_TEST_REDIS_URL");
            return None;
        }
    };
    let qurl = qdrant_url();
    reset_db(&dsn).await;
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();
    let _ = std::fs::remove_dir_all("uploads/kb");
    let c = reqwest::Client::new();
    let mut rconn = redis_conn(&redis_url).await;
    let _: Result<i64, _> = redis::cmd("DEL").arg(STREAM).query_async(&mut rconn).await;
    clear_collections(&c, &qurl).await;

    let (server, base) = start_server_conf(|conf| patch_qdrant(conf, &qurl)).await;
    let (tok_a, _) = register(&c, &base, "alice").await;
    let (tok_b, _) = register(&c, &base, "bob").await;
    let _ = register(&c, &base, "carol").await;
    let (org_a, org_a_num) = personal_org(&c, &base, &tok_a).await;

    let provider = new_row_id();
    sqlx::query(
        "INSERT INTO erik_llm_provider (id, name, kind, base_url, api_key_enc, enabled, config, \
         created_at, updated_at) VALUES (?, 'test-p', 'openai', '', '', 1, '{}', NOW(), NOW())",
    )
    .bind(provider)
    .execute(&pool)
    .await
    .unwrap();
    for (id, name, kind, dim, is_default, enabled) in [
        (EMB1, "emb-1", "embedding", 4, 1, 1),
        (EMB2, "emb-2", "embedding", 4, 0, 1),
        (CHAT, "chat-1", "chat", 0, 1, 1),
        (EMB_OFF, "emb-off", "embedding", 4, 0, 0),
    ] {
        sqlx::query(
            "INSERT INTO erik_llm_model (id, provider_id, model_name, kind, dimension, context_length, \
             max_output, is_default, enabled, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, 0, 0, ?, ?, NOW(), NOW())",
        )
        .bind(id)
        .bind(provider)
        .bind(name)
        .bind(kind)
        .bind(dim)
        .bind(is_default)
        .bind(enabled)
        .execute(&pool)
        .await
        .unwrap();
    }
    let q = QdrantIndex::new(qurl.clone());
    for m in [EMB1, EMB2] {
        q.ensure_collection(m, 4).await.expect("ensure collection");
    }
    Some((
        Env {
            c,
            pool,
            rconn,
            qurl,
            q,
            tok_a,
            tok_b,
            org_a,
            org_a_num,
            emb1_id: enc_id(EMB1 as u64),
            emb2_id: enc_id(EMB2 as u64),
            chat_id: enc_id(CHAT as u64),
            emb_off_id: enc_id(EMB_OFF as u64),
        },
        server,
        base,
    ))
}
