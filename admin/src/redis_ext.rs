// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! Redis 连接辅助。`ConnectionManager` 内部维护单连接并可自动重连，
//! 克隆廉价；启动时不建连（见 [`crate::state::AppState::redis`]）。

use redis::aio::ConnectionManager;

pub async fn connect(url: &str) -> Result<ConnectionManager, redis::RedisError> {
    let client = redis::Client::open(url)?;
    ConnectionManager::new(client).await
}
