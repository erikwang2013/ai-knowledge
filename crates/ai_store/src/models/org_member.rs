// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

#[derive(Model, Clone, Debug)]
#[bee(table = "org_member")]
pub struct OrgMember {
    #[bee(pk)]
    pub id: i64,
    pub org_id: i64,
    pub user_id: i64,
    /// owner / admin / member
    #[bee(sql_type = "VARCHAR(16)")]
    pub role: String,
    pub created_at: NaiveDateTime,
}
