//! Redis 连接辅助。`ConnectionManager` 内部维护单连接并可自动重连，
//! 克隆廉价；启动时不建连（见 [`crate::state::AppState::redis`]）。
//!
//! 另含平台账号的限流存储 [`RedisThrottleStore`]（security-rust 4 的 [`ThrottleStore`]）：
//! 同步 `redis::Client` + `Mutex<Option<Connection>>`，断线下次请求重建 —— 与
//! poster-rust 的 `RedisStorage` 同一套路；`Client::open` 不建连，Redis 不可达时服务照常启动。

use redis::aio::ConnectionManager;
use security_rust::throttle::{
    MemoryThrottleStore, StoreError, Throttle, ThrottleDecision, ThrottleOutcome, ThrottleStore,
};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub async fn connect(url: &str) -> Result<ConnectionManager, redis::RedisError> {
    let client = redis::Client::open(url)?;
    // 默认退避 6 次 × 最长 60s，Redis 不可达时首个请求要挂几分钟；这里只重试 1 次并压
    // 低延迟上限，快速返回 Err 让调用方降级（如任务入队标失败）。
    let cfg = redis::aio::ConnectionManagerConfig::new()
        .set_number_of_retries(1)
        .set_max_delay(300)
        .set_connection_timeout(Duration::from_secs(2))
        .set_response_timeout(Duration::from_secs(5));
    ConnectionManager::new_with_config(client, cfg).await
}

/// 单次建连 / 命令的超时上限（与 poster 的 RedisStorage 一致）。
const OP_TIMEOUT: Duration = Duration::from_secs(5);

/// 同秒多次失败的 ZSET member 去重（同一秒内 ZADD 相同 member 会覆盖而不是新增）。
static SEQ: AtomicU64 = AtomicU64::new(0);

/// 封禁只延长不缩短，且 TTL 用 Redis 服务端时钟算（避免客户端时钟偏差）。
/// `ttl <= 0` 的 until 直接忽略：不能留下没有 EXPIRE 的永久键。
const BAN_SCRIPT: &str = r#"
local cur = tonumber(redis.call('GET', KEYS[1]) or '0')
local until_ts = tonumber(ARGV[1])
local ttl = until_ts - tonumber(redis.call('TIME')[1])
if until_ts > cur and ttl > 0 then
  redis.call('SET', KEYS[1], ARGV[1], 'EX', ttl)
end
return 0
"#;

/// 平台账号限流状态（失败时间窗 ZSET + 封禁截止时间键），多实例共享。
///
/// 键布局：`{prefix}throttle:{key}`（ZSET，score=失败时刻）与
/// `{prefix}throttle:{key}:b`（封禁截止 unix 秒）。两者都带 TTL，Redis 自动过期。
pub struct RedisThrottleStore {
    client: redis::Client,
    prefix: String,
    conn: Mutex<Option<redis::Connection>>,
}

impl RedisThrottleStore {
    /// 只解析 URL，不建连：Redis 暂时不可达也不阻断启动（请求期 `Unavailable` 放行）。
    pub fn new(url: &str, prefix: &str) -> Result<Self, redis::RedisError> {
        Ok(Self {
            client: redis::Client::open(url)?,
            prefix: prefix.to_string(),
            conn: Mutex::new(None),
        })
    }

    fn fkey(&self, key: &str) -> String {
        format!("{}throttle:{key}", self.prefix)
    }

    fn bkey(&self, key: &str) -> String {
        format!("{}throttle:{key}:b", self.prefix)
    }

    /// 连接丢了就重建；命令失败丢弃连接（下次重建）并映射成 `Unavailable`。
    fn with_conn<T>(
        &self,
        op: impl FnOnce(&mut redis::Connection) -> redis::RedisResult<T>,
    ) -> Result<T, StoreError> {
        let mut guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let conn = match self.client.get_connection_with_timeout(OP_TIMEOUT) {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!("Redis 限流连接失败: {e}");
                    return Err(StoreError::Unavailable);
                }
            };
            let _ = conn.set_write_timeout(Some(OP_TIMEOUT));
            let _ = conn.set_read_timeout(Some(OP_TIMEOUT));
            *guard = Some(conn);
        }
        let conn = guard.as_mut().expect("上面刚补齐");
        match op(conn) {
            Ok(v) => Ok(v),
            Err(e) => {
                tracing::warn!("Redis 限流命令失败: {e}");
                *guard = None;
                Err(StoreError::Unavailable)
            }
        }
    }
}

/// 管理员登录失败锁定的存储后端：生产默认 Redis（多实例共享），
/// 单实例/测试可用 `[auth] throttle_store = memory`。
pub enum LoginThrottle {
    Memory(Arc<Throttle<MemoryThrottleStore>>),
    Redis(Arc<Throttle<RedisThrottleStore>>),
}

impl LoginThrottle {
    pub fn check_any(&self, keys: &[&str], now: u64) -> ThrottleDecision {
        match self {
            Self::Memory(t) => t.check_any(keys, now),
            Self::Redis(t) => t.check_any(keys, now),
        }
    }

    pub fn record_failure(&self, key: &str, now: u64) -> Result<ThrottleOutcome, StoreError> {
        match self {
            Self::Memory(t) => t.record_failure(key, now),
            Self::Redis(t) => t.record_failure(key, now),
        }
    }

    pub fn record_success(&self, key: &str) -> Result<(), StoreError> {
        match self {
            Self::Memory(t) => t.record_success(key),
            Self::Redis(t) => t.record_success(key),
        }
    }

    /// Redis 键自带 TTL，无需周期清扫；内存实现需要。
    pub fn purge_expired(&self, now: u64) -> Result<usize, StoreError> {
        match self {
            Self::Memory(t) => t.purge_expired(now),
            Self::Redis(_) => Ok(0),
        }
    }
}

impl ThrottleStore for RedisThrottleStore {
    fn record_failure(&self, key: &str, now: u64, window_secs: u64) -> Result<u32, StoreError> {
        let fkey = self.fkey(key);
        let cutoff = now.saturating_sub(window_secs);
        let member = format!(
            "{now}:{}:{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        );
        // 失败键按最新一次失败续窗口，窗口滑过后整键自然过期
        let ttl = window_secs.max(1);
        let count = self.with_conn(|conn| {
            let (count,): (i64,) = redis::pipe()
                .atomic()
                .cmd("ZREMRANGEBYSCORE")
                .arg(&fkey)
                .arg("-inf")
                .arg(cutoff)
                .ignore()
                .cmd("ZADD")
                .arg(&fkey)
                .arg(now)
                .arg(&member)
                .ignore()
                .cmd("ZCARD")
                .arg(&fkey)
                .cmd("EXPIRE")
                .arg(&fkey)
                .arg(ttl)
                .ignore()
                .query(conn)?;
            Ok(count)
        })?;
        Ok(count.clamp(0, u32::MAX as i64) as u32)
    }

    fn failure_count(&self, key: &str, now: u64, window_secs: u64) -> Result<u32, StoreError> {
        let fkey = self.fkey(key);
        let cutoff = now.saturating_sub(window_secs);
        // 开区间 `(cutoff`：与内存实现「只保留 t > cutoff」一致
        let count: i64 = self.with_conn(|conn| {
            redis::cmd("ZCOUNT")
                .arg(&fkey)
                .arg(format!("({cutoff}"))
                .arg("+inf")
                .query(conn)
        })?;
        Ok(count.clamp(0, u32::MAX as i64) as u32)
    }

    fn is_banned(&self, key: &str, _now: u64) -> Result<Option<u64>, StoreError> {
        let bkey = self.bkey(key);
        self.with_conn(|conn| redis::cmd("GET").arg(&bkey).query(conn))
    }

    fn ban(&self, key: &str, until: u64) -> Result<(), StoreError> {
        let bkey = self.bkey(key);
        self.with_conn(|conn| {
            redis::Script::new(BAN_SCRIPT)
                .key(&bkey)
                .arg(until)
                .invoke::<i64>(conn)
        })?;
        Ok(())
    }

    fn clear_failures(&self, key: &str) -> Result<(), StoreError> {
        let fkey = self.fkey(key);
        self.with_conn(|conn| redis::cmd("DEL").arg(&fkey).query::<i64>(conn))?;
        Ok(())
    }

    fn reset(&self, key: &str) -> Result<(), StoreError> {
        let fkey = self.fkey(key);
        let bkey = self.bkey(key);
        self.with_conn(|conn| redis::cmd("DEL").arg(&fkey).arg(&bkey).query::<i64>(conn))?;
        Ok(())
    }

    fn purge_expired(&self, now: u64) -> Result<usize, StoreError> {
        // 失败键自带 TTL；只剩封禁键，扫出来删掉已过期的（防御 Lua 之外写入的脏值）
        let pattern = format!("{}throttle:*:b", self.prefix);
        self.with_conn(|conn| {
            let mut cursor: u64 = 0;
            let mut removed = 0usize;
            loop {
                let (next, keys): (u64, Vec<String>) = redis::cmd("SCAN")
                    .arg(cursor)
                    .arg("MATCH")
                    .arg(&pattern)
                    .arg("COUNT")
                    .arg(100)
                    .query(conn)?;
                for k in keys {
                    let until: Option<u64> = redis::cmd("GET").arg(&k).query(conn)?;
                    if until.is_none_or(|u| u <= now) {
                        let n: i64 = redis::cmd("DEL").arg(&k).query(conn)?;
                        removed += n.max(0) as usize;
                    }
                }
                cursor = next;
                if cursor == 0 {
                    break;
                }
            }
            Ok(removed)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试 Redis 由 `AK_TEST_REDIS_URL` 指定（未设置则跳过：不连本机默认库）。
    fn test_store() -> Option<RedisThrottleStore> {
        let url = std::env::var("AK_TEST_REDIS_URL").ok()?;
        let prefix = format!(
            "ak-test-{}-{}:",
            std::process::id(),
            crate::util::now_unix()
        );
        Some(RedisThrottleStore::new(&url, &prefix).expect("redis url 合法"))
    }

    #[test]
    fn keys_use_prefix_and_throttle_namespace() {
        let s =
            RedisThrottleStore::new("redis://127.0.0.1:1/0", "ak:").expect("只解析 URL，不建连");
        assert_eq!(s.fkey("user:alice"), "ak:throttle:user:alice");
        assert_eq!(s.bkey("user:alice"), "ak:throttle:user:alice:b");
    }

    #[test]
    fn redis_throttle_store_window_ban_and_reset() {
        let Some(store) = test_store() else {
            eprintln!("跳过：未设置 AK_TEST_REDIS_URL");
            return;
        };
        let key = "k";
        let now = crate::util::now_unix();
        // 窗口内：旧的滑出、新的计入
        assert_eq!(store.record_failure(key, now - 100, 60).unwrap(), 1);
        assert_eq!(
            store.failure_count(key, now - 50, 60).unwrap(),
            1,
            "t=now-100 仍在窗口内"
        );
        assert_eq!(
            store.failure_count(key, now, 60).unwrap(),
            0,
            "t=now-100 已滑出窗口"
        );
        assert_eq!(store.record_failure(key, now, 60).unwrap(), 1);
        assert_eq!(
            store.record_failure(key, now, 60).unwrap(),
            2,
            "同秒两次失败不互相覆盖"
        );
        assert_eq!(store.failure_count(key, now, 60).unwrap(), 2);

        // 封禁只延长不缩短；过期时间不写永久键
        store.ban(key, now - 10).unwrap();
        assert_eq!(store.is_banned(key, now).unwrap(), None, "ttl <= 0 不落键");
        store.ban(key, now + 30).unwrap();
        assert_eq!(store.is_banned(key, now).unwrap(), Some(now + 30));
        store.ban(key, now + 10).unwrap();
        assert_eq!(
            store.is_banned(key, now).unwrap(),
            Some(now + 30),
            "更早的 until 被忽略"
        );
        store.ban(key, now + 100).unwrap();
        assert_eq!(store.is_banned(key, now).unwrap(), Some(now + 100));

        // 清失败保留封禁；reset 全清
        store.clear_failures(key).unwrap();
        assert_eq!(store.failure_count(key, now, 60).unwrap(), 0);
        assert_eq!(store.is_banned(key, now).unwrap(), Some(now + 100));
        store.reset(key).unwrap();
        assert_eq!(store.is_banned(key, now).unwrap(), None);
        assert_eq!(store.failure_count(key, now, 60).unwrap(), 0);

        // purge 清掉已过期的封禁键
        let key2 = "k2";
        store.ban(key2, now + 1).unwrap();
        assert!(store.purge_expired(now + 2).unwrap() >= 1);
        assert_eq!(
            store.is_banned(key2, now + 2).unwrap(),
            None,
            "过期封禁键已被删"
        );
        store.reset(key).unwrap();
        store.reset(key2).unwrap();
    }
}
