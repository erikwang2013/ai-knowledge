//! worker 主循环：读 stream、并发执行任务、定时重投/回收/清扫、优雅退出。

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ai_index::qdrant::QdrantIndex;
use ai_index::storage::{LocalStore, ObjectStore};
use ai_llm::Gateway;
use ai_worker::conf::WorkerConf;
use ai_worker::pipeline::{self, JobError, WorkerCtx};
use ai_worker::queue::{self, Job, QueueConsumer};
use bee_orm::Value;
use bee_orm::pool::mysql::Pool;
use redis::aio::ConnectionManager;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tracing_subscriber::EnvFilter;

const DUE_INTERVAL: Duration = Duration::from_secs(5);
const RECLAIM_INTERVAL: Duration = Duration::from_secs(30);
const HOUSEKEEPING_INTERVAL: Duration = Duration::from_secs(3600);
const READ_BLOCK_MS: u64 = 5000;
const STREAM_LEN_WARN: i64 = 10_000;

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("ai_worker 启动失败: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let _ = std::hint::black_box(ai_store::copyright::notice());
    let conf_path = std::env::var("AK_CONF").unwrap_or_else(|_| "conf/app.conf".to_string());
    let text = std::fs::read_to_string(&conf_path)
        .map_err(|e| format!("读取配置 {conf_path} 失败: {e}"))?;
    let mut conf = WorkerConf::from_ini(&text)?;
    conf.apply_env_overrides(|key| std::env::var(key).ok())?;
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .try_init();
    if !conf.worker_enabled {
        tracing::warn!("[queue] worker_enabled=false，worker 已停用，不消费任务；等待退出信号");
        shutdown_signal().await;
        return Ok(());
    }
    if conf.storage_driver != "local" {
        return Err(format!(
            "暂不支持 storage.driver={}，当前仅支持 local",
            conf.storage_driver
        ));
    }
    ai_store::snowflake::init(conf.snowflake_worker, conf.snowflake_dc)?;
    let pool = Pool::connect(&conf.db_dsn, conf.db_max_connections)
        .map_err(|e| format!("MySQL 连接失败: {e}"))?;
    let client =
        redis::Client::open(conf.redis_url.as_str()).map_err(|e| format!("Redis URL 非法: {e}"))?;
    let mut redis = ConnectionManager::new(client)
        .await
        .map_err(|e| format!("Redis 连接失败: {e}"))?;
    let index = QdrantIndex::with_timeout(
        conf.qdrant_url.clone(),
        Duration::from_millis(conf.qdrant_timeout_ms.max(1)),
    );
    let store: Arc<dyn ObjectStore> = Arc::new(
        LocalStore::new(conf.storage_dir.clone())
            .map_err(|e| format!("初始化本地存储 {} 失败: {e}", conf.storage_dir))?,
    );
    let host = std::env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "worker".to_string());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let consumer_name = format!("{host}:{}:{nanos}", std::process::id());
    let stream = conf.stream.clone();
    let group = conf.group.clone();
    let limiter = ai_llm::Limiter::new(redis.clone(), conf.redis_key_prefix.clone());
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("创建 LLM HTTP 客户端失败: {e}"))?;
    let ctx = Arc::new(WorkerCtx {
        db: pool,
        redis: redis.clone(),
        gateway: Gateway::new(http).with_limiter(limiter),
        index,
        store,
        conf,
    });
    let mut reader = QueueConsumer::new(ctx.redis.clone(), &stream, &group, &consumer_name)
        .await
        .map_err(|e| format!("初始化消费者失败: {e}"))?;

    recover_running_jobs(&ctx, &mut redis).await;

    let sem = Arc::new(Semaphore::new(ctx.conf.worker_concurrency.max(1)));
    let mut tasks: JoinSet<()> = JoinSet::new();
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);
    let mut next_due = Instant::now() + DUE_INTERVAL;
    let mut next_reclaim = Instant::now() + RECLAIM_INTERVAL;
    let mut next_housekeeping = Instant::now() + HOUSEKEEPING_INTERVAL;

    loop {
        let now = Instant::now();
        if now >= next_due {
            run_due(&ctx, &mut redis).await;
            next_due = Instant::now() + DUE_INTERVAL;
        }
        let now = Instant::now();
        if now >= next_reclaim {
            reclaim_jobs(&ctx, &mut reader, &mut tasks, &sem, &consumer_name).await;
            next_reclaim = Instant::now() + RECLAIM_INTERVAL;
        }
        let now = Instant::now();
        if now >= next_housekeeping {
            housekeeping(&ctx, &mut redis).await;
            next_housekeeping = Instant::now() + HOUSEKEEPING_INTERVAL;
        }
        while let Some(res) = tasks.try_join_next() {
            if let Err(e) = res {
                tracing::warn!("任务异常结束: {e}");
            }
        }

        let msg = if sem.available_permits() > 0 {
            let permit = match sem.clone().acquire_owned().await {
                Ok(p) => p,
                Err(_) => break,
            };
            tokio::select! {
                _ = shutdown.as_mut() => {
                    tracing::info!("收到退出信号，停止读取新任务");
                    drop(permit);
                    break;
                }
                res = reader.read_next(READ_BLOCK_MS) => (permit, res),
            }
        } else {
            let deadline = next_due.min(next_reclaim).min(next_housekeeping);
            tokio::select! {
                _ = shutdown.as_mut() => {
                    tracing::info!("收到退出信号");
                    break;
                }
                Some(res) = tasks.join_next() => {
                    if let Err(e) = res {
                        tracing::warn!("任务异常结束: {e}");
                    }
                    continue;
                }
                _ = tokio::time::sleep_until(deadline) => continue,
            }
        };
        let (permit, res) = msg;
        match res {
            Ok(Some((entry_id, job))) => {
                spawn_job(&mut tasks, &ctx, entry_id, job, permit, &consumer_name);
            }
            Ok(None) => drop(permit),
            Err(e) => {
                drop(permit);
                tracing::warn!("读取任务失败: {e}");
                tokio::select! {
                    _ = shutdown.as_mut() => break,
                    _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                }
            }
        }
    }

    tracing::info!("等待 {} 个在途任务结束", tasks.len());
    let deadline = Instant::now() + Duration::from_secs(5);
    while !tasks.is_empty() {
        match tokio::time::timeout_at(deadline, tasks.join_next()).await {
            Ok(Some(res)) => {
                if let Err(e) = res {
                    tracing::warn!("任务异常结束: {e}");
                }
            }
            Ok(None) => break,
            Err(_) => {
                tracing::warn!("等待在途任务超时，强制中止剩余任务");
                tasks.abort_all();
                break;
            }
        }
    }
    Ok(())
}

/// 退出信号：Ctrl-C 或 Unix SIGTERM（容器 stop / systemd 发 SIGTERM）。
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::warn!("监听 Ctrl-C 失败: {e}");
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(e) => {
                tracing::warn!("监听 SIGTERM 失败: {e}");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

fn spawn_job(
    tasks: &mut JoinSet<()>,
    ctx: &Arc<WorkerCtx>,
    entry_id: String,
    job: Job,
    permit: OwnedSemaphorePermit,
    consumer_name: &str,
) {
    let ctx = ctx.clone();
    let consumer_name = consumer_name.to_string();
    let stream = ctx.conf.stream.clone();
    let group = ctx.conf.group.clone();
    tasks.spawn(async move {
        let _permit = permit;
        let mut consumer =
            match QueueConsumer::new(ctx.redis.clone(), &stream, &group, &consumer_name).await {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!("任务 {} 创建消费者失败: {e}", job.id);
                    return;
                }
            };
        match pipeline::execute_job(&ctx, &mut consumer, &entry_id, &job).await {
            Ok(()) => tracing::info!("任务 {} ({}) 完成", job.id, job.kind.as_str()),
            Err(JobError::Fatal(msg)) => {
                tracing::warn!("任务 {} ({}) 终止失败: {msg}", job.id, job.kind.as_str())
            }
            Err(JobError::Retry(msg)) => {
                tracing::warn!("任务 {} ({}) 稍后重试: {msg}", job.id, job.kind.as_str())
            }
        }
    });
}

/// 启动恢复：运行中超过 10 分钟未更新的任务视为前进程遗留，重新入队并重置为 queued。
async fn recover_running_jobs(ctx: &Arc<WorkerCtx>, redis: &mut ConnectionManager) {
    let rows = match ctx
        .db
        .query(
            "SELECT * FROM erik_kb_job WHERE status = 1 AND updated_at < DATE_SUB(NOW(), INTERVAL 10 MINUTE)",
            &[],
        )
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("启动恢复查询失败: {e}");
            return;
        }
    };
    for row in rows {
        let Some(job) = queue::job_from_row(&row) else {
            tracing::warn!("启动恢复跳过无法解析的任务行");
            continue;
        };
        match queue::enqueue(redis, &ctx.conf.stream, &job).await {
            Ok(entry_id) => {
                if let Err(e) = ctx
                    .db
                    .execute(
                        "UPDATE erik_kb_job SET status = 0, stream_entry_id = ?, updated_at = NOW() WHERE id = ? AND status = 1",
                        &[Value::from(entry_id.as_str()), Value::from(job.id)],
                    )
                    .await
                {
                    tracing::warn!("启动恢复回写任务 {} 失败: {e}", job.id);
                } else {
                    tracing::info!("启动恢复重投任务 {}", job.id);
                }
            }
            Err(e) => tracing::warn!("启动恢复重投任务 {} 失败: {e}", job.id),
        }
    }
}

async fn run_due(ctx: &Arc<WorkerCtx>, redis: &mut ConnectionManager) {
    match queue::enqueue_due_delayed(&ctx.db, redis, &ctx.conf.stream).await {
        Ok(n) if n > 0 => tracing::info!("重投到期延迟任务 {n} 条"),
        Ok(_) => {}
        Err(e) => tracing::warn!("扫描到期延迟任务失败: {e}"),
    }
}

#[allow(clippy::too_many_arguments)]
async fn reclaim_jobs(
    ctx: &Arc<WorkerCtx>,
    reader: &mut QueueConsumer,
    tasks: &mut JoinSet<()>,
    sem: &Arc<Semaphore>,
    consumer_name: &str,
) {
    let available = sem.available_permits();
    if available == 0 {
        return;
    }
    let jobs = match reader
        .reclaim_stale_limit(ctx.conf.reclaim_idle_ms, available)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!("回收滞留任务失败: {e}");
            return;
        }
    };
    let fresh_secs = ctx
        .conf
        .heartbeat_secs
        .max(1)
        .saturating_mul(2)
        .min(i64::MAX as u64) as i64;
    for (entry_id, job) in jobs {
        let rows = match ctx
            .db
            .query(
                "SELECT \
                   CASE WHEN status = 1 AND updated_at IS NOT NULL \
                     AND TIMESTAMPDIFF(SECOND, updated_at, NOW()) <= ? THEN 1 ELSE 0 END AS fresh, \
                   CASE WHEN next_attempt_at IS NOT NULL AND next_attempt_at > NOW() THEN 1 ELSE 0 END AS delayed \
                 FROM erik_kb_job WHERE id = ?",
                &[Value::from(fresh_secs), Value::from(job.id)],
            )
            .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!("检查任务 {} 状态失败: {e}", job.id);
                continue;
            }
        };
        let flag = |key: &str| {
            rows.first()
                .and_then(|r| r.get(key))
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                > 0
        };
        if flag("fresh") {
            tracing::debug!("任务 {} 仍在运行且心跳新鲜，保留 pending 不重投", job.id);
            continue;
        }
        // 延迟重试尚未到期：留在 pending，不 ACK，等 enqueue_due_delayed 重投新消息
        if flag("delayed") {
            tracing::debug!("任务 {} 退避中，保留 pending 等待到期重投", job.id);
            continue;
        }
        let Ok(permit) = sem.clone().try_acquire_owned() else {
            break;
        };
        spawn_job(tasks, ctx, entry_id, job, permit, consumer_name);
    }
}

/// 每小时：清扫孤儿对象、裁剪主 stream 与死信流，并检查 stream 长度。
async fn housekeeping(ctx: &Arc<WorkerCtx>, redis: &mut ConnectionManager) {
    match pipeline::sweep_orphans(ctx).await {
        Ok(n) => tracing::info!("孤儿对象清扫完成，删除 {n} 个"),
        Err(e) => tracing::warn!("孤儿对象清扫失败: {e:?}"),
    }
    let older_ms = ctx.conf.stream_trim_secs.saturating_mul(1000);
    match queue::trim_stream_safe(redis, &ctx.conf.stream, Some(&ctx.conf.group), older_ms).await {
        Ok(n) => tracing::info!("裁剪 stream {} 删除 {n} 条", ctx.conf.stream),
        Err(e) => tracing::warn!("裁剪 stream 失败: {e}"),
    }
    let dead = format!("{}:dead", ctx.conf.stream);
    match queue::trim_stream_safe(redis, &dead, None, older_ms).await {
        Ok(n) => tracing::info!("裁剪死信流 {dead} 删除 {n} 条"),
        Err(e) => tracing::warn!("裁剪死信流 {dead} 失败: {e}"),
    }
    for name in [&ctx.conf.stream, &dead] {
        let res: Result<i64, redis::RedisError> =
            redis::cmd("XLEN").arg(name).query_async(redis).await;
        match res {
            Ok(len) if len > STREAM_LEN_WARN => {
                tracing::warn!("stream {name} 长度 {len} 超过 {STREAM_LEN_WARN}");
            }
            Ok(len) => tracing::info!("stream {name} 长度 {len}"),
            Err(e) => tracing::warn!("查询 stream {name} 长度失败: {e}"),
        }
    }
}
