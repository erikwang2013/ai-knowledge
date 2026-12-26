// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;

/// LLM 用量日汇总（唯一键 `(org_id, stat_date, model_id, kind)`）。
#[derive(Model, Clone, Debug)]
#[bee(table = "usage_daily")]
pub struct UsageDaily {
    #[bee(pk)]
    pub id: i64,
    pub org_id: i64,
    /// YYYY-MM-DD
    #[bee(sql_type = "VARCHAR(10)")]
    pub stat_date: String,
    pub model_id: i64,
    #[bee(sql_type = "VARCHAR(16)")]
    pub kind: String,
    pub requests: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
}
