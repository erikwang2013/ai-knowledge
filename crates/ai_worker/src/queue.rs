// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! Redis Streams 任务队列：Job 编解码、入队、消费组读取 / ACK、退避重试 / 死信、
//! 租约回收（XAUTOCLAIM）、到期延迟重投与安全裁剪。
use std::time::{SystemTime, UNIX_EPOCH};

use bee_orm::Value as DbValue;
use bee_orm::pool::mysql::Pool;
use chrono::{Duration, Local, NaiveDateTime};
use redis::aio::{ConnectionLike, ConnectionManager};
use serde::{Deserialize, Serialize};

/// stream entry 里承载 Job JSON 的字段名。
pub const JOB_FIELD: &str = "job";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Ingest,
    Reindex,
    ChunkReembed,
    Summarize,
}

impl JobKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobKind::Ingest => "ingest",
            JobKind::Reindex => "reindex",
            JobKind::ChunkReembed => "chunk_reembed",
            JobKind::Summarize => "summarize",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub id: i64,
    pub org_id: i64,
    pub kind: JobKind,
    pub payload: serde_json::Value,
    pub idempotency_key: String,
    pub attempts: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum QueueError {
    #[error("redis: {0}")]
    Redis(String),
    #[error("json: {0}")]
    Json(String),
}

impl From<redis::RedisError> for QueueError {
    fn from(e: redis::RedisError) -> Self {
        Self::Redis(e.to_string())
    }
}

impl From<serde_json::Error> for QueueError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e.to_string())
    }
}

impl From<bee_orm::OrmError> for QueueError {
    // QueueError 的公开形态只有 Redis/Json 两类；DB 失败没有独立变体，归到 Redis
    // 并保留 "db:" 前缀，至少错误信息不会丢。
    fn from(e: bee_orm::OrmError) -> Self {
        Self::Redis(format!("db: {e}"))
    }
}

pub fn job_to_json(job: &Job) -> Result<String, QueueError> {
    Ok(serde_json::to_string(job)?)
}

pub fn job_from_json(s: &str) -> Result<Job, QueueError> {
    Ok(serde_json::from_str(s)?)
}

/// 从 `kb_job` 查询行重建 Job（payload 是存库的 JSON 文本）；缺列/坏值返回 None。
pub fn job_from_row(row: &bee_orm::Row) -> Option<Job> {
    let id = row.get("id")?.as_i64()?;
    let org_id = row.get("org_id")?.as_i64()?;
    let kind_s = row.get("kind")?.as_str()?;
    let kind: JobKind = serde_json::from_value(serde_json::Value::String(kind_s.to_string())).ok()?;
    let payload_s = row.get("payload")?.as_str()?;
    let payload = serde_json::from_str(payload_s).ok()?;
    let idempotency_key = row.get("idempotency_key")?.as_str()?.to_string();
    let attempts = row.get("attempts")?.as_i64()? as u32;
    Some(Job { id, org_id, kind, payload, idempotency_key, attempts })
}

/// XADD 一条 Job，返回 entry id。
pub async fn enqueue<C: ConnectionLike>(
    conn: &mut C,
    stream: &str,
    job: &Job,
) -> Result<String, QueueError> {
    let body = job_to_json(job)?;
    let id: String = redis::cmd("XADD")
        .arg(stream)
        .arg("*")
        .arg(JOB_FIELD)
        .arg(body)
        .query_async(conn)
        .await?;
    Ok(id)
}

/// 把到期（`next_attempt_at <= now`）的延迟重试任务重新 XADD 进 stream。
/// 只在 XADD 成功后清 `next_attempt_at` 并回写 `stream_entry_id`；单行 XADD 失败仅告警跳过，
/// 行留给下一轮扫描（不会因一条坏消息拖住整批）。
pub async fn enqueue_due_delayed<C: ConnectionLike>(
    pool: &Pool,
    conn: &mut C,
    stream: &str,
    now: NaiveDateTime,
) -> Result<usize, QueueError> {
    let rows = pool
        .query(
            "SELECT * FROM kb_job WHERE status = 0 AND next_attempt_at IS NOT NULL \
             AND next_attempt_at <= ? ORDER BY id LIMIT 100",
            &[DbValue::from(now)],
        )
        .await?;
    let mut count = 0usize;
    for row in &rows {
        let Some(job) = job_from_row(row) else {
            tracing::warn!("kb_job 行无法解析，跳过到期重投: {:?}", row.get("id"));
            continue;
        };
        match enqueue(conn, stream, &job).await {
            Ok(entry_id) => {
                pool.execute(
                    "UPDATE kb_job SET stream_entry_id = ?, next_attempt_at = NULL, \
                     updated_at = NOW() WHERE id = ?",
                    &[DbValue::from(entry_id.as_str()), DbValue::from(job.id)],
                )
                .await?;
                count += 1;
            }
            Err(e) => tracing::warn!("到期重投 XADD 失败，保留待下轮: job={} err={e}", job.id),
        }
    }
    Ok(count)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RetryOutcome {
    /// 未耗尽：已写 `kb_job.next_attempt_at = now + delay` 并 XACK，等 `enqueue_due_delayed` 重投
    Delayed { next_attempt_at: NaiveDateTime },
    /// 重试耗尽：已写 `kb_job.status=3` 并把 Job 投进 `{stream}:dead`
    Dead,
}

pub struct QueueConsumer {
    conn: ConnectionManager,
    stream: String,
    group: String,
    consumer: String,
}

impl QueueConsumer {
    /// 建消费组（`XGROUP CREATE ... 0 MKSTREAM`，已存在则忽略 BUSYGROUP）。
    /// 起点用 `0` 而不是 `$`：组创建前已在 stream 里的任务也要被消费。
    pub async fn new(
        mut conn: ConnectionManager,
        stream: &str,
        group: &str,
        consumer: &str,
    ) -> Result<Self, QueueError> {
        let res: Result<redis::Value, redis::RedisError> = redis::cmd("XGROUP")
            .arg("CREATE")
            .arg(stream)
            .arg(group)
            .arg(0)
            .arg("MKSTREAM")
            .query_async(&mut conn)
            .await;
        match res {
            Ok(_) => {}
            Err(e) if e.to_string().contains("BUSYGROUP") => {}
            Err(e) => return Err(e.into()),
        }
        Ok(Self {
            conn,
            stream: stream.to_string(),
            group: group.to_string(),
            consumer: consumer.to_string(),
        })
    }

    /// 读一条本组未投递的新消息；`block_ms` 超时返回 `Ok(None)`。
    pub async fn read_next(&mut self, block_ms: u64) -> Result<Option<(String, Job)>, QueueError> {
        let reply: redis::Value = redis::cmd("XREADGROUP")
            .arg("GROUP")
            .arg(&self.group)
            .arg(&self.consumer)
            .arg("COUNT")
            .arg(1)
            .arg("BLOCK")
            .arg(block_ms)
            .arg("STREAMS")
            .arg(&self.stream)
            .arg(">")
            .query_async(&mut self.conn)
            .await?;
        match reply {
            redis::Value::Nil => Ok(None),
            redis::Value::Array(streams) => {
                // 兼容 `[[stream, [[id, fields]]]]` 与空/多消息形态
                for stream in streams {
                    let redis::Value::Array(parts) = stream else { continue };
                    let Some(redis::Value::Array(entries)) = parts.get(1) else { continue };
                    if let Some(first) = entries.first() {
                        return parse_entry(first).map(Some);
                    }
                }
                Ok(None)
            }
            other => Err(QueueError::Redis(format!("XREADGROUP 响应形态异常: {other:?}"))),
        }
    }

    pub async fn ack(&mut self, entry_id: &str) -> Result<(), QueueError> {
        let _: i64 = redis::cmd("XACK")
            .arg(&self.stream)
            .arg(&self.group)
            .arg(entry_id)
            .query_async(&mut self.conn)
            .await?;
        Ok(())
    }

    /// 失败重试：未耗尽 → 只写 `kb_job` 退避时间并 XACK（不立即 XADD，由
    /// [`enqueue_due_delayed`] 到期重投）；耗尽 → `kb_job` 置 failed、Job 进死信流、XACK 原消息。
    pub async fn retry_or_dead(
        &mut self,
        pool: &Pool,
        entry_id: &str,
        job: &Job,
        max_retries: u32,
        error: &str,
        backoff_secs: &[u64],
    ) -> Result<RetryOutcome, QueueError> {
        let attempts_new = job.attempts + 1;
        if attempts_new <= max_retries {
            let delay = backoff_secs
                .get((attempts_new - 1) as usize)
                .copied()
                .unwrap_or(0);
            let next_attempt_at = Local::now().naive_local() + Duration::seconds(delay as i64);
            pool.execute(
                "UPDATE kb_job SET attempts = ?, status = 0, error = ?, next_attempt_at = ?, \
                 updated_at = NOW() WHERE id = ?",
                &[
                    DbValue::from(attempts_new as i32),
                    DbValue::from(error),
                    DbValue::from(next_attempt_at),
                    DbValue::from(job.id),
                ],
            )
            .await?;
            self.ack(entry_id).await?;
            Ok(RetryOutcome::Delayed { next_attempt_at })
        } else {
            let dead_job = Job { attempts: attempts_new, ..job.clone() };
            pool.execute(
                "UPDATE kb_job SET attempts = ?, status = 3, error = ?, updated_at = NOW() WHERE id = ?",
                &[
                    DbValue::from(attempts_new as i32),
                    DbValue::from(error),
                    DbValue::from(job.id),
                ],
            )
            .await?;
            enqueue(&mut self.conn, &format!("{}:dead", self.stream), &dead_job).await?;
            self.ack(entry_id).await?;
            Ok(RetryOutcome::Dead)
        }
    }

    /// 把 idle 超过 `min_idle_ms` 的 pending 消息收归本消费者（租约回收），返回其 id 与 Job。
    pub async fn reclaim_stale(&mut self, min_idle_ms: u64) -> Result<Vec<(String, Job)>, QueueError> {
        let mut out = Vec::new();
        let mut cursor = "0-0".to_string();
        loop {
            let reply: redis::Value = redis::cmd("XAUTOCLAIM")
                .arg(&self.stream)
                .arg(&self.group)
                .arg(&self.consumer)
                .arg(min_idle_ms)
                .arg(&cursor)
                .arg("COUNT")
                .arg(10)
                .query_async(&mut self.conn)
                .await?;
            let redis::Value::Array(parts) = reply else {
                return Err(QueueError::Redis(format!("XAUTOCLAIM 响应形态异常: {reply:?}")));
            };
            let Some(next) = parts.first().and_then(bulk_string) else { break };
            if let Some(redis::Value::Array(entries)) = parts.get(1) {
                for entry in entries {
                    out.push(parse_entry(entry)?);
                }
            }
            if next == "0-0" {
                break;
            }
            cursor = next;
        }
        Ok(out)
    }
}

/// 按时间窗口安全裁剪 stream：`XTRIM MINID ~ <cutoff>`。
///
/// 有消费组时阈值被最老 pending 条目的 id 封顶（`XPENDING` 摘要的 min id），
/// 因此 pending / 待重试消息永远不会被裁掉；死信流没有消费组时传 `group = None`。
/// 注意 `~` 是近似裁剪，只整包（~100 条）回收宏节点，这是 Redis 的既定语义。
pub async fn trim_stream_safe<C: ConnectionLike>(
    conn: &mut C,
    stream: &str,
    group: Option<&str>,
    older_than_ms: u64,
) -> Result<usize, QueueError> {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let mut threshold_ms = now_ms.saturating_sub(older_than_ms);
    if let Some(group) = group {
        let pending: Result<redis::Value, redis::RedisError> = redis::cmd("XPENDING")
            .arg(stream)
            .arg(group)
            .query_async(conn)
            .await;
        match pending {
            Ok(redis::Value::Array(parts)) => {
                let count = match parts.first() {
                    Some(redis::Value::Int(n)) => *n,
                    _ => 0,
                };
                if count > 0 {
                    let Some(min_id) = parts.get(1).and_then(bulk_string) else { return Ok(0) };
                    let Some((min_ms, _)) = parse_stream_id(&min_id) else { return Ok(0) };
                    threshold_ms = threshold_ms.min(min_ms);
                }
            }
            Ok(_) => {}
            // 消费组不存在（空流/尚未建组）时没有 pending 需要保护
            Err(e) if e.to_string().contains("NOGROUP") => {}
            Err(e) => return Err(e.into()),
        }
    }
    let exists: i64 = redis::cmd("EXISTS").arg(stream).query_async(conn).await?;
    if exists == 0 {
        return Ok(0);
    }
    let trimmed: i64 = redis::cmd("XTRIM")
        .arg(stream)
        .arg("MINID")
        .arg("~")
        .arg(format!("{threshold_ms}-0"))
        .query_async(conn)
        .await?;
    Ok(trimmed.max(0) as usize)
}

fn parse_entry(v: &redis::Value) -> Result<(String, Job), QueueError> {
    let redis::Value::Array(parts) = v else {
        return Err(QueueError::Redis(format!("stream entry 形态异常: {v:?}")));
    };
    let id = parts
        .first()
        .and_then(bulk_string)
        .ok_or_else(|| QueueError::Redis(format!("stream entry 缺 id: {v:?}")))?;
    let fields = parts
        .get(1)
        .ok_or_else(|| QueueError::Redis(format!("stream entry 缺字段: {v:?}")))?;
    let mut body: Option<String> = None;
    match fields {
        redis::Value::Array(kv) => {
            for pair in kv.chunks(2) {
                if let (Some(k), Some(val)) =
                    (pair.first().and_then(bulk_string), pair.get(1).and_then(bulk_string))
                {
                    if k == JOB_FIELD {
                        body = Some(val);
                        break;
                    }
                }
            }
        }
        redis::Value::Map(kv) => {
            for (k, val) in kv {
                if bulk_string(k).as_deref() == Some(JOB_FIELD) {
                    body = bulk_string(val);
                    break;
                }
            }
        }
        _ => {}
    }
    let body = body.ok_or_else(|| QueueError::Json(format!("stream entry 缺 {JOB_FIELD} 字段: {v:?}")))?;
    Ok((id, job_from_json(&body)?))
}

fn bulk_string(v: &redis::Value) -> Option<String> {
    match v {
        redis::Value::BulkString(b) => String::from_utf8(b.clone()).ok(),
        redis::Value::SimpleString(s) => Some(s.clone()),
        _ => None,
    }
}

fn parse_stream_id(s: &str) -> Option<(u64, u64)> {
    let (ms, seq) = s.split_once('-')?;
    Some((ms.parse().ok()?, seq.parse().ok()?))
}
