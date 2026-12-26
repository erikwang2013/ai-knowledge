// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

/// 文档解析缓存（唯一键 `(org_id, content_md5)`）。
#[derive(Model, Clone, Debug)]
#[bee(table = "parse_cache")]
pub struct ParseCache {
    #[bee(pk)]
    pub id: i64,
    pub org_id: i64,
    #[bee(sql_type = "VARCHAR(32)")]
    pub content_md5: String,
    #[bee(sql_type = "VARCHAR(512)")]
    pub parsed_object_key: String,
    /// 0 pending / 1 ready / 2 failed
    pub status: i8,
    pub parser_version: i32,
    #[bee(sql_type = "TEXT")]
    pub error: String,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}
