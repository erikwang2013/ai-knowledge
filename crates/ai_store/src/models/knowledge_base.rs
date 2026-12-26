// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

/// 知识库。
#[derive(Model, Clone, Debug)]
#[bee(table = "knowledge_base")]
pub struct KnowledgeBase {
    #[bee(pk)]
    pub id: i64,
    pub org_id: i64,
    #[bee(sql_type = "VARCHAR(255)")]
    pub name: String,
    #[bee(sql_type = "TEXT")]
    pub description: String,
    /// 0 = 未设
    pub embedding_model_id: i64,
    /// JSON
    #[bee(sql_type = "TEXT")]
    pub chunk_config: String,
    /// 1 启用 / 0 禁用
    pub status: i8,
    pub created_by: i64,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}
