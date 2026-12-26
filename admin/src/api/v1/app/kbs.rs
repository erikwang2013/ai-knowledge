//! 平台知识库接口：列表 / 创建 / 详情 / 更新 / 配置变更（含重建确认）/ 删除 / 重建。

use super::kb_shared as shared;
use crate::app_auth::AppAuth;
use crate::error::{ApiError, AppJson, AppPath, AppQuery, ok};
use crate::hid;
use crate::state::AppState;
use crate::util::now;
use ai_index::qdrant::SearchFilter;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use bee_orm::Value as DbValue;
use serde::Deserialize;
use serde_json::{Map, Value, json};

#[derive(Deserialize)]
pub struct CreateKbBody {
    #[serde(default, deserialize_with = "hid::de_id")]
    pub org_id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "hid::de_id")]
    pub embedding_model_id: i64,
    #[serde(default)]
    pub chunk_config: Option<Map<String, Value>>,
}

#[derive(Deserialize)]
pub struct UpdateKbBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateConfigBody {
    #[serde(default, deserialize_with = "hid::de_opt_id")]
    pub embedding_model_id: Option<i64>,
    #[serde(default)]
    pub chunk_config: Option<Map<String, Value>>,
    #[serde(default)]
    pub confirm_reindex: Option<bool>,
}

#[derive(Deserialize)]
pub struct DeleteKbBody {
    #[serde(default)]
    pub confirm_name: String,
}

#[derive(Deserialize)]
pub struct OrgQuery {
    #[serde(default, deserialize_with = "hid::de_id")]
    pub org_id: i64,
}

fn invalid_kb_name() -> ApiError {
    shared::invalid_chunk_config("知识库名称不能为空且不能超过 255 个字符")
}

async fn count_ready_docs(state: &AppState, org_id: i64, kb_id: i64) -> Result<i64, ApiError> {
    let rows = state
        .db
        .query(
            "SELECT COUNT(*) AS c FROM erik_kb_document WHERE org_id = ? AND kb_id = ? AND status = 3",
            &[DbValue::from(org_id), DbValue::from(kb_id)],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(rows.first().map(|r| shared::row_i64(r, "c")).unwrap_or(0))
}

async fn count_chunks(state: &AppState, org_id: i64, kb_id: i64) -> Result<i64, ApiError> {
    let rows = state
        .db
        .query(
            "SELECT COUNT(*) AS c FROM erik_kb_chunk WHERE org_id = ? AND kb_id = ?",
            &[DbValue::from(org_id), DbValue::from(kb_id)],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(rows.first().map(|r| shared::row_i64(r, "c")).unwrap_or(0))
}

/// 组织内知识库列表。
pub async fn list_kbs(
    State(state): State<AppState>,
    auth: AppAuth,
    AppQuery(q): AppQuery<OrgQuery>,
) -> Result<Json<Value>, ApiError> {
    if q.org_id <= 0 {
        return Err(ApiError::BadRequest(hid::INVALID_ID.into()));
    }
    super::require_member(&state, &auth.0, q.org_id).await?;
    let rows = state
        .db
        .query(
            "SELECT * FROM erik_knowledge_base WHERE org_id = ? ORDER BY id ASC",
            &[DbValue::from(q.org_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let list: Vec<Value> = rows.iter().map(shared::kb_json).collect();
    Ok(ok(list))
}

/// 创建知识库（owner/admin）。
pub async fn create_kb(
    State(state): State<AppState>,
    auth: AppAuth,
    AppJson(body): AppJson<CreateKbBody>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    if body.org_id <= 0 {
        return Err(ApiError::BadRequest(hid::INVALID_ID.into()));
    }
    super::require_admin(&state, &auth.0, body.org_id).await?;
    let name = body.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 255 {
        return Err(invalid_kb_name());
    }
    shared::validate_embedding_model(&state, body.embedding_model_id).await?;
    let base = shared::default_chunk_config(&state);
    let cfg = shared::merge_chunk_config(&base, body.chunk_config.as_ref())?;
    let cfg_json = shared::serialize_chunk_config(&cfg)?;

    let kb_id = state.next_id()?;
    let ts = now();
    state
        .db
        .execute(
            "INSERT INTO erik_knowledge_base (id, org_id, name, description, embedding_model_id, \
             chunk_config, status, created_by, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, 1, ?, ?, ?)",
            &[
                DbValue::from(kb_id),
                DbValue::from(body.org_id),
                DbValue::from(name),
                DbValue::from(body.description.unwrap_or_default()),
                DbValue::from(body.embedding_model_id),
                DbValue::from(cfg_json),
                DbValue::from(auth.0.user_id),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let row = shared::load_kb(&state, kb_id).await?;
    Ok(ok(shared::kb_json(&row)))
}

/// 知识库详情（成员）。
pub async fn get_kb(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(kb_id): AppPath<String>,
) -> Result<Json<Value>, ApiError> {
    let kb_id = hid::dec(&kb_id)?;
    let row = shared::load_kb(&state, kb_id).await?;
    super::require_member(&state, &auth.0, shared::row_i64(&row, "org_id")).await?;
    Ok(ok(shared::kb_json(&row)))
}

/// 更新知识库名称 / 描述（owner/admin）。
pub async fn update_kb(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(kb_id): AppPath<String>,
    AppJson(body): AppJson<UpdateKbBody>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let kb_id = hid::dec(&kb_id)?;
    let row = shared::load_kb(&state, kb_id).await?;
    super::require_admin(&state, &auth.0, shared::row_i64(&row, "org_id")).await?;
    let name = match body.name {
        Some(n) => {
            let n = n.trim().to_string();
            if n.is_empty() || n.chars().count() > 255 {
                return Err(invalid_kb_name());
            }
            n
        }
        None => shared::row_str(&row, "name").to_string(),
    };
    let description = body
        .description
        .unwrap_or_else(|| shared::row_str(&row, "description").to_string());
    state
        .db
        .execute(
            "UPDATE erik_knowledge_base SET name = ?, description = ?, updated_at = NOW() WHERE id = ?",
            &[
                DbValue::from(name),
                DbValue::from(description),
                DbValue::from(kb_id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let row = shared::load_kb(&state, kb_id).await?;
    Ok(ok(shared::kb_json(&row)))
}

/// 修改知识库配置：有效变更未带 `confirm_reindex=true` 时 409 返回重建预览；
/// 确认后先在旧嵌入模型 collection 删该 KB 的点，再更新配置并重建 ready 文档。
pub async fn update_kb_config(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(kb_id): AppPath<String>,
    AppJson(body): AppJson<UpdateConfigBody>,
) -> Result<Response, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let kb_id = hid::dec(&kb_id)?;
    let row = shared::load_kb(&state, kb_id).await?;
    let org_id = shared::row_i64(&row, "org_id");
    super::require_admin(&state, &auth.0, org_id).await?;

    let old_model = shared::row_i64(&row, "embedding_model_id");
    let (new_model, embedding_changed) = match body.embedding_model_id {
        Some(id) => {
            shared::validate_embedding_model(&state, id).await?;
            (id, id != old_model)
        }
        None => (old_model, false),
    };
    let base_cfg = shared::stored_chunk_config(&state, &row);
    let new_cfg = match &body.chunk_config {
        Some(patch) => shared::merge_chunk_config(&base_cfg, Some(patch))?,
        None => base_cfg.clone(),
    };
    let chunk_changed = new_cfg != base_cfg;
    if !embedding_changed && !chunk_changed {
        return Ok(ok(json!({ "queued": 0 })).into_response());
    }
    if body.confirm_reindex != Some(true) {
        let ready_docs = count_ready_docs(&state, org_id, kb_id).await?;
        let total_chunks = count_chunks(&state, org_id, kb_id).await?;
        let payload = json!({
            "code": 409,
            "msg": "变更嵌入模型或分块配置需要确认重建索引",
            "err": "kb.reindex_confirm_required",
            "data": {
                "ready_docs": ready_docs,
                "total_chunks": total_chunks,
                "embedding_model_changed": embedding_changed,
                "chunk_config_changed": chunk_changed,
            },
        });
        return Ok((StatusCode::CONFLICT, Json(payload)).into_response());
    }

    if embedding_changed {
        let filter = SearchFilter {
            org_id,
            kb_ids: vec![kb_id],
            doc_id: None,
            chunk_id: None,
            enabled_only: false,
        };
        shared::delete_points(&state, old_model, &filter).await?;
    }
    let cfg_json = shared::serialize_chunk_config(&new_cfg)?;
    state
        .db
        .execute(
            "UPDATE erik_knowledge_base SET embedding_model_id = ?, chunk_config = ?, updated_at = NOW() \
             WHERE id = ?",
            &[
                DbValue::from(new_model),
                DbValue::from(cfg_json),
                DbValue::from(kb_id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let queued = shared::reindex_ready_docs(&state, org_id, kb_id).await?;
    Ok(ok(json!({ "queued": queued })).into_response())
}

/// 删除知识库：先删 Qdrant 点，再清 Redis emb 缓存，事务删行，最后按引用计数清共享对象。
pub async fn delete_kb(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(kb_id): AppPath<String>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let kb_id = hid::dec(&kb_id)?;
    let kb_row = shared::load_kb(&state, kb_id).await?;
    let org_id = shared::row_i64(&kb_row, "org_id");
    super::require_admin(&state, &auth.0, org_id).await?;
    let kb_name = shared::row_str(&kb_row, "name").to_string();
    let confirm = serde_json::from_slice::<DeleteKbBody>(&body)
        .map(|b| b.confirm_name)
        .unwrap_or_default();
    if confirm != kb_name {
        return Err(shared::confirm_mismatch());
    }
    let model_id = shared::row_i64(&kb_row, "embedding_model_id");

    let doc_rows = state
        .db
        .query(
            "SELECT id, content_md5, source_key FROM erik_kb_document WHERE org_id = ? AND kb_id = ?",
            &[DbValue::from(org_id), DbValue::from(kb_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let chunk_rows = state
        .db
        .query(
            "SELECT content_hash FROM erik_kb_chunk WHERE org_id = ? AND kb_id = ?",
            &[DbValue::from(org_id), DbValue::from(kb_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let hashes: Vec<String> = chunk_rows
        .iter()
        .map(|r| shared::row_str(r, "content_hash").to_string())
        .collect();

    // Qdrant 失败直接 500，不动 DB / Redis；404 集合不存在按无点处理
    let filter = SearchFilter {
        org_id,
        kb_ids: vec![kb_id],
        doc_id: None,
        chunk_id: None,
        enabled_only: false,
    };
    shared::delete_points(&state, model_id, &filter).await?;
    shared::delete_emb_cache(&state, model_id, &hashes).await;

    // 删行前统计共享引用
    let mut distinct_md5: Vec<String> = Vec::new();
    let mut distinct_keys: Vec<String> = Vec::new();
    for r in &doc_rows {
        let md5 = shared::row_str(r, "content_md5").to_string();
        if !md5.is_empty() && !distinct_md5.contains(&md5) {
            distinct_md5.push(md5);
        }
        let key = shared::row_str(r, "source_key").to_string();
        if !key.is_empty() && !distinct_keys.contains(&key) {
            distinct_keys.push(key);
        }
    }
    let mut parse_md5s: Vec<String> = Vec::new();
    let mut parsed_keys: Vec<String> = Vec::new();
    for md5 in &distinct_md5 {
        let others = state
            .db
            .query(
                "SELECT COUNT(*) AS c FROM erik_kb_document \
                 WHERE org_id = ? AND content_md5 = ? AND kb_id <> ?",
                &[
                    DbValue::from(org_id),
                    DbValue::from(md5.as_str()),
                    DbValue::from(kb_id),
                ],
            )
            .await
            .map_err(ApiError::from)?;
        if others.first().map(|r| shared::row_i64(r, "c")).unwrap_or(0) == 0 {
            let pc = state
                .db
                .query(
                    "SELECT parsed_object_key FROM erik_parse_cache WHERE org_id = ? AND content_md5 = ?",
                    &[DbValue::from(org_id), DbValue::from(md5.as_str())],
                )
                .await
                .map_err(ApiError::from)?;
            if let Some(p) = pc.first() {
                let pk = shared::row_str(p, "parsed_object_key").to_string();
                if !pk.is_empty() {
                    parsed_keys.push(pk);
                }
                parse_md5s.push(md5.clone());
            }
        }
    }
    let mut raw_keys: Vec<String> = Vec::new();
    for key in &distinct_keys {
        // 上传资源（kb/...）是无组织共享命名空间，source_key 引用计数必须全局；
        // raw/... 键本身含 org_id，全局查也不会命中别的组织。
        let others = state
            .db
            .query(
                "SELECT COUNT(*) AS c FROM erik_kb_document WHERE source_key = ? AND kb_id <> ?",
                &[DbValue::from(key.as_str()), DbValue::from(kb_id)],
            )
            .await
            .map_err(ApiError::from)?;
        if others.first().map(|r| shared::row_i64(r, "c")).unwrap_or(0) == 0 {
            raw_keys.push(key.clone());
        }
    }

    let mut conn = state.db.get().await.map_err(ApiError::from)?;
    conn.begin().await.map_err(ApiError::from)?;
    let result: Result<(), ApiError> = async {
        conn.execute(
            "DELETE FROM erik_kb_chunk WHERE org_id = ? AND kb_id = ?",
            &[DbValue::from(org_id), DbValue::from(kb_id)],
        )
        .await?;
        conn.execute(
            "DELETE FROM erik_kb_document WHERE org_id = ? AND kb_id = ?",
            &[DbValue::from(org_id), DbValue::from(kb_id)],
        )
        .await?;
        conn.execute(
            "DELETE FROM erik_knowledge_base WHERE id = ? AND org_id = ?",
            &[DbValue::from(kb_id), DbValue::from(org_id)],
        )
        .await?;
        for md5 in &parse_md5s {
            conn.execute(
                "DELETE FROM erik_parse_cache WHERE org_id = ? AND content_md5 = ?",
                &[DbValue::from(org_id), DbValue::from(md5.as_str())],
            )
            .await?;
        }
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

    for key in &raw_keys {
        shared::delete_object_warn(&state, key).await;
    }
    for pk in &parsed_keys {
        shared::delete_parsed_if_unreferenced(&state, pk).await;
    }
    Ok(ok(Value::Null))
}

/// 重建知识库内全部 ready 文档（owner/admin）。
pub async fn reindex_kb(
    State(state): State<AppState>,
    auth: AppAuth,
    AppPath(kb_id): AppPath<String>,
) -> Result<Json<Value>, ApiError> {
    state.app_rates.check_write(auth.user_id).await?;
    let kb_id = hid::dec(&kb_id)?;
    let row = shared::load_kb(&state, kb_id).await?;
    let org_id = shared::row_i64(&row, "org_id");
    super::require_admin(&state, &auth.0, org_id).await?;
    let queued = shared::reindex_ready_docs(&state, org_id, kb_id).await?;
    Ok(ok(json!({ "queued": queued })))
}
