#![allow(dead_code)]
//! 种子数据、任务构造与 Qdrant 直连测试辅助。

use std::time::SystemTime;

use ai_worker::queue::{self, Job, JobKind};
use bee_orm::{Row, Value};
use chrono::NaiveDateTime;
use serde_json::{Value as JsonValue, json};

use super::{KB_ID, ORG_ID, TestEnv, USER_ID};

// ── 行/时间/摘要辅助 ─────────────────────────────────────────

pub fn r_i64(row: &Row, key: &str) -> i64 {
    row.get(key).and_then(JsonValue::as_i64).unwrap_or(0)
}

pub fn r_str<'a>(row: &'a Row, key: &str) -> &'a str {
    row.get(key).and_then(JsonValue::as_str).unwrap_or("")
}

pub fn r_dt(row: &Row, key: &str) -> Option<NaiveDateTime> {
    let s = row.get(key)?.as_str()?;
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").ok()
}

pub fn md5_hex(bytes: &[u8]) -> String {
    use md5::{Digest, Md5};
    format!("{:x}", Md5::digest(bytes))
}

pub fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../ai_core/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("读取 fixture")
}

pub fn set_mtime(path: &std::path::Path, time: SystemTime) {
    let f = std::fs::File::options()
        .write(true)
        .open(path)
        .expect("打开文件设置 mtime");
    f.set_modified(time).expect("设置 mtime");
}

/// 缺 `/MediaBox` 的最小合法 PDF：pdf-extract 解析页面尺寸时确定性 panic（"MediaBox"）。
pub fn panicking_pdf() -> Vec<u8> {
    let content = "BT /F1 12 Tf 72 720 Td (Hello world) Tj ET";
    let bodies = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> /Contents 4 0 R >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in bodies.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    let size = bodies.len() + 1;
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    out
}

/// 生成 `pages` 个空白页的最小合法 PDF（用于 `pdf_max_pages` 上限测试）。
pub fn blank_pdf(pages: usize) -> Vec<u8> {
    let mut bodies = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string()];
    let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", i + 3)).collect();
    bodies.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {pages} >>",
        kids.join(" ")
    ));
    for _ in 0..pages {
        bodies.push("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>".to_string());
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::with_capacity(bodies.len());
    for (i, body) in bodies.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    let size = bodies.len() + 1;
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    out
}

// ── 数据种子 ─────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
pub async fn insert_doc(
    env: &TestEnv,
    id: i64,
    title: &str,
    source_type: &str,
    source_key: &str,
    source_uri: &str,
    content_md5: &str,
    mime: &str,
    size: i64,
) {
    env.ctx
        .db
        .execute(
            "INSERT INTO erik_kb_document (id, org_id, kb_id, title, source_type, source_key, source_uri, \
             content_md5, mime, size, status, error, chunk_count, token_count, version, created_by, \
             created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, '', 0, 0, 1, ?, NOW(), NOW())",
            &[
                Value::from(id),
                Value::from(ORG_ID),
                Value::from(KB_ID),
                Value::from(title),
                Value::from(source_type),
                Value::from(source_key),
                Value::from(source_uri),
                Value::from(content_md5),
                Value::from(mime),
                Value::from(size),
                Value::from(USER_ID),
            ],
        )
        .await
        .expect("插 kb_document");
}

pub async fn insert_note(env: &TestEnv, content: &str) -> (i64, String) {
    let md5 = md5_hex(content.as_bytes());
    let key = format!("raw/{ORG_ID}/{md5}.txt");
    env.ctx
        .store
        .put(&key, content.as_bytes())
        .await
        .expect("写入 raw 笔记");
    let id = ai_store::snowflake::next_id().expect("snowflake");
    insert_doc(
        env,
        id,
        "测试笔记",
        "note",
        &key,
        "",
        &md5,
        "text/plain; charset=utf-8",
        content.len() as i64,
    )
    .await;
    (id, md5)
}

pub async fn insert_file(env: &TestEnv, filename: &str, mime: &str, bytes: &[u8]) -> (i64, String) {
    let md5 = md5_hex(bytes);
    let ext = filename.rsplit_once('.').map(|(_, e)| e).unwrap_or("bin");
    let key = format!("raw/{ORG_ID}/{md5}.{ext}");
    env.ctx.store.put(&key, bytes).await.expect("写入 raw 文件");
    let id = ai_store::snowflake::next_id().expect("snowflake");
    insert_doc(
        env,
        id,
        filename,
        "file",
        &key,
        "",
        &md5,
        mime,
        bytes.len() as i64,
    )
    .await;
    (id, md5)
}

pub async fn insert_qa(env: &TestEnv, question: &str, answer: &str) -> i64 {
    let md5 = md5_hex(format!("{question}\n{answer}").as_bytes());
    let key = format!("raw/{ORG_ID}/{md5}.json");
    let bytes = serde_json::to_vec(&json!({"question": question, "answer": answer})).unwrap();
    env.ctx.store.put(&key, &bytes).await.expect("写入 raw QA");
    let id = ai_store::snowflake::next_id().expect("snowflake");
    insert_doc(
        env,
        id,
        question,
        "qa",
        &key,
        "",
        &md5,
        "application/json",
        bytes.len() as i64,
    )
    .await;
    id
}

pub async fn insert_parse_cache(env: &TestEnv, md5: &str, parsed_key: &str, status: i8) {
    let pc_id = ai_store::snowflake::next_id().expect("snowflake");
    env.ctx
        .db
        .execute(
            "INSERT INTO erik_parse_cache (id, org_id, content_md5, parsed_object_key, status, \
             parser_version, error, created_at, updated_at) VALUES (?, ?, ?, ?, ?, 1, '', NOW(), NOW()) \
             ON DUPLICATE KEY UPDATE parsed_object_key = VALUES(parsed_object_key), \
             status = VALUES(status), updated_at = NOW()",
            &[
                Value::from(pc_id),
                Value::from(ORG_ID),
                Value::from(md5),
                Value::from(parsed_key),
                Value::from(status),
            ],
        )
        .await
        .expect("upsert parse_cache");
}

pub async fn insert_url_doc(env: &TestEnv, markdown: &str, ready: bool) -> i64 {
    let md5 = md5_hex(markdown.as_bytes());
    let parsed_key = format!("parsed/{ORG_ID}/{md5}.md");
    if ready {
        env.ctx
            .store
            .put(&parsed_key, markdown.as_bytes())
            .await
            .expect("写入 parsed");
        insert_parse_cache(env, &md5, &parsed_key, 1).await;
    }
    let id = ai_store::snowflake::next_id().expect("snowflake");
    insert_doc(
        env,
        id,
        "URL 文档",
        "url",
        "",
        "https://example.com/doc",
        &md5,
        "text/markdown",
        markdown.len() as i64,
    )
    .await;
    id
}

/// 模拟管理员“重建文档”时的内容改写：更新 source_key / content_md5 / size。
pub async fn rewrite_doc_source(env: &TestEnv, doc_id: i64, content: &str) -> String {
    let md5 = md5_hex(content.as_bytes());
    let key = format!("raw/{ORG_ID}/{md5}.txt");
    env.ctx
        .store
        .put(&key, content.as_bytes())
        .await
        .expect("写入新 raw");
    env.ctx
        .db
        .execute(
            "UPDATE erik_kb_document SET source_key = ?, content_md5 = ?, size = ?, updated_at = NOW() WHERE id = ?",
            &[
                Value::from(key.as_str()),
                Value::from(md5.as_str()),
                Value::from(content.len() as i64),
                Value::from(doc_id),
            ],
        )
        .await
        .expect("更新文档来源");
    md5
}

pub async fn bump_doc_version(env: &TestEnv, doc_id: i64) -> i64 {
    env.ctx
        .db
        .execute(
            "UPDATE erik_kb_document SET version = version + 1, status = 0, error = '', updated_at = NOW() WHERE id = ?",
            &[Value::from(doc_id)],
        )
        .await
        .expect("提升文档版本");
    r_i64(&env.doc(doc_id).await, "version")
}

pub fn ingest_job(doc_id: i64, job_id: i64) -> Job {
    Job {
        id: job_id,
        org_id: ORG_ID,
        kind: JobKind::Ingest,
        payload: json!({"doc_id": doc_id}),
        idempotency_key: format!("doc:{doc_id}:v1"),
        attempts: 0,
    }
}

pub fn reindex_job(doc_id: i64, version: i64, job_id: i64) -> Job {
    Job {
        id: job_id,
        org_id: ORG_ID,
        kind: JobKind::Reindex,
        payload: json!({"doc_id": doc_id, "version": version}),
        idempotency_key: format!("doc:{doc_id}:v{version}"),
        attempts: 0,
    }
}

pub fn chunk_reembed_job(chunk_id: i64, job_id: i64) -> Job {
    Job {
        id: job_id,
        org_id: ORG_ID,
        kind: JobKind::ChunkReembed,
        payload: json!({"chunk_id": chunk_id}),
        idempotency_key: format!("chunk:{chunk_id}"),
        attempts: 0,
    }
}

pub fn next_job_id() -> i64 {
    ai_store::snowflake::next_id().expect("snowflake")
}

pub async fn insert_job_row(env: &TestEnv, job: &Job) {
    let ref_id = match job.kind {
        JobKind::ChunkReembed => job
            .payload
            .get("chunk_id")
            .and_then(JsonValue::as_i64)
            .unwrap_or(0),
        _ => job
            .payload
            .get("doc_id")
            .and_then(JsonValue::as_i64)
            .unwrap_or(0),
    };
    env.ctx
        .db
        .execute(
            "INSERT INTO erik_kb_job (id, org_id, kind, ref_id, status, attempts, error, payload, \
             idempotency_key, next_attempt_at, stream_entry_id, created_at, updated_at) \
             VALUES (?, ?, ?, ?, 0, ?, '', ?, ?, NULL, NULL, NOW(), NOW())",
            &[
                Value::from(job.id),
                Value::from(job.org_id),
                Value::from(job.kind.as_str()),
                Value::from(ref_id),
                Value::from(job.attempts as i32),
                Value::from(job.payload.to_string()),
                Value::from(job.idempotency_key.as_str()),
            ],
        )
        .await
        .expect("插 kb_job");
}

/// 直接调用 `pipeline::handle` 的测试辅助：先确保 kb_job 行存在（生产里流消息必有对应行）。
pub async fn run_handle(env: &TestEnv, job: &Job) -> Result<(), ai_worker::pipeline::JobError> {
    if env.job(job.id).await.is_none() {
        insert_job_row(env, job).await;
    }
    ai_worker::pipeline::handle(&env.ctx, job).await
}

/// 插 kb_job 行 + XADD + 回写 stream_entry_id。
pub async fn enqueue_job(env: &TestEnv, job: &Job) -> String {
    insert_job_row(env, job).await;
    let mut conn = env.ctx.redis.clone();
    let entry_id = queue::enqueue(&mut conn, &env.stream, job)
        .await
        .expect("XADD");
    env.ctx
        .db
        .execute(
            "UPDATE erik_kb_job SET stream_entry_id = ?, updated_at = NOW() WHERE id = ?",
            &[Value::from(entry_id.as_str()), Value::from(job.id)],
        )
        .await
        .expect("回写 stream_entry_id");
    entry_id
}

// ── Qdrant 直连辅助 ─────────────────────────────────────────

pub async fn delete_collection(qdrant_url: &str, model_id: i64) {
    let url = format!("{qdrant_url}/collections/emb_{model_id}");
    let _ = reqwest::Client::new().delete(url).send().await;
}

pub async fn scroll_points(env: &TestEnv, model_id: i64, doc_id: Option<i64>) -> Vec<JsonValue> {
    let mut must = vec![
        json!({"key": "org_id", "match": {"value": ORG_ID}}),
        json!({"key": "kb_id", "match": {"value": KB_ID}}),
    ];
    if let Some(d) = doc_id {
        must.push(json!({"key": "doc_id", "match": {"value": d}}));
    }
    let body = json!({"filter": {"must": must}, "limit": 1000, "with_payload": true, "with_vector": false});
    let resp = reqwest::Client::new()
        .post(format!(
            "{}/collections/emb_{model_id}/points/scroll",
            env.qdrant_url
        ))
        .json(&body)
        .send()
        .await
        .expect("Qdrant scroll");
    if resp.status().as_u16() == 404 {
        return Vec::new();
    }
    let v: JsonValue = resp.json().await.expect("scroll JSON");
    v["result"]["points"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}
