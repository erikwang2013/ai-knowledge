//! 平台任务入队（`kb_job` ↔ Redis Streams）与 queued 补偿扫描。
use crate::error::ApiError;
use crate::state::AppState;
use ai_worker::queue::{self, Job, JobKind};
use bee_orm::Value;
use bee_orm::pool::mysql::Pool;
use chrono::{Duration, NaiveDateTime};

/// 正常入队：插 `kb_job(status=0)` → XADD → 回写 `stream_entry_id`。
/// Redis 连接或 XADD 失败时把该行置 `status=3, error=…` 并返回 500
/// （调用方负责把刚创建的业务对象置失败，用户可重试）。
pub async fn enqueue_job(
    state: &AppState,
    kind: JobKind,
    org_id: i64,
    ref_id: i64,
    payload: serde_json::Value,
    idempotency_key: String,
) -> Result<i64, ApiError> {
    let id = state.next_id()?;
    let body = payload.to_string();
    let job = Job {
        id,
        org_id,
        kind,
        payload,
        idempotency_key: idempotency_key.clone(),
        attempts: 0,
    };
    // kb_job 的时间列统一用 DB 时钟（NOW()）：worker/重试/补偿的 UPDATE 都是 NOW()，
    // 混用进程本地时间会在进程与 MySQL 时区不一致时把 updated_at 写乱。
    state
        .db
        .execute(
            "INSERT INTO erik_kb_job (id, org_id, kind, ref_id, status, attempts, error, payload, \
             idempotency_key, next_attempt_at, stream_entry_id, created_at, updated_at) \
             VALUES (?, ?, ?, ?, 0, 0, '', ?, ?, NULL, NULL, NOW(), NOW())",
            &[
                Value::from(id),
                Value::from(org_id),
                Value::from(kind.as_str()),
                Value::from(ref_id),
                Value::from(body.as_str()),
                Value::from(idempotency_key.as_str()),
            ],
        )
        .await
        .map_err(|e| ApiError::internal(format!("创建任务记录失败: {e}")))?;

    let mut conn = match state.redis().await {
        Ok(conn) => conn,
        Err(e) => {
            let msg = match &e {
                ApiError::Internal(s) => s.clone(),
                _ => "redis 连接失败".to_string(),
            };
            mark_failed(&state.db, id, &msg).await;
            return Err(ApiError::internal(msg));
        }
    };
    let stream = state.cfg.queue_stream().to_string();
    match queue::enqueue(&mut conn, &stream, &job).await {
        Ok(entry_id) => {
            state
                .db
                .execute(
                    "UPDATE erik_kb_job SET stream_entry_id = ?, updated_at = NOW() WHERE id = ?",
                    &[Value::from(entry_id.as_str()), Value::from(id)],
                )
                .await
                .map_err(|e| ApiError::internal(format!("回写 stream_entry_id 失败: {e}")))?;
            Ok(id)
        }
        Err(e) => {
            let msg = format!("任务入队失败: {e}");
            mark_failed(&state.db, id, &msg).await;
            Err(ApiError::internal(msg))
        }
    }
}

async fn db_now(pool: &Pool) -> Result<NaiveDateTime, ApiError> {
    let rows = pool
        .query("SELECT NOW() AS now", &[])
        .await
        .map_err(|e| ApiError::internal(format!("读取数据库时间失败: {e}")))?;
    let s = rows
        .first()
        .and_then(|r| r.get("now"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError::internal("读取数据库时间失败: 返回为空"))?;
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
        .map_err(|e| ApiError::internal(format!("解析数据库时间失败: {e}")))
}

async fn mark_failed(pool: &Pool, id: i64, msg: &str) {
    if let Err(e) = pool
        .execute(
            "UPDATE erik_kb_job SET status = 3, error = ?, updated_at = NOW() WHERE id = ?",
            &[Value::from(msg), Value::from(id)],
        )
        .await
    {
        tracing::warn!("标记 kb_job {id} 失败时写库出错: {e}");
    }
}

/// queued 补偿扫描：兜住「插 `kb_job(status=0)` 后、XADD 前进程崩溃」的窗口。
/// 只扫 `stream_entry_id IS NULL AND next_attempt_at IS NULL` 且 `updated_at` 超过
/// `older_than_secs` 的行，不会误扫仍在 stream 排队或延迟重投中的任务。
/// XADD 成功的行回写 `stream_entry_id`；单行失败仅告警跳过，下轮再试。
pub async fn requeue_stuck_queued(
    state: &AppState,
    older_than_secs: i64,
    limit: usize,
) -> Result<usize, ApiError> {
    // 截止时间用 DB 时钟算（`SELECT NOW()` 后在 Rust 侧减秒数，避开 INTERVAL 绑定）：
    // updated_at 由 SQL NOW() 写入，截止时间必须同一时区帧。
    let db_now = db_now(&state.db).await?;
    let cutoff = db_now - Duration::seconds(older_than_secs.max(0));
    let rows = state
        .db
        .query(
            "SELECT * FROM erik_kb_job WHERE status = 0 AND stream_entry_id IS NULL AND \
             next_attempt_at IS NULL AND updated_at < ? ORDER BY id LIMIT ?",
            &[Value::from(cutoff), Value::from(limit as i64)],
        )
        .await
        .map_err(|e| ApiError::internal(format!("查询待补偿任务失败: {e}")))?;
    if rows.is_empty() {
        return Ok(0);
    }
    let mut conn = state.redis().await?;
    let stream = state.cfg.queue_stream().to_string();
    let mut count = 0usize;
    for row in &rows {
        let Some(job) = queue::job_from_row(row) else {
            tracing::warn!("kb_job 行无法解析，跳过补偿入队: {:?}", row.get("id"));
            continue;
        };
        match queue::enqueue(&mut conn, &stream, &job).await {
            Ok(entry_id) => {
                let updated = state
                    .db
                    .execute(
                        "UPDATE erik_kb_job SET stream_entry_id = ?, updated_at = NOW() \
                         WHERE id = ? AND status = 0",
                        &[Value::from(entry_id.as_str()), Value::from(job.id)],
                    )
                    .await
                    .map_err(|e| ApiError::internal(format!("回写 stream_entry_id 失败: {e}")))?;
                if updated > 0 {
                    count += 1;
                }
            }
            Err(e) => tracing::warn!(
                "补偿入队 XADD 失败，跳过（下轮重试）: job={} err={e}",
                job.id
            ),
        }
    }
    Ok(count)
}

/// 定时任务入口（`kb_requeue_stuck`）：返回进 `job_log.msg` 的计数摘要。
pub async fn requeue_stuck_job(state: AppState) -> Result<String, String> {
    requeue_stuck_queued(&state, 120, 100)
        .await
        .map(|n| format!("补偿入队 {n} 条"))
        .map_err(|e| format!("补偿入队失败: {e:?}"))
}
