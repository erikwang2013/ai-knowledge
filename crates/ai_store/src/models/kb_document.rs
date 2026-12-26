// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

/// 知识库文档。
#[derive(Model, Clone, Debug)]
#[bee(table = "kb_document")]
pub struct KbDocument {
    #[bee(pk)]
    pub id: i64,
    pub org_id: i64,
    pub kb_id: i64,
    #[bee(sql_type = "VARCHAR(512)")]
    pub title: String,
    /// file / url / qa / note
    #[bee(sql_type = "VARCHAR(16)")]
    pub source_type: String,
    #[bee(sql_type = "VARCHAR(512)")]
    pub source_key: String,
    #[bee(sql_type = "VARCHAR(1024)")]
    pub source_uri: String,
    #[bee(sql_type = "VARCHAR(32)")]
    pub content_md5: String,
    #[bee(sql_type = "VARCHAR(128)")]
    pub mime: String,
    pub size: i64,
    /// 0 pending / 1 parsing / 2 indexing / 3 ready / 4 failed
    pub status: i8,
    #[bee(sql_type = "TEXT")]
    pub error: String,
    pub chunk_count: i32,
    pub token_count: i32,
    pub version: i64,
    pub created_by: i64,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}
