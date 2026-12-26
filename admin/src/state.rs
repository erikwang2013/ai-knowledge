use crate::config::AppConfig;
use crate::error::ApiError;
// 本项目只连 MySQL，直接持具体池类型（`Db` 是 trait，池层才有事务）
use crate::redis_ext::{LoginThrottle, RedisThrottleStore};
use bee_orm::pool::mysql::Pool;
use encryptable::guard::Guard;
use jwt_rust::Jwt;
use security_rust::throttle::{MemoryThrottleStore, Throttle};
use snowflake::Shared;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: Pool,
    pub cfg: Arc<AppConfig>,
    /// 登录限流闸门（账号维度 + IP 维度）。`None` = 配置关闭了锁定。
    /// 默认 Redis 存储（多实例共享）；`[auth] throttle_store = memory` 时退回进程内实现。
    /// `login_log` 仍是纯历史记录，限流判定不查它。
    pub throttle: Option<Arc<LoginThrottle>>,
    /// 雪花发号器：主键由代码给出（模型上没有 `#[bee(auto)]`），插入前取号。
    /// `Arc<Mutex<_>>` 壳子里只有一份生成器状态，克隆廉价。
    pub snowflake: Shared,
    /// jwt-rust 内核（有状态：密钥 + 配置 + 黑名单存储），启动时按 `[jwt]` 建一次。
    pub jwt: Arc<Jwt>,
    /// 平台用户 JWT（`[app_auth] jwt_secret`，与后台 `jwt` 隔离，见 [`crate::app_auth`]）。
    pub app_jwt: Arc<Jwt>,
    /// 平台验证码守卫（poster RedisStorage）懒初始化 cell；`[app_auth] captcha = false`
    /// 时为 `None`。启动不建 RedisStorage，首次使用才在 blocking 线程里建并缓存；
    /// 失败不缓存（Redis 恢复后下次请求可重试）。
    pub app_captcha: Option<Arc<tokio::sync::OnceCell<poster::Guard>>>,
    /// 平台限流闸门（登录账号/IP + 注册 IP，Redis 存储多实例共享）；
    /// `[app_auth] max_fail <= 0` 或 `lock_minutes <= 0` 时为 `None`。
    pub app_throttle: Option<Arc<Throttle<RedisThrottleStore>>>,
    /// 平台验证码生成限流：单 IP `captcha:{ip}` 60 次/分、全局 `captcha:all` 150 次/分。
    /// Redis 存储只 open URL 不建连；只计数不封禁（ban=0，窗口滑过自动恢复）。
    pub app_captcha_ip_throttle: Arc<Throttle<RedisThrottleStore>>,
    pub app_captcha_global_throttle: Arc<Throttle<RedisThrottleStore>>,
    /// 平台业务接口限流（[app_auth] rate_*，Redis 共享，按分钟固定窗口）。
    pub app_rates: crate::api::v1::app::AppRateLimits,
    /// admin.email / phone 的加解密守卫（[`crate::crypto`]）。内部是 Arc，克隆廉价。
    pub crypto: Guard,
    /// 登录验证码（poster-rust）。内部是 `Arc<CaptchaManager>`，克隆廉价。
    ///
    /// 存储是插件默认的**进程内** MemoryStorage（TTL 300s）：单实例部署够用，
    /// **多实例要么改插件的 Redis 存储，要么给登录路上的验证码请求做粘性会话**
    /// —— 验证码在 A 实例生成、B 实例校验必然查不到。开关在 `[auth] captcha`
    /// （`false` 时这个守卫还在，只是登录接口不看它）。
    pub captcha: poster::Guard,
    /// 验证码**生成**接口（`/captcha/new`）的限流闸门，恒存在（不像 `throttle` 可配 `None`）：
    /// 插件默认存储不会自动清扫过期 key，不设闸门就是一个公开的内存增长口，
    /// 见 `api::auth::captcha_create_throttle`。
    pub captcha_throttle: Arc<Throttle<MemoryThrottleStore>>,
    /// 「生成备用码 / 解绑 TOTP」两条已登录确认端点的当前码失败限流（per-admin，
    /// 5 次 / 5 分钟 → 429）。进程内实现：多实例不共享，单实例语义一致。
    pub totp_throttle: Arc<Throttle<MemoryThrottleStore>>,
    /// 请求安全扫描器（security-rust 4.0.0，32 个检测器）。
    ///
    /// 无状态、纯同步，但构造要编译 32 组正则 —— 进程内建一次共享，别按请求建。
    /// 拦截阈值在 `[security] scan`（[`AppConfig::security_scan`]，默认 `None` = 只报告），
    /// 扫描与留痕见 [`crate::security_scan`]。
    pub scanner: Arc<security_rust::Scanner>,
    /// 头像分片上传的运行时（aetherupload-rust 内核 + 进程内秒传表）。
    ///
    /// 构造后不可变、按 `[app] upload_dir` 装配（见 `api::avatar::build_runtime`），
    /// 构造失败**拒绝启动**——别带着半个上传口跑。秒传索引是进程内的：多实例部署下
    /// 各进程各命中各的，只是省流量；重启后第一次上传走完整流程，不影响正确性。
    pub aether: Arc<aetherupload::Runtime>,
    /// 知识库文档分片上传的运行时（aetherupload-rust 内核 + 进程内秒传表）。
    ///
    /// 按 `[storage] dir` 装配（见 `api::v1::app::upload::build_kb_runtime`），
    /// 构造失败拒绝启动；文件落 `{storage_dir}/kb/...`，与头像上传运行时分开。
    pub kb_aether: Arc<aetherupload::Runtime>,
    /// Redis 懒连接：首次调用 [`AppState::redis`] 时按 `[redis] url` 建立并缓存在
    /// cell 里；连接失败不缓存（下次请求重试）。服务启动不因 Redis 不可达而失败。
    pub redis_cell: Arc<tokio::sync::OnceCell<redis::aio::ConnectionManager>>,
    /// 对象存储（raw / parsed 文档对象），按 `[storage]` 构造，失败拒绝启动。
    pub storage: Arc<dyn ai_index::storage::ObjectStore>,
    /// Qdrant 索引适配器，按 `[qdrant] url` 构造（启动不探测连通性）。
    pub qdrant: ai_index::qdrant::QdrantIndex,
}

impl AppState {
    /// 新主键。发号失败（时钟回拨越界 / 序列耗尽）→ 500，不静默用 0。
    pub fn next_id(&self) -> Result<i64, ApiError> {
        self.snowflake
            .id() // snowflake-id-rust 2.x：Shared 的发号方法从 next_id 更名成 id
            .map_err(|e| ApiError::internal(format!("生成 id 失败: {e}")))
    }

    /// 懒建立 Redis 连接；之后复用同一个 `ConnectionManager`（内部可自动重连）。
    pub async fn redis(&self) -> Result<redis::aio::ConnectionManager, ApiError> {
        self.redis_cell
            .get_or_try_init(|| async {
                crate::redis_ext::connect(&self.cfg.redis_url())
                    .await
                    .map_err(|e| ApiError::internal(format!("redis 连接失败: {e}")))
            })
            .await
            .cloned()
    }
}
