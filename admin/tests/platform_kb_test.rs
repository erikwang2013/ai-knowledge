// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! 平台知识库 / 文档 / QA / 笔记 API 端到端测试（M2-10）。
//! 需要 MySQL（`BEE_ADMIN_DB_DSN`，*_test 库）+ Redis（`AK_TEST_REDIS_URL`）+ Qdrant，缺一跳过。
mod common;

use ai_core::sparse::SparseVector;
use ai_index::qdrant::{Point, QdrantIndex};
use common::{dec_id, enc_id, new_row_id, reset_db, start_server_conf};
use md5::{Digest, Md5};
use reqwest::Method;
use serde_json::{Value, json};
use std::path::Path;

const STREAM: &str = "kb:jobs";
const PREFIX: &str = "ak:";

fn client() -> reqwest::Client {
    reqwest::Client::new()
}

fn api(base: &str, p: &str) -> String {
    format!("{base}/api/v1/app{p}")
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
    let resp = req.send().await.unwrap_or_else(|e| panic!("请求失败 {url}: {e}"));
    let status = resp.status().as_u16();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    (status, v)
}

async fn register(c: &reqwest::Client, base: &str, username: &str) -> (String, String) {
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

async fn personal_org(c: &reqwest::Client, base: &str, token: &str) -> (String, i64) {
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

async fn invite_member(c: &reqwest::Client, base: &str, owner: &str, org_id: &str, member: &str) {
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

async fn create_kb(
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

fn md5_hex(s: &str) -> String {
    format!("{:x}", Md5::digest(s.as_bytes()))
}

fn qdrant_url() -> String {
    std::env::var("AK_TEST_QDRANT_URL").unwrap_or_else(|_| "http://127.0.0.1:6333".into())
}

fn patch_qdrant(conf: String, url: &str) -> String {
    conf.replace("http://127.0.0.1:6333", url)
}

async fn redis_conn(url: &str) -> redis::aio::ConnectionManager {
    let client = redis::Client::open(url).expect("redis url");
    redis::aio::ConnectionManager::new(client).await.expect("redis 连接")
}

async fn xlen(conn: &mut redis::aio::ConnectionManager) -> i64 {
    redis::cmd("XLEN").arg(STREAM).query_async(conn).await.unwrap()
}

async fn r_exists(conn: &mut redis::aio::ConnectionManager, key: &str) -> i64 {
    redis::cmd("EXISTS").arg(key).query_async(conn).await.unwrap()
}

async fn xmember(conn: &mut redis::aio::ConnectionManager, entry_id: &str) -> bool {
    let reply: redis::Value = redis::cmd("XRANGE")
        .arg(STREAM)
        .arg(entry_id)
        .arg(entry_id)
        .query_async(conn)
        .await
        .unwrap();
    matches!(reply, redis::Value::Array(ref a) if !a.is_empty())
}

async fn qdrant_count(c: &reqwest::Client, url: &str, model_id: i64, org_id: i64, kb_id: i64) -> i64 {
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
    v["result"]["points"].as_array().map(|a| a.len() as i64).unwrap_or(-1)
}

async fn put_point(q: &QdrantIndex, model_id: i64, org_id: i64, kb_id: i64, doc_id: i64, chunk_id: i64) {
    let payload = json!({
        "org_id": org_id, "kb_id": kb_id, "doc_id": doc_id, "chunk_id": chunk_id, "enabled": true
    });
    q.upsert(
        model_id,
        &[Point {
            id: new_row_id(),
            dense: vec![0.1f32; 4],
            sparse: SparseVector { indices: vec![0], values: vec![1.0] },
            payload,
        }],
    )
    .await
    .expect("qdrant upsert");
}

fn object_path(key: &str) -> std::path::PathBuf {
    Path::new("uploads/kb").join(key)
}

fn write_object(key: &str, bytes: &[u8]) {
    let p = object_path(key);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

async fn insert_chunk(pool: &sqlx::MySqlPool, org: i64, kb: i64, doc: i64, ordinal: i32, hash: &str) {
    sqlx::query(
        "INSERT INTO kb_chunk (id, org_id, kb_id, doc_id, ordinal, content, token_count, \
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

async fn insert_parse_cache(pool: &sqlx::MySqlPool, org: i64, md5: &str, parsed_key: &str) {
    sqlx::query(
        "INSERT INTO parse_cache (id, org_id, content_md5, parsed_object_key, status, \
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

async fn doc_state(pool: &sqlx::MySqlPool, id: i64) -> (i8, i64, String) {
    sqlx::query_as("SELECT status, version, error FROM kb_document WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn latest_job(pool: &sqlx::MySqlPool, ref_id: i64, kind: &str) -> (i8, String, String, Option<String>) {
    sqlx::query_as(
        "SELECT status, idempotency_key, payload, stream_entry_id FROM kb_job \
         WHERE ref_id = ? AND kind = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(ref_id)
    .bind(kind)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn total_jobs(pool: &sqlx::MySqlPool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM kb_job").fetch_one(pool).await.unwrap()
}

async fn db_count(pool: &sqlx::MySqlPool, sql: &str, binds: &[i64]) -> i64 {
    let mut q = sqlx::query_scalar::<_, i64>(sql);
    for b in binds {
        q = q.bind(*b);
    }
    q.fetch_one(pool).await.unwrap()
}

async fn parse_cache_count(pool: &sqlx::MySqlPool, org_id: i64, md5: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM parse_cache WHERE org_id = ? AND content_md5 = ?")
        .bind(org_id)
        .bind(md5)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn source_key_refs(pool: &sqlx::MySqlPool, org_id: i64, key: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM kb_document WHERE org_id = ? AND source_key = ?")
        .bind(org_id)
        .bind(key)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn kb_management_documents_and_qa_note_submission() {
    let Some(dsn) = common::dsn() else { return };
    let redis_url = match std::env::var("AK_TEST_REDIS_URL") {
        Ok(v) if !v.is_empty() => v,
        _ => {
            eprintln!("跳过：未设置 AK_TEST_REDIS_URL");
            return;
        }
    };
    reset_db(&dsn).await;
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();
    let qurl = qdrant_url();
    let _ = std::fs::remove_dir_all("uploads/kb");
    let c = client();
    let mut rconn = redis_conn(&redis_url).await;
    let _: Result<i64, _> = redis::cmd("DEL").arg(STREAM).query_async(&mut rconn).await;

    let (server, base) = start_server_conf(|conf| patch_qdrant(conf, &qurl)).await;

    let (tok_a, _) = register(&c, &base, "alice").await;
    let (tok_b, _) = register(&c, &base, "bob").await;
    let (tok_c, _) = register(&c, &base, "carol").await;
    let (org_a, org_a_num) = personal_org(&c, &base, &tok_a).await;

    // 模型夹具：emb1（默认）、emb2、chat、disabled embedding
    let provider = new_row_id();
    sqlx::query(
        "INSERT INTO llm_provider (id, name, kind, base_url, api_key_enc, enabled, config, \
         created_at, updated_at) VALUES (?, 'test-p', 'openai', '', '', 1, '{}', NOW(), NOW())",
    )
    .bind(provider)
    .execute(&pool)
    .await
    .unwrap();
    let emb1 = new_row_id();
    let emb2 = new_row_id();
    let chat = new_row_id();
    let emb_off = new_row_id();
    for (id, name, kind, dim, is_default, enabled) in [
        (emb1, "emb-1", "embedding", 4, 1, 1),
        (emb2, "emb-2", "embedding", 4, 0, 1),
        (chat, "chat-1", "chat", 0, 1, 1),
        (emb_off, "emb-off", "embedding", 4, 0, 0),
    ] {
        sqlx::query(
            "INSERT INTO llm_model (id, provider_id, model_name, kind, dimension, context_length, \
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
    let emb1_id = enc_id(emb1 as u64);
    let emb2_id = enc_id(emb2 as u64);
    let chat_id = enc_id(chat as u64);
    let emb_off_id = enc_id(emb_off as u64);
    let q = QdrantIndex::new(qurl.clone());
    for m in [emb1, emb2] {
        let _ = c.delete(format!("{qurl}/collections/emb_{m}")).send().await;
        q.ensure_collection(m, 4).await.expect("ensure collection");
    }

    // 1. /models + 创建 KB + 列表/详情
    let (s, v) = call(&c, Method::GET, &api(&base, &format!("/models?org_id={org_a}")), Some(&tok_a), None).await;
    assert_eq!(s, 200, "{v}");
    let models = v["data"].as_array().unwrap();
    assert_eq!(models.len(), 3, "enabled=1 模型应 3 个: {v}");
    assert!(models.iter().any(|m| m["id"] == emb1_id.as_str()
        && m["model_name"] == "emb-1" && m["kind"] == "embedding"
        && m["dimension"] == 4 && m["is_default"] == 1));
    assert!(models.iter().any(|m| m["id"] == emb2_id.as_str() && m["kind"] == "embedding"));
    assert!(!models.iter().any(|m| m["id"] == emb_off_id.as_str()), "disabled 不应返回");

    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, "/kbs"),
        Some(&tok_a),
        Some(json!({"org_id": org_a, "name": "默认库", "description": "测试知识库", "embedding_model_id": emb1_id})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let kb_a = v["data"]["id"].as_str().unwrap().to_string();
    let kb_a_num = dec_id(&kb_a);
    assert_eq!(v["data"]["org_id"], org_a.as_str());
    assert_eq!(v["data"]["name"], "默认库");
    assert_eq!(v["data"]["description"], "测试知识库");
    assert_eq!(v["data"]["embedding_model_id"], emb1_id.as_str());
    assert_eq!(v["data"]["chunk_config"]["target_tokens"], 500);
    assert_eq!(v["data"]["chunk_config"]["overlap_tokens"], 50);
    assert_eq!(v["data"]["chunk_config"]["min_tokens"], 100);
    assert_eq!(v["data"]["chunk_config"]["max_tokens"], 1000);
    assert_eq!(v["data"]["chunk_config"]["strategy"], "structural");
    assert_eq!(v["data"]["status"], 1);
    let (s, v) = call(&c, Method::GET, &api(&base, &format!("/kbs?org_id={org_a}")), Some(&tok_a), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"].as_array().unwrap().len(), 1, "{v}");
    let (s, v) = call(&c, Method::GET, &api(&base, &format!("/kbs/{kb_a}")), Some(&tok_a), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["id"], kb_a.as_str());

    // 2. 非法嵌入模型 / 非法 chunk_config / 空名称 → 400 且不落库
    let kb_before = db_count(&pool, "SELECT COUNT(*) FROM knowledge_base", &[]).await;
    let missing_model = enc_id(999_999_999u64);
    for bad_model in [chat_id.as_str(), missing_model.as_str(), emb_off_id.as_str()] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, "/kbs"),
            Some(&tok_a),
            Some(json!({"org_id": org_a, "name": "坏模型库", "embedding_model_id": bad_model})),
        )
        .await;
        assert_eq!(s, 400, "{v}");
        assert_eq!(v["err"], "kb.embedding_model_invalid", "{v}");
    }
    for body in [
        json!({"org_id": org_a, "name": "坏配置库", "embedding_model_id": emb1_id, "chunk_config": {"overlap_tokens": 500}}),
        json!({"org_id": org_a, "name": "坏配置库", "embedding_model_id": emb1_id, "chunk_config": {"min_tokens": 900}}),
        json!({"org_id": org_a, "name": "   ", "embedding_model_id": emb1_id}),
    ] {
        let (s, v) = call(&c, Method::POST, &api(&base, "/kbs"), Some(&tok_a), Some(body)).await;
        assert_eq!(s, 400, "{v}");
        assert_eq!(v["err"], "kb.invalid_chunk_config", "{v}");
    }
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM knowledge_base", &[]).await, kb_before);

    // 3. 非成员 B 访问 → 404；未知 kb/doc → 404 kb.not_found / doc.not_found
    for (method, path, body) in [
        (Method::GET, format!("/kbs/{kb_a}"), None),
        (Method::GET, format!("/kbs?org_id={org_a}"), None),
        (Method::GET, format!("/kbs/{kb_a}/documents"), None),
        (Method::GET, format!("/models?org_id={org_a}"), None),
        (Method::POST, format!("/kbs/{kb_a}/documents"), Some(json!({"source_type": "note", "content": "越权"}))),
    ] {
        let (s, v) = call(&c, method, &api(&base, &path), Some(&tok_b), body).await;
        assert_eq!(s, 404, "非成员 {path}: {v}");
    }
    let missing_kb = enc_id(987_654_321_123);
    let (s, v) = call(&c, Method::GET, &api(&base, &format!("/kbs/{missing_kb}")), Some(&tok_a), None).await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(v["err"], "kb.not_found", "{v}");
    let missing_doc = enc_id(987_654_321_124);
    let (s, v) = call(&c, Method::GET, &api(&base, &format!("/documents/{missing_doc}")), Some(&tok_a), None).await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(v["err"], "doc.not_found", "{v}");

    // 4. 邀请 B 为 member：可提交，不能建库（403 org.role_denied）
    invite_member(&c, &base, &tok_a, &org_a, &tok_b).await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, "/kbs"),
        Some(&tok_b),
        Some(json!({"org_id": org_a, "name": "B 的库", "embedding_model_id": emb1_id})),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied", "{v}");

    // 5. 提交 note：标题取首行、对象落盘、入队/stream/kb_job 对齐、列表与状态过滤
    let note_content = "第一行标题\n正文：知识库笔记内容";
    let note_md5 = md5_hex(note_content);
    let xlen0 = xlen(&mut rconn).await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": note_content})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let note_id = v["data"]["id"].as_str().unwrap().to_string();
    let note_num = dec_id(&note_id);
    assert_eq!(v["data"]["title"], "第一行标题");
    assert_eq!(v["data"]["source_type"], "note");
    assert_eq!(v["data"]["source_key"].as_str().unwrap(), format!("raw/{org_a_num}/{note_md5}.txt"));
    assert_eq!(v["data"]["content_md5"], note_md5.as_str());
    assert_eq!(v["data"]["size"], note_content.len() as i64);
    assert_eq!(v["data"]["status"], 0);
    assert_eq!(v["data"]["version"], 1);
    assert_eq!(v["data"]["kb_id"], kb_a.as_str());
    let raw_note = object_path(&format!("raw/{org_a_num}/{note_md5}.txt"));
    assert_eq!(std::fs::read_to_string(&raw_note).unwrap(), note_content);
    assert_eq!(xlen(&mut rconn).await, xlen0 + 1, "入队应新增 1 条 stream 消息");
    let (jstatus, jkind, jkey, jpayload, jentry): (i8, String, String, String, Option<String>) = sqlx::query_as(
        "SELECT status, kind, idempotency_key, payload, stream_entry_id FROM kb_job \
         WHERE ref_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(note_num)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(jstatus, 0);
    assert_eq!(jkind, "ingest");
    assert_eq!(jkey, format!("doc:{note_num}:v1"));
    assert_eq!(serde_json::from_str::<Value>(&jpayload).unwrap(), json!({"doc_id": note_num}));
    let entry = jentry.expect("stream_entry_id 应回写");
    assert!(xmember(&mut rconn, &entry).await, "entry {entry} 应在 stream 中");
    let (s, v) = call(&c, Method::GET, &api(&base, &format!("/documents/{note_id}")), Some(&tok_a), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["status"], 0);
    assert_eq!(v["data"]["title"], "第一行标题");
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&base, &format!("/kbs/{kb_a}/documents?page=1&size=10")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["total"], 1);
    assert_eq!(v["data"]["list"].as_array().unwrap().len(), 1);
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&base, &format!("/kbs/{kb_a}/documents?status=4")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["total"], 0, "status 过滤: {v}");

    // 5b. QA 提交（成员 B 可提交）：长问题标题截断 128、JSON 对象落盘
    let question = format!("{}?", "问".repeat(140));
    let answer = "答案内容";
    let qa_md5 = md5_hex(&format!("{question}\n{answer}"));
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_b),
        Some(json!({"source_type": "qa", "question": question.as_str(), "answer": answer})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let qa_id = v["data"]["id"].as_str().unwrap().to_string();
    let qa_num = dec_id(&qa_id);
    let title128: String = question.chars().take(128).collect();
    assert_eq!(v["data"]["title"].as_str().unwrap(), title128);
    assert_eq!(v["data"]["title"].as_str().unwrap().chars().count(), 128);
    assert_eq!(v["data"]["source_key"].as_str().unwrap(), format!("raw/{org_a_num}/{qa_md5}.json"));
    assert_eq!(v["data"]["content_md5"], qa_md5.as_str());
    let raw_qa = object_path(&format!("raw/{org_a_num}/{qa_md5}.json"));
    let qa_obj: Value = serde_json::from_slice(&std::fs::read(&raw_qa).unwrap()).unwrap();
    assert_eq!(qa_obj, json!({"question": question, "answer": answer}));
    let (_, _, jkey, _, jentry): (i8, String, String, String, Option<String>) = sqlx::query_as(
        "SELECT status, kind, idempotency_key, payload, stream_entry_id FROM kb_job WHERE ref_id = ?",
    )
    .bind(qa_num)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(jkey, format!("doc:{qa_num}:v1"));
    assert!(xmember(&mut rconn, &jentry.expect("qa entry")).await);

    // 5c. 空字段 400；file/url 暂不支持 400 doc.unsupported_type
    for body in [
        json!({"source_type": "note", "content": "   "}),
        json!({"source_type": "qa", "question": "Q", "answer": "  "}),
    ] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, &format!("/kbs/{kb_a}/documents")),
            Some(&tok_a),
            Some(body),
        )
        .await;
        assert_eq!(s, 400, "{v}");
    }
    for st in ["file", "url"] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, &format!("/kbs/{kb_a}/documents")),
            Some(&tok_a),
            Some(json!({"source_type": st, "file_id": "x", "url": "http://example.com"})),
        )
        .await;
        assert_eq!(s, 400, "{st}: {v}");
        assert_eq!(v["err"], "doc.unsupported_type", "{v}");
    }

    // 6. 同 KB 同内容重复提交 → 409 kb.duplicate_document，不新增文档/任务，不动对象
    let jobs_before = total_jobs(&pool).await;
    let docs_before = db_count(&pool, "SELECT COUNT(*) FROM kb_document WHERE kb_id = ?", &[kb_a_num]).await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": note_content})),
    )
    .await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["err"], "kb.duplicate_document", "{v}");
    assert_eq!(total_jobs(&pool).await, jobs_before);
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_document WHERE kb_id = ?", &[kb_a_num]).await, docs_before);
    assert!(raw_note.exists(), "重复提交不应删掉已有对象");

    // 7. retry 非 failed → 400 doc.not_ready；成员无 reindex 权限；admin reindex 版本 +1 并新增任务
    let (s, v) = call(&c, Method::POST, &api(&base, &format!("/documents/{note_id}/retry")), Some(&tok_a), None).await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "doc.not_ready", "{v}");
    let (s, v) = call(&c, Method::POST, &api(&base, &format!("/documents/{note_id}/reindex")), Some(&tok_b), None).await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied", "{v}");
    let xlen_before = xlen(&mut rconn).await;
    let (s, v) = call(&c, Method::POST, &api(&base, &format!("/documents/{note_id}/reindex")), Some(&tok_a), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["version"], 2);
    assert_eq!(v["data"]["status"], 0);
    assert_eq!(doc_state(&pool, note_num).await, (0, 2, String::new()));
    let (js, jkey, jpayload, jentry) = latest_job(&pool, note_num, "reindex").await;
    assert_eq!(js, 0);
    assert_eq!(jkey, format!("doc:{note_num}:v2"));
    assert_eq!(serde_json::from_str::<Value>(&jpayload).unwrap(), json!({"doc_id": note_num, "version": 2}));
    assert!(xmember(&mut rconn, &jentry.expect("reindex entry")).await);
    assert_eq!(xlen(&mut rconn).await, xlen_before + 1);

    // 8/9c. 配置变更：构造 ready 文档 + 分块 + Qdrant 点
    let (kb_cfg, kb_cfg_num) = create_kb(&c, &base, &tok_a, &org_a, "配置库", &emb1_id).await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_cfg}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": "配置库文档内容"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let d_cfg = dec_id(v["data"]["id"].as_str().unwrap());
    sqlx::query("UPDATE kb_document SET status = 3, chunk_count = 2, token_count = 10 WHERE id = ?")
        .bind(d_cfg)
        .execute(&pool)
        .await
        .unwrap();
    insert_chunk(&pool, org_a_num, kb_cfg_num, d_cfg, 0, "cfg-h1").await;
    insert_chunk(&pool, org_a_num, kb_cfg_num, d_cfg, 1, "cfg-h2").await;
    put_point(&q, emb1, org_a_num, kb_cfg_num, d_cfg, new_row_id()).await;
    put_point(&q, emb1, org_a_num, kb_a_num, note_num, new_row_id()).await;
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_cfg_num).await, 1);

    // 无变化 PUT → 200 不触发重建
    let jobs_before = total_jobs(&pool).await;
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_a),
        Some(json!({"chunk_config": {"target_tokens": 500}})),
    )
    .await;
    assert_eq!(s, 200, "无变化应 200: {v}");
    assert_eq!(v["data"]["queued"], 0);
    assert_eq!(total_jobs(&pool).await, jobs_before);
    assert_eq!(doc_state(&pool, d_cfg).await, (3, 1, String::new()));

    // chunk_config 变更（confirm_reindex=true）→ ready 文档 version+1/pending + Reindex 任务
    let xlen_before = xlen(&mut rconn).await;
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_a),
        Some(json!({"chunk_config": {"target_tokens": 300}, "confirm_reindex": true})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["queued"], 1, "{v}");
    assert_eq!(doc_state(&pool, d_cfg).await, (0, 2, String::new()));
    let (js, jkey, jpayload, jentry) = latest_job(&pool, d_cfg, "reindex").await;
    assert_eq!(js, 0);
    assert_eq!(jkey, format!("doc:{d_cfg}:v2"));
    assert_eq!(serde_json::from_str::<Value>(&jpayload).unwrap(), json!({"doc_id": d_cfg, "version": 2}));
    assert!(xmember(&mut rconn, &jentry.expect("cfg reindex entry")).await);
    assert_eq!(xlen(&mut rconn).await, xlen_before + 1);
    let (_, cfg_str): (i64, String) = sqlx::query_as("SELECT embedding_model_id, chunk_config FROM knowledge_base WHERE id = ?")
        .bind(kb_cfg_num)
        .fetch_one(&pool)
        .await
        .unwrap();
    let cfg_json: Value = serde_json::from_str(&cfg_str).unwrap();
    assert_eq!(cfg_json["target_tokens"], 300);
    assert_eq!(cfg_json["min_tokens"], 100);
    assert_eq!(cfg_json["max_tokens"], 1000);
    assert_eq!(cfg_json["overlap_tokens"], 50);

    // KB reindex：重置 ready 后 queued=1，version+1
    sqlx::query("UPDATE kb_document SET status = 3 WHERE id = ?").bind(d_cfg).execute(&pool).await.unwrap();
    let (s, v) = call(&c, Method::POST, &api(&base, &format!("/kbs/{kb_cfg}/reindex")), Some(&tok_a), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["queued"], 1, "{v}");
    assert_eq!(doc_state(&pool, d_cfg).await, (0, 3, String::new()));
    let (js, jkey, jpayload, _) = latest_job(&pool, d_cfg, "reindex").await;
    assert_eq!(js, 0);
    assert_eq!(jkey, format!("doc:{d_cfg}:v3"));
    assert_eq!(serde_json::from_str::<Value>(&jpayload).unwrap(), json!({"doc_id": d_cfg, "version": 3}));

    // 非法嵌入模型 / 成员无权限 → 400 / 403
    for bad in [chat_id.as_str(), missing_model.as_str()] {
        let (s, v) = call(
            &c,
            Method::PUT,
            &api(&base, &format!("/kbs/{kb_cfg}/config")),
            Some(&tok_a),
            Some(json!({"embedding_model_id": bad, "confirm_reindex": true})),
        )
        .await;
        assert_eq!(s, 400, "{v}");
        assert_eq!(v["err"], "kb.embedding_model_invalid", "{v}");
    }
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_b),
        Some(json!({"chunk_config": {"target_tokens": 310}, "confirm_reindex": true})),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied", "{v}");

    // 9c. 未确认变更 → 409 kb.reindex_confirm_required，带预览且不改任何数据/队列/Qdrant
    sqlx::query("UPDATE kb_document SET status = 3 WHERE id = ?").bind(d_cfg).execute(&pool).await.unwrap();
    let kb_row_before: (i64, String) = sqlx::query_as("SELECT embedding_model_id, chunk_config FROM knowledge_base WHERE id = ?")
        .bind(kb_cfg_num)
        .fetch_one(&pool)
        .await
        .unwrap();
    let jobs_before = total_jobs(&pool).await;
    let xlen_before = xlen(&mut rconn).await;
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_a),
        Some(json!({"embedding_model_id": emb2_id})),
    )
    .await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["err"], "kb.reindex_confirm_required", "{v}");
    assert_eq!(v["data"]["ready_docs"], 1, "{v}");
    assert_eq!(v["data"]["total_chunks"], 2, "{v}");
    assert_eq!(v["data"]["embedding_model_changed"], true);
    assert_eq!(v["data"]["chunk_config_changed"], false);
    assert_eq!(
        sqlx::query_as::<_, (i64, String)>("SELECT embedding_model_id, chunk_config FROM knowledge_base WHERE id = ?")
            .bind(kb_cfg_num)
            .fetch_one(&pool)
            .await
            .unwrap(),
        kb_row_before
    );
    assert_eq!(doc_state(&pool, d_cfg).await, (3, 3, String::new()));
    assert_eq!(total_jobs(&pool).await, jobs_before);
    assert_eq!(xlen(&mut rconn).await, xlen_before);
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_cfg_num).await, 1);

    // chunk_config 预览与非法值 400
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_a),
        Some(json!({"chunk_config": {"target_tokens": 350}})),
    )
    .await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["err"], "kb.reindex_confirm_required", "{v}");
    assert_eq!(v["data"]["embedding_model_changed"], false);
    assert_eq!(v["data"]["chunk_config_changed"], true);
    assert_eq!(v["data"]["ready_docs"], 1);
    assert_eq!(v["data"]["total_chunks"], 2);
    for bad in [
        json!({"overlap_tokens": 300}),
        json!({"min_tokens": 900}),
        json!({"max_tokens": 200}),
        json!({"strategy": "bad"}),
    ] {
        let (s, v) = call(
            &c,
            Method::PUT,
            &api(&base, &format!("/kbs/{kb_cfg}/config")),
            Some(&tok_a),
            Some(json!({"chunk_config": bad, "confirm_reindex": true})),
        )
        .await;
        assert_eq!(s, 400, "非法 chunk_config {bad}: {v}");
        assert_eq!(v["err"], "kb.invalid_chunk_config", "{v}");
    }
    assert_eq!(
        sqlx::query_as::<_, (i64, String)>("SELECT embedding_model_id, chunk_config FROM knowledge_base WHERE id = ?")
            .bind(kb_cfg_num)
            .fetch_one(&pool)
            .await
            .unwrap(),
        kb_row_before
    );
    assert_eq!(total_jobs(&pool).await, jobs_before);

    // 更新名称/描述：空名称 400 kb.invalid_chunk_config；合法更新 200
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}")),
        Some(&tok_a),
        Some(json!({"name": "   "})),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "kb.invalid_chunk_config", "{v}");
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}")),
        Some(&tok_a),
        Some(json!({"name": "配置库改", "description": "新描述"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["name"], "配置库改");
    assert_eq!(v["data"]["description"], "新描述");
    assert_eq!(
        sqlx::query_as::<_, (String, String)>("SELECT name, description FROM knowledge_base WHERE id = ?")
            .bind(kb_cfg_num)
            .fetch_one(&pool)
            .await
            .unwrap(),
        ("配置库改".to_string(), "新描述".to_string())
    );

    // 确认换嵌入模型：旧 collection 该 KB 点清空、其他 KB 点保留
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_a),
        Some(json!({"embedding_model_id": emb2_id, "confirm_reindex": true})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["queued"], 1, "{v}");
    assert_eq!(doc_state(&pool, d_cfg).await, (0, 4, String::new()));
    let (model_db, _): (i64, String) = sqlx::query_as("SELECT embedding_model_id, chunk_config FROM knowledge_base WHERE id = ?")
        .bind(kb_cfg_num)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(model_db, emb2);
    let (js, jkey, jpayload, _) = latest_job(&pool, d_cfg, "reindex").await;
    assert_eq!(js, 0);
    assert_eq!(jkey, format!("doc:{d_cfg}:v4"));
    assert_eq!(serde_json::from_str::<Value>(&jpayload).unwrap(), json!({"doc_id": d_cfg, "version": 4}));
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_cfg_num).await, 0, "旧 collection 该 KB 点应清空");
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_a_num).await, 1, "其他 KB 点应保留");

    // 9b. 删除文档：清分块 / Qdrant 点 / Redis emb 缓存 / parse_cache 与对象
    let (kb_del, kb_del_num) = create_kb(&c, &base, &tok_a, &org_a, "删除库", &emb1_id).await;
    let content_u = "删除文档独有内容";
    let long_title = "标".repeat(140);
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_del}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": content_u, "title": long_title})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let custom_title128 = "标".repeat(128);
    assert_eq!(v["data"]["title"].as_str().unwrap(), custom_title128);
    let d_u_id = v["data"]["id"].as_str().unwrap().to_string();
    let d_u = dec_id(&d_u_id);
    let md5_u = md5_hex(content_u);
    sqlx::query("UPDATE kb_document SET status = 3 WHERE id = ?").bind(d_u).execute(&pool).await.unwrap();
    insert_chunk(&pool, org_a_num, kb_del_num, d_u, 0, "del-h1").await;
    insert_chunk(&pool, org_a_num, kb_del_num, d_u, 1, "del-h2").await;
    let parsed_u = format!("parsed/{org_a_num}/{md5_u}.md");
    insert_parse_cache(&pool, org_a_num, &md5_u, &parsed_u).await;
    write_object(&parsed_u, b"parsed-u");
    put_point(&q, emb1, org_a_num, kb_del_num, d_u, new_row_id()).await;
    let emb_key1 = format!("{PREFIX}emb:{emb1}:del-h1");
    let emb_key2 = format!("{PREFIX}emb:{emb1}:del-h2");
    let _: String = redis::cmd("SET").arg(&emb_key1).arg("x").query_async(&mut rconn).await.unwrap();
    let _: String = redis::cmd("SET").arg(&emb_key2).arg("x").query_async(&mut rconn).await.unwrap();
    assert!(object_path(&format!("raw/{org_a_num}/{md5_u}.txt")).exists());
    let (s, v) = call(&c, Method::DELETE, &api(&base, &format!("/documents/{d_u_id}")), Some(&tok_a), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_chunk WHERE doc_id = ?", &[d_u]).await, 0);
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_document WHERE id = ?", &[d_u]).await, 0);
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_u).await, 0);
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_del_num).await, 0);
    assert_eq!(r_exists(&mut rconn, &emb_key1).await, 0, "Redis emb 缓存应删除");
    assert_eq!(r_exists(&mut rconn, &emb_key2).await, 0, "Redis emb 缓存应删除");
    assert!(!object_path(&format!("raw/{org_a_num}/{md5_u}.txt")).exists(), "raw 对象应删除");
    assert!(!object_path(&parsed_u).exists(), "parsed 对象应删除");

    // 9b 去重清理：同 org 两文档共享 content_md5/source_key，删第一个保留缓存与对象，删第二个全清
    let (kb_del2, _kb_del2_num) = create_kb(&c, &base, &tok_a, &org_a, "删除库二", &emb1_id).await;
    let content_s = "共享内容S\n第二行";
    let md5_s = md5_hex(content_s);
    let mut shared_docs = Vec::new();
    for kb in [&kb_del, &kb_del2] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, &format!("/kbs/{kb}/documents")),
            Some(&tok_a),
            Some(json!({"source_type": "note", "content": content_s})),
        )
        .await;
        assert_eq!(s, 200, "{v}");
        assert_eq!(v["data"]["title"], "共享内容S");
        shared_docs.push((v["data"]["id"].as_str().unwrap().to_string(), dec_id(v["data"]["id"].as_str().unwrap())));
    }
    let (s1_id, s1) = &shared_docs[0];
    let (s2_id, s2) = &shared_docs[1];
    let parsed_s = format!("parsed/{org_a_num}/{md5_s}.md");
    insert_parse_cache(&pool, org_a_num, &md5_s, &parsed_s).await;
    write_object(&parsed_s, b"parsed-s");
    insert_chunk(&pool, org_a_num, kb_del_num, *s1, 0, "del-hs").await;
    let (s, v) = call(&c, Method::DELETE, &api(&base, &format!("/documents/{s1_id}")), Some(&tok_a), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_s).await, 1);
    assert!(object_path(&format!("raw/{org_a_num}/{md5_s}.txt")).exists(), "共享 raw 对象应保留");
    assert!(object_path(&parsed_s).exists(), "共享 parsed 对象应保留");
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_document WHERE id = ?", &[*s2]).await, 1);
    let (s, v) = call(&c, Method::DELETE, &api(&base, &format!("/documents/{s2_id}")), Some(&tok_a), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_s).await, 0);
    assert!(!object_path(&format!("raw/{org_a_num}/{md5_s}.txt")).exists(), "无引用 raw 对象应删除");
    assert!(!object_path(&parsed_s).exists(), "无引用 parsed 对象应删除");

    // 9b Qdrant 不可用：删文档 500 且不删库行
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_del}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": "向量故障删除文档"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let d_down_id = v["data"]["id"].as_str().unwrap().to_string();
    let d_down = dec_id(&d_down_id);
    insert_chunk(&pool, org_a_num, kb_del_num, d_down, 0, "down-h").await;
    put_point(&q, emb1, org_a_num, kb_del_num, d_down, new_row_id()).await;
    let (s_qd, base_qd) = start_server_conf(|conf| patch_qdrant(conf, "http://127.0.0.1:1")).await;
    let (s, v) = call(&c, Method::DELETE, &api(&base_qd, &format!("/documents/{d_down_id}")), Some(&tok_a), None).await;
    assert_eq!(s, 500, "{v}");
    assert!(v["err"].as_str().is_some_and(|e| !e.is_empty()), "{v}");
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_document WHERE id = ?", &[d_down]).await, 1, "Qdrant 失败不应删文档");
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_chunk WHERE doc_id = ?", &[d_down]).await, 1, "Qdrant 失败不应删分块");
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_del_num).await, 1);
    let (s, v) = call(&c, Method::DELETE, &api(&base, &format!("/documents/{d_down_id}")), Some(&tok_a), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_document WHERE id = ?", &[d_down]).await, 0);
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_del_num).await, 0);

    // 9d. 删库确认 + 共享资源保留 + Qdrant 点清理 / Redis 缓存清理
    let (kb_kdel, kb_kdel_num) = create_kb(&c, &base, &tok_a, &org_a, "删库测试", &emb1_id).await;
    let (kb_kdel2, kb_kdel2_num) = create_kb(&c, &base, &tok_a, &org_a, "删库保留", &emb1_id).await;
    // kb_kdel 独有文档
    let content_ku = "删库独有内容";
    let md5_ku = md5_hex(content_ku);
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_kdel}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": content_ku})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let ku = dec_id(v["data"]["id"].as_str().unwrap());
    insert_chunk(&pool, org_a_num, kb_kdel_num, ku, 0, "kdel-h-u").await;
    let parsed_ku = format!("parsed/{org_a_num}/{md5_ku}.md");
    insert_parse_cache(&pool, org_a_num, &md5_ku, &parsed_ku).await;
    write_object(&parsed_ku, b"parsed-ku");
    put_point(&q, emb1, org_a_num, kb_kdel_num, ku, new_row_id()).await;
    let emb_key_u = format!("{PREFIX}emb:{emb1}:kdel-h-u");
    let _: String = redis::cmd("SET").arg(&emb_key_u).arg("x").query_async(&mut rconn).await.unwrap();
    // 共享文档：kb_kdel 与 kb_kdel2 各一份同内容
    let content_ks = "删库共享内容\n第二行";
    let md5_ks = md5_hex(content_ks);
    for (kb, kb_num) in [(&kb_kdel, kb_kdel_num), (&kb_kdel2, kb_kdel2_num)] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, &format!("/kbs/{kb}/documents")),
            Some(&tok_a),
            Some(json!({"source_type": "note", "content": content_ks})),
        )
        .await;
        assert_eq!(s, 200, "{v}");
        let d = dec_id(v["data"]["id"].as_str().unwrap());
        insert_chunk(&pool, org_a_num, kb_num, d, 0, "kdel-h-s").await;
        if kb_num == kb_kdel2_num {
            put_point(&q, emb1, org_a_num, kb_num, d, new_row_id()).await;
        }
    }
    let parsed_ks = format!("parsed/{org_a_num}/{md5_ks}.md");
    insert_parse_cache(&pool, org_a_num, &md5_ks, &parsed_ks).await;
    write_object(&parsed_ks, b"parsed-ks");
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_kdel_num).await, 1);
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_kdel2_num).await, 1);

    let kb_kdel_path = api(&base, &format!("/kbs/{kb_kdel}"));
    for (body, label) in [
        (None, "缺 body"),
        (Some(json!({})), "缺 confirm_name"),
        (Some(json!({"confirm_name": "错误名称"})), "错 confirm_name"),
    ] {
        let (s, v) = call(&c, Method::DELETE, &kb_kdel_path, Some(&tok_a), body).await;
        assert_eq!(s, 400, "{label}: {v}");
        assert_eq!(v["err"], "kb.confirm_mismatch", "{label}: {v}");
    }
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM knowledge_base WHERE id = ?", &[kb_kdel_num]).await, 1);
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_chunk WHERE kb_id = ?", &[kb_kdel_num]).await, 2);
    let (s, v) = call(&c, Method::DELETE, &kb_kdel_path, Some(&tok_b), Some(json!({"confirm_name": "删库测试"}))).await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied", "{v}");
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM knowledge_base WHERE id = ?", &[kb_kdel_num]).await, 1);
    let (s, v) = call(&c, Method::DELETE, &kb_kdel_path, Some(&tok_a), Some(json!({"confirm_name": "删库测试"}))).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM knowledge_base WHERE id = ?", &[kb_kdel_num]).await, 0);
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_document WHERE kb_id = ?", &[kb_kdel_num]).await, 0);
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_chunk WHERE kb_id = ?", &[kb_kdel_num]).await, 0);
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_document WHERE kb_id = ?", &[kb_kdel2_num]).await, 1);
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_ks).await, 1);
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_ku).await, 0);
    assert!(!object_path(&format!("raw/{org_a_num}/{md5_ku}.txt")).exists(), "独有 raw 应删");
    assert!(!object_path(&parsed_ku).exists(), "独有 parsed 应删");
    assert!(object_path(&format!("raw/{org_a_num}/{md5_ks}.txt")).exists(), "共享 raw 应保留");
    assert!(object_path(&parsed_ks).exists(), "共享 parsed 应保留");
    assert_eq!(r_exists(&mut rconn, &emb_key_u).await, 0, "删库应清 Redis emb 缓存");
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_kdel_num).await, 0);
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_kdel2_num).await, 1);
    // 删除 kb_kdel2 后共享资源全清
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base, &format!("/kbs/{kb_kdel2}")),
        Some(&tok_a),
        Some(json!({"confirm_name": "删库保留"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_ks).await, 0);
    assert!(!object_path(&format!("raw/{org_a_num}/{md5_ks}.txt")).exists(), "共享 raw 最后引用消失应删");
    assert!(!object_path(&parsed_ks).exists(), "共享 parsed 最后引用消失应删");
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_kdel2_num).await, 0);

    // 9. Qdrant 不可用：删库 500 且不删库行/分块
    let (kb_qdown, kb_qdown_num) = create_kb(&c, &base, &tok_a, &org_a, "向量故障库", &emb1_id).await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_qdown}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": "向量故障库内容"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let dq = dec_id(v["data"]["id"].as_str().unwrap());
    insert_chunk(&pool, org_a_num, kb_qdown_num, dq, 0, "qdown-h").await;
    put_point(&q, emb1, org_a_num, kb_qdown_num, dq, new_row_id()).await;
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base_qd, &format!("/kbs/{kb_qdown}")),
        Some(&tok_a),
        Some(json!({"confirm_name": "向量故障库"})),
    )
    .await;
    assert_eq!(s, 500, "{v}");
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM knowledge_base WHERE id = ?", &[kb_qdown_num]).await, 1);
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_chunk WHERE kb_id = ?", &[kb_qdown_num]).await, 1);
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_qdown_num).await, 1);
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base, &format!("/kbs/{kb_qdown}")),
        Some(&tok_a),
        Some(json!({"confirm_name": "向量故障库"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM knowledge_base WHERE id = ?", &[kb_qdown_num]).await, 0);
    assert_eq!(db_count(&pool, "SELECT COUNT(*) FROM kb_chunk WHERE kb_id = ?", &[kb_qdown_num]).await, 0);
    assert_eq!(qdrant_count(&c, &qurl, emb1, org_a_num, kb_qdown_num).await, 0);

    // 9e. 入队失败补偿：Redis 不可达 → 500，文档 failed，kb_job failed，对象仍被引用；retry 恢复
    let (s_br, base_br) = start_server_conf(|conf| {
        patch_qdrant(conf, &qurl).replace("redis://127.0.0.1:6379/15", "redis://127.0.0.1:1/0")
    })
    .await;
    let content_br = "坏Redis笔记内容";
    let md5_br = md5_hex(content_br);
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base_br, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": content_br})),
    )
    .await;
    assert_eq!(s, 500, "{v}");
    assert!(v["err"].as_str().is_some_and(|e| !e.is_empty()), "错误信封应有 err: {v}");
    assert!(v["msg"].as_str().is_some_and(|m| !m.is_empty()), "{v}");
    let (doc_br, st_br, err_br): (i64, i8, String) = sqlx::query_as(
        "SELECT id, status, error FROM kb_document WHERE kb_id = ? AND content_md5 = ?",
    )
    .bind(kb_a_num)
    .bind(&md5_br)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(st_br, 4, "文档应置 failed");
    assert!(!err_br.is_empty(), "文档 error 应非空");
    let key_br = format!("raw/{org_a_num}/{md5_br}.txt");
    assert!(object_path(&key_br).exists(), "对象应保留（被文档引用）");
    assert!(
        source_key_refs(&pool, org_a_num, &key_br).await >= 1,
        "对象必须被 kb_document 引用"
    );
    let (jbr_status, jbr_err): (i8, String) = sqlx::query_as(
        "SELECT status, error FROM kb_job WHERE ref_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(doc_br)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(jbr_status, 3, "kb_job 应置 failed");
    assert!(!jbr_err.is_empty());
    // QA 同样补偿
    let q_br = "坏Redis问题?";
    let a_br = "坏Redis回答";
    let md5_qbr = md5_hex(&format!("{q_br}\n{a_br}"));
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base_br, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "qa", "question": q_br, "answer": a_br})),
    )
    .await;
    assert_eq!(s, 500, "{v}");
    assert!(v["err"].as_str().is_some_and(|e| !e.is_empty()), "{v}");
    let (doc_qbr, st_qbr, err_qbr): (i64, i8, String) = sqlx::query_as(
        "SELECT id, status, error FROM kb_document WHERE kb_id = ? AND content_md5 = ?",
    )
    .bind(kb_a_num)
    .bind(&md5_qbr)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(st_qbr, 4);
    assert!(!err_qbr.is_empty());
    let key_qbr = format!("raw/{org_a_num}/{md5_qbr}.json");
    assert!(object_path(&key_qbr).exists(), "QA 对象应保留");
    let (jqbr_status, jqbr_err): (i8, String) = sqlx::query_as(
        "SELECT status, error FROM kb_job WHERE ref_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(doc_qbr)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(jqbr_status, 3);
    assert!(!jqbr_err.is_empty());
    drop(s_br);

    // 正常服务上 retry 恢复：清旧失败任务、重新入队、stream 有条目
    for doc_id in [doc_br, doc_qbr] {
        let h_id = enc_id(doc_id as u64);
        let (s, v) = call(&c, Method::POST, &api(&base, &format!("/documents/{h_id}/retry")), Some(&tok_a), None).await;
        assert_eq!(s, 200, "retry {h_id}: {v}");
        assert_eq!(doc_state(&pool, doc_id).await, (0, 1, String::new()));
        assert_eq!(
            db_count(&pool, "SELECT COUNT(*) FROM kb_job WHERE ref_id = ? AND status = 3", &[doc_id]).await,
            0,
            "旧失败 kb_job 应清除"
        );
        let (js, jkind, jkey, jentry): (i8, String, String, Option<String>) = sqlx::query_as(
            "SELECT status, kind, idempotency_key, stream_entry_id FROM kb_job WHERE ref_id = ? ORDER BY id DESC LIMIT 1",
        )
        .bind(doc_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(js, 0);
        assert_eq!(jkind, "ingest");
        assert_eq!(jkey, format!("doc:{doc_id}:v1"));
        assert!(xmember(&mut rconn, &jentry.expect("retry entry")).await);
    }

    // 9. 非法 hashid → 400
    for (method, path, body) in [
        (Method::GET, "/kbs/!!!".to_string(), None),
        (Method::GET, format!("/kbs?org_id=!!!"), None),
        (Method::GET, format!("/models?org_id=!!!"), None),
        (Method::GET, "/documents/!!!".to_string(), None),
        (Method::POST, "/kbs/!!!/documents".to_string(), Some(json!({"source_type": "note", "content": "x"}))),
        (Method::PUT, "/kbs/!!!/config".to_string(), Some(json!({"chunk_config": {}}))),
        (Method::DELETE, "/documents/!!!".to_string(), None),
    ] {
        let (s, v) = call(&c, method, &api(&base, &path), Some(&tok_a), body).await;
        assert_eq!(s, 400, "非法 hashid {path}: {v}");
    }

    // 清理 Qdrant collections / stream / 上传目录
    drop(server);
    drop(s_qd);
    drop(tok_c);
    for m in [emb1, emb2] {
        let _ = c.delete(format!("{qurl}/collections/emb_{m}")).send().await;
    }
    let _: Result<i64, _> = redis::cmd("DEL").arg(STREAM).query_async(&mut rconn).await;
    let _ = std::fs::remove_dir_all("uploads/kb");
}
