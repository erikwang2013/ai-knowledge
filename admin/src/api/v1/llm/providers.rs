//! 模型供应商管理接口与连通性测试。

use super::presets;
use super::{
    PROVIDER_KINDS, build_config, coded, coded_args, encrypt_api_key, load_provider, model_counts,
    parse_extra, provider_json, row_i64, run_connectivity, validate_provider_url,
};
use crate::audit::{AuditDetail, Diff, masked_changed};
use crate::auth::Auth;
use crate::error::{ApiError, AppJson, AppPath, AppQuery, ok};
use crate::hid;
use crate::state::AppState;
use crate::util::now;
use ai_store::models::LlmProvider;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use bee_orm::Value as DbValue;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Default)]
pub struct ProviderListQuery {
    pub keyword: Option<String>,
}

#[derive(Deserialize)]
pub struct ProviderBody {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub enabled: Option<i8>,
    #[serde(default)]
    pub rate_limit_rps: Option<u32>,
    #[serde(default)]
    pub max_concurrency: Option<u32>,
}

#[derive(Deserialize, Default)]
pub struct ProviderTestBody {
    #[serde(default, deserialize_with = "hid::de_opt_id")]
    pub model_id: Option<i64>,
}

struct ProviderInput {
    name: String,
    kind: String,
    base_url: String,
    enabled: i8,
    rate_limit_rps: u32,
    max_concurrency: u32,
}

fn normalize_provider(
    body: &ProviderBody,
    old: Option<&LlmProvider>,
) -> Result<ProviderInput, ApiError> {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.name_required",
            "供应商名称不能为空",
        ));
    }
    if name.chars().count() > 128 {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.name_too_long",
            "供应商名称最长 128 个字符",
        ));
    }
    let kind = body.kind.trim().to_ascii_lowercase();
    if !PROVIDER_KINDS.contains(&kind.as_str()) {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.invalid_kind",
            "供应商类型只能是 openai_compatible / anthropic / ollama",
        ));
    }
    let base_url = body.base_url.trim().trim_end_matches('/').to_string();
    if base_url.is_empty() {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.base_url_required",
            "接口地址不能为空",
        ));
    }
    if base_url.chars().count() > 512
        || base_url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.invalid_url",
            "接口地址不合法（最长 512 字符，不能包含空白）",
        ));
    }
    let url = url::Url::parse(&base_url).map_err(|_| {
        coded(
            StatusCode::BAD_REQUEST,
            "llm.invalid_url",
            "接口地址必须是合法的 http(s) URL",
        )
    })?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.invalid_url",
            "接口地址必须是合法的 http(s) URL",
        ));
    }
    let old_rps = old.map(|p| parse_extra(&p.config).0).unwrap_or(0);
    let old_conc = old.map(|p| parse_extra(&p.config).1).unwrap_or(0);
    let rate_limit_rps = body.rate_limit_rps.unwrap_or(old_rps);
    let max_concurrency = body.max_concurrency.unwrap_or(old_conc);
    if rate_limit_rps > 1_000_000 || max_concurrency > 1_000_000 {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.invalid_config",
            "限流 RPS / 最大并发不能超过 1000000",
        ));
    }
    let enabled = body
        .enabled
        .unwrap_or_else(|| old.map(|p| p.enabled).unwrap_or(1));
    if !matches!(enabled, 0 | 1) {
        return Err(coded(
            StatusCode::BAD_REQUEST,
            "llm.invalid_flag",
            "启用状态只能是 0 或 1",
        ));
    }
    Ok(ProviderInput {
        name,
        kind,
        base_url,
        enabled,
        rate_limit_rps,
        max_concurrency,
    })
}

async fn count_models_of_provider(state: &AppState, provider_id: i64) -> Result<i64, ApiError> {
    let rows = state
        .db
        .query(
            "SELECT COUNT(*) AS cnt FROM erik_llm_model WHERE provider_id = ?",
            &[DbValue::from(provider_id)],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(rows.first().map(|r| row_i64(r, "cnt")).unwrap_or(0))
}

async fn provider_in_use_count(state: &AppState, provider_id: i64) -> Result<i64, ApiError> {
    let rows = state
        .db
        .query(
            "SELECT \
               (SELECT COUNT(*) FROM erik_knowledge_base k JOIN erik_llm_model m ON m.id = k.embedding_model_id WHERE m.provider_id = ?) + \
               (SELECT COUNT(*) FROM erik_org o JOIN erik_llm_model m ON m.id = o.default_chat_model_id WHERE m.provider_id = ?) AS cnt",
            &[DbValue::from(provider_id), DbValue::from(provider_id)],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(rows.first().map(|r| row_i64(r, "cnt")).unwrap_or(0))
}

#[apidoc::title("模型供应商预设")]
#[apidoc::desc("国内外主流模型供应商的地址与常用模型预设（新建时可一键带入，仍可修改）")]
#[apidoc::url("/api/v1/llm-providers/presets")]
#[apidoc::method("GET")]
#[apidoc::tag("模型管理")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
pub async fn preset_list(auth: Auth) -> Result<Json<Value>, ApiError> {
    auth.require("kb:model:list")?;
    Ok(ok(presets::presets()))
}

#[apidoc::title("模型供应商列表")]
#[apidoc::desc("供应商字段 + 模型数量 + 密钥掩码（永不回显完整密钥）")]
#[apidoc::url("/api/v1/llm-providers")]
#[apidoc::method("GET")]
#[apidoc::tag("模型管理")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::query(name = "keyword", ty = "string", desc = "按供应商名称模糊匹配")]
#[apidoc::response_status("200")]
pub async fn list_providers(
    State(state): State<AppState>,
    auth: Auth,
    AppQuery(q): AppQuery<ProviderListQuery>,
) -> Result<Json<Value>, ApiError> {
    auth.require("kb:model:list")?;
    let mut qs = LlmProvider::query();
    if let Some(kw) = q
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        qs = qs.filter_contains("name", kw).map_err(ApiError::from)?;
    }
    let rows = qs
        .order_by("id ASC")
        .all(&state.db)
        .await
        .map_err(ApiError::from)?;
    let counts = model_counts(&state).await?;
    let list: Vec<Value> = rows
        .iter()
        .map(|p| provider_json(&state, p, counts.get(&p.id).copied().unwrap_or(0)))
        .collect();
    let total = list.len();
    Ok(ok(json!({ "list": list, "total": total })))
}

#[apidoc::title("新增模型供应商")]
#[apidoc::desc("校验类型/地址，api_key AES-256-GCM 加密落库；审计只记密钥是否变更")]
#[apidoc::url("/api/v1/llm-providers")]
#[apidoc::method("POST")]
#[apidoc::tag("模型管理")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("403")]
pub async fn create_provider(
    State(state): State<AppState>,
    auth: Auth,
    AppJson(body): AppJson<ProviderBody>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:model:add")?;
    let input = normalize_provider(&body, None)?;
    validate_provider_url(&input.base_url).await?;
    let key_enc = match body.api_key.as_deref() {
        Some(raw) => encrypt_api_key(&state, raw)?,
        None => String::new(),
    };
    let id = state.next_id()?;
    let ts = now();
    let config = build_config("", input.rate_limit_rps, input.max_concurrency)?;
    state
        .db
        .execute(
            "INSERT INTO erik_llm_provider (id, name, kind, base_url, api_key_enc, enabled, config, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            &[
                DbValue::from(id),
                DbValue::from(input.name.clone()),
                DbValue::from(input.kind.clone()),
                DbValue::from(input.base_url.clone()),
                DbValue::from(key_enc.clone()),
                DbValue::from(input.enabled),
                DbValue::from(config),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let p = load_provider(&state, id).await?;
    let changes = Diff::default()
        .field("name", "", input.name)
        .field("kind", "", input.kind)
        .field("base_url", "", input.base_url)
        .field("enabled", 0i64, input.enabled as i64)
        .field("rate_limit_rps", 0i64, input.rate_limit_rps as i64)
        .field("max_concurrency", 0i64, input.max_concurrency as i64)
        .masked("api_key", !key_enc.is_empty())
        .done();
    Ok((changes, ok(provider_json(&state, &p, 0))))
}

#[apidoc::title("编辑模型供应商")]
#[apidoc::desc("整体更新；api_key 缺省=不改、空串=清空、非空=换新；被使用中不可停用")]
#[apidoc::url("/api/v1/llm-providers/{id}")]
#[apidoc::method("PUT")]
#[apidoc::tag("模型管理")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::route_param(name = "id", ty = "string", required, desc = "供应商对外 id")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("404")]
#[apidoc::response_status("409")]
pub async fn update_provider(
    State(state): State<AppState>,
    auth: Auth,
    AppPath(id): AppPath<String>,
    AppJson(body): AppJson<ProviderBody>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:model:edit")?;
    let id = hid::dec(&id)?;
    let old = load_provider(&state, id).await?;
    let input = normalize_provider(&body, Some(&old))?;
    validate_provider_url(&input.base_url).await?;
    if input.kind == "anthropic" {
        let rows = state
            .db
            .query(
                "SELECT COUNT(*) AS cnt FROM erik_llm_model WHERE provider_id = ? AND kind <> 'chat'",
                &[DbValue::from(id)],
            )
            .await
            .map_err(ApiError::from)?;
        let cnt = rows.first().map(|r| row_i64(r, "cnt")).unwrap_or(0);
        if cnt > 0 {
            return Err(coded(
                StatusCode::BAD_REQUEST,
                "llm.kind_unsupported",
                "anthropic 供应商仅支持 chat 模型，请先调整该供应商下的其他模型",
            ));
        }
    }
    if old.enabled == 1 && input.enabled == 0 {
        let in_use = provider_in_use_count(&state, id).await?;
        if in_use > 0 {
            return Err(coded_args(
                StatusCode::CONFLICT,
                "llm.provider_in_use",
                &format!("该供应商下模型正被使用（{in_use} 处引用），不能停用"),
                json!({ "models": in_use }),
            ));
        }
    }
    let (key_enc, key_changed) = match body.api_key.as_deref() {
        None => (old.api_key_enc.clone(), false),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                let changed = !old.api_key_enc.is_empty();
                (String::new(), changed)
            } else {
                (
                    encrypt_api_key(&state, raw)?,
                    masked_changed(&state.crypto, &old.api_key_enc, trimmed),
                )
            }
        }
    };
    let config = build_config(&old.config, input.rate_limit_rps, input.max_concurrency)?;
    state
        .db
        .execute(
            "UPDATE erik_llm_provider SET name = ?, kind = ?, base_url = ?, api_key_enc = ?, enabled = ?, config = ?, updated_at = ? WHERE id = ?",
            &[
                DbValue::from(input.name.clone()),
                DbValue::from(input.kind.clone()),
                DbValue::from(input.base_url.clone()),
                DbValue::from(key_enc),
                DbValue::from(input.enabled),
                DbValue::from(config),
                DbValue::from(now()),
                DbValue::from(id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    let (old_rps, old_conc, _) = parse_extra(&old.config);
    let changes = Diff::default()
        .field("name", old.name, input.name)
        .field("kind", old.kind, input.kind)
        .field("base_url", old.base_url, input.base_url)
        .field("enabled", old.enabled as i64, input.enabled as i64)
        .field(
            "rate_limit_rps",
            old_rps as i64,
            input.rate_limit_rps as i64,
        )
        .field(
            "max_concurrency",
            old_conc as i64,
            input.max_concurrency as i64,
        )
        .masked("api_key", key_changed)
        .done();
    let p = load_provider(&state, id).await?;
    let cnt = count_models_of_provider(&state, id).await?;
    Ok((changes, ok(provider_json(&state, &p, cnt))))
}

#[apidoc::title("删除模型供应商")]
#[apidoc::desc("供应商下仍有模型时 409 llm.provider_in_use，需先删除模型")]
#[apidoc::url("/api/v1/llm-providers/{id}")]
#[apidoc::method("DELETE")]
#[apidoc::tag("模型管理")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::route_param(name = "id", ty = "string", required, desc = "供应商对外 id")]
#[apidoc::response_status("200")]
#[apidoc::response_status("404")]
#[apidoc::response_status("409")]
pub async fn remove_provider(
    State(state): State<AppState>,
    auth: Auth,
    AppPath(id): AppPath<String>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:model:remove")?;
    let id = hid::dec(&id)?;
    let old = load_provider(&state, id).await?;
    let cnt = count_models_of_provider(&state, id).await?;
    if cnt > 0 {
        return Err(coded_args(
            StatusCode::CONFLICT,
            "llm.provider_in_use",
            &format!("该供应商下还有 {cnt} 个模型，请先删除模型"),
            json!({ "models": cnt }),
        ));
    }
    state
        .db
        .execute(
            "DELETE FROM erik_llm_provider WHERE id = ?",
            &[DbValue::from(id)],
        )
        .await
        .map_err(ApiError::from)?;
    let changes = Diff::default().field("name", old.name, Value::Null).done();
    Ok((changes, ok(Value::Null)))
}

#[apidoc::title("测试供应商连通性")]
#[apidoc::desc(
    "可选传 model_id；不传则取该供应商第一个启用模型。始终 200 返回 {ok, latency_ms, message}"
)]
#[apidoc::url("/api/v1/llm-providers/{id}/test")]
#[apidoc::method("POST")]
#[apidoc::tag("模型管理")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::route_param(name = "id", ty = "string", required, desc = "供应商对外 id")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("404")]
pub async fn test_provider(
    State(state): State<AppState>,
    auth: Auth,
    AppPath(id): AppPath<String>,
    AppJson(body): AppJson<ProviderTestBody>,
) -> Result<(AuditDetail, Json<Value>), ApiError> {
    auth.require("kb:model:test")?;
    crate::feature::ensure(state.cfg.features.model_test_enabled, "model_test_enabled")?;
    let id = hid::dec(&id)?;
    let provider = load_provider(&state, id).await?;
    let model = if let Some(mid) = body.model_id {
        let m = super::load_model(&state, mid).await?;
        if m.provider_id != provider.id {
            return Err(coded(
                StatusCode::BAD_REQUEST,
                "llm.provider_mismatch",
                "该模型不属于这个供应商",
            ));
        }
        m
    } else {
        let rows = state
            .db
            .query(
                "SELECT id FROM erik_llm_model WHERE provider_id = ? ORDER BY enabled DESC, is_default DESC, id ASC LIMIT 1",
                &[DbValue::from(id)],
            )
            .await
            .map_err(ApiError::from)?;
        let Some(row) = rows.first() else {
            return Err(coded(
                StatusCode::BAD_REQUEST,
                "llm.model_required",
                "请先为该供应商添加模型再测试连通性",
            ));
        };
        super::load_model(&state, row_i64(row, "id")).await?
    };
    let (ok_flag, latency_ms, message) = run_connectivity(&state, &provider, &model).await?;
    let data = json!({
        "ok": ok_flag,
        "latency_ms": latency_ms,
        "message": message,
        "provider_id": hid::enc(provider.id),
        "provider_name": provider.name,
        "model_id": hid::enc(model.id),
        "model_name": model.model_name,
        "kind": model.kind,
    });
    let changes = AuditDetail(json!({
        "provider": provider.name,
        "model": model.model_name,
        "ok": ok_flag,
        "latency_ms": latency_ms,
    }));
    Ok((changes, ok(data)))
}
