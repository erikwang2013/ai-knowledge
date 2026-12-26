// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! 任务处理入口：加锁 → 心跳 → 按类型分发 → 收尾更新 kb_job 状态。

use std::sync::Arc;

use ai_index::qdrant::QdrantIndex;
use ai_index::storage::ObjectStore;
use ai_llm::Gateway;
use bee_orm::pool::mysql::Pool;
use futures_util::FutureExt;

use crate::conf::WorkerConf;
use crate::queue::{Job, JobKind, QueueConsumer, RetryOutcome};

mod common;
mod ingest;
mod lock;
mod orphans;
mod reembed;

pub use orphans::{ORPHAN_GRACE_SECS, sweep_orphans, sweep_orphans_with_grace};

pub struct WorkerCtx {
    pub db: Pool,
    pub redis: redis::aio::ConnectionManager,
    pub gateway: Gateway,
    pub index: QdrantIndex,
    pub store: Arc<dyn ObjectStore>,
    pub conf: WorkerConf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobError {
    Retry(String),
    Fatal(String),
}

/// 处理单个任务：终态任务直接返回 Ok；获取文档锁后执行；锁被占用时 queued 任务
/// 安排 5 秒后延迟重投，其余由调用方根据 kb_job 状态决定是否 ACK。
pub async fn handle(ctx: &WorkerCtx, job: &Job) -> Result<(), JobError> {
    if lock::is_terminal(ctx, job.id).await? {
        return Ok(());
    }
    let (scope, ref_id) = match lock::lock_target(job) {
        Ok(v) => v,
        Err(e) => {
            if let JobError::Fatal(msg) = &e {
                if let Err(err) = lock::mark_job_failed(ctx, job.id, msg).await {
                    tracing::warn!("任务 {} 标记失败状态失败: {err:?}", job.id);
                }
            }
            return Err(e);
        }
    };
    let key = format!("{}lock:{scope}:{ref_id}", ctx.conf.redis_key_prefix);
    let token = lock::new_lock_token();
    if !lock::acquire_lock(ctx, &key, &token).await? {
        lock::on_lock_busy(ctx, job.id).await;
        return Ok(());
    }
    let result = run_locked(ctx, job, &key, &token).await;
    lock::release_lock(ctx, &key, &token).await;
    result
}

async fn run_locked(ctx: &WorkerCtx, job: &Job, key: &str, token: &str) -> Result<(), JobError> {
    if !lock::mark_job_running(ctx, job.id).await? {
        // 行不存在或已被改成终态（2/3）：不执行
        return Ok(());
    }
    let _heartbeat = lock::spawn_heartbeat(ctx, job.id, key.to_string(), token.to_string());
    let res = match job.kind {
        JobKind::Ingest | JobKind::Reindex => ingest::run(ctx, job).await,
        JobKind::ChunkReembed => reembed::run(ctx, job).await,
        JobKind::Summarize => Err(JobError::Fatal("summarize 未实现".into())),
    };
    match res {
        Ok(()) => {
            lock::mark_job_done(ctx, job.id).await?;
            Ok(())
        }
        Err(JobError::Fatal(msg)) => {
            lock::mark_job_failed(ctx, job.id, &msg).await?;
            Err(JobError::Fatal(msg))
        }
        Err(e @ JobError::Retry(_)) => Err(e),
    }
}

/// 消费者侧包装：捕获 panic，按 handle 结果与 kb_job 状态决定 ACK / 重试 / 死信。
pub async fn execute_job(
    ctx: &WorkerCtx,
    consumer: &mut QueueConsumer,
    entry_id: &str,
    job: &Job,
) -> Result<(), JobError> {
    let outcome = std::panic::AssertUnwindSafe(handle(ctx, job))
        .catch_unwind()
        .await;
    let result = match outcome {
        Ok(r) => r,
        Err(payload) => Err(JobError::Retry(format!(
            "任务 panic: {}",
            common::panic_message(payload)
        ))),
    };
    match result {
        Ok(()) => {
            let ack = match lock::job_state(ctx, job.id).await? {
                None => true,               // 任务行已删除：旧消息直接 ACK
                Some((2 | 3, _)) => true,   // 终态（含重投的终态消息）直接 ACK
                Some((0, true)) => true,    // 锁忙已安排延迟重投：ACK 当前消息
                Some(_) => false,           // 运行中（1）或无调度排队：保持 pending
            };
            if ack {
                consumer
                    .ack(entry_id)
                    .await
                    .map_err(|e| JobError::Retry(format!("ACK 失败: {e}")))?;
            }
            Ok(())
        }
        Err(JobError::Fatal(msg)) => {
            lock::mark_job_failed(ctx, job.id, &msg).await?;
            consumer
                .ack(entry_id)
                .await
                .map_err(|e| JobError::Retry(format!("ACK 失败: {e}")))?;
            Err(JobError::Fatal(msg))
        }
        Err(JobError::Retry(msg)) => {
            let res = consumer
                .retry_or_dead(
                    &ctx.db,
                    entry_id,
                    job,
                    ctx.conf.max_retries,
                    &msg,
                    &ctx.conf.retry_backoff_secs,
                )
                .await;
            match res {
                Ok(RetryOutcome::Dead) => {
                    lock::fail_doc_on_dead(ctx, job, &msg).await;
                    Err(JobError::Retry(msg))
                }
                Ok(_) => Err(JobError::Retry(msg)),
                Err(e) => Err(JobError::Retry(format!("重试入队失败: {e}"))),
            }
        }
    }
}
