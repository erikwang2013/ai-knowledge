// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! 孤儿对象清扫：删除超过宽限期且在 DB 中无引用的 raw/、parsed/、kb/ 最终对象。

use std::time::{Duration, SystemTime};

use ai_index::storage::ObjectMeta;
use bee_orm::Value;

use super::common;
use super::{JobError, WorkerCtx};

pub const ORPHAN_GRACE_SECS: u64 = 86_400;
const MAX_PER_ROUND: usize = 200;
const PREFIXES: [&str; 3] = ["raw/", "parsed/", "kb/"];

pub async fn sweep_orphans(ctx: &WorkerCtx) -> Result<usize, JobError> {
    sweep_orphans_with_grace(ctx, ORPHAN_GRACE_SECS).await
}

/// 可注入宽限期的清扫实现（测试用小宽限期验证）。
pub async fn sweep_orphans_with_grace(
    ctx: &WorkerCtx,
    grace_secs: u64,
) -> Result<usize, JobError> {
    let now = SystemTime::now();
    let grace = Duration::from_secs(grace_secs);
    let mut candidates: Vec<(String, bool)> = Vec::new();
    for prefix in PREFIXES {
        let objects = ctx
            .store
            .list_prefix(prefix)
            .await
            .map_err(|e| JobError::Retry(format!("列举对象 {prefix} 失败: {e}")))?;
        for meta in objects {
            if !is_candidate(prefix, &meta) {
                continue;
            }
            let aged = now
                .duration_since(meta.last_modified)
                .map(|d| d > grace)
                .unwrap_or(false);
            if aged {
                candidates.push((meta.key, prefix == "parsed/"));
            }
        }
    }

    let mut deleted = 0usize;
    for (key, is_parsed) in candidates {
        if deleted >= MAX_PER_ROUND {
            break;
        }
        // 删除前再次确认引用数（防止列举与删除之间出现新引用）
        let rows = ctx
            .db
            .query(
                if is_parsed {
                    "SELECT COUNT(*) AS c FROM parse_cache WHERE parsed_object_key = ?"
                } else {
                    "SELECT COUNT(*) AS c FROM kb_document WHERE source_key = ?"
                },
                &[Value::from(key.as_str())],
            )
            .await
            .map_err(|e| JobError::Retry(format!("查询对象引用失败: {e}")))?;
        let refs = rows.first().map(|r| common::row_i64(r, "c")).unwrap_or(0);
        if refs > 0 {
            continue;
        }
        match ctx.store.delete(&key).await {
            Ok(()) => deleted += 1,
            Err(e) => tracing::warn!("删除孤儿对象 {key} 失败: {e}"),
        }
    }
    tracing::info!("孤儿对象清扫完成，本轮删除 {deleted} 个");
    Ok(deleted)
}

fn is_candidate(prefix: &str, meta: &ObjectMeta) -> bool {
    let key = meta.key.as_str();
    if !key.starts_with(prefix) {
        return false;
    }
    // 跳过内部/临时目录（_header、.xxx 等）与隐藏文件
    if key.split('/').any(|c| c.starts_with('_') || c.starts_with('.')) {
        return false;
    }
    if prefix == "kb/" {
        return is_final_kb_resource(key);
    }
    true
}

/// 仅清理上传插件写入的最终资源：`kb/<6 位数字>/<32 位 hex>.<ext>`。
fn is_final_kb_resource(key: &str) -> bool {
    let Some(rest) = key.strip_prefix("kb/") else { return false };
    let mut parts = rest.split('/');
    let (Some(dir), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if dir.len() != 6 || !dir.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Some((stem, ext)) = name.split_once('.') else { return false };
    if stem.len() != 32 || !stem.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    !ext.is_empty() && ext != "part" && !ext.contains('.')
}
