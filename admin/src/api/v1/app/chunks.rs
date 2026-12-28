//! 平台分块管理接口：分块列表 / 新增 / 编辑（版本防呆）/ 启停 / 删除与检索测试。

use super::kb_shared as shared;
use crate::app_auth::AppAuth;
use crate::error::{ApiError, AppJson, AppPath, AppQuery, ok};
use crate::hid;
use crate::job_queue;
use crate::state::AppState;
use crate::util::now;
use ai_core::chunk::estimate_tokens;
use ai_core::retrieval::RetrievalConfig;
use ai_index::error::IndexError;
use ai_index::qdrant::SearchFilter;
use ai_store::models::{KnowledgeBase, Org};
use ai_worker::queue::JobKind;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use bee_orm::Row;
use bee_orm::Value as DbValue;
use serde::Deserialize;
use serde_json::{Map, Value, json};

const MAX_CHUNK_CHARS: usize = 100_000;
const MAX_HEADING_CHARS: usize = 1024;
const MAX_RETRIEVE_TOP_K: usize = 100;
const MAX_RETRIEVE_QUERY_CHARS: usize = 2000;

fn chunk_not_found() -> ApiError {
    shared::coded(StatusCode::NOT_FOUND, "chunk.not_found", "分块不存在")
}

fn version_conflict() -> ApiError {
    shared::coded(
        StatusCode::CONFLICT,
        "chunk.version_conflict",
        "分块内容已被修改，请刷新后重试",
    )
}

fn invalid_content(msg: &str) -> ApiError {
    shared::coded(StatusCode::BAD_REQUEST, "chunk.invalid_content", msg)
}

fn validate_content(content: &str) -> Result<(), ApiError> {
    if content.trim().is_empty() {
        return Err(invalid_content("分块内容不能为空"));
    }
    if content.chars().count() > MAX_CHUNK_CHARS {
        return Err(invalid_content("分块内容不能超过 100000 个字符"));
    }
    Ok(())
}

fn chunk_json(row: &Row) -> Value {
    json!({
        "id": hid::enc(shared::row_i64(row, "id")),
        "ordinal": shared::row_i64(row, "ordinal"),
        "content": shared::row_str(row, "content"),
        "heading_path": shared::row_str(row, "heading_path"),
        "token_count": shared::row_i64(row, "token_count"),
        "enabled": shared::row_i64(row, "enabled") != 0,
        "content_hash": shared::row_str(row, "content_hash"),
        "created_at": shared::fmt_dt(shared::row_str(row, "created_at")),
        "updated_at": shared::fmt_dt(shared::row_str(row, "updated_at")),
    })
}

async fn load_chunk(state: &AppState, chunk_id: i64) -> Result<Row, ApiError> {
    let rows = state
        .db
        .query(
            "SELECT * FROM erik_kb_chunk WHERE id = ?",
            &[DbValue::from(chunk_id)],
        )
        .await
        .map_err(ApiError::from)?;
    rows.into_iter().next().ok_or_else(chunk_not_found)
}

/// 分块 + 其所属文档（用于解析组织并校验文档存在）。
async fn load_chunk_doc(state: &AppState, chunk_id: i64) -> Result<(Row, Row), ApiError> {
    let chunk = load_chunk(state, chunk_id).await?;
    let doc = shared::load_doc(state, shared::row_i64(&chunk, "doc_id")).await?;
    Ok((chunk, doc))
}

async fn enqueue_reembed(
    state: &AppState,
    org_id: i64,
    chunk_id: i64,
    content_hash: &str,
) -> Result<(), ApiError> {
    job_queue::enqueue_job(
        state,
        JobKind::ChunkReembed,
        org_id,
        chunk_id,
        json!({"chunk_id": chunk_id}),
        format!("chunk:{chunk_id}:{content_hash}"),
    )
    .await
    .map(|_| ())
}

#[derive(Deserialize)]
pub struct ListChunksQuery {
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub size: Option<u32>,
}

/// 分块列表（成员）：按 ordinal 升序分页，每项带 content_hash（编辑防呆依据）。
pub async fn list_chunks(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(doc_id): AppPath<String>,
    AppQuery(q): AppQuery<ListChunksQuery>,
) -> Result<Json<Value>, ApiError> {
    let doc_id = hid::dec(&doc_id)?;
    let doc = shared::load_doc(&state, doc_id).await?;
    super::require_member(&state, &auth.0, shared::row_i64(&doc, "org_id")).await?;
    let (page, size) = crate::api::page_size(q.page, q.size);
    let offset = ((page - 1) * size) as i64;
    let total_rows = state
        .db
        .query(
            "SELECT COUNT(*) AS c FROM erik_kb_chunk WHERE doc_id = ?",
            &[DbValue::from(doc_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let rows = state
        .db
        .query(
            "SELECT * FROM erik_kb_chunk WHERE doc_id = ? ORDER BY ordinal ASC, id ASC \
             LIMIT ? OFFSET ?",
            &[
                DbValue::from(doc_id),
                DbValue::from(size as i64),
                DbValue::from(offset),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let total = total_rows
        .first()
        .map(|r| shared::row_i64(r, "c"))
        .unwrap_or(0);
    let list: Vec<Value> = rows.iter().map(chunk_json).collect();
    Ok(ok(json!({ "list": list, "total": total })))
}

#[derive(Deserialize)]
pub struct CreateChunkBody {
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub heading_path: Option<String>,
}

/// 新增分块（owner/admin）：插行 → 入队 ChunkReembed。
pub async fn create_chunk(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(doc_id): AppPath<String>,
    AppJson(body): AppJson<CreateChunkBody>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let doc_id = hid::dec(&doc_id)?;
    let doc = shared::load_doc(&state, doc_id).await?;
    let org_id = shared::row_i64(&doc, "org_id");
    let kb_id = shared::row_i64(&doc, "kb_id");
    super::require_admin(&state, &auth.0, org_id).await?;
    validate_content(&body.content)?;
    let heading_path = body.heading_path.unwrap_or_default();
    if heading_path.chars().count() > MAX_HEADING_CHARS {
        return Err(shared::coded(
            StatusCode::BAD_REQUEST,
            "chunk.invalid_heading_path",
            "标题路径不能超过 1024 个字符",
        ));
    }
    let content_hash = shared::md5_hex(&body.content);
    let token_count = estimate_tokens(&body.content) as i32;
    let max_rows = state
        .db
        .query(
            "SELECT COALESCE(MAX(ordinal), -1) AS m FROM erik_kb_chunk WHERE doc_id = ?",
            &[DbValue::from(doc_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let ordinal = max_rows
        .first()
        .map(|r| shared::row_i64(r, "m"))
        .unwrap_or(-1)
        + 1;
    let chunk_id = state.next_id()?;
    let ts = now();
    state
        .db
        .execute(
            "INSERT INTO erik_kb_chunk (id, org_id, kb_id, doc_id, ordinal, content, token_count, \
             heading_path, enabled, content_hash, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?)",
            &[
                DbValue::from(chunk_id),
                DbValue::from(org_id),
                DbValue::from(kb_id),
                DbValue::from(doc_id),
                DbValue::from(ordinal),
                DbValue::from(body.content.as_str()),
                DbValue::from(token_count),
                DbValue::from(heading_path.as_str()),
                DbValue::from(content_hash.as_str()),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    if let Err(e) = enqueue_reembed(&state, org_id, chunk_id, &content_hash).await {
        // 入队失败：尽力删除刚插入的分块行，避免无向量的孤儿分块
        if let Err(de) = state
            .db
            .execute(
                "DELETE FROM erik_kb_chunk WHERE id = ?",
                &[DbValue::from(chunk_id)],
            )
            .await
        {
            tracing::warn!("入队失败后回滚分块 {chunk_id} 失败: {de:?}");
        }
        return Err(e);
    }
    let row = load_chunk(&state, chunk_id).await?;
    Ok(ok(chunk_json(&row)))
}

#[derive(Deserialize)]
pub struct UpdateChunkBody {
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub expected_content_hash: String,
}

/// 编辑分块（owner/admin）：expected_content_hash 不一致 → 409（不写库不入队）；
/// 内容相同 → 200 no-op；否则更新内容/哈希/词数并入队 ChunkReembed。
pub async fn update_chunk(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(chunk_id): AppPath<String>,
    AppJson(body): AppJson<UpdateChunkBody>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let chunk_id = hid::dec(&chunk_id)?;
    let (chunk, doc) = load_chunk_doc(&state, chunk_id).await?;
    let org_id = shared::row_i64(&doc, "org_id");
    super::require_admin(&state, &auth.0, org_id).await?;
    let prev_hash = shared::row_str(&chunk, "content_hash");
    let prev_content = shared::row_str(&chunk, "content").to_string();
    let prev_token_count = shared::row_i64(&chunk, "token_count");
    let prev_updated_at = shared::row_str(&chunk, "updated_at").to_string();
    if body.expected_content_hash != prev_hash {
        return Err(version_conflict());
    }
    validate_content(&body.content)?;
    if body.content == prev_content {
        return Ok(ok(chunk_json(&chunk)));
    }
    let content_hash = shared::md5_hex(&body.content);
    let token_count = estimate_tokens(&body.content) as i32;
    // CAS：SELECT 与 UPDATE 之间若被并发改过，content_hash 不再匹配 → 0 行 → 409
    let affected = state
        .db
        .execute(
            "UPDATE erik_kb_chunk SET content = ?, content_hash = ?, token_count = ?, \
             updated_at = NOW() WHERE id = ? AND content_hash = ?",
            &[
                DbValue::from(body.content.as_str()),
                DbValue::from(content_hash.as_str()),
                DbValue::from(token_count),
                DbValue::from(chunk_id),
                DbValue::from(prev_hash),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    if affected == 0 {
        return Err(version_conflict());
    }
    if let Err(e) = enqueue_reembed(&state, org_id, chunk_id, &content_hash).await {
        // 入队失败：按新哈希 CAS 回滚旧内容/词数/更新时间，避免行与向量不一致
        if let Err(de) = state
            .db
            .execute(
                "UPDATE erik_kb_chunk SET content = ?, content_hash = ?, token_count = ?, updated_at = ? \
                 WHERE id = ? AND content_hash = ?",
                &[
                    DbValue::from(prev_content.as_str()),
                    DbValue::from(prev_hash),
                    DbValue::from(prev_token_count),
                    DbValue::from(prev_updated_at.as_str()),
                    DbValue::from(chunk_id),
                    DbValue::from(content_hash.as_str()),
                ],
            )
            .await
        {
            tracing::warn!("入队失败后回滚分块 {chunk_id} 失败: {de:?}");
        }
        return Err(e);
    }
    let row = load_chunk(&state, chunk_id).await?;
    Ok(ok(chunk_json(&row)))
}

#[derive(Deserialize)]
pub struct SetEnabledBody {
    /// 接口层统一用布尔（请求与响应一致），库内落 0/1；必填，缺字段 400。
    pub enabled: bool,
}

/// 启停分块（owner/admin）：先同步 Qdrant payload，成功后再改 `kb_chunk.enabled`；
/// Qdrant 失败 → 500 且行不变。
pub async fn set_chunk_enabled(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(chunk_id): AppPath<String>,
    AppJson(body): AppJson<SetEnabledBody>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let chunk_id = hid::dec(&chunk_id)?;
    let (chunk, doc) = load_chunk_doc(&state, chunk_id).await?;
    let org_id = shared::row_i64(&doc, "org_id");
    super::require_admin(&state, &auth.0, org_id).await?;
    let kb_row = shared::load_kb(&state, shared::row_i64(&chunk, "kb_id")).await?;
    let model_id = shared::row_i64(&kb_row, "embedding_model_id");
    // 集合不存在（从未建索引）视作无点可更新，继续改 kb_chunk.enabled
    match state
        .qdrant
        .set_chunk_enabled(model_id, chunk_id, body.enabled)
        .await
    {
        Ok(()) | Err(IndexError::Status(404, _)) => {}
        Err(e) => {
            return Err(shared::coded(
                StatusCode::INTERNAL_SERVER_ERROR,
                "common.dependency_unavailable",
                &format!("更新向量索引失败: {e}"),
            ));
        }
    }
    let enabled = if body.enabled { 1i64 } else { 0 };
    state
        .db
        .execute(
            "UPDATE erik_kb_chunk SET enabled = ?, updated_at = NOW() WHERE id = ?",
            &[DbValue::from(enabled), DbValue::from(chunk_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let row = load_chunk(&state, chunk_id).await?;
    Ok(ok(chunk_json(&row)))
}

/// 删除分块（owner/admin）：先删 Qdrant 点（失败 → 500 且不删行），再删行并尽力清 emb 缓存。
pub async fn delete_chunk(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(chunk_id): AppPath<String>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let chunk_id = hid::dec(&chunk_id)?;
    let (chunk, doc) = load_chunk_doc(&state, chunk_id).await?;
    let org_id = shared::row_i64(&doc, "org_id");
    super::require_admin(&state, &auth.0, org_id).await?;
    let kb_id = shared::row_i64(&chunk, "kb_id");
    let doc_id = shared::row_i64(&chunk, "doc_id");
    let kb_row = shared::load_kb(&state, kb_id).await?;
    let model_id = shared::row_i64(&kb_row, "embedding_model_id");
    let content_hash = shared::row_str(&chunk, "content_hash").to_string();
    let filter = SearchFilter {
        org_id,
        kb_ids: vec![kb_id],
        doc_id: Some(doc_id),
        chunk_id: Some(chunk_id),
        enabled_only: false,
    };
    shared::delete_points(&state, model_id, &filter).await?;
    state
        .db
        .execute(
            "DELETE FROM erik_kb_chunk WHERE id = ?",
            &[DbValue::from(chunk_id)],
        )
        .await
        .map_err(ApiError::from)?;
    shared::delete_emb_cache(&state, model_id, &[content_hash]).await;
    Ok(ok(Value::Null))
}

#[derive(Deserialize)]
pub struct RetrieveTestBody {
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub top_k: Option<usize>,
    #[serde(default)]
    pub config_override: Option<Value>,
}

/// 检索测试（成员）：组织默认检索配置 ← config_override / top_k ← 校验 → 混合检索。
pub async fn retrieve_test(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(kb_id): AppPath<String>,
    AppJson(body): AppJson<RetrieveTestBody>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_retrieve(auth.user_id).await?;
    let kb_id = hid::dec(&kb_id)?;
    let kb_row = shared::load_kb(&state, kb_id).await?;
    let org_id = shared::row_i64(&kb_row, "org_id");
    super::require_member(&state, &auth.0, org_id).await?;
    if body.query.trim().is_empty() {
        return Err(shared::coded(
            StatusCode::BAD_REQUEST,
            "retrieval.invalid_query",
            "查询内容不能为空",
        ));
    }
    crate::api::check_len("query", body.query.trim(), MAX_RETRIEVE_QUERY_CHARS)?;
    let org = Org::query()
        .filter_eq("id", org_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::NotFound)?;
    let base = RetrievalConfig::from_json_or_default(&org.default_retrieval_config);
    let mut patch: Map<String, Value> = match body.config_override {
        None => Map::new(),
        Some(Value::Object(m)) => m,
        Some(_) => {
            return Err(shared::coded(
                StatusCode::BAD_REQUEST,
                "retrieval.invalid_config",
                "检索配置覆盖必须为对象",
            ));
        }
    };
    if let Some(top_k) = body.top_k {
        patch.insert("top_k".to_string(), Value::from(top_k));
    }
    let cfg = base.overlay(&Value::Object(patch));
    cfg.validate()
        .map_err(|e| shared::coded(StatusCode::BAD_REQUEST, "retrieval.invalid_config", &e))?;
    if cfg.top_k > MAX_RETRIEVE_TOP_K {
        return Err(shared::coded(
            StatusCode::BAD_REQUEST,
            "retrieval.invalid_config",
            "top_k 不能超过 100",
        ));
    }
    let kb = KnowledgeBase::query()
        .filter_eq("id", kb_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(shared::kb_not_found)?;
    let (results, timings) =
        crate::retrieval::hybrid_search_kb(&state, &kb, &body.query, &cfg).await?;
    let list: Vec<Value> = results
        .into_iter()
        .map(|r| {
            json!({
                "chunk_id": hid::enc(r.chunk_id),
                "doc_id": hid::enc(r.doc_id),
                "doc_title": r.doc_title,
                "content": r.content,
                "heading_path": r.heading_path,
                "score": r.score,
            })
        })
        .collect();
    Ok(ok(json!({ "results": list, "timings": timings })))
}
