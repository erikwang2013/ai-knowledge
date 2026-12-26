//! 供应商级 Redis 令牌桶（按秒固定窗口计数，多副本共享）。
//!
//! key 布局 `{prefix}rl:{provider_id}:{unix_second}`；每次 `INCR`，首次写入时
//! `EXPIRE 2`（只设一次，避免每次刷新 TTL）。

use crate::error::LlmError;
use redis::aio::ConnectionManager;

pub struct Limiter {
    redis: ConnectionManager,
    key_prefix: String,
}

impl Limiter {
    pub fn new(redis: ConnectionManager, key_prefix: String) -> Self {
        Self { redis, key_prefix }
    }

    /// 申请 1 个该供应商在当前秒的配额；`rps == 0` 表示不限。
    pub async fn try_acquire_at(
        &self,
        provider_id: i64,
        rps: u32,
        now_sec: u64,
    ) -> Result<(), LlmError> {
        if rps == 0 {
            return Ok(());
        }
        let key = format!("{}rl:{}:{}", self.key_prefix, provider_id, now_sec);
        let mut conn = self.redis.clone();
        let count: i64 = redis::cmd("INCR")
            .arg(&key)
            .query_async(&mut conn)
            .await
            .map_err(|e| LlmError::Upstream(format!("redis limiter: {e}")))?;
        if count == 1 {
            let _: Result<bool, redis::RedisError> = redis::cmd("EXPIRE")
                .arg(&key)
                .arg(2)
                .query_async(&mut conn)
                .await;
        }
        if count as u32 > rps {
            Err(LlmError::RateLimited)
        } else {
            Ok(())
        }
    }
}
