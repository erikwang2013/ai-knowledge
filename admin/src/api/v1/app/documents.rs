//! 平台知识库文档接口：QA / 笔记提交、列表、详情、删除、重试与重建。

use super::kb_shared as shared;
use crate::app_auth::AppAuth;
use crate::error::{ApiError, AppJson, AppPath, AppQuery, ok};
use crate::hid;
use crate::job_queue;
use crate::state::AppState;
use crate::util::now;
use ai_index::qdrant::SearchFilter;
use ai_worker::queue::JobKind;
use axum::Json;
use axum::extract::State;
use bee_orm::Value as DbValue;
use serde::Deserialize;
use serde_json::{Value, json};

/// QA / 笔记提交内容长度上限（字符数，与 `api::check_len` 同口径）。
const MAX_QA_QUESTION_CHARS: usize = 2_000;
const MAX_QA_ANSWER_CHARS: usize = 20_000;
const MAX_NOTE_CONTENT_CHARS: usize = 100_000;

#[derive(Deserialize)]
pub struct SubmitDocumentBody {
    #[serde(default)]
    pub source_type: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub question: Option<String>,
    #[serde(default)]
    pub answer: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub upload: Option<super::kb_submit::UploadRef>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Deserialize)]
pub struct ListDocumentsQuery {
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub size: Option<u32>,
    #[serde(default)]
    pub status: Option<i32>,
}

/// 提交 QA / 笔记文档（成员）：对象落盘 → 插库 → Ingest 入队；入队失败置 failed 等重试。
pub async fn submit_document(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(kb_id): AppPath<String>,
    AppJson(body): AppJson<SubmitDocumentBody>,
) -> Result<Json<Value>, ApiError> {
    let f = &state.cfg.features;
    crate::feature::ensure(
        f.platform_document_submit_enabled,
        "platform_document_submit_enabled",
    )?;
    crate::feature::ensure(f.platform_kb_write_enabled, "platform_kb_write_enabled")?;
    match body.source_type.as_str() {
        "file" => crate::feature::ensure(
            f.platform_file_upload_enabled,
            "platform_file_upload_enabled",
        )?,
        "url" => {
            crate::feature::ensure(f.platform_url_submit_enabled, "platform_url_submit_enabled")?
        }
        "qa" | "note" => crate::feature::ensure(
            f.platform_qa_note_submit_enabled,
            "platform_qa_note_submit_enabled",
        )?,
        _ => {}
    }
    state.app_rates.check_write(auth.user_id).await?;
    let kb_id = hid::dec(&kb_id)?;
    let kb_row = shared::load_kb(&state, kb_id).await?;
    let org_id = shared::row_i64(&kb_row, "org_id");
    super::require_member(&state, &auth.0, org_id).await?;

    if body.source_type == "file" {
        return super::kb_submit::submit_file(&state, &auth.0, kb_id, org_id, body.upload).await;
    }
    if body.source_type == "url" {
        return super::kb_submit::submit_url(&state, &auth.0, kb_id, org_id, body.url).await;
    }

    let (title, source_type, bytes, md5, mime): (String, &str, Vec<u8>, String, &str) =
        match body.source_type.as_str() {
            "qa" => {
                let question = body.question.unwrap_or_default();
                let answer = body.answer.unwrap_or_default();
                crate::api::check_len("question", &question, MAX_QA_QUESTION_CHARS)?;
                crate::api::check_len("answer", &answer, MAX_QA_ANSWER_CHARS)?;
                if question.trim().is_empty() || answer.trim().is_empty() {
                    return Err(ApiError::BadRequest("问题和答案不能为空".into()));
                }
                let md5 = shared::md5_hex(&format!("{question}\n{answer}"));
                let bytes = serde_json::to_vec(&json!({"question": &question, "answer": &answer}))
                    .map_err(|e| ApiError::internal(format!("序列化 QA 内容失败: {e}")))?;
                (
                    shared::truncate_chars(&question, 128),
                    "qa",
                    bytes,
                    md5,
                    "application/json",
                )
            }
            "note" => {
                let content = body.content.unwrap_or_default();
                crate::api::check_len("content", &content, MAX_NOTE_CONTENT_CHARS)?;
                if content.trim().is_empty() {
                    return Err(ApiError::BadRequest("笔记内容不能为空".into()));
                }
                let title = match body
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(t) => shared::truncate_chars(t, 128),
                    None => content
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty())
                        .map(|l| shared::truncate_chars(l, 128))
                        .unwrap_or_else(|| "未命名笔记".to_string()),
                };
                let md5 = shared::md5_hex(&content);
                (
                    title,
                    "note",
                    content.into_bytes(),
                    md5,
                    "text/plain; charset=utf-8",
                )
            }
            _ => return Err(shared::unsupported_type()),
        };

    let dup = state
        .db
        .query(
            "SELECT COUNT(*) AS c FROM erik_kb_document WHERE kb_id = ? AND content_md5 = ?",
            &[DbValue::from(kb_id), DbValue::from(md5.as_str())],
        )
        .await
        .map_err(ApiError::from)?;
    if dup.first().map(|r| shared::row_i64(r, "c")).unwrap_or(0) > 0 {
        return Err(shared::duplicate_document());
    }

    let source_key = if source_type == "qa" {
        format!("raw/{org_id}/{md5}.json")
    } else {
        format!("raw/{org_id}/{md5}.txt")
    };
    state
        .storage
        .put(&source_key, &bytes)
        .await
        .map_err(|e| ApiError::internal(format!("写入对象存储失败: {e}")))?;

    let doc_id = state.next_id()?;
    let ts = now();
    let insert = state
        .db
        .execute(
            "INSERT INTO erik_kb_document (id, org_id, kb_id, title, source_type, source_key, \
             source_uri, content_md5, mime, size, status, error, chunk_count, token_count, \
             version, created_by, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, '', ?, ?, ?, 0, '', 0, 0, 1, ?, ?, ?)",
            &[
                DbValue::from(doc_id),
                DbValue::from(org_id),
                DbValue::from(kb_id),
                DbValue::from(title),
                DbValue::from(source_type),
                DbValue::from(source_key.as_str()),
                DbValue::from(md5.as_str()),
                DbValue::from(mime),
                DbValue::from(bytes.len() as i64),
                DbValue::from(auth.0.user_id),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await;
    if let Err(e) = insert {
        // 插库失败补偿：只有没有任何 kb_document 引用该 source_key 才删对象，避免误删共享对象
        match state
            .db
            .query(
                "SELECT COUNT(*) AS c FROM erik_kb_document WHERE source_key = ?",
                &[DbValue::from(source_key.as_str())],
            )
            .await
        {
            Ok(rows) if rows.first().map(|r| shared::row_i64(r, "c")).unwrap_or(0) == 0 => {
                shared::delete_object_warn(&state, &source_key).await;
            }
            Ok(_) => {}
            Err(qe) => {
                tracing::warn!("插库失败后查询对象引用失败，跳过删除 {source_key}: {qe:?}");
            }
        }
        return Err(ApiError::from(e));
    }
    if let Err(e) = job_queue::enqueue_job(
        &state,
        JobKind::Ingest,
        org_id,
        doc_id,
        json!({"doc_id": doc_id}),
        format!("doc:{doc_id}:v1"),
    )
    .await
    {
        // 对象仍被 kb_document.source_key 引用，保留；文档置失败供 retry
        shared::mark_doc_failed(&state, doc_id).await;
        return Err(e);
    }
    let row = shared::load_doc(&state, doc_id).await?;
    Ok(ok(shared::doc_json(&row)))
}

/// 文档列表（成员）：分页 + 状态过滤，按 id 倒序。
pub async fn list_documents(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(kb_id): AppPath<String>,
    AppQuery(q): AppQuery<ListDocumentsQuery>,
) -> Result<Json<Value>, ApiError> {
    let kb_id = hid::dec(&kb_id)?;
    let kb_row = shared::load_kb(&state, kb_id).await?;
    super::require_member(&state, &auth.0, shared::row_i64(&kb_row, "org_id")).await?;
    let (page, size) = crate::api::page_size(q.page, q.size);
    let offset = ((page - 1) * size) as i64;
    let (count_sql, list_sql) = if q.status.is_some() {
        (
            "SELECT COUNT(*) AS c FROM erik_kb_document WHERE kb_id = ? AND status = ?",
            "SELECT * FROM erik_kb_document WHERE kb_id = ? AND status = ? \
             ORDER BY id DESC LIMIT ? OFFSET ?",
        )
    } else {
        (
            "SELECT COUNT(*) AS c FROM erik_kb_document WHERE kb_id = ?",
            "SELECT * FROM erik_kb_document WHERE kb_id = ? ORDER BY id DESC LIMIT ? OFFSET ?",
        )
    };
    let mut count_binds = vec![DbValue::from(kb_id)];
    let mut list_binds = vec![DbValue::from(kb_id)];
    if let Some(status) = q.status {
        count_binds.push(DbValue::from(status));
        list_binds.push(DbValue::from(status));
    }
    list_binds.push(DbValue::from(size as i64));
    list_binds.push(DbValue::from(offset));
    let total_rows = state
        .db
        .query(count_sql, &count_binds)
        .await
        .map_err(ApiError::from)?;
    let rows = state
        .db
        .query(list_sql, &list_binds)
        .await
        .map_err(ApiError::from)?;
    let total = total_rows
        .first()
        .map(|r| shared::row_i64(r, "c"))
        .unwrap_or(0);
    let list: Vec<Value> = rows.iter().map(shared::doc_json).collect();
    Ok(ok(json!({ "list": list, "total": total })))
}

/// 文档详情（成员）。
pub async fn get_document(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(doc_id): AppPath<String>,
) -> Result<Json<Value>, ApiError> {
    let doc_id = hid::dec(&doc_id)?;
    let row = shared::load_doc(&state, doc_id).await?;
    super::require_member(&state, &auth.0, shared::row_i64(&row, "org_id")).await?;
    Ok(ok(shared::doc_json(&row)))
}

/// 删除文档（owner/admin）：Qdrant 点 → Redis emb 缓存 → 事务删行 → 按引用计数清对象/parse_cache。
pub async fn delete_document(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(doc_id): AppPath<String>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let doc_id = hid::dec(&doc_id)?;
    let doc = shared::load_doc(&state, doc_id).await?;
    let org_id = shared::row_i64(&doc, "org_id");
    super::require_admin(&state, &auth.0, org_id).await?;
    let kb_id = shared::row_i64(&doc, "kb_id");
    let kb_row = shared::load_kb(&state, kb_id).await?;
    let model_id = shared::row_i64(&kb_row, "embedding_model_id");
    let content_md5 = shared::row_str(&doc, "content_md5").to_string();
    let source_key = shared::row_str(&doc, "source_key").to_string();

    let chunk_rows = state
        .db
        .query(
            "SELECT content_hash FROM erik_kb_chunk WHERE org_id = ? AND doc_id = ?",
            &[DbValue::from(org_id), DbValue::from(doc_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let hashes: Vec<String> = chunk_rows
        .iter()
        .map(|r| shared::row_str(r, "content_hash").to_string())
        .collect();

    let filter = SearchFilter {
        org_id,
        kb_ids: vec![kb_id],
        doc_id: Some(doc_id),
        chunk_id: None,
        enabled_only: false,
    };
    shared::delete_points(&state, model_id, &filter).await?;
    shared::delete_emb_cache(&state, model_id, &hashes).await;

    let other_md5 = state
        .db
        .query(
            "SELECT COUNT(*) AS c FROM erik_kb_document \
             WHERE org_id = ? AND content_md5 = ? AND id <> ?",
            &[
                DbValue::from(org_id),
                DbValue::from(content_md5.as_str()),
                DbValue::from(doc_id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let remove_parse_cache = other_md5
        .first()
        .map(|r| shared::row_i64(r, "c"))
        .unwrap_or(0)
        == 0;
    let parsed_key = if remove_parse_cache {
        let pc = state
            .db
            .query(
                "SELECT parsed_object_key FROM erik_parse_cache WHERE org_id = ? AND content_md5 = ?",
                &[DbValue::from(org_id), DbValue::from(content_md5.as_str())],
            )
            .await
            .map_err(ApiError::from)?;
        pc.first()
            .map(|r| shared::row_str(r, "parsed_object_key").to_string())
            .filter(|k| !k.is_empty())
    } else {
        None
    };
    // 上传资源（kb/...）是无组织共享命名空间：别的组织可能引用同一文件，计数必须全局
    let other_key = state
        .db
        .query(
            "SELECT COUNT(*) AS c FROM erik_kb_document WHERE source_key = ? AND id <> ?",
            &[DbValue::from(source_key.as_str()), DbValue::from(doc_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let remove_raw = !source_key.is_empty()
        && other_key
            .first()
            .map(|r| shared::row_i64(r, "c"))
            .unwrap_or(0)
            == 0;

    let mut conn = state.db.get().await.map_err(ApiError::from)?;
    conn.begin().await.map_err(ApiError::from)?;
    let result: Result<(), ApiError> = async {
        conn.execute(
            "DELETE FROM erik_kb_chunk WHERE org_id = ? AND doc_id = ?",
            &[DbValue::from(org_id), DbValue::from(doc_id)],
        )
        .await?;
        if remove_parse_cache {
            conn.execute(
                "DELETE FROM erik_parse_cache WHERE org_id = ? AND content_md5 = ?",
                &[DbValue::from(org_id), DbValue::from(content_md5.as_str())],
            )
            .await?;
        }
        conn.execute(
            "DELETE FROM erik_kb_document WHERE id = ? AND org_id = ?",
            &[DbValue::from(doc_id), DbValue::from(org_id)],
        )
        .await?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => conn.commit().await.map_err(ApiError::from)?,
        Err(e) => {
            let _ = conn.rollback().await;
            return Err(e);
        }
    }
    drop(conn);

    if remove_raw {
        shared::delete_object_warn(&state, &source_key).await;
    }
    if let Some(pk) = parsed_key {
        shared::delete_parsed_if_unreferenced(&state, &pk).await;
    }
    Ok(ok(Value::Null))
}

/// 重试失败文档（owner/admin）：仅 status=4；沿用最近一次任务类型/版本，清旧失败任务后重新入队。
pub async fn retry_document(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(doc_id): AppPath<String>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let doc_id = hid::dec(&doc_id)?;
    let doc = shared::load_doc(&state, doc_id).await?;
    let org_id = shared::row_i64(&doc, "org_id");
    super::require_admin(&state, &auth.0, org_id).await?;
    if shared::row_i64(&doc, "status") != 4 {
        return Err(shared::doc_not_ready());
    }
    let version = shared::row_i64(&doc, "version");
    let latest = state
        .db
        .query(
            "SELECT kind FROM erik_kb_job WHERE ref_id = ? AND kind IN ('ingest', 'reindex') \
             ORDER BY id DESC LIMIT 1",
            &[DbValue::from(doc_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let kind = if latest
        .first()
        .is_some_and(|r| shared::row_str(r, "kind") == "reindex")
    {
        JobKind::Reindex
    } else {
        JobKind::Ingest
    };
    state
        .db
        .execute(
            "UPDATE erik_kb_document SET status = 0, error = '', updated_at = NOW() WHERE id = ?",
            &[DbValue::from(doc_id)],
        )
        .await
        .map_err(ApiError::from)?;
    state
        .db
        .execute(
            "DELETE FROM erik_kb_job WHERE ref_id = ? AND org_id = ? AND status = 3 \
             AND kind IN ('ingest', 'reindex')",
            &[DbValue::from(doc_id), DbValue::from(org_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let payload = if kind == JobKind::Reindex {
        json!({"doc_id": doc_id, "version": version})
    } else {
        json!({"doc_id": doc_id})
    };
    if let Err(e) = job_queue::enqueue_job(
        &state,
        kind,
        org_id,
        doc_id,
        payload,
        format!("doc:{doc_id}:v{version}"),
    )
    .await
    {
        shared::mark_doc_failed(&state, doc_id).await;
        return Err(e);
    }
    let row = shared::load_doc(&state, doc_id).await?;
    Ok(ok(shared::doc_json(&row)))
}

/// 重建单个文档（owner/admin）：version+1、置 pending、入队 Reindex。
pub async fn reindex_document(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(doc_id): AppPath<String>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let doc_id = hid::dec(&doc_id)?;
    let doc = shared::load_doc(&state, doc_id).await?;
    let org_id = shared::row_i64(&doc, "org_id");
    super::require_admin(&state, &auth.0, org_id).await?;
    let version = shared::row_i64(&doc, "version") + 1;
    state
        .db
        .execute(
            "UPDATE erik_kb_document SET version = ?, status = 0, error = '', updated_at = NOW() \
             WHERE id = ?",
            &[DbValue::from(version), DbValue::from(doc_id)],
        )
        .await
        .map_err(ApiError::from)?;
    if let Err(e) = job_queue::enqueue_job(
        &state,
        JobKind::Reindex,
        org_id,
        doc_id,
        json!({"doc_id": doc_id, "version": version}),
        format!("doc:{doc_id}:v{version}"),
    )
    .await
    {
        shared::mark_doc_failed(&state, doc_id).await;
        return Err(e);
    }
    let row = shared::load_doc(&state, doc_id).await?;
    Ok(ok(shared::doc_json(&row)))
}
