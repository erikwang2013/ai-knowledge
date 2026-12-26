//! `/metrics` 数据库表占用指标（60s 缓存）。

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use crate::state::AppState;

/// 数据表占用（`information_schema.tables`）缓存：抓取频繁，60s 内不重复查库。
#[derive(Clone)]
pub(super) struct DbTableStat {
    table: String,
    rows: i64,
    bytes: i64,
}

type DbTableCache = std::sync::Mutex<Option<(Instant, Vec<DbTableStat>)>>;
static DB_CACHE: LazyLock<DbTableCache> = LazyLock::new(|| std::sync::Mutex::new(None));
const DB_CACHE_TTL: Duration = Duration::from_secs(60);

pub(super) async fn db_table_stats(state: &AppState) -> Vec<DbTableStat> {
    {
        let guard = DB_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, stats)) = guard.as_ref()
            && at.elapsed() < DB_CACHE_TTL
        {
            return stats.clone();
        }
    }
    let rows = state
        .db
        .query(
            "SELECT table_name AS tbl, table_rows AS rows_est, \
             (data_length + index_length) AS size_bytes \
             FROM information_schema.tables WHERE table_schema = DATABASE() \
             ORDER BY size_bytes DESC LIMIT 100",
            &[],
        )
        .await;
    let stats: Vec<DbTableStat> = match rows {
        Ok(rows) => rows
            .iter()
            .map(|r| DbTableStat {
                table: r
                    .get("tbl")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                rows: r.get("rows_est").and_then(|v| v.as_i64()).unwrap_or(0),
                bytes: r.get("size_bytes").and_then(|v| v.as_i64()).unwrap_or(0),
            })
            .filter(|s| !s.table.is_empty())
            .collect(),
        Err(e) => {
            tracing::warn!("采集数据库表大小指标失败: {e}");
            return DB_CACHE
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
        }
    };
    let mut guard = DB_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some((Instant::now(), stats.clone()));
    stats
}

fn escape_label(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('"', "\\\"")
}

pub(super) fn append_db_metrics(out: &mut String, stats: &[DbTableStat]) {
    if stats.is_empty() {
        return;
    }
    out.push_str("# HELP db_table_size_bytes 数据库表占用（数据+索引，字节）\n");
    out.push_str("# TYPE db_table_size_bytes gauge\n");
    for s in stats {
        out.push_str(&format!(
            "db_table_size_bytes{{table=\"{}\"}} {}\n",
            escape_label(&s.table),
            s.bytes.max(0)
        ));
    }
    out.push_str("# HELP db_table_rows_est 数据库表行数（InnoDB 估算值）\n");
    out.push_str("# TYPE db_table_rows_est gauge\n");
    for s in stats {
        out.push_str(&format!(
            "db_table_rows_est{{table=\"{}\"}} {}\n",
            escape_label(&s.table),
            s.rows.max(0)
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 数据库表大小指标：标签转义、数值输出、空列表不输出。
    #[test]
    fn db_table_metrics_are_rendered() {
        let mut out = String::new();
        append_db_metrics(
            &mut out,
            &[DbTableStat {
                table: "erik_kb_chunk".into(),
                rows: 10,
                bytes: 2048,
            }],
        );
        assert!(
            out.contains("db_table_size_bytes{table=\"erik_kb_chunk\"} 2048\n"),
            "{out}"
        );
        assert!(
            out.contains("db_table_rows_est{table=\"erik_kb_chunk\"} 10\n"),
            "{out}"
        );
        let mut empty = String::new();
        append_db_metrics(&mut empty, &[]);
        assert!(empty.is_empty());
        let mut escaped = String::new();
        append_db_metrics(
            &mut escaped,
            &[DbTableStat {
                table: "a\"b".into(),
                rows: 1,
                bytes: 1,
            }],
        );
        assert!(escaped.contains("table=\"a\\\"b\""), "{escaped}");
    }
}
