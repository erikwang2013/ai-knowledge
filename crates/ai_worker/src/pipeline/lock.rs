//! 文档锁、心跳、kb_job 状态更新与文档守卫。

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bee_orm::Value;
use serde_json::Value as JsonValue;

use super::common::row_i64;
use super::{JobError, WorkerCtx};
use crate::queue::{Job, JobKind};

pub(crate) const LOCK_TTL_MS: u64 = 600_000;
const LOCK_TTL_SECS: u64 = LOCK_TTL_MS / 1000;
const LOCK_RENEW_MS: u64 = LOCK_TTL_MS;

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
    format!(
        "{}:{}:{}",
        std::process::id(),
        nanos,
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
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

/// 条件置运行中；返回 false 表示行不存在或已是终态（2/3），调用方不得继续执行。
pub async fn mark_job_running(ctx: &WorkerCtx, job_id: i64) -> Result<bool, JobError> {
    let affected = ctx
        .db
        .execute(
            "UPDATE erik_kb_job SET status = 1, updated_at = NOW() WHERE id = ? AND status IN (0, 1)",
            &[Value::from(job_id)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("更新任务为运行中失败: {e}")))?;
    if affected > 0 {
        return Ok(true);
    }
    // MySQL 按 changed rows 计数：status 已为 1 且同一秒 updated_at 未变时 affected=0，重读判定
    Ok(matches!(job_status(ctx, job_id).await?, Some(0 | 1)))
}

pub async fn mark_job_done(ctx: &WorkerCtx, job_id: i64) -> Result<(), JobError> {
    ctx.db
        .execute(
            "UPDATE erik_kb_job SET status = 2, error = '', updated_at = NOW() WHERE id = ?",
            &[Value::from(job_id)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("更新任务完成失败: {e}")))?;
    Ok(())
}

pub async fn mark_job_failed(ctx: &WorkerCtx, job_id: i64, msg: &str) -> Result<(), JobError> {
    ctx.db
        .execute(
            "UPDATE erik_kb_job SET status = 3, error = ?, updated_at = NOW() WHERE id = ?",
            &[Value::from(msg), Value::from(job_id)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("更新任务失败状态失败: {e}")))?;
    Ok(())
}

pub async fn job_status(ctx: &WorkerCtx, job_id: i64) -> Result<Option<i64>, JobError> {
    let rows = ctx
        .db
        .query(
            "SELECT status FROM erik_kb_job WHERE id = ?",
            &[Value::from(job_id)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("查询任务状态失败: {e}")))?;
    Ok(rows.first().map(|r| row_i64(r, "status")))
}

/// 终态（2=done / 3=failed）或行已不存在：不再执行。
pub async fn is_terminal(ctx: &WorkerCtx, job_id: i64) -> Result<bool, JobError> {
    Ok(matches!(
        job_status(ctx, job_id).await?,
        None | Some(2) | Some(3)
    ))
}

/// 查询任务状态与是否已安排延迟重投（next_attempt_at 非空）；行不存在返回 None。
pub async fn job_state(ctx: &WorkerCtx, job_id: i64) -> Result<Option<(i64, bool)>, JobError> {
    let rows = ctx
        .db
        .query(
            "SELECT status, next_attempt_at FROM erik_kb_job WHERE id = ?",
            &[Value::from(job_id)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("查询任务状态失败: {e}")))?;
    Ok(rows.first().map(|r| {
        let delayed = r
            .get("next_attempt_at")
            .and_then(JsonValue::as_str)
            .is_some_and(|s| !s.is_empty());
        (row_i64(r, "status"), delayed)
    }))
}

/// 锁被占用时：queued（0）任务安排约 5 秒后延迟重投（随后 ACK 当前消息）；
/// running（1）保持 pending 等持有者完成；终态（2/3）不触碰，由 execute_job ACK。
pub async fn on_lock_busy(ctx: &WorkerCtx, job_id: i64) {
    match job_status(ctx, job_id).await {
        Ok(Some(0)) => {
            if let Err(e) = ctx
                .db
                .execute(
                    "UPDATE erik_kb_job SET next_attempt_at = DATE_ADD(NOW(), INTERVAL 5 SECOND), \
                     updated_at = NOW() WHERE id = ? AND status = 0",
                    &[Value::from(job_id)],
                )
                .await
            {
                tracing::warn!("任务 {job_id} 锁忙后安排延迟重投失败: {e}");
            }
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("任务 {job_id} 锁忙后查询状态失败: {e:?}"),
    }
}

/// 任务目标文档版本：优先 payload.version，其次幂等键 `:v{n}` 后缀（doc:{id}:v{version}）。
fn job_version(job: &Job) -> Option<i64> {
    job.payload
        .get("version")
        .and_then(JsonValue::as_i64)
        .or_else(|| {
            job.idempotency_key
                .rsplit_once(":v")
                .and_then(|(_, v)| v.parse::<i64>().ok())
        })
}

/// 重试耗尽：按任务目标版本把文档置 failed，不覆盖新版本或已就绪/失败的文档。
pub async fn fail_doc_on_dead(ctx: &WorkerCtx, job: &Job, msg: &str) {
    let Ok(("doc", doc_id)) = lock_target(job) else {
        return;
    };
    let Some(version) = job_version(job) else {
        tracing::warn!("任务 {} 重试耗尽但无法确定目标文档版本，跳过置失败", job.id);
        return;
    };
    if let Err(e) = ctx
        .db
        .execute(
            "UPDATE erik_kb_document SET status = 4, error = ?, updated_at = NOW() \
             WHERE id = ? AND version = ? AND status IN (1, 2)",
            &[Value::from(msg), Value::from(doc_id), Value::from(version)],
        )
        .await
    {
        tracing::warn!("任务 {} 重试耗尽后标记文档 {doc_id} 失败失败: {e}", job.id);
    }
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
            "SELECT version, status FROM erik_kb_document WHERE id = ?",
            &[Value::from(doc_id)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("重查文档状态失败: {e}")))?;
    let Some(row) = rows.first() else {
        return Ok(false);
    };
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
            "UPDATE erik_kb_document SET status = 4, error = ?, updated_at = NOW() WHERE id = ? AND version = ?",
            &[Value::from(msg), Value::from(doc_id), Value::from(expected_version)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("标记文档失败失败: {e}")))?;
    if updated == 0 {
        let rows = ctx
            .db
            .query(
                "SELECT version FROM erik_kb_document WHERE id = ?",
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
                            "UPDATE erik_kb_job SET updated_at = NOW() WHERE id = ? AND status = 1",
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
    HeartbeatGuard {
        handle: Some(handle),
    }
}
