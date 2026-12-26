// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

/// LLM 模型。
#[derive(Model, Clone, Debug)]
#[bee(table = "llm_model")]
pub struct LlmModel {
    #[bee(pk)]
    pub id: i64,
    pub provider_id: i64,
    #[bee(sql_type = "VARCHAR(255)")]
    pub model_name: String,
    /// chat / embedding / rerank
    #[bee(sql_type = "VARCHAR(16)")]
    pub kind: String,
    pub dimension: i32,
    pub context_length: i32,
    pub max_output: i32,
    pub is_default: i8,
    pub enabled: i8,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}
