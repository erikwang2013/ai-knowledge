//! 知识库 / 文档接口共用的错误码、行映射、分块配置合并与删除补偿辅助。

use crate::error::ApiError;
use crate::hid;
use crate::job_queue;
use crate::state::AppState;
use ai_core::chunk::{ChunkConfig, ChunkStrategy};
use ai_index::error::IndexError;
use ai_index::qdrant::SearchFilter;
use ai_worker::queue::JobKind;
use axum::http::StatusCode;
use bee_orm::Row;
use bee_orm::Value as DbValue;
use serde_json::{Map, Value, json};

pub(crate) fn coded(status: StatusCode, err: &'static str, msg: &str) -> ApiError {
    ApiError::Coded {
        status,
        err,
        msg: msg.into(),
        args: Value::Null,
    }
}

pub(crate) fn kb_not_found() -> ApiError {
    coded(StatusCode::NOT_FOUND, "kb.not_found", "知识库不存在")
}

pub(crate) fn doc_not_found() -> ApiError {
    coded(StatusCode::NOT_FOUND, "doc.not_found", "文档不存在")
}

pub(crate) fn embedding_model_invalid() -> ApiError {
    coded(
        StatusCode::BAD_REQUEST,
        "kb.embedding_model_invalid",
        "嵌入模型不存在或不可用",
    )
}

pub(crate) fn invalid_chunk_config(msg: impl Into<String>) -> ApiError {
    ApiError::Coded {
        status: StatusCode::BAD_REQUEST,
        err: "kb.invalid_chunk_config",
        msg: msg.into(),
        args: Value::Null,
    }
}

pub(crate) fn duplicate_document() -> ApiError {
    coded(
        StatusCode::CONFLICT,
        "kb.duplicate_document",
        "知识库中已存在相同内容的文档",
    )
}

pub(crate) fn confirm_mismatch() -> ApiError {
    coded(
        StatusCode::BAD_REQUEST,
        "kb.confirm_mismatch",
        "确认名称与知识库名称不一致",
    )
}

pub(crate) fn doc_not_ready() -> ApiError {
    coded(
        StatusCode::BAD_REQUEST,
        "doc.not_ready",
        "只有失败状态的文档可以重试",
    )
}

pub(crate) fn unsupported_type() -> ApiError {
    coded(
        StatusCode::BAD_REQUEST,
        "doc.unsupported_type",
        "不支持的文档类型",
    )
}

pub(crate) fn row_str<'a>(row: &'a Row, key: &str) -> &'a str {
    row.get(key).and_then(|v| v.as_str()).unwrap_or("")
}

pub(crate) fn row_i64(row: &Row, key: &str) -> i64 {
    row.get(key).and_then(|v| v.as_i64()).unwrap_or(0)
}

pub(crate) fn fmt_dt(raw: &str) -> String {
    for f in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(raw, f) {
            return dt.format("%Y-%m-%d %H:%M:%S").to_string();
        }
    }
    raw.chars().take(19).collect()
}

pub(crate) fn kb_json(row: &Row) -> Value {
    let cfg: Value =
        serde_json::from_str(row_str(row, "chunk_config")).unwrap_or_else(|_| json!({}));
    json!({
        "id": hid::enc(row_i64(row, "id")),
        "org_id": hid::enc(row_i64(row, "org_id")),
        "name": row_str(row, "name"),
        "description": row_str(row, "description"),
        "embedding_model_id": hid::enc(row_i64(row, "embedding_model_id")),
        "chunk_config": cfg,
        "status": row_i64(row, "status"),
        "created_by": hid::enc(row_i64(row, "created_by")),
        "created_at": fmt_dt(row_str(row, "created_at")),
        "updated_at": fmt_dt(row_str(row, "updated_at")),
    })
}

pub(crate) fn doc_json(row: &Row) -> Value {
    json!({
        "id": hid::enc(row_i64(row, "id")),
        "org_id": hid::enc(row_i64(row, "org_id")),
        "kb_id": hid::enc(row_i64(row, "kb_id")),
        "title": row_str(row, "title"),
        "source_type": row_str(row, "source_type"),
        "source_key": row_str(row, "source_key"),
        "source_uri": row_str(row, "source_uri"),
        "content_md5": row_str(row, "content_md5"),
        "mime": row_str(row, "mime"),
        "size": row_i64(row, "size"),
        "status": row_i64(row, "status"),
        "error": row_str(row, "error"),
        "chunk_count": row_i64(row, "chunk_count"),
        "token_count": row_i64(row, "token_count"),
        "version": row_i64(row, "version"),
        "created_by": hid::enc(row_i64(row, "created_by")),
        "created_at": fmt_dt(row_str(row, "created_at")),
        "updated_at": fmt_dt(row_str(row, "updated_at")),
    })
}

pub(crate) async fn load_kb(state: &AppState, kb_id: i64) -> Result<Row, ApiError> {
    let rows = state
        .db
        .query(
            "SELECT * FROM erik_knowledge_base WHERE id = ?",
            &[DbValue::from(kb_id)],
        )
        .await
        .map_err(ApiError::from)?;
    rows.into_iter().next().ok_or_else(kb_not_found)
}

pub(crate) async fn load_doc(state: &AppState, doc_id: i64) -> Result<Row, ApiError> {
    let rows = state
        .db
        .query(
            "SELECT * FROM erik_kb_document WHERE id = ?",
            &[DbValue::from(doc_id)],
        )
        .await
        .map_err(ApiError::from)?;
    rows.into_iter().next().ok_or_else(doc_not_found)
}

pub(crate) fn default_chunk_config(state: &AppState) -> ChunkConfig {
    let r = state.cfg.rag();
    ChunkConfig {
        target_tokens: r.chunk_target_tokens,
        overlap_tokens: r.chunk_overlap_tokens,
        min_tokens: r.chunk_min_tokens,
        max_tokens: r.chunk_max_tokens,
        strategy: ChunkStrategy::Structural,
    }
}

fn overlay_chunk_config(
    base: &ChunkConfig,
    patch: Option<&Map<String, Value>>,
) -> Result<Value, ApiError> {
    let mut obj = serde_json::to_value(base)
        .map_err(|e| ApiError::internal(format!("序列化分块配置失败: {e}")))?
        .as_object()
        .cloned()
        .unwrap_or_default();
    if let Some(p) = patch {
        for (k, v) in p {
            obj.insert(k.clone(), v.clone());
        }
    }
    Ok(Value::Object(obj))
}

/// 合并分块配置：`base` ← 本次请求的局部覆盖，再按 [`ChunkConfig::validate`] 校验。
pub(crate) fn merge_chunk_config(
    base: &ChunkConfig,
    patch: Option<&Map<String, Value>>,
) -> Result<ChunkConfig, ApiError> {
    let v = overlay_chunk_config(base, patch)?;
    let cfg: ChunkConfig = serde_json::from_value(v)
        .map_err(|e| invalid_chunk_config(format!("分块配置格式错误: {e}")))?;
    cfg.validate().map_err(invalid_chunk_config)?;
    Ok(cfg)
}

/// 库里存的 chunk_config（残缺/非法时回落到默认值，再叠加已存字段）。
pub(crate) fn stored_chunk_config(state: &AppState, row: &Row) -> ChunkConfig {
    let base = default_chunk_config(state);
    let stored = serde_json::from_str::<Value>(row_str(row, "chunk_config")).ok();
    overlay_chunk_config(&base, stored.as_ref().and_then(|v| v.as_object()))
        .ok()
        .and_then(|v| serde_json::from_value::<ChunkConfig>(v).ok())
        .unwrap_or(base)
}

pub(crate) fn serialize_chunk_config(cfg: &ChunkConfig) -> Result<String, ApiError> {
    serde_json::to_string(cfg).map_err(|e| ApiError::internal(format!("序列化分块配置失败: {e}")))
}

pub(crate) async fn validate_embedding_model(
    state: &AppState,
    model_id: i64,
) -> Result<(), ApiError> {
    if model_id <= 0 {
        return Err(embedding_model_invalid());
    }
    let rows = state
        .db
        .query(
            "SELECT id FROM erik_llm_model WHERE id = ? AND kind = 'embedding' AND enabled = 1",
            &[DbValue::from(model_id)],
        )
        .await
        .map_err(ApiError::from)?;
    if rows.is_empty() {
        return Err(embedding_model_invalid());
    }
    Ok(())
}

/// 删除 Qdrant 点位；集合不存在（从未建索引）视作无点可删。
pub(crate) async fn delete_points(
    state: &AppState,
    model_id: i64,
    filter: &SearchFilter,
) -> Result<(), ApiError> {
    match state.qdrant.delete_points(model_id, filter).await {
        Ok(()) => Ok(()),
        Err(IndexError::Status(404, _)) => Ok(()),
        Err(e) => Err(ApiError::internal(format!("删除向量索引失败: {e}"))),
    }
}

/// 尽力删除 emb 缓存 keys，失败只告警不阻断主流程。
/// 缓存键包含模型 context_length（与 worker 写入口径一致），需先查模型配置。
pub(crate) async fn delete_emb_cache(state: &AppState, model_id: i64, hashes: &[String]) {
    if hashes.is_empty() {
        return;
    }
    let context_length = match state
        .db
        .query(
            "SELECT context_length FROM erik_llm_model WHERE id = ?",
            &[DbValue::from(model_id)],
        )
        .await
    {
        Ok(rows) => rows
            .first()
            .map(|r| row_i64(r, "context_length"))
            .unwrap_or(0),
        Err(e) => {
            tracing::warn!("查询模型 {model_id} context_length 失败，跳过 emb 缓存清理: {e:?}");
            return;
        }
    };
    let prefix = state.cfg.redis_key_prefix();
    let keys: Vec<String> = hashes
        .iter()
        .map(|h| format!("{prefix}emb:{model_id}:{context_length}:{h}"))
        .collect();
    let res: Result<i64, ApiError> = async {
        let mut conn = state.redis().await?;
        redis::cmd("DEL")
            .arg(&keys)
            .query_async(&mut conn)
            .await
            .map_err(|e| ApiError::internal(format!("redis DEL 失败: {e}")))
    }
    .await;
    if let Err(e) = res {
        tracing::warn!("删除 emb 缓存失败（继续）: {e:?}");
    }
}

pub(crate) async fn delete_object_warn(state: &AppState, key: &str) {
    if key.is_empty() {
        return;
    }
    if let Err(e) = state.storage.delete(key).await {
        tracing::warn!("删除对象 {key} 失败（继续）: {e}");
    }
}

/// 删行提交后按 parse_cache 引用计数删 parsed 对象；查询失败仅告警跳过（孤儿由清理任务兜底）。
pub(crate) async fn delete_parsed_if_unreferenced(state: &AppState, key: &str) {
    match state
        .db
        .query(
            "SELECT COUNT(*) AS c FROM erik_parse_cache WHERE parsed_object_key = ?",
            &[DbValue::from(key)],
        )
        .await
    {
        Ok(refs) if refs.first().map(|r| row_i64(r, "c")).unwrap_or(0) == 0 => {
            delete_object_warn(state, key).await;
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("查询 parsed 对象 {key} 引用失败，跳过删除: {e:?}"),
    }
}

/// 入队失败时把文档置为失败态（4），供 retry 重新入队。
pub(crate) async fn mark_doc_failed(state: &AppState, doc_id: i64) {
    if let Err(e) = state
        .db
        .execute(
            "UPDATE erik_kb_document SET status = 4, error = ?, updated_at = NOW() WHERE id = ?",
            &[DbValue::from("任务入队失败"), DbValue::from(doc_id)],
        )
        .await
    {
        tracing::warn!("文档 {doc_id} 置失败态失败: {e:?}");
    }
}

pub(crate) fn md5_hex(s: &str) -> String {
    use md5::{Digest, Md5};
    format!("{:x}", Md5::digest(s.as_bytes()))
}

pub(crate) fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// 把所有 ready(3) 文档置 pending（version+1）并逐个入队 Reindex；返回成功入队数。
/// 入队失败的文档按版本守卫置 failed（4，可 retry 重新入队）。
pub(crate) async fn reindex_ready_docs(
    state: &AppState,
    org_id: i64,
    kb_id: i64,
) -> Result<u64, ApiError> {
    let rows = state
        .db
        .query(
            "SELECT id, version FROM erik_kb_document WHERE org_id = ? AND kb_id = ? AND status = 3 \
             ORDER BY id ASC",
            &[DbValue::from(org_id), DbValue::from(kb_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let mut queued = 0u64;
    for row in &rows {
        let doc_id = row_i64(row, "id");
        let new_version = row_i64(row, "version") + 1;
        state
            .db
            .execute(
                "UPDATE erik_kb_document SET version = ?, status = 0, error = '', updated_at = NOW() \
                 WHERE id = ?",
                &[DbValue::from(new_version), DbValue::from(doc_id)],
            )
            .await
            .map_err(ApiError::from)?;
        match job_queue::enqueue_job(
            state,
            JobKind::Reindex,
            org_id,
            doc_id,
            json!({"doc_id": doc_id, "version": new_version}),
            format!("doc:{doc_id}:v{new_version}"),
        )
        .await
        {
            Ok(_) => queued += 1,
            Err(e) => {
                tracing::warn!("文档 {doc_id} 重建任务入队失败: {e:?}");
                if let Err(me) = state
                    .db
                    .execute(
                        "UPDATE erik_kb_document SET status = 4, error = ?, updated_at = NOW() \
                         WHERE id = ? AND version = ?",
                        &[
                            DbValue::from("任务入队失败"),
                            DbValue::from(doc_id),
                            DbValue::from(new_version),
                        ],
                    )
                    .await
                {
                    tracing::warn!("文档 {doc_id} 入队失败后置失败态失败: {me:?}");
                }
            }
        }
    }
    Ok(queued)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_chunk_config_overlays_patch_and_validates() {
        let base = ChunkConfig::default();
        let patch =
            serde_json::from_value::<Map<String, Value>>(json!({"target_tokens": 300})).unwrap();
        let merged = merge_chunk_config(&base, Some(&patch)).unwrap();
        assert_eq!(merged.target_tokens, 300);
        assert_eq!(merged.min_tokens, base.min_tokens);
        assert_eq!(merged.strategy, base.strategy);

        let bad =
            serde_json::from_value::<Map<String, Value>>(json!({"overlap_tokens": 300})).unwrap();
        let err = merge_chunk_config(
            &ChunkConfig {
                target_tokens: 300,
                ..base.clone()
            },
            Some(&bad),
        );
        assert!(matches!(
            err,
            Err(ApiError::Coded {
                err: "kb.invalid_chunk_config",
                ..
            })
        ));
    }

    #[test]
    fn fmt_dt_normalizes_mysql_and_timestamp_forms() {
        assert_eq!(fmt_dt("2026-01-02T03:04:05.123456"), "2026-01-02 03:04:05");
        assert_eq!(fmt_dt("2026-01-02 03:04:05"), "2026-01-02 03:04:05");
    }
}
