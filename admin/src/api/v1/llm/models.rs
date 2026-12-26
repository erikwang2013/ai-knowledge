//! 模型管理接口：列表、增删改、连通性测试与引用保护。

use super::{
    coded, coded_args, fmt_dt, load_model, load_provider, parse_model_kind, row_i64, row_str,
};
use crate::audit::{AuditDetail, Diff};
use crate::auth::Auth;
use crate::error::{ApiError, AppJson, AppPath, AppQuery, ok};
use crate::hid;
use crate::state::AppState;
use crate::util::now;
use ai_store::models::LlmModel;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use bee_orm::Value as DbValue;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Default)]
pub struct ModelListQuery {
    #[serde(default, deserialize_with = "hid::de_opt_id")]
    pub provider_id: Option<i64>,
    pub kind: Option<String>,
    pub keyword: Option<String>,
}

#[derive(Deserialize)]
pub struct ModelBody {
    #[serde(default, deserialize_with = "hid::de_opt_id")]
    pub provider_id: Option<i64>,
    #[serde(default)]
    pub model_name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub dimension: Option<i32>,
    #[serde(default)]
    pub context_length: Option<i32>,
    #[serde(default)]
    pub max_output: Option<i32>,
    #[serde(default)]
    pub is_default: Option<i8>,
    #[serde(default)]
    pub enabled: Option<i8>,
}

struct ModelInput {
    provider_id: i64,
    model_name: String,
    kind: String,
    dimension: i32,
    context_length: i32,
    max_output: i32,
    is_default: i8,
    enabled: i8,
}

#[derive(Default)]
struct ModelRefs {
    kb: i64,
    org: i64,
}

impl ModelRefs {
    fn total(&self) -> i64 {
        self.kb + self.org
    }
}

fn model_in_use(refs: &ModelRefs) -> ApiError {
    coded_args(
        StatusCode::CONFLICT,
        "llm.model_in_use",
        &format!(
            "模型正被使用（知识库 {} 个、组织 {} 个），不能停用、删除或修改关键字段",
            refs.kb, refs.org
        ),
        json!({ "kb_count": refs.kb, "org_count": refs.org }),
    )
}

fn normalize_model(
    body: &ModelBody,
    old: Option<&LlmModel>,
    provider_kind: &str,
) -> Result<ModelInput, ApiError> {
    let model_name = body.model_name.trim().to_string();
    if model_name.is_empty() {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.model_name_required",
            "模型名称不能为空",
        ));
    }
    if model_name.chars().count() > 255 {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.model_name_too_long",
            "模型名称最长 255 个字符",
        ));
    }
    let kind = body.kind.trim().to_ascii_lowercase();
    if kind.is_empty() {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.invalid_model_kind",
            "模型类型只能是 chat / embedding / rerank",
        ));
    }
    parse_model_kind(&kind)?;
    if provider_kind == "anthropic" && kind != "chat" {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.kind_unsupported",
            "anthropic 供应商仅支持 chat 模型",
        ));
    }
    let raw_dim = body
        .dimension
        .unwrap_or_else(|| old.map(|m| m.dimension).unwrap_or(0));
    let dimension = if kind == "embedding" {
        if !(1..=8192).contains(&raw_dim) {
            return Err(coded(
                StatusCode::BAD_REQUEST,
                "llm.invalid_dimension",
                "嵌入模型维度需在 1-8192 之间",
            ));
        }
        raw_dim
    } else {
        0
    };
    let context_length = body
        .context_length
        .unwrap_or_else(|| old.map(|m| m.context_length).unwrap_or(0));
    let max_output = body
        .max_output
        .unwrap_or_else(|| old.map(|m| m.max_output).unwrap_or(0));
    if !(0..=100_000_000).contains(&context_length) || !(0..=100_000_000).contains(&max_output) {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.invalid_meta",
            "上下文长度 / 最大输出需为非负整数（不超过 100000000）",
        ));
    }
    let is_default = body
        .is_default
        .unwrap_or_else(|| old.map(|m| m.is_default).unwrap_or(0));
    let enabled = body
        .enabled
        .unwrap_or_else(|| old.map(|m| m.enabled).unwrap_or(1));
    if !matches!(is_default, 0 | 1) || !matches!(enabled, 0 | 1) {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.invalid_flag",
            "默认 / 启用标记只能是 0 或 1",
        ));
    }
    Ok(ModelInput {
        provider_id: old.map(|m| m.provider_id).unwrap_or(0),
        model_name,
        kind,
        dimension,
        context_length,
        max_output,
        is_default,
        enabled,
    })
}

async fn model_refs(state: &AppState, model_id: i64) -> Result<ModelRefs, ApiError> {
    let rows = state
        .db
        .query(
            "SELECT \
               (SELECT COUNT(*) FROM erik_knowledge_base WHERE embedding_model_id = ?) AS kb_count, \
               (SELECT COUNT(*) FROM erik_org WHERE default_chat_model_id = ?) AS org_count",
            &[DbValue::from(model_id), DbValue::from(model_id)],
        )
        .await
        .map_err(ApiError::from)?;
    let row = rows.first();
    Ok(ModelRefs {
        kb: row.map(|r| row_i64(r, "kb_count")).unwrap_or(0),
        org: row.map(|r| row_i64(r, "org_count")).unwrap_or(0),
    })
}

fn model_json(m: &LlmModel, provider_name: &str, refs: &ModelRefs) -> Value {
    json!({
        "id": hid::enc(m.id),
        "provider_id": hid::enc(m.provider_id),
        "provider_name": provider_name,
        "model_name": m.model_name,
        "kind": m.kind,
        "dimension": m.dimension,
        "context_length": m.context_length,
        "max_output": m.max_output,
        "is_default": m.is_default,
        "enabled": m.enabled,
        "kb_count": refs.kb,
        "org_count": refs.org,
        "created_at": m.created_at.format("%Y-%m-%d %H:%M:%S").to_string(),
        "updated_at": m.updated_at.format("%Y-%m-%d %H:%M:%S").to_string(),
    })
}

fn row_model_json(r: &bee_orm::Row) -> Value {
    json!({
        "id": hid::enc(row_i64(r, "id")),
        "provider_id": hid::enc(row_i64(r, "provider_id")),
        "provider_name": row_str(r, "provider_name"),
        "model_name": row_str(r, "model_name"),
        "kind": row_str(r, "kind"),
        "dimension": row_i64(r, "dimension"),
        "context_length": row_i64(r, "context_length"),
        "max_output": row_i64(r, "max_output"),
        "is_default": row_i64(r, "is_default"),
        "enabled": row_i64(r, "enabled"),
        "kb_count": row_i64(r, "kb_count"),
        "org_count": row_i64(r, "org_count"),
        "created_at": fmt_dt(row_str(r, "created_at")),
        "updated_at": fmt_dt(row_str(r, "updated_at")),
    })
}

#[apidoc::title("模型列表")]
#[apidoc::desc("支持按 provider_id / kind / keyword 过滤；每行带知识库与组织引用计数")]
#[apidoc::url("/api/v1/llm-models")]
#[apidoc::method("GET")]
#[apidoc::tag("模型管理")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::query(name = "provider_id", ty = "string", desc = "按供应商过滤（hashid）")]
#[apidoc::query(name = "kind", ty = "string", desc = "chat / embedding / rerank")]
#[apidoc::query(name = "keyword", ty = "string", desc = "按模型名称模糊匹配")]
#[apidoc::response_status("200")]
pub async fn list_models(
    State(state): State<AppState>,
    auth: Auth,
    AppQuery(q): AppQuery<ModelListQuery>,
) -> Result<Json<Value>, ApiError> {
    auth.require("kb:model:list")?;
    let mut sql = String::from(
        "SELECT m.id, m.provider_id, p.name AS provider_name, m.model_name, m.kind, m.dimension, \
         m.context_length, m.max_output, m.is_default, m.enabled, m.created_at, m.updated_at, \
         (SELECT COUNT(*) FROM erik_knowledge_base k WHERE k.embedding_model_id = m.id) AS kb_count, \
         (SELECT COUNT(*) FROM erik_org o WHERE o.default_chat_model_id = m.id) AS org_count \
         FROM erik_llm_model m LEFT JOIN erik_llm_provider p ON p.id = m.provider_id WHERE 1 = 1",
    );
    let mut params: Vec<DbValue> = Vec::new();
    if let Some(pid) = q.provider_id {
        sql.push_str(" AND m.provider_id = ?");
        params.push(DbValue::from(pid));
    }
    if let Some(kind) = q
        .kind
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
    {
        sql.push_str(" AND m.kind = ?");
        params.push(DbValue::from(kind));
    }
    if let Some(kw) = q
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        sql.push_str(" AND m.model_name LIKE ?");
        params.push(DbValue::from(format!("%{kw}%")));
    }
    sql.push_str(" ORDER BY m.id ASC");
    let rows = state
        .db
        .query(&sql, &params)
        .await
        .map_err(ApiError::from)?;
    let list: Vec<Value> = rows.iter().map(row_model_json).collect();
    let total = list.len();
    Ok(ok(json!({ "list": list, "total": total })))
}

#[apidoc::title("新增模型")]
#[apidoc::desc("校验供应商/类型/维度；is_default=1 会清除同类型其他默认")]
#[apidoc::url("/api/v1/llm-models")]
#[apidoc::method("POST")]
#[apidoc::tag("模型管理")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("403")]
pub async fn create_model(
    State(state): State<AppState>,
    auth: Auth,
    AppJson(body): AppJson<ModelBody>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:model:add")?;
    let provider_id = match body.provider_id {
        Some(id) if id > 0 => id,
        _ => {
            return Err(coded(
                StatusCode::BAD_REQUEST,
                "llm.provider_required",
                "请选择模型供应商",
            ));
        }
    };
    let provider = load_provider(&state, provider_id).await?;
    let mut input = normalize_model(&body, None, &provider.kind)?;
    input.provider_id = provider_id;
    let id = state.next_id()?;
    let ts = now();
    state
        .db
        .execute(
            "INSERT INTO erik_llm_model (id, provider_id, model_name, kind, dimension, context_length, max_output, is_default, enabled, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            &[
                DbValue::from(id),
                DbValue::from(input.provider_id),
                DbValue::from(input.model_name.clone()),
                DbValue::from(input.kind.clone()),
                DbValue::from(input.dimension),
                DbValue::from(input.context_length),
                DbValue::from(input.max_output),
                DbValue::from(input.is_default),
                DbValue::from(input.enabled),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    if input.is_default == 1 {
        state
            .db
            .execute(
                "UPDATE erik_llm_model SET is_default = 0 WHERE kind = ? AND id <> ?",
                &[DbValue::from(input.kind.clone()), DbValue::from(id)],
            )
            .await
            .map_err(ApiError::from)?;
    }
    let m = load_model(&state, id).await?;
    let refs = ModelRefs::default();
    let changes = Diff::default()
        .field("provider", "", provider.name.clone())
        .field("model_name", "", input.model_name)
        .field("kind", "", input.kind)
        .field("dimension", 0i64, input.dimension as i64)
        .field("context_length", 0i64, input.context_length as i64)
        .field("max_output", 0i64, input.max_output as i64)
        .field("is_default", 0i64, input.is_default as i64)
        .field("enabled", 0i64, input.enabled as i64)
        .done();
    Ok((changes, ok(model_json(&m, &provider.name, &refs))))
}

#[apidoc::title("编辑模型")]
#[apidoc::desc("被知识库/组织引用时不可停用、删除、改供应商/名称/类型/维度；改维度前需清空旧向量")]
#[apidoc::url("/api/v1/llm-models/{id}")]
#[apidoc::method("PUT")]
#[apidoc::tag("模型管理")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::route_param(name = "id", ty = "string", required, desc = "模型对外 id")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("404")]
#[apidoc::response_status("409")]
pub async fn update_model(
    State(state): State<AppState>,
    auth: Auth,
    AppPath(id): AppPath<String>,
    AppJson(body): AppJson<ModelBody>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:model:edit")?;
    let id = hid::dec(&id)?;
    let old = load_model(&state, id).await?;
    let provider_id = match body.provider_id {
        Some(pid) if pid > 0 => pid,
        _ if body.provider_id.is_none() => old.provider_id,
        _ => {
            return Err(coded(
                StatusCode::BAD_REQUEST,
                "llm.provider_required",
                "请选择模型供应商",
            ));
        }
    };
    let provider = load_provider(&state, provider_id).await?;
    let mut input = normalize_model(&body, Some(&old), &provider.kind)?;
    input.provider_id = provider_id;
    let refs = model_refs(&state, id).await?;
    let key_changed = old.provider_id != input.provider_id
        || old.model_name != input.model_name
        || old.kind != input.kind
        || old.dimension != input.dimension;
    let disabling = old.enabled == 1 && input.enabled == 0;
    if refs.total() > 0 && (key_changed || disabling) {
        return Err(model_in_use(&refs));
    }
    if old.kind == "embedding" && old.dimension != input.dimension {
        let points = state
            .qdrant
            .count_points(id)
            .await
            .map_err(|e| ApiError::internal(format!("查询向量集合点数失败: {e}")))?;
        if points > 0 {
            return Err(coded_args(
                StatusCode::CONFLICT,
                "llm.dimension_in_use",
                &format!("旧向量集合仍有 {points} 条向量，不能修改维度或类型"),
                json!({ "points": points }),
            ));
        }
        state
            .qdrant
            .delete_collection(id)
            .await
            .map_err(|e| ApiError::internal(format!("清理旧向量集合失败: {e}")))?;
    }
    state
        .db
        .execute(
            "UPDATE erik_llm_model SET provider_id = ?, model_name = ?, kind = ?, dimension = ?, \
             context_length = ?, max_output = ?, is_default = ?, enabled = ?, updated_at = ? WHERE id = ?",
            &[
                DbValue::from(input.provider_id),
                DbValue::from(input.model_name.clone()),
                DbValue::from(input.kind.clone()),
                DbValue::from(input.dimension),
                DbValue::from(input.context_length),
                DbValue::from(input.max_output),
                DbValue::from(input.is_default),
                DbValue::from(input.enabled),
                DbValue::from(now()),
                DbValue::from(id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    if input.is_default == 1 {
        state
            .db
            .execute(
                "UPDATE erik_llm_model SET is_default = 0 WHERE kind = ? AND id <> ?",
                &[DbValue::from(input.kind.clone()), DbValue::from(id)],
            )
            .await
            .map_err(ApiError::from)?;
    }
    let m = load_model(&state, id).await?;
    let changes = Diff::default()
        .field("provider_id", old.provider_id, input.provider_id)
        .field("model_name", old.model_name, input.model_name)
        .field("kind", old.kind, input.kind)
        .field("dimension", old.dimension as i64, input.dimension as i64)
        .field(
            "context_length",
            old.context_length as i64,
            input.context_length as i64,
        )
        .field("max_output", old.max_output as i64, input.max_output as i64)
        .field("is_default", old.is_default as i64, input.is_default as i64)
        .field("enabled", old.enabled as i64, input.enabled as i64)
        .done();
    let refs = model_refs(&state, id).await?;
    Ok((changes, ok(model_json(&m, &provider.name, &refs))))
}

#[apidoc::title("删除模型")]
#[apidoc::desc("被知识库/组织引用时 409 llm.model_in_use")]
#[apidoc::url("/api/v1/llm-models/{id}")]
#[apidoc::method("DELETE")]
#[apidoc::tag("模型管理")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::route_param(name = "id", ty = "string", required, desc = "模型对外 id")]
#[apidoc::response_status("200")]
#[apidoc::response_status("404")]
#[apidoc::response_status("409")]
pub async fn remove_model(
    State(state): State<AppState>,
    auth: Auth,
    AppPath(id): AppPath<String>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:model:remove")?;
    let id = hid::dec(&id)?;
    let old = load_model(&state, id).await?;
    let refs = model_refs(&state, id).await?;
    if refs.total() > 0 {
        return Err(model_in_use(&refs));
    }
    if old.kind == "embedding"
        && let Err(e) = state.qdrant.delete_collection(id).await
    {
        tracing::warn!("删除模型向量集合失败（继续删库）: {e}");
    }
    state
        .db
        .execute(
            "DELETE FROM erik_llm_model WHERE id = ?",
            &[DbValue::from(id)],
        )
        .await
        .map_err(ApiError::from)?;
    let changes = Diff::default()
        .field("model_name", old.model_name, Value::Null)
        .done();
    Ok((changes, ok(Value::Null)))
}
