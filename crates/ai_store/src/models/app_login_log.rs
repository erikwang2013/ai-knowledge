// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

#[derive(Model, Clone, Debug)]
#[bee(table = "app_login_log")]
pub struct AppLoginLog {
    #[bee(pk)]
    pub id: i64,
    /// 登录失败且用户不存在时为 0
    pub user_id: i64,
    #[bee(sql_type = "VARCHAR(64)")]
    pub username: String,
    /// 0 失败 / 1 成功
    pub status: i8,
    /// empty / wrong_password / locked / disabled / logout …
    #[bee(sql_type = "VARCHAR(64)")]
    pub reason: String,
    #[bee(sql_type = "VARCHAR(45)")]
    pub ip: String,
    #[bee(sql_type = "VARCHAR(255)")]
    pub user_agent: String,
    pub created_at: NaiveDateTime,
}
