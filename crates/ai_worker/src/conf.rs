//! worker 配置：与 admin 共用同一份 INI（`admin/conf/app.conf`）。
//!
//! 只读 worker 用到的节/键；默认值与 admin 侧 `AppConfig` 保持一致（见 development-plan §3.3）。
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct WorkerConf {
    pub db_dsn: String,
    /// `[db] max_connections`：与 admin 同一口径，默认 10，必须 > 0。
    pub db_max_connections: u32,
    pub redis_url: String,
    pub redis_key_prefix: String,
    pub qdrant_url: String,
    pub storage_driver: String,
    pub storage_dir: String,
    pub stream: String,
    pub group: String,
    pub max_retries: u32,
    pub worker_concurrency: usize,
    pub heartbeat_secs: u64,
    pub reclaim_idle_ms: u64,
    pub retry_backoff_secs: Vec<u64>,
    pub stream_trim_secs: u64,
    /// 消费开关（`[queue] worker_enabled`，默认 true）：false 时 worker 启动后不消费任务、等待退出信号。
    pub worker_enabled: bool,
    pub parse_timeout_secs: u64,
    pub snowflake_worker: i64,
    pub snowflake_dc: i64,
    pub encrypt_key: String,
    pub qdrant_timeout_ms: u64,
    pub max_chunks_per_doc: usize,
    pub max_doc_tokens: usize,
    pub pdf_max_pages: usize,
}

impl WorkerConf {
    /// 解析 INI 文本（`[section]`、`key = value`，忽略空行与 `#` / `;` 注释）。
    /// 缺 `[db] dsn`（或为空）→ `Err`，其余键用默认值。
    pub fn from_ini(text: &str) -> Result<WorkerConf, String> {
        let mut map: HashMap<(String, String), String> = HashMap::new();
        let mut section = String::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some(rest) = line.strip_prefix('[') {
                let name = rest
                    .strip_suffix(']')
                    .ok_or_else(|| format!("第 {} 行节头非法: {line}", i + 1))?;
                section = name.trim().to_string();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                return Err(format!("第 {} 行缺少 '=': {line}", i + 1));
            };
            let key = k.trim();
            if key.is_empty() {
                return Err(format!("第 {} 行键为空: {line}", i + 1));
            }
            map.insert((section.clone(), key.to_string()), v.trim().to_string());
        }

        let opt = |sec: &str, key: &str, default: &str| -> String {
            map.get(&(sec.to_string(), key.to_string()))
                .cloned()
                .unwrap_or_else(|| default.to_string())
        };
        let num = |sec: &str, key: &str, default: i64| -> Result<i64, String> {
            match map.get(&(sec.to_string(), key.to_string())) {
                None => Ok(default),
                Some(v) => v
                    .parse::<i64>()
                    .map_err(|_| format!("[{sec}] {key} 必须是整数，得到 {v:?}")),
            }
        };
        let uint = |sec: &str, key: &str, default: u64| -> Result<u64, String> {
            let n = num(sec, key, default as i64)?;
            u64::try_from(n).map_err(|_| format!("[{sec}] {key} 不能为负，得到 {n}"))
        };
        let flag = |sec: &str, key: &str, default: bool| -> Result<bool, String> {
            let raw = opt(sec, key, if default { "true" } else { "false" });
            match raw.trim().to_ascii_lowercase().as_str() {
                "true" | "1" => Ok(true),
                "false" | "0" => Ok(false),
                _ => Err(format!("[{sec}] {key} 只能是 true / false，得到 {raw:?}")),
            }
        };

        let db_dsn = opt("db", "dsn", "");
        if db_dsn.is_empty() {
            return Err("缺少 [db] dsn".to_string());
        }
        let db_max_connections = u32::try_from(uint("db", "max_connections", 10)?)
            .map_err(|_| "[db] max_connections 超出 u32 范围".to_string())?;
        if db_max_connections == 0 {
            return Err("[db] max_connections 必须大于 0".to_string());
        }
        let mut retry_backoff_secs = Vec::new();
        for part in opt("queue", "retry_backoff_secs", "5,30,120")
            .split(',')
            .map(str::trim)
        {
            let secs = part.parse::<u64>().map_err(|_| {
                format!("[queue] retry_backoff_secs 每项必须是非负整数，得到 {part:?}")
            })?;
            retry_backoff_secs.push(secs);
        }
        let heartbeat_secs = uint("queue", "heartbeat_secs", 60)?;
        let reclaim_idle_ms = uint("queue", "reclaim_idle_ms", 900_000)?;
        if heartbeat_secs == 0 {
            return Err("[queue] heartbeat_secs 必须大于 0".to_string());
        }
        let heartbeat_ms = heartbeat_secs
            .checked_mul(1000)
            .ok_or_else(|| "[queue] heartbeat_secs 过大".to_string())?;
        if heartbeat_ms >= crate::pipeline::lock::LOCK_TTL_MS {
            return Err(format!(
                "[queue] heartbeat_secs * 1000 必须小于锁 TTL（{} ms），得到 {}",
                crate::pipeline::lock::LOCK_TTL_MS,
                heartbeat_ms
            ));
        }
        if reclaim_idle_ms <= heartbeat_ms {
            return Err(format!(
                "[queue] reclaim_idle_ms 必须大于 heartbeat_secs * 1000（{heartbeat_ms}），得到 {reclaim_idle_ms}"
            ));
        }
        let max_retries = u32::try_from(uint("queue", "max_retries", 3)?)
            .map_err(|_| "[queue] max_retries 超出 u32 范围".to_string())?;
        let worker_concurrency = usize::try_from(uint("queue", "worker_concurrency", 2)?)
            .map_err(|_| "[queue] worker_concurrency 超出范围".to_string())?;
        let max_chunks_per_doc = usize::try_from(uint("rag", "max_chunks_per_doc", 2000)?)
            .map_err(|_| "[rag] max_chunks_per_doc 超出范围".to_string())?;
        let max_doc_tokens = usize::try_from(uint("rag", "max_doc_tokens", 2_000_000)?)
            .map_err(|_| "[rag] max_doc_tokens 超出范围".to_string())?;
        let pdf_max_pages = usize::try_from(uint("rag", "pdf_max_pages", 2000)?)
            .map_err(|_| "[rag] pdf_max_pages 超出范围".to_string())?;

        Ok(WorkerConf {
            db_dsn,
            db_max_connections,
            redis_url: opt("redis", "url", "redis://127.0.0.1:6379/0"),
            redis_key_prefix: opt("redis", "key_prefix", "ak:"),
            qdrant_url: opt("qdrant", "url", "http://127.0.0.1:6333"),
            storage_driver: opt("storage", "driver", "local"),
            storage_dir: opt("storage", "dir", "uploads/kb"),
            stream: opt("queue", "stream", "kb:jobs"),
            group: opt("queue", "group", "kb-workers"),
            max_retries,
            worker_concurrency,
            heartbeat_secs,
            reclaim_idle_ms,
            retry_backoff_secs,
            stream_trim_secs: uint("queue", "stream_trim_secs", 86_400)?,
            worker_enabled: flag("queue", "worker_enabled", true)?,
            parse_timeout_secs: uint("rag", "parse_timeout_secs", 120)?,
            snowflake_worker: num("app", "snowflake_worker", 0)?,
            snowflake_dc: num("app", "snowflake_dc", 0)?,
            encrypt_key: opt("app", "encrypt_key", ""),
            qdrant_timeout_ms: uint("rag", "qdrant_timeout_ms", 1500)?,
            max_chunks_per_doc,
            max_doc_tokens,
            pdf_max_pages,
        })
    }

    /// 环境变量覆盖（`AK_SNOWFLAKE_WORKER` / `AK_SNOWFLAKE_DC`）：
    /// 手动启动 worker 复用 server 的 conf 时可避免与 server 使用相同雪花节点号。
    pub fn apply_env_overrides(
        &mut self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<(), String> {
        if let Some(raw) = lookup("AK_SNOWFLAKE_WORKER") {
            self.snowflake_worker = raw
                .trim()
                .parse::<i64>()
                .map_err(|_| format!("AK_SNOWFLAKE_WORKER 必须是整数，得到 {raw:?}"))?;
        }
        if let Some(raw) = lookup("AK_SNOWFLAKE_DC") {
            self.snowflake_dc = raw
                .trim()
                .parse::<i64>()
                .map_err(|_| format!("AK_SNOWFLAKE_DC 必须是整数，得到 {raw:?}"))?;
        }
        Ok(())
    }
}
