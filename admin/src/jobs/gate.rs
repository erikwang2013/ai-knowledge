//! 定时任务互斥闸（进程内 + Redis 跨实例）与任务执行体。

use super::*;
use bee_orm::Value as DbValue;
use std::time::Duration;

/// 抢占：**只写 `last_run_at`**。整行 update 会把读快照写回 job 行，撤销管理员在
/// 执行期间改的 cron / status（任务跑一半时点「停用」会被悄悄改回启用）。
const CLAIM_SQL: &str = "UPDATE erik_job SET last_run_at = ? WHERE id = ?";

/// 收尾：**只写执行结果三列**，同样不能整行 update —— 读快照里的 cron / status /
/// last_run_at 都可能已被并发编辑或下一轮抢占改过。
const FINISH_SQL: &str =
    "UPDATE erik_job SET last_status = ?, last_msg = ?, updated_at = ? WHERE id = ?";

/// 同进程内的「已在跑」闸：手动触发改成**后台执行**后（api::job::run 里 spawn），
/// 光靠 `last_run_at` 拦不住并发 —— 它只在调度 tick 内部串行有效，连点几次触发就是
/// 几份同时跑（db_backup 叠出多份 mysqldump）。粒度是 code：同一个任务不并发，
/// 不同任务互不影响。跨实例互斥由 Redis 锁（[`Busy::acquire_shared`]）承担，
/// Redis 不可用时退回这里。
static RUNNING: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

/// 任务锁 TTL / 续期间隔：单次 Redis 故障内不会过期；进程崩溃后最多 5 分钟自动解封。
const LOCK_TTL_SECS: u64 = 300;
const LOCK_RENEW_SECS: u64 = 100;

/// 只删仍由本实例持有的锁：token 不匹配说明锁已过期被别的实例抢到，不能误删。
const RELEASE_SCRIPT: &str = r#"
if redis.call('GET', KEYS[1]) == ARGV[1] then
  return redis.call('DEL', KEYS[1])
end
return 0
"#;

/// 续期同样校验 token，避免把别人刚抢到的锁续成自己的。
const RENEW_SCRIPT: &str = r#"
if redis.call('GET', KEYS[1]) == ARGV[1] then
  return redis.call('EXPIRE', KEYS[1], ARGV[2])
end
return 0
"#;

fn lock_key(prefix: &str, code: &str) -> String {
    format!("{prefix}lock:job:{code}")
}

fn lock_token() -> String {
    let mut buf = [0u8; 16];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut buf);
    crate::util::hex_lower(&buf)
}

async fn acquire_redis(
    conn: &mut redis::aio::ConnectionManager,
    key: &str,
    token: &str,
) -> redis::RedisResult<bool> {
    let reply: Option<String> = redis::cmd("SET")
        .arg(key)
        .arg(token)
        .arg("NX")
        .arg("EX")
        .arg(LOCK_TTL_SECS)
        .query_async(conn)
        .await?;
    Ok(reply.is_some())
}

async fn release_redis(
    conn: &mut redis::aio::ConnectionManager,
    key: &str,
    token: &str,
) -> redis::RedisResult<i64> {
    redis::Script::new(RELEASE_SCRIPT)
        .key(key)
        .arg(token)
        .invoke_async(conn)
        .await
}

async fn renew_redis(
    conn: &mut redis::aio::ConnectionManager,
    key: &str,
    token: &str,
) -> redis::RedisResult<i64> {
    redis::Script::new(RENEW_SCRIPT)
        .key(key)
        .arg(token)
        .arg(LOCK_TTL_SECS)
        .invoke_async(conn)
        .await
}

struct RedisLock {
    conn: redis::aio::ConnectionManager,
    key: String,
    token: String,
}

/// 占位凭据：执行全程持有，释放时校验 token 删除 Redis 锁，再释放进程内占位。
/// 手动触发的接口在 **spawn 之前** 调 [`Busy::acquire_shared`]（失败当场 409），把
/// permit 交给 [`run_holding`]；调度循环走 [`run`]（内部自己拿）。
/// 正常路径在 [`Busy::release`] 里异步释放 Redis 锁；panic/取消时 Drop 兜底
/// （Redis 锁由 TTL + 续期兜底过期）。
pub struct Busy {
    code: &'static str,
    redis: Option<RedisLock>,
    renew: Option<tokio::task::JoinHandle<()>>,
}
impl Busy {
    /// 进程内占位（无 Redis 时的兜底，也是单测入口）。
    pub fn acquire(code: &'static str) -> Option<Self> {
        let mut v = RUNNING.lock().ok()?;
        if v.contains(&code) {
            return None;
        }
        v.push(code);
        Some(Self {
            code,
            redis: None,
            renew: None,
        })
    }

    /// 跨实例占位：先进程内闸，再取 Redis 锁（`SET NX EX` + 随机 token）。
    /// Redis 不可用时告警并退回进程内闸（保持单实例行为，不阻塞任务）。
    pub async fn acquire_shared(state: &AppState, code: &'static str) -> Option<Self> {
        let mut busy = Self::acquire(code)?;
        let mut conn = match state.redis().await {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("任务锁 {code} 取 Redis 连接失败，退回进程内锁: {e:?}");
                return Some(busy);
            }
        };
        let key = lock_key(state.cfg.redis_key_prefix(), code);
        let token = lock_token();
        match acquire_redis(&mut conn, &key, &token).await {
            Ok(true) => {
                let mut renew_conn = conn.clone();
                let renew_key = key.clone();
                let renew_token = token.clone();
                busy.renew = Some(tokio::spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(LOCK_RENEW_SECS)).await;
                        match renew_redis(&mut renew_conn, &renew_key, &renew_token).await {
                            Ok(1) => {}
                            Ok(_) => {
                                tracing::warn!("任务锁 {renew_key} 已不再由本实例持有，停止续期");
                                break;
                            }
                            Err(e) => tracing::warn!("任务锁 {renew_key} 续期失败: {e}"),
                        }
                    }
                }));
                busy.redis = Some(RedisLock { conn, key, token });
                Some(busy)
            }
            Ok(false) => None, // 别的实例持有；busy 随作用域 Drop 释放进程内占位
            Err(e) => {
                tracing::warn!("任务锁 {code} 取 Redis 失败，退回进程内锁: {e}");
                Some(busy)
            }
        }
    }

    /// 正常收尾：停续期 → 异步释放 Redis 锁（token 校验）→ Drop 释放进程内占位。
    pub async fn release(mut self) {
        if let Some(h) = self.renew.take() {
            h.abort();
        }
        if let Some(lock) = self.redis.take() {
            let mut conn = lock.conn;
            if let Err(e) = release_redis(&mut conn, &lock.key, &lock.token).await {
                tracing::warn!("释放任务锁 {} 失败（TTL 兜底过期）: {e}", lock.key);
            }
        }
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        if let Ok(mut v) = RUNNING.lock() {
            v.retain(|c| *c != self.code);
        }
        if let Some(h) = self.renew.take() {
            h.abort();
        }
        if let Some(lock) = self.redis.take()
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            handle.spawn(async move {
                let mut conn = lock.conn;
                if let Err(e) = release_redis(&mut conn, &lock.key, &lock.token).await {
                    tracing::warn!("释放任务锁 {} 失败（TTL 兜底过期）: {e}", lock.key);
                }
            });
        }
    }
}

/// 调度循环的入口：自己拿闸，拿不到就跳过（不写 job_log、不动 `last_run_at`：
/// 没执行就不是一次执行记录）。
pub async fn run(state: &AppState, job: Job, spec: &JobSpec) -> (i8, String, i64) {
    let Some(permit) = Busy::acquire_shared(state, spec.code).await else {
        return (0, format!("跳过：任务 {} 上一次还在执行中", spec.code), 0);
    };
    run_holding(state, job, spec, permit).await
}

/// 执行一个任务（**调用方已持 permit**）：抢占 → 跑 → 写 `job_log` → 回写 job 行。
/// 手动触发在接口层先 [`Busy::acquire_shared`]，拿到才 spawn 到这里 —— 这样「受理」
/// 与「占住闸」是同一个动作，不存在「接口回 200、任务体却静默跳过」的窗口。
/// permit 随任务走到函数结束（正常路径显式异步释放，异常路径由 Drop 兜底）。
pub async fn run_holding(
    state: &AppState,
    job: Job,
    spec: &JobSpec,
    permit: Busy,
) -> (i8, String, i64) {
    let started = now();
    // 抢占：先把 last_run_at 落库，同一进程的下一 tick 不会再选它。
    // 只写这一列（见 [`CLAIM_SQL`]）。
    if let Err(e) = state
        .db
        .execute(CLAIM_SQL, &[DbValue::from(started), DbValue::from(job.id)])
        .await
    {
        tracing::warn!("抢占任务 {} 失败: {e}", job.code);
    }

    let t0 = std::time::Instant::now();
    let (status, msg) = match (spec.run)(state.clone()).await {
        Ok(m) => (1i8, m),
        Err(e) => (0i8, e),
    };
    let duration_ms = t0.elapsed().as_millis() as i64;
    // 手工摘要/错误信息可能带换行或超长：列是 varchar(255)
    let msg: String = msg.replace(['\r', '\n'], " ").chars().take(255).collect();

    // 记录写失败不能影响任务本身（发号失败也一样：跳过这条记录）
    match state.next_id() {
        Ok(id) => {
            let row = JobLog {
                id,
                job_code: job.code.clone(),
                started_at: started,
                duration_ms,
                status,
                msg: msg.clone(),
            };
            if let Err(e) = row.insert(&state.db).await {
                tracing::warn!("写任务执行记录失败: {e}");
            }
        }
        Err(e) => tracing::warn!("生成任务记录 id 失败: {e:?}"),
    }

    // 收尾：只回写执行结果（见 [`FINISH_SQL`]），不碰 cron / status / last_run_at
    if let Err(e) = state
        .db
        .execute(
            FINISH_SQL,
            &[
                DbValue::from(status),
                DbValue::from(msg.clone()),
                DbValue::from(now()),
                DbValue::from(job.id),
            ],
        )
        .await
    {
        tracing::warn!("回写任务 {} 状态失败: {e}", job.code);
    }
    permit.release().await;
    (status, msg, duration_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 任务执行只写自己负责的列：整行 update 会撤销并发编辑 / 下一轮抢占。
    /// 这里把 SQL 钉死（回归时改回 `job.update()` 会立刻在这里红）。
    #[test]
    fn job_execution_writes_only_its_own_columns() {
        assert_eq!(
            CLAIM_SQL,
            "UPDATE erik_job SET last_run_at = ? WHERE id = ?"
        );
        assert_eq!(
            FINISH_SQL,
            "UPDATE erik_job SET last_status = ?, last_msg = ?, updated_at = ? WHERE id = ?"
        );
        for sql in [CLAIM_SQL, FINISH_SQL] {
            assert!(!sql.contains("cron"), "执行路径不能回写 cron: {sql}");
            assert!(!sql.contains("name"), "执行路径不能回写 name: {sql}");
        }
    }

    /// 锁键带配置前缀与任务 code；token 每次随机且为 16 字节 hex。
    #[test]
    fn lock_key_and_token_shape() {
        assert_eq!(lock_key("ak:", "db_backup"), "ak:lock:job:db_backup");
        assert_eq!(lock_key("test:", "export_run"), "test:lock:job:export_run");
        let a = lock_token();
        let b = lock_token();
        assert_eq!(a.len(), 32, "16 字节 hex: {a}");
        assert_ne!(a, b, "token 必须随机");
    }

    async fn test_redis_conn() -> Option<redis::aio::ConnectionManager> {
        let url = std::env::var("AK_TEST_REDIS_URL").ok()?;
        Some(
            crate::redis_ext::connect(&url)
                .await
                .expect("连接测试 Redis"),
        )
    }

    /// Redis 跨实例锁：SET NX 互斥、TTL 存在、错 token 既不能续期也不能释放、
    /// 释放后可重新占用。需要 AK_TEST_REDIS_URL，未设置则跳过。
    #[tokio::test]
    async fn redis_lock_acquire_release_renew_and_token_mismatch() {
        let Some(mut conn) = test_redis_conn().await else {
            eprintln!("跳过：未设置 AK_TEST_REDIS_URL");
            return;
        };
        let key = format!(
            "ak-test-{}-{}:lock:job:test",
            std::process::id(),
            crate::util::now_unix()
        );
        let token1 = lock_token();
        let token2 = lock_token();

        assert!(
            acquire_redis(&mut conn, &key, &token1).await.unwrap(),
            "首次占锁应成功"
        );
        assert!(
            !acquire_redis(&mut conn, &key, &token2).await.unwrap(),
            "已占锁时第二次应失败"
        );
        let ttl: i64 = redis::cmd("TTL")
            .arg(&key)
            .query_async(&mut conn)
            .await
            .unwrap();
        assert!(
            (1..=LOCK_TTL_SECS as i64).contains(&ttl),
            "锁必须带 TTL: {ttl}"
        );

        assert_eq!(
            renew_redis(&mut conn, &key, &token2).await.unwrap(),
            0,
            "错 token 不能续期"
        );
        assert_eq!(
            renew_redis(&mut conn, &key, &token1).await.unwrap(),
            1,
            "持有人可以续期"
        );
        assert_eq!(
            release_redis(&mut conn, &key, &token2).await.unwrap(),
            0,
            "错 token 不能释放"
        );
        let still: Option<String> = redis::cmd("GET")
            .arg(&key)
            .query_async(&mut conn)
            .await
            .unwrap();
        assert_eq!(
            still.as_deref(),
            Some(token1.as_str()),
            "错 token 释放不得删锁"
        );

        assert_eq!(
            release_redis(&mut conn, &key, &token1).await.unwrap(),
            1,
            "持有人可以释放"
        );
        assert!(
            acquire_redis(&mut conn, &key, &token2).await.unwrap(),
            "释放后可重新占用"
        );
        assert_eq!(release_redis(&mut conn, &key, &token2).await.unwrap(), 1);
    }
}
