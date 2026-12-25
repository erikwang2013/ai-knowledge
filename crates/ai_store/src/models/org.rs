// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

#[derive(Model, Clone, Debug)]
#[bee(table = "org")]
pub struct Org {
    #[bee(pk)]
    pub id: i64,
    /// 0 personal / 1 enterprise
    pub kind: i8,
    #[bee(sql_type = "VARCHAR(128)")]
    pub name: String,
    pub owner_user_id: i64,
    /// 1 启用 / 0 禁用
    pub status: i8,
    /// 0 = 不限
    pub monthly_token_quota: i64,
    /// 0 = 未设
    pub default_chat_model_id: i64,
    /// JSON
    #[bee(sql_type = "TEXT")]
    pub default_retrieval_config: String,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}
