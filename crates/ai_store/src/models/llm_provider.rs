// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

/// LLM 供应商。
#[derive(Model, Clone, Debug)]
#[bee(table = "llm_provider")]
pub struct LlmProvider {
    #[bee(pk)]
    pub id: i64,
    #[bee(sql_type = "VARCHAR(128)")]
    pub name: String,
    /// openai_compatible / anthropic / ollama
    #[bee(sql_type = "VARCHAR(32)")]
    pub kind: String,
    #[bee(sql_type = "VARCHAR(512)")]
    pub base_url: String,
    #[bee(sql_type = "VARCHAR(1024)")]
    pub api_key_enc: String,
    pub enabled: i8,
    /// JSON
    #[bee(sql_type = "TEXT")]
    pub config: String,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}
