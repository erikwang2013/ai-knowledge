//! 平台账号接口：验证码、注册、登录、登出、个人资料、改密。
//!
//! 与后台登录（`api::v1::auth`）同口径但独立：账号表是 `user_account`，token 是
//! `state.app_jwt`，限流是 Redis（多实例共享），验证码存储是 poster 的 RedisStorage。

use crate::api::auth::{DUMMY_PASSWORD_HASH, client_ip, ip_key, lock_secs, user_agent, user_key};
use crate::api::check_len;
use crate::app_auth::{AppAuth, sign_app_token};
use crate::config::AppConfig;
use crate::error::{ApiError, AppJson, ok};
use crate::hid;
use crate::redis_ext::RedisThrottleStore;
use crate::state::AppState;
use crate::util::{hash_password_async, now, now_unix, verify_password_async};
use ai_store::models::{AppLoginLog, Org, OrgMember, UserAccount};
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use bee_orm::{Model, OrmError, Value as DbValue};
use poster::captcha::Answer;
use security_rust::throttle::{Throttle, ThrottleConfig, ThrottleDecision};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::task::spawn_blocking;

/// 平台密码长度上下限（与注册/改密一致）。
const PASSWORD_MIN: usize = 8;
const PASSWORD_MAX: usize = 1024;
/// 平台用户名长度上下限（与注册一致）。
const USERNAME_MIN: usize = 3;
const USERNAME_MAX: usize = 64;
/// `captcha/new` 生成限流：单 IP 次数来自 `[app_auth] rate_captcha_per_min`（默认 60，0 = 不限），
/// 全局 150 次/分固定上限；`ban_secs = 0` 只限速不封人。
const CAPTCHA_GLOBAL_MAX: u32 = 150;
const CAPTCHA_THROTTLE_WINDOW_SECS: u64 = 60;
const CAPTCHA_GLOBAL_KEY: &str = "captcha:all";

#[derive(Deserialize)]
pub struct AuthBody {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    /// `[app_auth] captcha = true` 时必填：`/api/v1/app/captcha/new` 返回的 `captcha_id`
    #[serde(default)]
    pub captcha_id: Option<String>,
    /// 答案：poster `Answer` 的 serde 表示（`{"Slider": 123.0}` 等）
    #[serde(default)]
    pub captcha: Option<Value>,
}

#[derive(Deserialize)]
pub struct UpdateMeBody {
    #[serde(default)]
    pub nickname: String,
}

#[derive(Deserialize)]
pub struct ChangePasswordBody {
    pub old_password: String,
    pub new_password: String,
}

fn coded(status: StatusCode, err: &'static str, msg: &str) -> ApiError {
    ApiError::Coded {
        status,
        err,
        msg: msg.into(),
        args: Value::Null,
    }
}

fn invalid_username() -> ApiError {
    coded(
        StatusCode::BAD_REQUEST,
        "auth.invalid_username",
        "用户名需为 3-64 位字母、数字或下划线",
    )
}

fn invalid_password(msg: &str) -> ApiError {
    coded(StatusCode::BAD_REQUEST, "auth.invalid_password", msg)
}

fn invalid_credentials() -> ApiError {
    coded(
        StatusCode::BAD_REQUEST,
        "auth.invalid_credentials",
        "用户名或密码错误",
    )
}

fn captcha_invalid() -> ApiError {
    coded(
        StatusCode::BAD_REQUEST,
        "auth.captcha_invalid",
        "验证码错误",
    )
}

fn account_disabled() -> ApiError {
    coded(StatusCode::FORBIDDEN, "auth.forbidden", "账号已被禁用")
}

/// 事务里任意唯一键冲突（实际只有 `username`）→ 409 `auth.username_taken`；
/// 其它错误保持原映射（500）。
fn username_taken(e: OrmError) -> ApiError {
    match ApiError::from(e) {
        ApiError::BadRequest(_) => {
            coded(StatusCode::CONFLICT, "auth.username_taken", "用户名已存在")
        }
        other => other,
    }
}

/// 注册 IP 限流桶；直连（`unknown`）不按 IP 限流（全员共桶会误伤）。
fn register_ip_key(ip: &str) -> Option<String> {
    (ip != "unknown").then(|| format!("register:ip:{ip}"))
}

/// 注册 / 登录统一的用户名规则：trim 后 3-64 位 ASCII 字母、数字或下划线。
/// 与 admin `validate_username`/`valid_login_username` 同字符集，防 MySQL `_ai_ci`
/// 下 `ádmin` 之类的变体命中真实账号却落到不同的限流桶。
fn valid_username(u: &str) -> bool {
    let u = u.trim();
    (USERNAME_MIN..=USERNAME_MAX).contains(&u.chars().count())
        && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// 平台验证码：`[app_auth] captcha = false` → `None`；true 时返回空 cell，
/// 启动阶段不建 RedisStorage、不碰 Redis（首次请求在 spawn_blocking 里懒建）。
pub fn build_captcha(cfg: &AppConfig) -> Option<Arc<tokio::sync::OnceCell<poster::Guard>>> {
    cfg.app_auth()
        .captcha
        .then(|| Arc::new(tokio::sync::OnceCell::new()))
}

/// 同步构造 poster 守卫（调用方负责放进 spawn_blocking）。
fn build_captcha_guard(cfg: &AppConfig) -> Result<poster::Guard, ApiError> {
    let prefix = format!("{}captcha:", cfg.redis_key_prefix());
    let storage = poster::storage::RedisStorage::new(cfg.redis_url(), &prefix)
        .map_err(|e| ApiError::internal(format!("初始化平台验证码存储失败: {e}")))?;
    let manager = poster::captcha::CaptchaManager::with_config_and_storage(
        Arc::new(poster::PosterConfig::default()),
        Arc::new(storage),
    );
    poster::Guard::from_manager(Arc::new(manager))
        .map_err(|e| ApiError::internal(format!("初始化平台验证码存储失败: {e}")))
}

/// 取平台验证码守卫；未启用 → None。首次使用时在 blocking 线程里建，
/// 构造失败不写进 cell（返回 500，Redis 恢复后下次重试）。
async fn app_captcha_guard(state: &AppState) -> Result<Option<poster::Guard>, ApiError> {
    let Some(cell) = &state.app_captcha else {
        return Ok(None);
    };
    let cfg = state.cfg.clone();
    let cell = cell.clone();
    let guard = cell
        .get_or_try_init(|| async move {
            match spawn_blocking(move || build_captcha_guard(&cfg)).await {
                Ok(r) => r,
                Err(e) => Err(ApiError::internal(format!("平台验证码初始化任务失败: {e}"))),
            }
        })
        .await?;
    Ok(Some(guard.clone()))
}

type CaptchaThrottle = Arc<Throttle<RedisThrottleStore>>;

/// `GET /api/v1/app/captcha/new` 的 Redis 限流闸门（单 IP + 全局，固定阈值不随配置关闭）。
/// 只用 `RedisThrottleStore::new`（只 open URL，不建连），启动不因 Redis 不可达失败。
pub fn captcha_throttles(
    cfg: &AppConfig,
) -> Result<(CaptchaThrottle, CaptchaThrottle), Box<dyn std::error::Error>> {
    let ip_max = cfg.app_auth().rate_captcha_per_min;
    let make = |threshold: u32| -> Result<CaptchaThrottle, Box<dyn std::error::Error>> {
        let store = RedisThrottleStore::new(cfg.redis_url(), cfg.redis_key_prefix())
            .map_err(|e| format!("初始化平台验证码限流 Redis 客户端失败: {e}"))?;
        Ok(Arc::new(Throttle::new(
            store,
            ThrottleConfig {
                threshold,
                window_secs: CAPTCHA_THROTTLE_WINDOW_SECS,
                ban_secs: 0,
            },
        )))
    };
    let ip_threshold = if ip_max == 0 { u32::MAX } else { ip_max };
    Ok((make(ip_threshold)?, make(CAPTCHA_GLOBAL_MAX)?))
}

/// 平台限流闸门（登录账号/IP 与注册 IP 共用一套阈值，键前缀不同）。
/// `[app_auth] max_fail <= 0` 或 `lock_minutes <= 0` = 关闭。
pub fn app_throttle(
    cfg: &AppConfig,
) -> Result<Option<Arc<Throttle<RedisThrottleStore>>>, Box<dyn std::error::Error>> {
    let a = cfg.app_auth();
    if a.max_fail <= 0 || a.lock_minutes <= 0 {
        return Ok(None);
    }
    let store = RedisThrottleStore::new(cfg.redis_url(), cfg.redis_key_prefix())
        .map_err(|e| format!("初始化平台限流 Redis 客户端失败: {e}"))?;
    let secs = lock_secs(a.lock_minutes);
    Ok(Some(Arc::new(Throttle::new(
        store,
        ThrottleConfig {
            threshold: a.max_fail.min(u32::MAX as i64) as u32,
            window_secs: secs,
            ban_secs: secs,
        },
    ))))
}

/// 在 blocking 线程里查限流（同步 Redis），Banned / 额度耗尽 → 429 `auth.throttled`；
/// 存储不可用失败开放（只告警）。
async fn check_gate(
    throttle: Arc<Throttle<RedisThrottleStore>>,
    keys: Vec<String>,
    minutes: i64,
) -> Result<(), ApiError> {
    let keys_for_log = keys.clone();
    let decision = spawn_blocking(move || {
        let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        throttle.check_any(&refs, now_unix())
    })
    .await
    .map_err(|e| ApiError::internal(format!("平台限流检查任务失败: {e}")))?;
    match decision {
        ThrottleDecision::Banned { .. } | ThrottleDecision::Allow { remaining: 0 } => {
            Err(ApiError::throttled(minutes))
        }
        ThrottleDecision::Unavailable => {
            tracing::warn!("平台限流存储不可用，本次放行: {keys_for_log:?}");
            Ok(())
        }
        ThrottleDecision::Allow { .. } => Ok(()),
    }
}

/// 平台登录 / 注册 / 加入组织失败锁定检查（`app_throttle` 可在配置里关闭）。
pub(crate) async fn check_throttle(state: &AppState, keys: &[String]) -> Result<(), ApiError> {
    let Some(throttle) = state.app_throttle.clone() else {
        return Ok(());
    };
    check_gate(throttle, keys.to_vec(), state.cfg.app_auth().lock_minutes).await
}

/// 记一次失败（在 blocking 线程里写同步 Redis）；写失败只告警。
async fn record_failure_on(throttle: Arc<Throttle<RedisThrottleStore>>, key: String) {
    let key_for_log = key.clone();
    let res = spawn_blocking(move || throttle.record_failure(&key, now_unix())).await;
    match res {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => tracing::warn!("平台限流计数失败 ({key_for_log}): {e}"),
        Err(e) => tracing::warn!("平台限流计数任务失败 ({key_for_log}): {e}"),
    }
}

/// 记一次失败：写 `app_throttle`（未启用则跳过）。
pub(crate) async fn record_failure_key(state: &AppState, key: &str) {
    let Some(throttle) = state.app_throttle.clone() else {
        return;
    };
    record_failure_on(throttle, key.to_string()).await;
}

/// 登录失败计两个维度：账号（谁被猜）+ IP（从哪猜的）。
async fn record_login_failure(state: &AppState, username: &str, ip: &str) {
    record_failure_key(state, &user_key(username)).await;
    if let Some(ik) = ip_key(ip) {
        record_failure_key(state, &ik).await;
    }
}

/// 登录成功只清账号桶（不清 IP 共享桶）；写失败只告警。
async fn clear_login_failures(state: &AppState, key: &str) {
    let Some(throttle) = state.app_throttle.clone() else {
        return;
    };
    let key = key.to_string();
    let key_for_log = key.clone();
    match spawn_blocking(move || throttle.record_success(&key)).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => tracing::warn!("平台登录成功后清零限流计数失败 ({key_for_log}): {e}"),
        Err(e) => tracing::warn!("平台登录成功后清零限流任务失败 ({key_for_log}): {e}"),
    }
}

/// 验证码校验（启用时）：未带 / 答错 / 过期一律 400 `auth.captcha_invalid`。
async fn verify_app_captcha(
    state: &AppState,
    captcha_id: Option<&str>,
    captcha: &Option<Value>,
    identity: &str,
) -> Result<(), ApiError> {
    let Some(guard) = app_captcha_guard(state).await? else {
        return Ok(());
    };
    let key = captcha_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let answer = captcha
        .as_ref()
        .and_then(|v| serde_json::from_value::<Answer>(v.clone()).ok());
    let (Some(key), Some(answer)) = (key, answer) else {
        return Err(captcha_invalid());
    };
    let identity = identity.to_string();
    let outcome = spawn_blocking(move || {
        guard
            .verify_as(&key, answer, &identity)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| ApiError::internal(format!("验证码校验任务失败: {e}")))?;
    match outcome {
        Ok(true) => Ok(()),
        Ok(false) => Err(captcha_invalid()),
        // 存储故障是服务端问题（500），不是「你答错了」
        Err(e) => Err(ApiError::internal(format!("验证码存储故障: {e}"))),
    }
}

/// 写平台登录日志；失败只告警，不阻断登录 / 登出本身。
/// 匿名失败原因按 `app_login:{ip}:{reason}` 采样（`log_gate`），成功/登出日志照常落库。
async fn write_app_login_log(
    state: &AppState,
    user_id: i64,
    username: &str,
    headers: &HeaderMap,
    status: i8,
    reason: &str,
) {
    let ip = client_ip(headers);
    if matches!(
        reason,
        "locked" | "captcha_invalid" | "wrong_password" | "disabled"
    ) && !crate::log_gate::allow(format!("app_login:{ip}:{reason}"))
    {
        return;
    }
    let Ok(id) = state.next_id() else {
        tracing::warn!("生成平台登录日志 id 失败，跳过留档");
        return;
    };
    let log = AppLoginLog {
        id,
        user_id,
        username: username.chars().take(64).collect(),
        status,
        reason: reason.chars().take(64).collect(),
        ip,
        user_agent: user_agent(headers),
        created_at: now(),
    };
    if let Err(e) = log.insert(&state.db).await {
        tracing::warn!("写平台登录日志失败: {e}");
    }
}

/// 默认组织：个人组织优先，否则第一个；都不存在 → None。
fn pick_default_org(orgs: &[(i64, i8)]) -> Option<i64> {
    orgs.iter()
        .find(|(_, kind)| *kind == 0)
        .or_else(|| orgs.first())
        .map(|(id, _)| *id)
}

/// 平台验证码（公开）。
#[apidoc::title("平台验证码")]
#[apidoc::desc(
    "**公开接口**。`[app_auth] captcha = false` 时返回 `{enabled:false}`（不碰 Redis）；开启时返回 captcha_id + 图形数据，按单 IP 60 次/分 + 全局 150 次/分限流"
)]
#[apidoc::url("/api/v1/app/captcha/new")]
#[apidoc::method("GET")]
#[apidoc::tag("平台认证")]
#[apidoc::response_status("200")]
#[apidoc::response_status("429")]
pub async fn captcha_new(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    if state.app_captcha.is_none() {
        return Ok(ok(json!({ "enabled": false })));
    }
    // 生成口限流：单 IP + 全局（与 admin captcha/new 同值），Redis 存储只计数不封禁；
    // 60 秒窗口耗尽 → 429 报 1 分钟。
    let key = format!("captcha:{}", client_ip(&headers));
    check_gate(state.app_captcha_ip_throttle.clone(), vec![key.clone()], 1).await?;
    check_gate(
        state.app_captcha_global_throttle.clone(),
        vec![CAPTCHA_GLOBAL_KEY.to_string()],
        1,
    )
    .await?;

    let Some(guard) = app_captcha_guard(&state).await? else {
        return Ok(ok(json!({ "enabled": false })));
    };
    let created = spawn_blocking(move || guard.create_json(None).map_err(|e| e.to_string()))
        .await
        .map_err(|e| ApiError::internal(format!("生成验证码任务失败: {e}")))?;
    let v = created.map_err(|e| ApiError::internal(format!("生成验证码失败: {e}")))?;
    // 生成成功才计数：懒初始化或生成失败不消耗窗口额度
    record_failure_on(state.app_captcha_ip_throttle.clone(), key).await;
    record_failure_on(
        state.app_captcha_global_throttle.clone(),
        CAPTCHA_GLOBAL_KEY.to_string(),
    )
    .await;
    Ok(ok(json!({
        "enabled": true,
        "captcha_id": v.get("key").cloned().unwrap_or(Value::Null),
        "image": v.get("image").cloned().unwrap_or(Value::Null),
        "type": v.get("type").cloned().unwrap_or(Value::Null),
        "extra": v.get("extra").cloned().unwrap_or(Value::Null),
    })))
}

/// 平台注册：注册成功即建个人组织并返回 token。
#[apidoc::title("平台注册")]
#[apidoc::desc(
    "用户名 3-64 字符、密码 8-1024 字符；同事务创建 `user_account` + 个人组织 `org` + `org_member(owner)`；按 IP 限流"
)]
#[apidoc::url("/api/v1/app/auth/register")]
#[apidoc::method("POST")]
#[apidoc::tag("平台认证")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("409")]
#[apidoc::response_status("429")]
pub async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    AppJson(body): AppJson<AuthBody>,
) -> Result<Json<Value>, ApiError> {
    crate::feature::ensure(
        state.cfg.features.platform_users_enabled,
        "platform_users_enabled",
    )?;
    crate::feature::ensure(
        state.cfg.features.platform_register_enabled,
        "platform_register_enabled",
    )?;
    match state.cfg.app_auth().registration_mode.as_str() {
        "closed" => {
            return Err(ApiError::Coded {
                status: StatusCode::FORBIDDEN,
                err: "auth.registration_closed",
                msg: "平台暂未开放注册".into(),
                args: Value::Null,
            });
        }
        "invite_only" => {
            return Err(ApiError::Coded {
                status: StatusCode::FORBIDDEN,
                err: "auth.registration_invite_only",
                msg: "当前仅限邀请注册，暂不支持自助注册".into(),
                args: Value::Null,
            });
        }
        _ => {}
    }
    let username = body.username.trim().to_string();
    let ip = client_ip(&headers);
    let reg_key = register_ip_key(&ip);
    if let Some(k) = &reg_key {
        check_throttle(&state, std::slice::from_ref(k)).await?;
    }
    state.app_rates.check_register(&ip).await?;
    // 验证码失败不计入注册限流
    verify_app_captcha(&state, body.captcha_id.as_deref(), &body.captcha, &ip).await?;

    if !valid_username(&username) {
        return Err(invalid_username());
    }
    let pw_len = body.password.chars().count();
    if !(PASSWORD_MIN..=PASSWORD_MAX).contains(&pw_len) {
        return Err(invalid_password("密码长度需 8-1024 个字符"));
    }

    if let Some(k) = &reg_key {
        record_failure_key(&state, k).await;
    }

    let password_hash = hash_password_async(body.password)
        .await
        .map_err(ApiError::internal)?;
    let user_id = state.next_id()?;
    let org_id = state.next_id()?;
    let member_id = state.next_id()?;
    let ts = now();
    let org_name = format!("{username} 的个人空间");
    let retrieval = serde_json::to_string(state.cfg.rag())
        .map_err(|e| ApiError::internal(format!("序列化默认检索配置失败: {e}")))?;

    let mut conn = state.db.get().await.map_err(ApiError::from)?;
    conn.begin().await.map_err(ApiError::from)?;
    let result: Result<(), OrmError> = async {
        conn.execute(
            "INSERT INTO erik_user_account (id, username, password_hash, nickname, status, \
             token_version, created_at, updated_at) VALUES (?, ?, ?, ?, 1, 1, ?, ?)",
            &[
                DbValue::from(user_id),
                DbValue::from(username.clone()),
                DbValue::from(password_hash),
                DbValue::from(username.clone()),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await?;
        conn.execute(
            "INSERT INTO erik_org (id, kind, name, owner_user_id, status, monthly_token_quota, \
             default_chat_model_id, default_retrieval_config, created_at, updated_at) \
             VALUES (?, 0, ?, ?, 1, 0, 0, ?, ?, ?)",
            &[
                DbValue::from(org_id),
                DbValue::from(org_name),
                DbValue::from(user_id),
                DbValue::from(retrieval),
                DbValue::from(ts),
                DbValue::from(ts),
            ],
        )
        .await?;
        conn.execute(
            "INSERT INTO erik_org_member (id, org_id, user_id, role, created_at) \
             VALUES (?, ?, ?, 'owner', ?)",
            &[
                DbValue::from(member_id),
                DbValue::from(org_id),
                DbValue::from(user_id),
                DbValue::from(ts),
            ],
        )
        .await?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => conn.commit().await.map_err(ApiError::from)?,
        Err(e) => {
            let _ = conn.rollback().await;
            return Err(username_taken(e));
        }
    }

    let token = sign_app_token(&state, user_id, 1)?;
    Ok(ok(json!({
        "token": token,
        "user": { "id": hid::enc(user_id), "username": username, "nickname": username }
    })))
}

/// 平台登录。
#[apidoc::title("平台登录")]
#[apidoc::desc(
    "用户名 + 密码登录；受失败锁定（[app_auth] max_fail / lock_minutes，Redis）与图形验证码保护"
)]
#[apidoc::url("/api/v1/app/auth/login")]
#[apidoc::method("POST")]
#[apidoc::tag("平台认证")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("403")]
#[apidoc::response_status("429")]
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    AppJson(body): AppJson<AuthBody>,
) -> Result<Json<Value>, ApiError> {
    crate::feature::ensure(
        state.cfg.features.platform_users_enabled,
        "platform_users_enabled",
    )?;
    crate::feature::ensure(
        state.cfg.features.platform_login_enabled,
        "platform_login_enabled",
    )?;
    let username = body.username.trim().to_string();
    if username.is_empty() || body.password.is_empty() {
        return Err(ApiError::BadRequest("用户名和密码不能为空".into()));
    }
    // 超长输入在限流 / 查库 / argon2 之前截停（与普通错密码同一响应）
    if username.chars().count() > USERNAME_MAX || body.password.chars().count() > PASSWORD_MAX {
        return Err(invalid_credentials());
    }
    let ip = client_ip(&headers);
    let uk = user_key(&username);
    let mut keys = vec![uk.clone()];
    if let Some(ik) = ip_key(&ip) {
        keys.push(ik);
    }
    if let Err(e) = check_throttle(&state, &keys).await {
        write_app_login_log(&state, 0, &username, &headers, 0, "locked").await;
        return Err(e);
    }
    if let Err(e) = verify_app_captcha(&state, body.captcha_id.as_deref(), &body.captcha, &ip).await
    {
        // 验证码没过等于密码还没提交：不计入密码失败限流
        write_app_login_log(&state, 0, &username, &headers, 0, "captcha_invalid").await;
        return Err(e);
    }
    // 非 ASCII / 越界用户名在库里不可能存在，且 MySQL `_ai_ci` 会让 `ádmin` 命中
    // `admin` 却落到不同的限流桶；按「用户不存在」处理（同样烧一次 argon2），不查库。
    if !valid_username(&username) {
        let _ = verify_password_async(body.password.clone(), DUMMY_PASSWORD_HASH.to_string()).await;
        write_app_login_log(&state, 0, &username, &headers, 0, "wrong_password").await;
        record_login_failure(&state, &username, &ip).await;
        return Err(invalid_credentials());
    }

    let user = UserAccount::query()
        .filter_eq("username", username.as_str())
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?;
    let Some(user) = user else {
        // 与「密码错误」付同样的 argon2 代价，抹平用户名枚举时差
        let _ = verify_password_async(body.password.clone(), DUMMY_PASSWORD_HASH.to_string()).await;
        write_app_login_log(&state, 0, &username, &headers, 0, "wrong_password").await;
        record_login_failure(&state, &username, &ip).await;
        return Err(invalid_credentials());
    };
    if !verify_password_async(body.password.clone(), user.password_hash.clone()).await {
        write_app_login_log(
            &state,
            user.id,
            &user.username,
            &headers,
            0,
            "wrong_password",
        )
        .await;
        record_login_failure(&state, &username, &ip).await;
        return Err(invalid_credentials());
    }
    if user.status != 1 {
        write_app_login_log(&state, user.id, &user.username, &headers, 0, "disabled").await;
        record_login_failure(&state, &username, &ip).await;
        return Err(account_disabled());
    }

    let ts = now();
    state
        .db
        .execute(
            "UPDATE erik_user_account SET last_login_at = ?, updated_at = ? WHERE id = ?",
            &[DbValue::from(ts), DbValue::from(ts), DbValue::from(user.id)],
        )
        .await
        .map_err(ApiError::from)?;
    let token = sign_app_token(&state, user.id, user.token_version)?;

    // 成功只清账号桶，IP 桶不清（共享桶不能被一次成功登录洗干净）
    clear_login_failures(&state, &uk).await;
    write_app_login_log(&state, user.id, &user.username, &headers, 1, "ok").await;

    Ok(ok(json!({
        "token": token,
        "user": { "id": hid::enc(user.id), "username": user.username, "nickname": user.nickname }
    })))
}

/// 平台登出：`token_version + 1`，旧 token 立即失效。
#[apidoc::title("平台登出")]
#[apidoc::desc("token_version 自增，当前 token 立即失效")]
#[apidoc::url("/api/v1/app/auth/logout")]
#[apidoc::method("POST")]
#[apidoc::tag("平台认证")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("401")]
pub async fn logout(
    State(state): State<AppState>,
    auth: AppAuth,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    state
        .db
        .execute(
            "UPDATE erik_user_account SET token_version = token_version + 1, updated_at = ? WHERE id = ?",
            &[DbValue::from(now()), DbValue::from(auth.user_id)],
        )
        .await
        .map_err(ApiError::from)?;
    write_app_login_log(&state, auth.user_id, &auth.username, &headers, 1, "logout").await;
    Ok(ok(Value::Null))
}

/// 当前用户 + 所属组织。
#[apidoc::title("平台个人信息")]
#[apidoc::desc("返回当前用户与所属组织列表（个人组织优先作为 default_org_id）")]
#[apidoc::url("/api/v1/app/me")]
#[apidoc::method("GET")]
#[apidoc::tag("平台用户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("401")]
pub async fn me(State(state): State<AppState>, auth: AppAuth) -> Result<Json<Value>, ApiError> {
    let user = UserAccount::query()
        .filter_eq("id", auth.user_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::Unauthorized)?;
    let members = OrgMember::query()
        .filter_eq("user_id", auth.user_id)
        .map_err(ApiError::from)?
        .order_by("id ASC")
        .all(&state.db)
        .await
        .map_err(ApiError::from)?;
    let mut orgs: Vec<(Org, String)> = Vec::new();
    for m in members {
        let org = Org::query()
            .filter_eq("id", m.org_id)
            .map_err(ApiError::from)?
            .one(&state.db)
            .await
            .map_err(ApiError::from)?;
        if let Some(org) = org {
            orgs.push((org, m.role));
        }
    }
    let default_org =
        pick_default_org(&orgs.iter().map(|(o, _)| (o.id, o.kind)).collect::<Vec<_>>());
    let orgs_json: Vec<Value> = orgs
        .iter()
        .map(|(o, role)| {
            json!({
                "id": hid::enc(o.id),
                "name": o.name,
                "kind": o.kind,
                "role": role,
            })
        })
        .collect();
    Ok(ok(json!({
        "user": { "id": hid::enc(user.id), "username": user.username, "nickname": user.nickname },
        "orgs": orgs_json,
        "default_org_id": default_org.map(|id| json!(hid::enc(id))).unwrap_or(Value::Null),
    })))
}

/// 修改昵称。
#[apidoc::title("修改平台昵称")]
#[apidoc::desc("仅更新昵称")]
#[apidoc::url("/api/v1/app/me")]
#[apidoc::method("PUT")]
#[apidoc::tag("平台用户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("401")]
pub async fn update_me(
    State(state): State<AppState>,
    auth: AppAuth,
    AppJson(body): AppJson<UpdateMeBody>,
) -> Result<Json<Value>, ApiError> {
    check_len("nickname", &body.nickname, 64)?;
    state
        .db
        .execute(
            "UPDATE erik_user_account SET nickname = ?, updated_at = ? WHERE id = ?",
            &[
                DbValue::from(body.nickname),
                DbValue::from(now()),
                DbValue::from(auth.user_id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(ok(Value::Null))
}

/// 修改密码：校验原密码 → argon2id 重哈希 → `token_version + 1`（旧 token 全失效）。
#[apidoc::title("修改平台密码")]
#[apidoc::desc("校验原密码后换成新密码（argon2id）；token_version 自增，旧 token 立即失效")]
#[apidoc::url("/api/v1/app/me/password")]
#[apidoc::method("PUT")]
#[apidoc::tag("平台用户")]
#[apidoc::header(name = "Authorization", desc = "Bearer <token>")]
#[apidoc::response_status("200")]
#[apidoc::response_status("400")]
#[apidoc::response_status("401")]
pub async fn change_password(
    State(state): State<AppState>,
    auth: AppAuth,
    AppJson(body): AppJson<ChangePasswordBody>,
) -> Result<Json<Value>, ApiError> {
    if body.old_password.chars().count() > PASSWORD_MAX {
        return Err(ApiError::BadRequest("原密码错误".into()));
    }
    let new_len = body.new_password.chars().count();
    if !(PASSWORD_MIN..=PASSWORD_MAX).contains(&new_len) {
        return Err(invalid_password("新密码长度需 8-1024 个字符"));
    }
    let user = UserAccount::query()
        .filter_eq("id", auth.user_id)
        .map_err(ApiError::from)?
        .one(&state.db)
        .await
        .map_err(ApiError::from)?
        .ok_or(ApiError::Unauthorized)?;
    if !verify_password_async(body.old_password, user.password_hash).await {
        return Err(ApiError::BadRequest("原密码错误".into()));
    }
    let password = hash_password_async(body.new_password)
        .await
        .map_err(ApiError::internal)?;
    state
        .db
        .execute(
            "UPDATE erik_user_account SET password_hash = ?, token_version = token_version + 1, \
             updated_at = ? WHERE id = ?",
            &[
                DbValue::from(password),
                DbValue::from(now()),
                DbValue::from(auth.user_id),
            ],
        )
        .await
        .map_err(ApiError::from)?;
    Ok(ok(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_ip_key_skips_unknown() {
        assert_eq!(register_ip_key("unknown"), None);
        assert_eq!(
            register_ip_key("1.2.3.4").as_deref(),
            Some("register:ip:1.2.3.4")
        );
    }

    #[test]
    fn default_org_prefers_personal_then_first() {
        assert_eq!(pick_default_org(&[]), None);
        assert_eq!(
            pick_default_org(&[(10, 1), (11, 0), (12, 1)]),
            Some(11),
            "个人组织优先"
        );
        assert_eq!(
            pick_default_org(&[(10, 1), (12, 1)]),
            Some(10),
            "没有个人组织取第一个"
        );
    }

    #[test]
    fn username_rule_requires_ascii_alnum_underscore_3_to_64() {
        assert!(valid_username("alice"));
        assert!(valid_username("Alice_01"));
        assert!(valid_username(&"a".repeat(64)));
        assert!(!valid_username("ab"), "少于 3 字符");
        assert!(!valid_username(&"a".repeat(65)), "超过 64 字符");
        assert!(!valid_username("ádmin"), "非 ASCII 变体");
        assert!(!valid_username("ａｄｍｉｎ"), "全角");
        assert!(!valid_username("ad-min"), "连字符");
        assert!(!valid_username("a b"), "空格");
        assert!(!valid_username("   "));
    }

    #[test]
    fn validation_error_codes_are_stable() {
        let e = invalid_username();
        assert!(matches!(
            &e,
            ApiError::Coded { status, err, .. }
                if *status == StatusCode::BAD_REQUEST && *err == "auth.invalid_username"
        ));
        let e = invalid_password("密码长度需 8-1024 个字符");
        assert!(matches!(
            &e,
            ApiError::Coded { status, err, .. }
                if *status == StatusCode::BAD_REQUEST && *err == "auth.invalid_password"
        ));
    }

    #[test]
    fn build_captcha_is_lazy_and_config_driven() {
        let off = AppConfig::from_str_for_test("").expect("测试配置可解析");
        assert!(build_captcha(&off).is_none(), "captcha=false 不建 cell");
        let on =
            AppConfig::from_str_for_test("[app_auth]\ncaptcha = true\n").expect("覆盖配置可解析");
        let cell = build_captcha(&on).expect("captcha=true 应返回懒加载 cell");
        assert!(cell.get().is_none(), "启动阶段不应构造 Guard / 连接 Redis");
    }
}
