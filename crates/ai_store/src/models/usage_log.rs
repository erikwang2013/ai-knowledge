// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

/// LLM 用量明细。
#[derive(Model, Clone, Debug)]
#[bee(table = "usage_log")]
pub struct UsageLog {
    #[bee(pk)]
    pub id: i64,
    pub org_id: i64,
    pub user_id: i64,
    pub model_id: i64,
    #[bee(sql_type = "VARCHAR(16)")]
    pub kind: String,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub ref_id: i64,
    pub created_at: NaiveDateTime,
}
