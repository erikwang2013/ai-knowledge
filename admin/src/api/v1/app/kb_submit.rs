//! 文档提交的 `file` / `url` 分支：校验入参、落对象 / parse_cache、插 kb_document、入队 Ingest，
//! 以及失败时的引用计数补偿（只删确认无人引用的对象）。

use crate::app_auth::AppUser;
use crate::error::{ApiError, ok};
use crate::job_queue;
use crate::state::AppState;
use crate::url_fetch::{self, UrlFetchError};
use crate::util::now;
use ai_worker::queue::JobKind;
use axum::Json;
use axum::http::StatusCode;
use bee_orm::Value as DbValue;
use serde::Deserialize;
use serde_json::{Value, json};

use super::kb_shared as shared;
use super::upload::{KB_EXTS, KB_GROUP};

/// 文件提交里的 `upload` 对象：`size` / `content_hash` 等客户端自报值一律忽略，服务端重算。
#[derive(Deserialize)]
pub struct UploadRef {
    #[serde(default)]
    pub resource_key: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub mime: String,
}

pub async fn submit_file(
    state: &AppState,
    user: &AppUser,
    kb_id: i64,
    org_id: i64,
    upload: Option<UploadRef>,
) -> Result<Json<Value>, ApiError> {
    let upload = upload.ok_or_else(|| ApiError::BadRequest("缺少上传文件信息 upload".into()))?;
    let filename = upload.filename.trim().to_string();
    if filename.is_empty() {
        return Err(ApiError::BadRequest("文件名不能为空".into()));
    }
    crate::api::check_len("filename", &filename, 512)?;
    let sp = aetherupload::SavedPath::decode(upload.resource_key.trim())
        .map_err(|_| ApiError::BadRequest("上传资源标识非法".into()))?;
    if sp.group != KB_GROUP {
        return Err(ApiError::BadRequest("上传资源不属于知识库分组".into()));
    }
    // 纵深防御：上传口已按扩展名拦过，这里对回传的 resource_name 再核一次白名单
    if !KB_EXTS.contains(&aetherupload::util::extension_of(&sp.resource_name).as_str()) {
        return Err(shared::unsupported_type());
    }
    // 插件落盘路径 `{storage_dir}/{group}/{subdir}/{name}`；对象存储键是相对 storage_dir 的 `kb/{subdir}/{name}`
    let storage_key = format!("kb/{}/{}", sp.group_sub_dir, sp.resource_name);
    let bytes = state
        .storage
        .get(&storage_key)
        .await
        .map_err(|_| ApiError::BadRequest("上传的文件不存在或已失效，请重新上传".into()))?;
    if bytes.is_empty() {
        return Err(ApiError::BadRequest("上传的文件为空".into()));
    }
    let md5 = md5_bytes(&bytes);
    let saved = aetherupload::SavedPath::encode(&sp.group, &sp.group_sub_dir, &sp.resource_name);
    if has_duplicate(state, kb_id, &md5).await? {
        cleanup_upload(state, &storage_key, &md5, &saved).await;
        return Err(shared::duplicate_document());
    }
    let mime_raw = upload.mime.trim();
    let mime = if mime_raw.is_empty() {
        "application/octet-stream"
    } else {
        mime_raw
    };
    crate::api::check_len("mime", mime, 128)?;

    let doc_id = state.next_id()?;
    let ts = now();
    let insert = state
        .db
        .execute(
            "INSERT INTO erik_kb_document (id, org_id, kb_id, title, source_type, source_key, \
             source_uri, content_md5, mime, size, status, error, chunk_count, token_count, \
             version, created_by, created_at, updated_at) \
             VALUES (?, ?, ?, ?, 'file', ?, '', ?, ?, ?, 0, '', 0, 0, 1, ?, ?, ?)",
            &[
                DbValue::from(doc_id),
                DbValue::from(org_id),
                DbValue::from(kb_id),
                DbValue::from(filename.as_str()),
                DbValue::from(storage_key.as_str()),
                DbValue::from(md5.as_str()),
                DbValue::from(mime),
                DbValue::from(bytes.len() as i64),
                DbValue::from(user.user_id),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await;
    if let Err(e) = insert {
        cleanup_upload(state, &storage_key, &md5, &saved).await;
        return Err(ApiError::from(e));
    }
    if let Err(e) = job_queue::enqueue_job(
        state,
        JobKind::Ingest,
        org_id,
        doc_id,
        json!({"doc_id": doc_id}),
        format!("doc:{doc_id}:v1"),
    )
    .await
    {
        shared::mark_doc_failed(state, doc_id).await;
        cleanup_upload(state, &storage_key, &md5, &saved).await;
        return Err(e);
    }
    let row = shared::load_doc(state, doc_id).await?;
    Ok(ok(shared::doc_json(&row)))
}

pub async fn submit_url(
    state: &AppState,
    user: &AppUser,
    kb_id: i64,
    org_id: i64,
    url: Option<String>,
) -> Result<Json<Value>, ApiError> {
    let url = url.unwrap_or_default().trim().to_string();
    if url.is_empty() {
        return Err(ApiError::BadRequest("URL 不能为空".into()));
    }
    crate::api::check_len("url", &url, 1024)?;
    let page = url_fetch::fetch_page(&url, state.cfg.rag().allow_loopback_fetch)
        .await
        .map_err(url_fetch_error)?;
    let md5 = shared::md5_hex(&page.markdown);
    // 重复闸在写 parse_cache / parsed 对象之前：重复提交不留孤儿
    if has_duplicate(state, kb_id, &md5).await? {
        return Err(shared::duplicate_document());
    }
    let pc_id = state.next_id()?;
    let doc_id = state.next_id()?;
    let ts = now();
    let parsed_key = format!("parsed/{org_id}/{md5}.md");
    state
        .storage
        .put(&parsed_key, page.markdown.as_bytes())
        .await
        .map_err(|e| ApiError::internal(format!("写入解析对象失败: {e}")))?;
    if let Err(e) = state
        .db
        .execute(
            "INSERT INTO erik_parse_cache (id, org_id, content_md5, parsed_object_key, status, \
             parser_version, error, created_at, updated_at) \
             VALUES (?, ?, ?, ?, 1, 1, '', NOW(), NOW()) \
             ON DUPLICATE KEY UPDATE parsed_object_key = VALUES(parsed_object_key), status = 1, \
             parser_version = 1, error = '', updated_at = NOW()",
            &[
                DbValue::from(pc_id),
                DbValue::from(org_id),
                DbValue::from(md5.as_str()),
                DbValue::from(parsed_key.as_str()),
            ],
        )
        .await
    {
        cleanup_parsed(state, org_id, &md5, &parsed_key).await;
        return Err(ApiError::from(e));
    }
    let title = page
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| shared::truncate_chars(t, 128))
        .unwrap_or_else(|| shared::truncate_chars(&url, 128));
    let insert = state
        .db
        .execute(
            "INSERT INTO erik_kb_document (id, org_id, kb_id, title, source_type, source_key, \
             source_uri, content_md5, mime, size, status, error, chunk_count, token_count, \
             version, created_by, created_at, updated_at) \
             VALUES (?, ?, ?, ?, 'url', '', ?, ?, 'text/markdown', ?, 0, '', 0, 0, 1, ?, ?, ?)",
            &[
                DbValue::from(doc_id),
                DbValue::from(org_id),
                DbValue::from(kb_id),
                DbValue::from(title.as_str()),
                DbValue::from(page.final_url.as_str()),
                DbValue::from(md5.as_str()),
                DbValue::from(page.markdown.len() as i64),
                DbValue::from(user.user_id),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await;
    if let Err(e) = insert {
        cleanup_parsed(state, org_id, &md5, &parsed_key).await;
        return Err(ApiError::from(e));
    }
    if let Err(e) = job_queue::enqueue_job(
        state,
        JobKind::Ingest,
        org_id,
        doc_id,
        json!({"doc_id": doc_id}),
        format!("doc:{doc_id}:v1"),
    )
    .await
    {
        shared::mark_doc_failed(state, doc_id).await;
        cleanup_parsed(state, org_id, &md5, &parsed_key).await;
        return Err(e);
    }
    let row = shared::load_doc(state, doc_id).await?;
    Ok(ok(shared::doc_json(&row)))
}

async fn has_duplicate(state: &AppState, kb_id: i64, md5: &str) -> Result<bool, ApiError> {
    let rows = state
        .db
        .query(
            "SELECT COUNT(*) AS c FROM erik_kb_document WHERE kb_id = ? AND content_md5 = ?",
            &[DbValue::from(kb_id), DbValue::from(md5)],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(rows.first().map(|r| shared::row_i64(r, "c")).unwrap_or(0) > 0)
}

fn md5_bytes(bytes: &[u8]) -> String {
    use md5::{Digest, Md5};
    format!("{:x}", Md5::digest(bytes))
}

fn url_fetch_error(e: UrlFetchError) -> ApiError {
    match e {
        UrlFetchError::Blocked(m) => shared::coded(StatusCode::BAD_REQUEST, "doc.url_blocked", &m),
        UrlFetchError::FetchFailed(m) => {
            shared::coded(StatusCode::BAD_REQUEST, "doc.url_fetch_failed", &m)
        }
        UrlFetchError::TooLarge => shared::coded(
            StatusCode::BAD_REQUEST,
            "doc.unsupported_type",
            "网页内容过大",
        ),
        UrlFetchError::UnsupportedType => shared::coded(
            StatusCode::BAD_REQUEST,
            "doc.unsupported_type",
            "不支持的网页内容类型",
        ),
    }
}

/// 上传资源补偿：上传命名空间 `{storage_dir}/kb/...` 无组织（不同组织同内容同月共用同一文件），
/// 引用计数必须全局、不带 org 过滤，否则会误删别的组织仍在引用的文件。
/// 没有任何 kb_document 引用相同 source_key 或 content_md5 才删
/// （重复内容可能被别的文档引用；入队失败时文档行已存在，保留资源供 retry）。
async fn cleanup_upload(state: &AppState, storage_key: &str, md5: &str, saved_path: &str) {
    let refs = state
        .db
        .query(
            "SELECT COUNT(*) AS c FROM erik_kb_document WHERE source_key = ? OR content_md5 = ?",
            &[DbValue::from(storage_key), DbValue::from(md5)],
        )
        .await;
    match refs {
        Ok(rows) if rows.first().map(|r| shared::row_i64(r, "c")).unwrap_or(0) == 0 => {
            if !state.kb_aether.delete_resource(saved_path) {
                tracing::debug!("删除上传资源 {saved_path} 文件未成功（可能已删或路径非法）");
            }
            if !state.kb_aether.delete_instant_path(saved_path) {
                tracing::warn!("清理上传资源 {saved_path} 秒传索引未成功");
            }
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("查询上传资源引用失败，跳过删除 {storage_key}: {e:?}"),
    }
}

/// URL 解析产物补偿：同组织内没有 kb_document 引用该 content_md5 才删 parse_cache 行与 parsed 对象。
async fn cleanup_parsed(state: &AppState, org_id: i64, md5: &str, parsed_key: &str) {
    let refs = state
        .db
        .query(
            "SELECT COUNT(*) AS c FROM erik_kb_document WHERE org_id = ? AND content_md5 = ?",
            &[DbValue::from(org_id), DbValue::from(md5)],
        )
        .await;
    match refs {
        Ok(rows) if rows.first().map(|r| shared::row_i64(r, "c")).unwrap_or(0) == 0 => {
            if let Err(e) = state
                .db
                .execute(
                    "DELETE FROM erik_parse_cache \
                     WHERE org_id = ? AND content_md5 = ? AND parsed_object_key = ?",
                    &[
                        DbValue::from(org_id),
                        DbValue::from(md5),
                        DbValue::from(parsed_key),
                    ],
                )
                .await
            {
                tracing::warn!("删除 parse_cache ({org_id}, {md5}) 失败（继续）: {e:?}");
            }
            shared::delete_parsed_if_unreferenced(state, parsed_key).await;
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("查询 parsed 对象引用失败，跳过清理 {parsed_key}: {e:?}"),
    }
}
