// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! 文档锁、心跳、kb_job 状态更新与文档守卫。

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bee_orm::Value;
use serde_json::Value as JsonValue;

use super::common::row_i64;
use super::{JobError, WorkerCtx};
use crate::queue::{Job, JobKind};

const LOCK_TTL_SECS: u64 = 600;
const LOCK_RENEW_MS: u64 = 600_000;

const RENEW_SCRIPT: &str = "if redis.call('GET', KEYS[1]) == ARGV[1] then \
redis.call('PEXPIRE', KEYS[1], ARGV[2]); return 1 else return 0 end";
const RELEASE_SCRIPT: &str = "if redis.call('GET', KEYS[1]) == ARGV[1] then \
return redis.call('DEL', KEYS[1]) else return 0 end";

/// 按任务类型决定锁作用域与 ref_id；payload 缺关键字段直接 Fatal。
pub fn lock_target(job: &Job) -> Result<(&'static str, i64), JobError> {
    match job.kind {
        JobKind::Ingest | JobKind::Reindex => {
            let doc_id = job
                .payload
                .get("doc_id")
                .and_then(JsonValue::as_i64)
                .ok_or_else(|| JobError::Fatal("任务 payload 缺少 doc_id".into()))?;
            Ok(("doc", doc_id))
        }
        JobKind::ChunkReembed => {
            let chunk_id = job
                .payload
                .get("chunk_id")
                .and_then(JsonValue::as_i64)
                .ok_or_else(|| JobError::Fatal("任务 payload 缺少 chunk_id".into()))?;
            Ok(("chunk", chunk_id))
        }
        JobKind::Summarize => {
            // 暂无 summarize payload 约定：优先 doc_id，缺省退化到 job.id 避免与其它任务串锁
            let ref_id = job
                .payload
                .get("doc_id")
                .and_then(JsonValue::as_i64)
                .unwrap_or(job.id);
            Ok(("summary", ref_id))
        }
    }
}

pub fn new_lock_token() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}:{}:{}", std::process::id(), nanos, SEQ.fetch_add(1, Ordering::Relaxed))
}

pub async fn acquire_lock(ctx: &WorkerCtx, key: &str, token: &str) -> Result<bool, JobError> {
    let mut conn = ctx.redis.clone();
    let res: Result<Option<String>, redis::RedisError> = redis::cmd("SET")
        .arg(key)
        .arg(token)
        .arg("NX")
        .arg("EX")
        .arg(LOCK_TTL_SECS)
        .query_async(&mut conn)
        .await;
    let res = res.map_err(|e| JobError::Retry(format!("获取文档锁失败: {e}")))?;
    Ok(res.is_some())
}

/// token 匹配才释放；Redis 错误只告警（锁有 TTL 兜底）。
pub async fn release_lock(ctx: &WorkerCtx, key: &str, token: &str) {
    let mut conn = ctx.redis.clone();
    let res: Result<i64, redis::RedisError> = redis::cmd("EVAL")
        .arg(RELEASE_SCRIPT)
        .arg(1)
        .arg(key)
        .arg(token)
        .query_async(&mut conn)
        .await;
    if let Err(e) = res {
        tracing::warn!("释放锁 {key} 失败（TTL 兜底）: {e}");
    }
}

pub async fn mark_job_running(ctx: &WorkerCtx, job_id: i64) -> Result<(), JobError> {
    ctx.db
        .execute(
            "UPDATE kb_job SET status = 1, updated_at = NOW() WHERE id = ?",
            &[Value::from(job_id)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("更新任务为运行中失败: {e}")))?;
    Ok(())
}

pub async fn mark_job_done(ctx: &WorkerCtx, job_id: i64) -> Result<(), JobError> {
    ctx.db
        .execute(
            "UPDATE kb_job SET status = 2, error = '', updated_at = NOW() WHERE id = ?",
            &[Value::from(job_id)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("更新任务完成失败: {e}")))?;
    Ok(())
}

pub async fn mark_job_failed(ctx: &WorkerCtx, job_id: i64, msg: &str) -> Result<(), JobError> {
    ctx.db
        .execute(
            "UPDATE kb_job SET status = 3, error = ?, updated_at = NOW() WHERE id = ?",
            &[Value::from(msg), Value::from(job_id)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("更新任务失败状态失败: {e}")))?;
    Ok(())
}

pub async fn job_status(ctx: &WorkerCtx, job_id: i64) -> Result<Option<i64>, JobError> {
    let rows = ctx
        .db
        .query("SELECT status FROM kb_job WHERE id = ?", &[Value::from(job_id)])
        .await
        .map_err(|e| JobError::Retry(format!("查询任务状态失败: {e}")))?;
    Ok(rows.first().map(|r| row_i64(r, "status")))
}

/// 重读文档：必须存在、版本未变、且状态仍为解析中/索引中（1/2）。
pub async fn doc_active(
    ctx: &WorkerCtx,
    doc_id: i64,
    expected_version: i64,
) -> Result<bool, JobError> {
    let rows = ctx
        .db
        .query(
            "SELECT version, status FROM kb_document WHERE id = ?",
            &[Value::from(doc_id)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("重查文档状态失败: {e}")))?;
    let Some(row) = rows.first() else { return Ok(false) };
    Ok(row_i64(row, "version") == expected_version && matches!(row_i64(row, "status"), 1 | 2))
}

/// 把文档标记失败并返回 Fatal；若文档已被删除或被新版本取代则安静返回 Ok（由调用方按完成收尾）。
pub async fn fail_doc(
    ctx: &WorkerCtx,
    doc_id: i64,
    expected_version: i64,
    msg: &str,
) -> Result<(), JobError> {
    let updated = ctx
        .db
        .execute(
            "UPDATE kb_document SET status = 4, error = ?, updated_at = NOW() WHERE id = ? AND version = ?",
            &[Value::from(msg), Value::from(doc_id), Value::from(expected_version)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("标记文档失败失败: {e}")))?;
    if updated == 0 {
        let rows = ctx
            .db
            .query(
                "SELECT version FROM kb_document WHERE id = ?",
                &[Value::from(doc_id)],
            )
            .await
            .map_err(|e| JobError::Retry(format!("重查文档版本失败: {e}")))?;
        let superseded = !rows
            .first()
            .is_some_and(|r| row_i64(r, "version") == expected_version);
        if superseded {
            return Ok(());
        }
    }
    Err(JobError::Fatal(msg.to_string()))
}

/// 心跳任务守卫：Drop 时中止后台心跳。
pub struct HeartbeatGuard {
    handle: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for HeartbeatGuard {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            h.abort();
        }
    }
}

/// `heartbeat_secs == 0` 不启动；否则定时校验 token → 续锁 600s → 刷新 kb_job.updated_at。
pub fn spawn_heartbeat(ctx: &WorkerCtx, job_id: i64, key: String, token: String) -> HeartbeatGuard {
    let secs = ctx.conf.heartbeat_secs;
    if secs == 0 {
        return HeartbeatGuard { handle: None };
    }
    let pool = ctx.db.clone();
    let mut conn = ctx.redis.clone();
    let handle = tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(secs));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await; // 跳过立即触发的首拍
        loop {
            ticker.tick().await;
            let renewed: Result<i64, redis::RedisError> = redis::cmd("EVAL")
                .arg(RENEW_SCRIPT)
                .arg(1)
                .arg(&key)
                .arg(&token)
                .arg(LOCK_RENEW_MS)
                .query_async(&mut conn)
                .await;
            match renewed {
                Ok(1) => {
                    if let Err(e) = pool
                        .execute(
                            "UPDATE kb_job SET updated_at = NOW() WHERE id = ? AND status = 1",
                            &[Value::from(job_id)],
                        )
                        .await
                    {
                        tracing::warn!("心跳刷新 kb_job {job_id} updated_at 失败: {e}");
                    }
                }
                Ok(_) => {
                    tracing::warn!("任务 {job_id} 锁已丢失，停止心跳");
                    break;
                }
                Err(e) => tracing::warn!("任务 {job_id} 心跳续锁失败: {e}"),
            }
        }
    });
    HeartbeatGuard { handle: Some(handle) }
}
