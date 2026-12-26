// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
use bee_orm::Model;
use chrono::NaiveDateTime;

/// 平台异步任务（文档入库 / 重建索引 / 分块重嵌入 / 摘要）的持久化状态。
#[derive(Model, Clone, Debug)]
#[bee(table = "kb_job")]
pub struct KbJob {
    #[bee(pk)]
    pub id: i64,
    pub org_id: i64,
    #[bee(sql_type = "VARCHAR(16)")]
    pub kind: String,
    pub ref_id: i64,
    /// 0 queued / 1 running / 2 done / 3 failed
    pub status: i8,
    pub attempts: i32,
    #[bee(sql_type = "TEXT")]
    pub error: String,
    #[bee(sql_type = "TEXT")]
    pub payload: String,
    #[bee(sql_type = "VARCHAR(255)")]
    pub idempotency_key: String,
    pub next_attempt_at: Option<NaiveDateTime>,
    /// XADD 成功后回写的 Redis Stream entry id（queued 补偿扫描靠它区分「已入队」）
    #[bee(sql_type = "VARCHAR(64)")]
    pub stream_entry_id: Option<String>,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}
