use bee_orm::Model;
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

#[derive(Model, Serialize, Deserialize, Clone, Debug)]
#[bee(table = "erik_dept")]
pub struct Dept {
    #[bee(pk)]
    #[serde(
        serialize_with = "crate::hid::ser_id",
        deserialize_with = "crate::hid::de_id"
    )]
    pub id: i64,
    /// 0 = 根部门
    #[serde(
        serialize_with = "crate::hid::ser_id",
        deserialize_with = "crate::hid::de_id"
    )]
    pub parent_id: i64,
    #[bee(sql_type = "VARCHAR(64)")]
    pub name: String,
    pub sort: i32,
    #[bee(sql_type = "VARCHAR(64)")]
    pub leader: String,
    #[bee(sql_type = "VARCHAR(20)")]
    pub phone: String,
    pub status: i8,
    #[serde(serialize_with = "crate::util::ser_dt")]
    pub created_at: NaiveDateTime,
    #[serde(serialize_with = "crate::util::ser_dt")]
    pub updated_at: NaiveDateTime,
}
