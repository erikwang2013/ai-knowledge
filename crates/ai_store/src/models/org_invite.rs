// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

#[derive(Model, Clone, Debug)]
#[bee(table = "org_invite")]
pub struct OrgInvite {
    #[bee(pk)]
    pub id: i64,
    pub org_id: i64,
    #[bee(sql_type = "VARCHAR(64)")]
    pub code: String,
    #[bee(sql_type = "VARCHAR(16)")]
    pub role: String,
    pub created_by: i64,
    pub expires_at: Option<NaiveDateTime>,
    pub used_count: i32,
    /// 0 = 不限
    pub max_uses: i32,
    /// 1 有效 / 0 撤销
    pub status: i8,
    pub created_at: NaiveDateTime,
}
