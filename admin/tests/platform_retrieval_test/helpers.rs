//! M2-13 检索测试夹具：mock 嵌入服务、固定 id 的 KB/文档/分块/Qdrant 点与清理。

use crate::common::enc_id;
use crate::common::{self, Server, reset_db, start_server_conf};
use crate::platform_kb_common::{
    STREAM, md5_hex, patch_qdrant, personal_org, qdrant_url, redis_conn, register,
};
use ai_core::chunk::estimate_tokens;
use ai_core::sparse::sparse_encode;
use ai_index::qdrant::{Point, QdrantIndex};
use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::net::TcpListener;

pub const PROVIDER_ID: i64 = 9_000_000_000_000_000_011;
pub const EMBED_MODEL: i64 = 9_000_000_000_000_000_012;
pub const KB_ID: i64 = 9_000_000_000_000_000_021;
pub const DOC_ID: i64 = 9_000_000_000_000_000_031;
pub const CHUNK_A: i64 = 9_000_000_000_000_000_041;
pub const CHUNK_B: i64 = 9_000_000_000_000_000_042;

pub const CONTENT_A: &str = "测试查询 分块甲 苹果";
pub const CONTENT_B: &str = "分块乙 香蕉";
pub const DOC_TITLE: &str = "检索测试文档";

pub struct RetrievalEnv {
    pub c: reqwest::Client,
    pub pool: sqlx::MySqlPool,
    pub rconn: redis::aio::ConnectionManager,
    pub qurl: String,
    pub tok_alice: String,
    pub tok_bob: String,
    pub org_id: String,
    pub kb_hash: String,
    pub doc_hash: String,
    pub chunk_a_hash: String,
    pub chunk_b_hash: String,
    pub llm_hits: Arc<AtomicUsize>,
}

/// mock 嵌入服务：任何输入都返回固定 4 维向量 `[1,0,0,0]`，并统计调用次数。
async fn mock_embed(State(hits): State<Arc<AtomicUsize>>, Json(_req): Json<Value>) -> Json<Value> {
    hits.fetch_add(1, Ordering::SeqCst);
    Json(json!({
        "data": [{"index": 0, "embedding": [1.0, 0.0, 0.0, 0.0]}],
        "model": "emb-test"
    }))
}

pub async fn mock_embedding_server() -> (u16, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/embeddings", post(mock_embed))
        .with_state(hits.clone());
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(l, app).await;
    });
    (port, hits)
}

pub async fn setup_retrieval() -> Option<(RetrievalEnv, Server, String)> {
    let dsn = common::dsn()?;
    let redis_url = match std::env::var("AK_TEST_REDIS_URL") {
        Ok(v) if !v.is_empty() => v,
        _ => {
            if crate::common::strict_tests() {
                panic!("CI / AK_TEST_STRICT 下必须设置 AK_TEST_REDIS_URL，集成测试不允许静默跳过");
            }
            eprintln!("跳过：未设置 AK_TEST_REDIS_URL");
            return None;
        }
    };
    let qurl = qdrant_url();
    let probe = reqwest::Client::new();
    if probe
        .get(format!("{qurl}/collections"))
        .send()
        .await
        .is_err()
    {
        eprintln!("跳过：Qdrant 不可达 {qurl}");
        return None;
    }
    reset_db(&dsn).await;
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();
    let c = reqwest::Client::new();
    let mut rconn = redis_conn(&redis_url).await;
    let _: Result<i64, _> = redis::cmd("DEL").arg(STREAM).query_async(&mut rconn).await;
    let _ = c
        .delete(format!("{qurl}/collections/emb_{EMBED_MODEL}"))
        .send()
        .await;

    let (mock_port, llm_hits) = mock_embedding_server().await;
    let (server, base) = start_server_conf(|conf| patch_qdrant(conf, &qurl)).await;
    let (tok_alice, _) = register(&c, &base, "alice").await;
    let (tok_bob, _) = register(&c, &base, "bob").await;
    let (org_id, org_num) = personal_org(&c, &base, &tok_alice).await;

    let base_url = format!("http://127.0.0.1:{mock_port}");
    sqlx::query(
        "INSERT INTO erik_llm_provider (id, name, kind, base_url, api_key_enc, enabled, config, \
         created_at, updated_at) VALUES (?, 'mock', 'openai_compatible', ?, '', 1, '{}', NOW(), NOW())",
    )
    .bind(PROVIDER_ID)
    .bind(&base_url)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO erik_llm_model (id, provider_id, model_name, kind, dimension, context_length, \
         max_output, is_default, enabled, created_at, updated_at) \
         VALUES (?, ?, 'emb-test', 'embedding', 4, 0, 0, 1, 1, NOW(), NOW())",
    )
    .bind(EMBED_MODEL)
    .bind(PROVIDER_ID)
    .execute(&pool)
    .await
    .unwrap();

    let q = QdrantIndex::new(qurl.clone());
    q.ensure_collection(EMBED_MODEL, 4)
        .await
        .expect("ensure collection");

    sqlx::query(
        "INSERT INTO erik_knowledge_base (id, org_id, name, description, embedding_model_id, \
         chunk_config, status, created_by, created_at, updated_at) \
         VALUES (?, ?, '检索库', '', ?, '{}', 1, 0, NOW(), NOW())",
    )
    .bind(KB_ID)
    .bind(org_num)
    .bind(EMBED_MODEL)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO erik_kb_document (id, org_id, kb_id, title, source_type, source_key, source_uri, \
         content_md5, mime, size, status, error, chunk_count, token_count, version, created_by, \
         created_at, updated_at) \
         VALUES (?, ?, ?, ?, 'note', '', '', ?, 'text/plain; charset=utf-8', 0, 3, '', 2, 0, 1, 0, NOW(), NOW())",
    )
    .bind(DOC_ID)
    .bind(org_num)
    .bind(KB_ID)
    .bind(DOC_TITLE)
    .bind(md5_hex(&format!("{CONTENT_A}\n{CONTENT_B}")))
    .execute(&pool)
    .await
    .unwrap();
    for (id, ordinal, content, heading) in [
        (CHUNK_A, 0, CONTENT_A, "第一章"),
        (CHUNK_B, 1, CONTENT_B, ""),
    ] {
        sqlx::query(
            "INSERT INTO erik_kb_chunk (id, org_id, kb_id, doc_id, ordinal, content, token_count, \
             heading_path, enabled, content_hash, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?, NOW(), NOW())",
        )
        .bind(id)
        .bind(org_num)
        .bind(KB_ID)
        .bind(DOC_ID)
        .bind(ordinal)
        .bind(content)
        .bind(estimate_tokens(content) as i32)
        .bind(heading)
        .bind(md5_hex(content))
        .execute(&pool)
        .await
        .unwrap();
    }

    // A 与查询向量同向（余弦 1.0），B 偏离（余弦 ≈0.2）；稀疏侧 A 含查询词
    let points = vec![
        Point {
            id: CHUNK_A,
            dense: vec![1.0, 0.0, 0.0, 0.0],
            sparse: sparse_encode(CONTENT_A),
            payload: json!({
                "org_id": org_num, "kb_id": KB_ID, "doc_id": DOC_ID, "chunk_id": CHUNK_A,
                "enabled": true, "content_hash": md5_hex(CONTENT_A)
            }),
        },
        Point {
            id: CHUNK_B,
            dense: vec![0.2, 0.98, 0.0, 0.0],
            sparse: sparse_encode(CONTENT_B),
            payload: json!({
                "org_id": org_num, "kb_id": KB_ID, "doc_id": DOC_ID, "chunk_id": CHUNK_B,
                "enabled": true, "content_hash": md5_hex(CONTENT_B)
            }),
        },
    ];
    q.upsert(EMBED_MODEL, &points).await.expect("upsert points");

    let env = RetrievalEnv {
        c,
        pool,
        rconn,
        qurl,
        tok_alice,
        tok_bob,
        org_id,
        kb_hash: enc_id(KB_ID as u64),
        doc_hash: enc_id(DOC_ID as u64),
        chunk_a_hash: enc_id(CHUNK_A as u64),
        chunk_b_hash: enc_id(CHUNK_B as u64),
        llm_hits,
    };
    Some((env, server, base))
}

/// 某分块的 chunk_reembed 任务（id 升序）：(status, idempotency_key, payload, stream_entry_id)。
pub async fn chunk_jobs(
    pool: &sqlx::MySqlPool,
    chunk_id: i64,
) -> Vec<(i8, String, String, Option<String>)> {
    sqlx::query_as(
        "SELECT status, idempotency_key, payload, stream_entry_id FROM erik_kb_job \
         WHERE ref_id = ? AND kind = 'chunk_reembed' ORDER BY id ASC",
    )
    .bind(chunk_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// 集合中 `chunk_id` 匹配的点位数（验证删除/启用同步到 Qdrant）。
pub async fn qdrant_chunk_points(c: &reqwest::Client, qurl: &str, chunk_id: i64) -> i64 {
    let v: Value = c
        .post(format!(
            "{qurl}/collections/emb_{EMBED_MODEL}/points/scroll"
        ))
        .json(&json!({
            "filter": {"must": [{"key": "chunk_id", "match": {"value": chunk_id}}]},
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

pub async fn cleanup(c: &reqwest::Client, qurl: &str, rconn: &mut redis::aio::ConnectionManager) {
    let _ = c
        .delete(format!("{qurl}/collections/emb_{EMBED_MODEL}"))
        .send()
        .await;
    let _: Result<i64, _> = redis::cmd("DEL").arg(STREAM).query_async(rconn).await;
}
