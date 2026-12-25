// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! 平台可用模型列表（`GET /api/v1/app/models`）。

use crate::app_auth::AppAuth;
use crate::error::{ApiError, AppQuery, ok};
use crate::hid;
use crate::state::AppState;
use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct ModelsQuery {
    #[serde(default, deserialize_with = "hid::de_id")]
    pub org_id: i64,
}

/// 已启用模型列表（`id` 为 hashid）。
pub async fn list_models(
    State(state): State<AppState>,
    auth: AppAuth,
    AppQuery(q): AppQuery<ModelsQuery>,
) -> Result<Json<Value>, ApiError> {
    if q.org_id <= 0 {
        return Err(ApiError::BadRequest(hid::INVALID_ID.into()));
    }
    super::require_member(&state, &auth.0, q.org_id).await?;
    let rows = state
        .db
        .query(
            "SELECT id, model_name, kind, dimension, is_default FROM llm_model \
             WHERE enabled = 1 ORDER BY id ASC",
            &[],
        )
        .await
        .map_err(ApiError::from)?;
    let list: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": hid::enc(r.get("id").and_then(|v| v.as_i64()).unwrap_or(0)),
                "model_name": r.get("model_name").and_then(|v| v.as_str()).unwrap_or(""),
                "kind": r.get("kind").and_then(|v| v.as_str()).unwrap_or(""),
                "dimension": r.get("dimension").and_then(|v| v.as_i64()).unwrap_or(0),
                "is_default": r.get("is_default").and_then(|v| v.as_i64()).unwrap_or(0),
            })
        })
        .collect();
    Ok(ok(list))
}
