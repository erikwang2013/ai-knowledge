// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! 进程级全局雪花发号器（worker 与测试辅助用；admin 仍走自己的 `Snowflake`）。

use std::sync::OnceLock;

use snowflake::{Shared, Snowflake};

static SK: OnceLock<Shared> = OnceLock::new();

/// 初始化全局发号器。重复调用或 worker/dc 越界都报错。
pub fn init(worker: i64, dc: i64) -> Result<(), String> {
    let sk = Snowflake::builder()
        .worker_id(worker)
        .datacenter_id(dc)
        .build()
        .map_err(|e| format!("snowflake worker/dc 非法: {e}"))?;
    SK.set(Shared::new(sk))
        .map_err(|_| "snowflake 已初始化，不能重复 init".to_string())
}

/// 取下一个雪花 id；未 `init` 时返回错误。
pub fn next_id() -> Result<i64, String> {
    let sk = SK
        .get()
        .ok_or_else(|| "snowflake 未初始化，请先调用 ai_store::snowflake::init".to_string())?;
    sk.id().map_err(|e| format!("雪花发号失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_validates_and_issues_ids() {
        assert!(init(32, 0).is_err(), "worker 越界应报错");
        init(1, 1).unwrap();
        assert!(init(1, 1).is_err(), "重复 init 应报错");
        let a = next_id().unwrap();
        assert!(next_id().unwrap() > a, "发号应单调递增");
    }
}
