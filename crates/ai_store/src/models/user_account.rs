// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

/// 平台账号（与后台管理员 `admin` 是两套体系）。
#[derive(Model, Clone, Debug)]
#[bee(table = "user_account")]
pub struct UserAccount {
    #[bee(pk)]
    pub id: i64,
    #[bee(sql_type = "VARCHAR(64)")]
    pub username: String,
    #[bee(sql_type = "VARCHAR(255)")]
    pub password_hash: String,
    #[bee(sql_type = "VARCHAR(64)")]
    pub nickname: String,
    /// 1 启用 / 0 禁用
    pub status: i8,
    pub token_version: i64,
    pub last_login_at: Option<NaiveDateTime>,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}
