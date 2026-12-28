use security_rust::RiskLevel;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("读取配置失败 {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("配置缺少 [{section}] {key}")]
    Missing { section: String, key: String },
    #[error("配置非法: {0}")]
    Invalid(String),
}

/// 队列配置（`[queue]`，默认值见 development-plan §3.3）。
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct QueueConf {
    pub stream: String,
    pub group: String,
    pub max_retries: u32,
    pub worker_concurrency: usize,
    pub heartbeat_secs: u64,
    pub reclaim_idle_ms: u64,
    pub max_inflight_per_org: u32,
    pub retry_backoff_secs: Vec<u64>,
    pub stream_trim_secs: u64,
}

/// 检索 / 分块 / 解析配置（`[rag]`，默认值见 development-plan §3.3）。
/// Serialize 用于注册时把默认检索配置写进个人组织的 `default_retrieval_config`。
#[derive(Debug, Clone, serde::Serialize)]
pub struct RagConf {
    pub top_k: usize,
    pub score_threshold: f64,
    pub rrf_k: f64,
    pub vector_weight: f64,
    pub sparse_weight: f64,
    pub recall_k: usize,
    pub rerank_top_n: usize,
    pub rerank_score_threshold: f64,
    pub rerank_timeout_ms: u64,
    pub rerank_max_doc_tokens: usize,
    pub rerank_max_batch: usize,
    pub hyde_enabled: bool,
    pub multi_query_max: usize,
    pub max_streams_per_user: u32,
    pub max_streams_per_org: u32,
    pub stream_max_duration_secs: u64,
    pub followup_enabled: bool,
    pub rerank_enabled: bool,
    pub rewrite_enabled: bool,
    pub max_context_tokens: usize,
    pub no_hit_mode: String,
    pub chunk_target_tokens: usize,
    pub chunk_overlap_tokens: usize,
    pub chunk_min_tokens: usize,
    pub chunk_max_tokens: usize,
    pub parse_timeout_secs: u64,
    pub pdf_max_pages: usize,
    pub max_chunks_per_doc: usize,
    pub max_doc_tokens: usize,
    pub qdrant_timeout_ms: u64,
    pub allow_loopback_fetch: bool,
}

/// 平台用户鉴权配置（`[app_auth]`，默认值见 development-plan §3.3）。
#[derive(Debug, Clone)]
pub struct AppAuthConf {
    pub captcha: bool,
    pub max_fail: i64,
    pub lock_minutes: i64,
    pub jwt_expire_hours: i64,
    /// 平台用户 JWT 独立密钥：必填，与 admin 的 `[jwt] secret` 互不复用
    pub jwt_secret: String,
    #[allow(dead_code)]
    pub jwt_secret_previous: String,
    pub rate_join_per_min: u32,
    pub rate_org_create_per_min: u32,
    pub rate_write_per_min: u32,
    pub rate_register_per_min: u32,
    pub rate_upload_per_min: u32,
    pub rate_retrieve_per_min: u32,
    pub rate_captcha_per_min: u32,
    pub registration_mode: String,
    #[allow(dead_code)]
    pub email_domains_allow: Vec<String>,
    #[allow(dead_code)]
    pub email_domains_deny: Vec<String>,
}

/// 业务关停开关（`[features]`）：全部默认 true；关停返回 503 `feature.disabled`。
#[derive(Debug, Clone)]
pub struct FeaturesConf {
    /// 平台用户 API 总开关（`/api/v1/app/*` 全部 503；管理后台不受影响）。
    pub platform_api_enabled: bool,
    /// 管理后台登录开关（默认 true）：false 时 POST /api/v1/auth/login 503（已有会话不受影响）。
    pub admin_login_enabled: bool,
    /// 非超级管理员关停：false 时非超管不能登录且已有 token 立即 503；超管不受影响。
    pub admin_non_super_enabled: bool,
    /// 平台用户关停：false 时平台用户不能登录/注册且已有平台 token 立即 503；管理后台不受影响。
    pub platform_users_enabled: bool,
    /// 平台登录开关（默认 true）：false 时 POST /api/v1/app/auth/login 503（已有会话不受影响）。
    pub platform_login_enabled: bool,
    /// 平台注册开关（默认 true）：false 时 POST /api/v1/app/auth/register 503（与 registration_mode 叠加）。
    pub platform_register_enabled: bool,
    /// 创建企业组织（POST /api/v1/app/orgs）。
    pub platform_org_create_enabled: bool,
    /// 凭邀请码加入组织（POST /api/v1/app/orgs/join）。
    pub platform_org_join_enabled: bool,
    /// 组织管理写操作：邀请码 / 成员角色 / 组织设置。
    pub platform_org_manage_enabled: bool,
    /// 知识库 / 文档 / 分块 / 上传暂存等全部写操作总开关（读接口保留）。
    pub platform_kb_write_enabled: bool,
    /// 新文档提交总开关（POST /kbs/{id}/documents）。
    pub platform_document_submit_enabled: bool,
    /// 文件上传暂存与 `source_type=file` 提交。
    pub platform_file_upload_enabled: bool,
    /// 网页 URL 提交（source_type=url）。
    pub platform_url_submit_enabled: bool,
    /// 问答对 / 笔记提交（source_type=qa|note）。
    pub platform_qa_note_submit_enabled: bool,
    /// 检索测试（POST /kbs/{id}/retrieve-test）。
    pub platform_retrieval_test_enabled: bool,
    /// 管理后台模型供应商 / 模型写操作（POST/PUT/DELETE /api/v1/llm-*）。
    pub model_manage_enabled: bool,
    /// 管理后台模型连通性测试（供应商 / 模型 test 接口）。
    pub model_test_enabled: bool,
}

impl Default for FeaturesConf {
    fn default() -> Self {
        Self {
            platform_api_enabled: true,
            admin_login_enabled: true,
            admin_non_super_enabled: true,
            platform_users_enabled: true,
            platform_login_enabled: true,
            platform_register_enabled: true,
            platform_org_create_enabled: true,
            platform_org_join_enabled: true,
            platform_org_manage_enabled: true,
            platform_kb_write_enabled: true,
            platform_document_submit_enabled: true,
            platform_file_upload_enabled: true,
            platform_url_submit_enabled: true,
            platform_qa_note_submit_enabled: true,
            platform_retrieval_test_enabled: true,
            model_manage_enabled: true,
            model_test_enabled: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub app_name: String,
    pub http_addr: String,
    pub log_level: String,
    pub db_dsn: String,
    /// `[db] max_connections`：MySQL 连接池上限（默认 10）。
    pub db_max_connections: u32,
    pub jwt_secret: String,
    pub jwt_expire_hours: i64,
    pub initial_admin_password: String,
    /// 上传文件根目录（头像等），相对路径相对进程 cwd
    pub upload_dir: String,
    /// 登录失败锁定：窗口内允许的失败次数上限；0 = 关闭锁定
    pub max_fail: i64,
    /// 登录失败锁定时长（分钟）；0 = 关闭锁定
    pub lock_minutes: i64,
    /// 管理员登录失败锁定状态存储：`redis`（默认，多实例共享）或 `memory`（单实例/测试）。
    pub login_throttle_store: String,
    /// 登录图形验证码开关（`[auth] captcha`，poster-rust：点击/旋转/滑块随机切）。
    ///
    /// **默认 true**：登录是唯一没有鉴权的写入口，验证码是加在限流之前的另一道
    /// ——默认关着 = 新建的库裸奔。代价只是每次登录多一次点选/拖动（前端已接线，
    /// 不是「建库即用」的断点）。**关掉（false）时登录接口按老样子工作**：
    /// 不校验凭据、前端也不渲染验证码区。老部署升级时若暂时不重建前端，先设 false。
    pub captcha: bool,
    /// 滑块**拖拽轨迹校验**开关（`[auth] captcha_trajectory` → poster-rust 2.0 的
    /// `captcha.trajectory.enabled`）。**默认 false**：开启后滑块答案必须带轨迹
    /// （插件默认阈值：≥4 个采样点、300–5000ms 总耗时、线性度 ≤0.99），
    /// 只提交裸数值的客户端一律判失败；极快的甩动（<300ms）也会被判机器。
    /// 前端已经**总是**上报轨迹（开关关着时插件直接放行），所以开这个开关不需要重发前端。
    pub captcha_trajectory: bool,
    /// 登录设备保留天数（`[auth] device_keep_days`，默认 30）：**已踢**（软删，status=0）
    /// 的 `admin_login_device` 行留这么久的留痕，之后由 `device_clean` 任务删掉。
    /// **0 = 永久保留**（与 `[log] retain_days` 同一个口径）。在用的行一律不碰。
    pub device_keep_days: i64,
    /// 日志保留天数（login_log / audit_log / job_log）；0 = 永久保留
    pub retain_days: i64,
    /// 定时任务总开关（`[job] enabled`）：false = 不启动调度循环（手动触发仍可用）
    pub job_enabled: bool,
    /// 备份目录（`[backup] dir`）。空 = `{upload_dir}/backups`（见 `crate::backup`）。
    pub backup_dir: String,
    /// 备份保留份数（`[backup] keep`，默认 7）。**必须 >= 1**：0 等于每跑一次就把
    /// 所有备份删光（包括刚生成的那份），几乎必然是误配，拒绝启动。
    pub backup_keep: i64,
    /// 备份镜像目录（`[backup] mirror_dir`，缺省空 = 不镜像）：每次备份成功后
    /// 复制一份（含校验文件）到该目录，建议挂载独立磁盘 / 异地存储。不能与 dir 相同。
    pub backup_mirror_dir: String,
    /// 是否备份上传目录（`[backup] uploads`，默认 true）：`uploads_backup` 任务把
    /// `{upload_dir}` 打包成 tar.gz（排除 backups / exports / *.part）。
    pub backup_uploads: bool,
    /// 是否启用备份校验任务（`[backup] verify`，默认 true）：`backup_verify` 每天校验
    /// 最新数据库备份 / 上传备份存在、非空、sha256 正确、时效未超 max age；失败走 Webhook。
    pub backup_verify: bool,
    /// 备份校验允许的最大年龄（小时，`[backup] verify_max_age_hours`，默认 30，须 >= 1）。
    pub backup_verify_max_age_hours: i64,
    /// LLM 用量明细保留天数（`[usage] retain_days`，默认 180；0 = 永久保留）。
    /// `usage_daily` 日汇总长期保留，明细过期由 `usage_log_clean` 每天清理。
    pub usage_log_retain_days: i64,
    /// 终态 kb_job 记录保留天数（`[queue] job_retain_days`，默认 30；0 = 永久保留）。
    /// 只清 status=2（完成）/ 3（失败）的旧行，queued / running 一律不碰。
    pub kb_job_retain_days: i64,
    /// 业务关停开关（`[features]`，默认全部开启；见 `crate::feature`）。
    pub features: FeaturesConf,
    /// 导出文件保留天数（`[export] retain_days`，默认 7）——过期由 export_clean 任务
    /// 删记录 + 文件。**必须 >= 1**：0 等于刚导完就过期，导出中心什么也留不下。
    pub export_retain_days: i64,
    /// 每人的附件总量配额（`[attach] quota_mb`，默认 200）。**0 = 不限**（负数拒启动）：
    /// 口径是 `SUM(size)`，即磁盘占用，不是上传次数（见 `api::attach::check_quota`）。
    pub attach_quota_mb: i64,
    /// 请求安全扫描的拦截阈值（`[security] scan`）：`None` = `off`（**默认**，只报告不拦截）。
    ///
    /// `Some(High)` / `Some(Critical)` = 扫描等级达到该值就 403 + `err = "security.blocked"`
    /// （见 [`crate::security_scan`]）。默认 off 是刻意的：扫描是「有攻击迹象就记一笔」，
    /// 真要挡得先跑一段时间看过误报再定阈值（契约「配置」一节的说明）。
    pub security_scan: Option<RiskLevel>,
    /// 对外 id（hashids）的盐。**换了盐，已发出去的短串全部作废**（前端收藏的链接、
    /// 缓存里的列表都会对不上）；每个部署该是不同的随机串，老配置缺省为空串也能跑。
    pub hashids_salt: String,
    /// 短串最小长度（不够长时补位，短 id 不至于两三字符就可猜）
    pub hashids_min_len: usize,
    /// 雪花节点号与数据中心号（0-31）：多实例部署时各进程必须不同，否则会撞号
    pub snowflake_worker: i64,
    pub snowflake_dc: i64,
    /// `admin.email` / `admin.phone` 的落库加密密钥（`base64:<32 字节>` / 64 位 hex /
    /// 32 字节字面量）。**必填**：缺了直接拒绝启动，不让进程带着「以为加密了其实
    /// 没加密」跑起来。**换了密钥，库里已加密的数据就解不开了**（不可逆，没有救援）。
    pub encrypt_key: String,
    /// 接口文档站（`[apidoc] enabled`），**默认 false**：文档页会把整个后台的接口面
    /// 暴露出来（含请求/响应结构），它是开发/交付工具，不该跟着生产实例一起对外。
    pub apidoc_enabled: bool,
    /// 文档站口令（`[apidoc] password`）。**`enabled = true` 时必填**，缺了拒绝启动
    /// （不允许「以为有口令其实没有」地对外）。
    ///
    /// ⚠️ 插件那套口令的凭据是 `md5(口令)` 放在 query 上 —— 等价于一个**可重放的
    /// 通行证**（抓到一次就能一直用）。所以只在可信网络里开，见 README。
    pub apidoc_password: String,
    /// `/metrics` 可选 Bearer 令牌（`[metrics] token` / `BEE_ADMIN_METRICS_TOKEN`）：
    /// 空串保持现状（不鉴权），非空时抓取必须带 `Authorization: Bearer <token>`。
    pub metrics_token: String,
    pub redis_url: String,
    pub redis_key_prefix: String,
    pub qdrant_url: String,
    #[allow(dead_code)]
    pub storage_driver: String,
    pub storage_dir: String,
    pub queue: QueueConf,
    pub rag: RagConf,
    pub app_auth: AppAuthConf,
}

impl AppConfig {
    /// 从 INI 读取；环境变量可覆盖两项（容器/测试注入用）：
    /// - `BEE_ADMIN_DB_DSN` 覆盖 `[db] dsn`
    /// - `BEE_ADMIN_HTTP_ADDR` 覆盖 `[app] http_addr`（容器里必须绑 `0.0.0.0`，
    ///   否则同网络的其他容器连不上：127.0.0.1 是自己的网络命名空间）
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let content = std::fs::read_to_string(path).map_err(|e| ConfigError::Io {
            path: path.display().to_string(),
            source: e,
        })?;
        let map = bee_rust::bee_config::ini::IniParser::parse(&content);
        Self::from_ini(&map)
    }

    pub fn from_ini(map: &HashMap<String, HashMap<String, String>>) -> Result<Self, ConfigError> {
        let get = |section: &str, key: &str| -> Result<String, ConfigError> {
            map.get(section)
                .and_then(|s| s.get(key))
                .cloned()
                .ok_or_else(|| ConfigError::Missing {
                    section: section.to_string(),
                    key: key.to_string(),
                })
        };

        let db_dsn = std::env::var("BEE_ADMIN_DB_DSN").unwrap_or(get("db", "dsn")?);
        let jwt_secret = get("jwt", "secret")?;
        if jwt_secret.len() < 32 || jwt_secret == "changeme" {
            return Err(ConfigError::Invalid(
                "[jwt] secret 至少 32 字符且不能是 changeme".into(),
            ));
        }

        // 加密密钥必填（`get` 缺键就是 `[app] encrypt_key` 的缺键错误）。空值 / 占位符
        // 一律拒掉：空密钥会让「以为加密了」的部署把明文当密文写，占位符等于公开密钥。
        let encrypt_key = get("app", "encrypt_key")?;
        if encrypt_key.trim().is_empty() || encrypt_key.contains("change-me") {
            return Err(ConfigError::Invalid(
                "[app] encrypt_key 不能为空或占位符（生产用 `openssl rand -base64 32` 生成，写成 base64:<那串>）".into(),
            ));
        }

        // 可选键：老配置文件没有这些节也照样启动
        let opt = |section: &str, key: &str, default: &str| -> String {
            map.get(section)
                .and_then(|s| s.get(key))
                .cloned()
                .unwrap_or_else(|| default.to_string())
        };
        let num = |section: &str, key: &str, default: i64| -> Result<i64, ConfigError> {
            let raw = opt(section, key, &default.to_string());
            raw.parse()
                .map_err(|_| ConfigError::Invalid(format!("[{section}] {key} 必须是整数")))
        };
        // 布尔开关不接受「非 true/false」的拼写：总开关理解错了（任务默默不跑/照跑）
        // 比启动时报错更难查，直接拒掉。
        let flag = |section: &str, key: &str, default: bool| -> Result<bool, ConfigError> {
            let raw = opt(section, key, if default { "true" } else { "false" });
            match raw.trim().to_ascii_lowercase().as_str() {
                "true" | "1" => Ok(true),
                "false" | "0" => Ok(false),
                other => Err(ConfigError::Invalid(format!(
                    "[{section}] {key} 必须是 true/false，得到 {other}"
                ))),
            }
        };
        let uint = |section: &str, key: &str, default: u64| -> Result<u64, ConfigError> {
            let raw = opt(section, key, &default.to_string());
            raw.trim().parse().map_err(|_| {
                ConfigError::Invalid(format!("[{section}] {key} 必须是非负整数，得到 {raw:?}"))
            })
        };
        let float = |section: &str, key: &str, default: f64| -> Result<f64, ConfigError> {
            let raw = opt(section, key, &default.to_string());
            raw.trim().parse().map_err(|_| {
                ConfigError::Invalid(format!("[{section}] {key} 必须是数字，得到 {raw:?}"))
            })
        };
        let list = |section: &str, key: &str| -> Vec<String> {
            opt(section, key, "")
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        };

        let db_max_connections = uint("db", "max_connections", 10)?;
        if db_max_connections == 0 {
            return Err(ConfigError::Invalid(
                "[db] max_connections 必须大于 0".into(),
            ));
        }
        let db_max_connections = db_max_connections as u32;

        // 负数 `as usize` 会绕成天文数字（hashids 拿去补位会当场炸在内存上），先拦掉
        let hashids_min_len = num("app", "hashids_min_len", 8)?;
        if hashids_min_len < 1 {
            return Err(ConfigError::Invalid(
                "[app] hashids_min_len 必须 >= 1".into(),
            ));
        }

        // 备份保留份数：0/负数 = 每轮把（含刚生成的）备份全删光，是误配不是意图
        let backup_keep = num("backup", "keep", 7)?;
        if backup_keep < 1 {
            return Err(ConfigError::Invalid(
                "[backup] keep 必须 >= 1（0 等于跑一次就把备份全删了）".into(),
            ));
        }
        let backup_verify_max_age_hours = num("backup", "verify_max_age_hours", 30)?;
        if backup_verify_max_age_hours < 1 {
            return Err(ConfigError::Invalid(
                "[backup] verify_max_age_hours 必须 >= 1".into(),
            ));
        }
        let usage_log_retain_days = num("usage", "retain_days", 180)?;
        if usage_log_retain_days < 0 {
            return Err(ConfigError::Invalid(
                "[usage] retain_days 不能是负数（0 = 永久保留）".into(),
            ));
        }
        let kb_job_retain_days = num("queue", "job_retain_days", 30)?;
        if kb_job_retain_days < 0 {
            return Err(ConfigError::Invalid(
                "[queue] job_retain_days 不能是负数（0 = 永久保留）".into(),
            ));
        }

        // 导出文件保留天数：0 = 刚导完就过期（导出中心白建），是误配不是意图
        let export_retain_days = num("export", "retain_days", 7)?;
        if export_retain_days < 1 {
            return Err(ConfigError::Invalid(
                "[export] retain_days 必须 >= 1（0 等于导出文件立刻过期）".into(),
            ));
        }

        // 附件配额：0 = 不限（合法意图），负数一定是误配 —— 那时 `quota <= 0` 会被
        // 当成「不限」，等于悄悄把闸门全打开，得在启动时说清楚。
        let attach_quota_mb = num("attach", "quota_mb", 200)?;
        if attach_quota_mb < 0 {
            return Err(ConfigError::Invalid(
                "[attach] quota_mb 不能是负数（0 = 不限）".into(),
            ));
        }

        // 文档站开关 + 口令：**enabled = true 却没配口令 = 拒绝启动**。默认 false：
        // 文档站把整个接口面（含请求/响应结构）摊开，是开发/交付工具，不该跟着
        // 生产实例一起对外；真要开，就必须带口令 —— 不允许「以为有口令其实没有」。
        let login_throttle_store = opt("auth", "throttle_store", "redis")
            .trim()
            .to_ascii_lowercase();
        if !matches!(login_throttle_store.as_str(), "redis" | "memory") {
            return Err(ConfigError::Invalid(format!(
                "[auth] throttle_store 只能是 redis 或 memory，得到 {login_throttle_store}"
            )));
        }
        let apidoc_enabled = flag("apidoc", "enabled", false)?;
        let apidoc_password = opt("apidoc", "password", "");
        if apidoc_enabled && apidoc_password.trim().is_empty() {
            return Err(ConfigError::Invalid(
                "[apidoc] password 不能为空（[apidoc] enabled = true 时必填）".into(),
            ));
        }

        let metrics_token = std::env::var("BEE_ADMIN_METRICS_TOKEN")
            .unwrap_or_else(|_| opt("metrics", "token", ""))
            .trim()
            .to_string();

        // 安全扫描的拦截阈值。取值拼错的后果很实际：「以为在拦其实只报告」（或反过来把
        // 正常用户拦掉）都比启动时报错难查，所以非 off/high/critical 一律拒绝启动
        // —— 与 `[job] enabled` / `[auth] captcha` 一个态度。
        let security_scan = match opt("security", "scan", "off")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "off" => None,
            "high" => Some(RiskLevel::High),
            "critical" => Some(RiskLevel::Critical),
            other => {
                return Err(ConfigError::Invalid(format!(
                    "[security] scan 只能是 off/high/critical，得到 {other}"
                )));
            }
        };

        let mut retry_backoff_secs = Vec::new();
        for part in opt("queue", "retry_backoff_secs", "5,30,120")
            .split(',')
            .map(str::trim)
        {
            let secs: u64 = part.parse().map_err(|_| {
                ConfigError::Invalid(format!(
                    "invalid config: [queue] retry_backoff_secs 每项必须是非负整数，得到 {part:?}"
                ))
            })?;
            retry_backoff_secs.push(secs);
        }

        let queue = QueueConf {
            stream: opt("queue", "stream", "kb:jobs"),
            group: opt("queue", "group", "kb-workers"),
            max_retries: uint("queue", "max_retries", 3)? as u32,
            worker_concurrency: uint("queue", "worker_concurrency", 2)? as usize,
            heartbeat_secs: uint("queue", "heartbeat_secs", 60)?,
            reclaim_idle_ms: uint("queue", "reclaim_idle_ms", 900000)?,
            max_inflight_per_org: uint("queue", "max_inflight_per_org", 2)? as u32,
            retry_backoff_secs,
            stream_trim_secs: uint("queue", "stream_trim_secs", 86400)?,
        };

        let rag = RagConf {
            top_k: uint("rag", "top_k", 6)? as usize,
            score_threshold: float("rag", "score_threshold", 0.0)?,
            rrf_k: float("rag", "rrf_k", 60.0)?,
            vector_weight: float("rag", "vector_weight", 1.0)?,
            sparse_weight: float("rag", "sparse_weight", 1.0)?,
            recall_k: uint("rag", "recall_k", 50)? as usize,
            rerank_top_n: uint("rag", "rerank_top_n", 20)? as usize,
            rerank_score_threshold: float("rag", "rerank_score_threshold", 0.0)?,
            rerank_timeout_ms: uint("rag", "rerank_timeout_ms", 5000)?,
            rerank_max_doc_tokens: uint("rag", "rerank_max_doc_tokens", 512)? as usize,
            rerank_max_batch: uint("rag", "rerank_max_batch", 20)? as usize,
            hyde_enabled: flag("rag", "hyde_enabled", false)?,
            multi_query_max: uint("rag", "multi_query_max", 3)? as usize,
            max_streams_per_user: uint("rag", "max_streams_per_user", 3)? as u32,
            max_streams_per_org: uint("rag", "max_streams_per_org", 20)? as u32,
            stream_max_duration_secs: uint("rag", "stream_max_duration_secs", 300)?,
            followup_enabled: flag("rag", "followup_enabled", false)?,
            rerank_enabled: flag("rag", "rerank_enabled", false)?,
            rewrite_enabled: flag("rag", "rewrite_enabled", false)?,
            max_context_tokens: uint("rag", "max_context_tokens", 6000)? as usize,
            no_hit_mode: opt("rag", "no_hit_mode", "strict"),
            chunk_target_tokens: uint("rag", "chunk_target_tokens", 500)? as usize,
            chunk_overlap_tokens: uint("rag", "chunk_overlap_tokens", 50)? as usize,
            chunk_min_tokens: uint("rag", "chunk_min_tokens", 100)? as usize,
            chunk_max_tokens: uint("rag", "chunk_max_tokens", 1000)? as usize,
            parse_timeout_secs: uint("rag", "parse_timeout_secs", 120)?,
            pdf_max_pages: uint("rag", "pdf_max_pages", 2000)? as usize,
            max_chunks_per_doc: uint("rag", "max_chunks_per_doc", 2000)? as usize,
            max_doc_tokens: uint("rag", "max_doc_tokens", 2000000)? as usize,
            qdrant_timeout_ms: uint("rag", "qdrant_timeout_ms", 1500)?,
            allow_loopback_fetch: flag("rag", "allow_loopback_fetch", false)?,
        };

        let features = FeaturesConf {
            platform_api_enabled: flag("features", "platform_api_enabled", true)?,
            admin_login_enabled: flag("features", "admin_login_enabled", true)?,
            admin_non_super_enabled: flag("features", "admin_non_super_enabled", true)?,
            platform_users_enabled: flag("features", "platform_users_enabled", true)?,
            platform_login_enabled: flag("features", "platform_login_enabled", true)?,
            platform_register_enabled: flag("features", "platform_register_enabled", true)?,
            platform_org_create_enabled: flag("features", "platform_org_create_enabled", true)?,
            platform_org_join_enabled: flag("features", "platform_org_join_enabled", true)?,
            platform_org_manage_enabled: flag("features", "platform_org_manage_enabled", true)?,
            platform_kb_write_enabled: flag("features", "platform_kb_write_enabled", true)?,
            platform_document_submit_enabled: flag(
                "features",
                "platform_document_submit_enabled",
                true,
            )?,
            platform_file_upload_enabled: flag("features", "platform_file_upload_enabled", true)?,
            platform_url_submit_enabled: flag("features", "platform_url_submit_enabled", true)?,
            platform_qa_note_submit_enabled: flag(
                "features",
                "platform_qa_note_submit_enabled",
                true,
            )?,
            platform_retrieval_test_enabled: flag(
                "features",
                "platform_retrieval_test_enabled",
                true,
            )?,
            model_manage_enabled: flag("features", "model_manage_enabled", true)?,
            model_test_enabled: flag("features", "model_test_enabled", true)?,
        };

        let registration_mode = opt("app_auth", "registration_mode", "open")
            .trim()
            .to_ascii_lowercase();
        if !matches!(
            registration_mode.as_str(),
            "open" | "invite_only" | "closed"
        ) {
            return Err(ConfigError::Invalid(format!(
                "[app_auth] registration_mode 只能是 open / invite_only / closed，得到 {registration_mode}"
            )));
        }

        let app_auth = AppAuthConf {
            captcha: flag("app_auth", "captcha", true)?,
            max_fail: num("app_auth", "max_fail", 5)?,
            lock_minutes: num("app_auth", "lock_minutes", 10)?,
            jwt_expire_hours: num("app_auth", "jwt_expire_hours", 168)?,
            jwt_secret: get("app_auth", "jwt_secret")?,
            jwt_secret_previous: opt("app_auth", "jwt_secret_previous", ""),
            rate_join_per_min: uint("app_auth", "rate_join_per_min", 10)? as u32,
            rate_org_create_per_min: uint("app_auth", "rate_org_create_per_min", 10)? as u32,
            rate_write_per_min: uint("app_auth", "rate_write_per_min", 120)? as u32,
            rate_register_per_min: uint("app_auth", "rate_register_per_min", 10)? as u32,
            rate_upload_per_min: uint("app_auth", "rate_upload_per_min", 60)? as u32,
            rate_retrieve_per_min: uint("app_auth", "rate_retrieve_per_min", 60)? as u32,
            rate_captcha_per_min: uint("app_auth", "rate_captcha_per_min", 60)? as u32,
            registration_mode,
            email_domains_allow: list("app_auth", "email_domains_allow"),
            email_domains_deny: list("app_auth", "email_domains_deny"),
        };

        let cfg = Self {
            app_name: get("app", "name")?,
            http_addr: std::env::var("BEE_ADMIN_HTTP_ADDR").unwrap_or(get("app", "http_addr")?),
            log_level: get("app", "log_level").unwrap_or_else(|_| "info".into()),
            db_dsn,
            db_max_connections,
            jwt_secret,
            jwt_expire_hours: get("jwt", "expire_hours")?
                .parse()
                .map_err(|_| ConfigError::Invalid("[jwt] expire_hours 必须是整数".into()))?,
            initial_admin_password: get("seed", "initial_admin_password")?,
            upload_dir: opt("app", "upload_dir", "uploads"),
            max_fail: num("auth", "max_fail", 5)?,
            lock_minutes: num("auth", "lock_minutes", 10)?,
            login_throttle_store,
            captcha: flag("auth", "captcha", true)?,
            // 轨迹校验默认关：开了老前端（只提交裸数值）会被判失败，不能默认打开
            captcha_trajectory: flag("auth", "captcha_trajectory", false)?,
            // 登录设备留痕：0 = 永久保留（合法意图，与 [log] retain_days 一致），
            // 负数没必要拦（`device_clean` 按 `<= 0` 一视同仁地跳过）
            device_keep_days: num("auth", "device_keep_days", 30)?,
            retain_days: num("log", "retain_days", 90)?,
            job_enabled: flag("job", "enabled", true)?,
            features,
            backup_dir: opt("backup", "dir", ""),
            backup_keep,
            backup_mirror_dir: opt("backup", "mirror_dir", ""),
            backup_uploads: flag("backup", "uploads", true)?,
            backup_verify: flag("backup", "verify", true)?,
            backup_verify_max_age_hours,
            usage_log_retain_days,
            kb_job_retain_days,
            export_retain_days,
            attach_quota_mb,
            security_scan,
            hashids_salt: opt("app", "hashids_salt", ""),
            hashids_min_len: hashids_min_len as usize,
            snowflake_worker: num("app", "snowflake_worker", 0)?,
            snowflake_dc: num("app", "snowflake_dc", 0)?,
            encrypt_key,
            apidoc_enabled,
            apidoc_password,
            metrics_token,
            redis_url: opt("redis", "url", "redis://127.0.0.1:6379/0"),
            redis_key_prefix: opt("redis", "key_prefix", "ak:"),
            qdrant_url: opt("qdrant", "url", "http://127.0.0.1:6333"),
            storage_driver: opt("storage", "driver", "local"),
            storage_dir: opt("storage", "dir", "uploads/kb"),
            queue,
            rag,
            app_auth,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    /// 启动交叉校验（第十五轮复核）：`[app_auth]` / `[queue]` / `[rag]` 的约束不满足
    /// 即拒绝启动，错误消息点名配置键；`config check` 复用同一规则。
    pub fn validate(&self) -> Result<(), ConfigError> {
        let invalid = |msg: &str| ConfigError::Invalid(format!("invalid config: {msg}"));
        let s = &self.app_auth.jwt_secret;
        if s.len() < 32 || s.contains("change-me") || s == &self.jwt_secret {
            return Err(invalid(
                "[app_auth] jwt_secret 至少 32 字符、不能是占位符且不能与 [jwt] secret 相同",
            ));
        }

        let q = &self.queue;
        if q.heartbeat_secs == 0 {
            return Err(invalid("[queue] heartbeat_secs must be > 0"));
        }
        let Some(heartbeat_ms) = q.heartbeat_secs.checked_mul(1000) else {
            return Err(invalid("[queue] heartbeat_secs is too large"));
        };
        // 与 worker 的锁 TTL（crates/ai_worker/src/pipeline/lock.rs LOCK_TTL_MS）保持一致：
        // 心跳间隔必须小于锁过期时间，否则锁会在续期前过期。
        if heartbeat_ms >= 600_000 {
            return Err(invalid(
                "[queue] heartbeat_secs * 1000 must be < 600000 (worker lock TTL)",
            ));
        }
        if q.reclaim_idle_ms <= heartbeat_ms {
            return Err(invalid(
                "[queue] reclaim_idle_ms must be > heartbeat_secs * 1000",
            ));
        }
        if q.worker_concurrency < 1 {
            return Err(invalid("[queue] worker_concurrency must be >= 1"));
        }
        if q.stream_trim_secs == 0 {
            return Err(invalid("[queue] stream_trim_secs must be > 0"));
        }

        let r = &self.rag;
        if r.chunk_min_tokens > r.chunk_target_tokens {
            return Err(invalid(
                "[rag] chunk_min_tokens must be <= chunk_target_tokens",
            ));
        }
        if r.chunk_target_tokens > r.chunk_max_tokens {
            return Err(invalid(
                "[rag] chunk_target_tokens must be <= chunk_max_tokens",
            ));
        }
        if r.chunk_overlap_tokens >= r.chunk_target_tokens {
            return Err(invalid(
                "[rag] chunk_overlap_tokens must be < chunk_target_tokens",
            ));
        }
        if r.top_k < 1 {
            return Err(invalid("[rag] top_k must be >= 1"));
        }
        if r.rrf_k.is_nan() || r.rrf_k <= 0.0 {
            return Err(invalid("[rag] rrf_k must be > 0"));
        }
        if r.vector_weight.is_nan() || r.vector_weight < 0.0 {
            return Err(invalid("[rag] vector_weight must be >= 0"));
        }
        if r.sparse_weight.is_nan() || r.sparse_weight < 0.0 {
            return Err(invalid("[rag] sparse_weight must be >= 0"));
        }
        if r.vector_weight == 0.0 && r.sparse_weight == 0.0 {
            return Err(invalid(
                "[rag] vector_weight and sparse_weight must not both be 0",
            ));
        }
        if r.max_context_tokens == 0 {
            return Err(invalid("[rag] max_context_tokens must be > 0"));
        }
        if r.max_chunks_per_doc == 0 {
            return Err(invalid("[rag] max_chunks_per_doc must be > 0"));
        }
        if r.max_doc_tokens == 0 {
            return Err(invalid("[rag] max_doc_tokens must be > 0"));
        }
        if r.qdrant_timeout_ms == 0 {
            return Err(invalid("[rag] qdrant_timeout_ms must be > 0"));
        }
        if r.parse_timeout_secs == 0 {
            return Err(invalid("[rag] parse_timeout_secs must be > 0"));
        }
        Ok(())
    }

    pub fn redis_url(&self) -> &str {
        &self.redis_url
    }
    pub fn redis_key_prefix(&self) -> &str {
        &self.redis_key_prefix
    }
    pub fn qdrant_url(&self) -> &str {
        &self.qdrant_url
    }
    #[allow(dead_code)]
    pub fn storage_driver(&self) -> &str {
        &self.storage_driver
    }
    pub fn storage_dir(&self) -> &str {
        &self.storage_dir
    }
    pub fn queue_stream(&self) -> &str {
        &self.queue.stream
    }
    #[allow(dead_code)]
    pub fn queue_group(&self) -> &str {
        &self.queue.group
    }
    #[allow(dead_code)]
    pub fn queue_max_retries(&self) -> u32 {
        self.queue.max_retries
    }
    #[allow(dead_code)]
    pub fn queue_worker_concurrency(&self) -> usize {
        self.queue.worker_concurrency
    }
    pub fn rag(&self) -> &RagConf {
        &self.rag
    }
    pub fn app_auth(&self) -> &AppAuthConf {
        &self.app_auth
    }
}

#[cfg(test)]
impl AppConfig {
    /// 测试专用：以 `conf/app.conf.test` 为底，叠加传入的 INI 片段后解析
    /// （测试片段可省略 `[seed]` / `[app_auth]` 等必需项）。
    pub(crate) fn from_str_for_test(conf: &str) -> Result<Self, ConfigError> {
        let mut map =
            bee_rust::bee_config::ini::IniParser::parse(include_str!("../conf/app.conf.test"));
        for (section, keys) in bee_rust::bee_config::ini::IniParser::parse(conf) {
            map.entry(section).or_default().extend(keys);
        }
        Self::from_ini(&map)
    }
}

#[cfg(test)]
mod tests;
