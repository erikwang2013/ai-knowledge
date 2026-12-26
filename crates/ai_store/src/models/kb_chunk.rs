// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

/// 文档分块。
#[derive(Model, Clone, Debug)]
#[bee(table = "kb_chunk")]
pub struct KbChunk {
    #[bee(pk)]
    pub id: i64,
    pub org_id: i64,
    pub kb_id: i64,
    pub doc_id: i64,
    pub ordinal: i32,
    #[bee(sql_type = "MEDIUMTEXT")]
    pub content: String,
    pub token_count: i32,
    #[bee(sql_type = "VARCHAR(1024)")]
    pub heading_path: String,
    /// 1 启用 / 0 禁用
    pub enabled: i8,
    #[bee(sql_type = "VARCHAR(64)")]
    pub content_hash: String,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}
