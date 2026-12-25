# M1 骨架与账号 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 让平台能编译、能起基础设施、能注册登录、能建组织与邀请码、管理后台能看租户与平台用户，Flutter 客户端能走通登录注册壳。

**Architecture:** 在 `ai-knowledge` 仓库接入 bee-rust-admin（`admin/` + `admin/web/`），新增 workspace 库 crate；平台用户 API 挂在 `/api/v1/app/`（独立 `AppAuth` JWT 与 `user_account` 表），管理后台 API 仍走 `/api/v1/` 的 RBAC；Redis 作为验证码/限流共享存储；Flutter 新建 `app/` 工程。

**Tech Stack:** Rust 2024 · bee_rust 1.6.2 · bee_orm（MySQL 8.4）· Redis 7（`redis` crate）· poster-rust（验证码）· security-rust 4.x（Throttle）· jwt-rust · argon2 · snowflake-id-rust · hashids-rust · Flutter 3.x（Riverpod / go_router / dio / flutter_secure_storage）· docker compose。

**Spec:** `docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md`

**继承：** 全局约束见 [development-plan.md](development-plan.md) §Global Constraints；Review Focus 1、2 在本计划 M1-4 / M1-9 落地；跨任务契约见 §3。

---

### Task M1-1: 仓库初始化、Cargo workspace 与管理后台接入

**Files:**
- Create: `Cargo.toml`
- Create: `.gitignore`
- Create: `crates/ai_core/{Cargo.toml,src/lib.rs}`
- Create: `crates/ai_llm/{Cargo.toml,src/lib.rs}`
- Create: `crates/ai_index/{Cargo.toml,src/lib.rs}`
- Create: `crates/ai_store/{Cargo.toml,src/lib.rs}`
- Create: `crates/ai_worker/{Cargo.toml,src/lib.rs,src/main.rs}`
- Create: `admin/`（从 `/home/wwwroot/project/bee-rust-admin/admin` 复制，排除 `target/`、`uploads/`）
- Create: `ASSETS-LICENSE.md`（从 bee-rust-admin 复制）
- Modify: `admin/Cargo.toml`（去掉 `bee_rust` / `bee_orm` 的 `path`）

**Interfaces:**
- Consumes: —
- Produces: workspace members `["admin", "crates/ai_core", "crates/ai_llm", "crates/ai_index", "crates/ai_store", "crates/ai_worker"]`；crate 名 `ai_core` / `ai_llm` / `ai_index` / `ai_store` / `ai_worker`；`ai_worker` 同时有 lib 与 bin（bin 名 `ai_worker`）。

- [ ] **Step 1: 初始化仓库并复制管理后台**

```bash
cd /home/wwwroot/open-project/ai-knowledge
git init
rsync -a --exclude target --exclude uploads /home/wwwroot/project/bee-rust-admin/admin ./admin/
cp /home/wwwroot/project/bee-rust-admin/ASSETS-LICENSE.md ./ASSETS-LICENSE.md
```

- [ ] **Step 2: 创建根 workspace 与五个 crate 骨架**

`Cargo.toml`：

```toml
[workspace]
resolver = "2"
members = [
    "admin",
    "crates/ai_core",
    "crates/ai_llm",
    "crates/ai_index",
    "crates/ai_store",
    "crates/ai_worker",
]
```

`.gitignore` 至少包含：`/target`、`admin/target`、`admin/uploads`、`admin/web/node_modules`、`admin/web/dist`、`app/build`、`app/.dart_tool`、`.env`、`deploy/.env`。

各 crate 的 `Cargo.toml` 起始依赖（后续任务按需增加，**不写空依赖**）：

- `ai_core`：`serde`（derive）、`serde_json`、`thiserror`。
- `ai_llm`：`reqwest`（`json`, `rustls-tls`）、`serde`、`serde_json`、`thiserror`、`tokio`（`full`）、`futures-util`。
- `ai_index`：`reqwest`（`json`, `rustls-tls`）、`serde`、`serde_json`、`thiserror`、`tokio`；dev：`tempfile`。
- `ai_store`：`bee_orm`（`mysql`, `chrono`）、`serde`、`serde_json`、`chrono`（`serde`）、`snowflake-id-rust`、`thiserror`。
- `ai_worker`：`ai_core = { path = "../ai_core" }`、`ai_llm = { path = "../ai_llm" }`、`ai_index = { path = "../ai_index" }`、`ai_store = { path = "../ai_store" }`、`tokio`（`full`）、`serde`、`serde_json`、`thiserror`、`tracing`；`[lib] name = "ai_worker"` + `[[bin]] name = "ai_worker" path = "src/main.rs"`。

每个 `src/lib.rs` 只放 `//! <crate 用途>。` 一行文档注释；`ai_worker/src/main.rs` 放 `fn main() {}`。

- [ ] **Step 3: 修正 `admin/Cargo.toml` 的外部 path 依赖**

把这两行改成版本依赖（去掉 `path = "../crates/..."`，其余 feature 不动）：

```toml
bee_rust = { version = "1.6.2", default-features = false, features = ["router", "orm", "logs", "config"] }
bee_orm = { version = "1.6.2", features = ["mysql", "chrono"] }
```

- [ ] **Step 4: 编译检查**

Run: `cargo check --workspace`
Expected: 成功退出（exit 0），六个 workspace 成员全部编译通过。

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "chore: init ai-knowledge workspace with bee-rust-admin base"
```

---

### Task M1-2: 新增配置段与 AppState 的 Redis 懒连接

**Files:**
- Modify: `admin/conf/app.conf.example`、`admin/conf/app.conf.test`
- Modify: `admin/src/config.rs`、`admin/src/config/tests.rs`
- Modify: `admin/src/state.rs`
- Create: `admin/src/redis_ext.rs`
- Modify: `admin/Cargo.toml`（加 `redis = { version = "0.27", features = ["tokio-comp", "streams"] }`）

**Interfaces:**
- Consumes: —
- Produces:
  - `config::AppConfig` 读取新增段：`[redis] url/key_prefix`、`[qdrant] url`、`[storage] driver/dir`、`[queue] stream/group/max_retries/worker_concurrency`、`[rag]`（`top_k / score_threshold / rrf_k / vector_weight / sparse_weight / rerank_enabled / rewrite_enabled / max_context_tokens / no_hit_mode / chunk_target_tokens / chunk_overlap_tokens / chunk_min_tokens / chunk_max_tokens / allow_loopback_fetch`）、`[app_auth] captcha/max_fail/lock_minutes/jwt_expire_hours/jwt_secret`。访问方法：`cfg.redis_url() -> &str`、`cfg.redis_key_prefix() -> &str`、`cfg.qdrant_url() -> &str`、`cfg.storage_driver() -> &str`、`cfg.storage_dir() -> &str`、`cfg.queue_stream() -> &str`、`cfg.queue_group() -> &str`、`cfg.queue_max_retries() -> u32`、`cfg.queue_worker_concurrency() -> usize`、`cfg.rag() -> &RagConf`、`cfg.app_auth() -> &AppAuthConf`（字段 `pub`，含 `jwt_secret`）。
  - 启动校验：`[app_auth] jwt_secret` 少于 32 字符、为占位符（含 `change-me`）或与 `[jwt] secret` 相同 → **拒绝启动**（沿用 admin 对 `[jwt] secret` 的校验方式）。
  - 配置交叉校验（第十五轮复核：防呆）：启动时校验 `[queue] reclaim_idle_ms > heartbeat_secs * 1000`、`retry_backoff_secs` 每项可解析为非负数、`worker_concurrency >= 1`、`stream_trim_secs > 0`；`[rag]` `chunk_min_tokens <= chunk_target_tokens <= chunk_max_tokens`、`chunk_overlap_tokens < chunk_target_tokens`、`top_k >= 1`、`rrf_k > 0`、`vector_weight >= 0 && sparse_weight >= 0` 且不同时为 0、`max_context_tokens > 0`、`max_chunks_per_doc > 0`、`max_doc_tokens > 0`、`qdrant_timeout_ms > 0`、`parse_timeout_secs > 0`；违规返回 `Err` 并在消息中点名配置键（如 `invalid config: [rag] chunk_overlap_tokens must be < chunk_target_tokens`），拒绝启动。
  - `state::AppState::redis(&self) -> Result<redis::aio::ConnectionManager, ApiError>`：首次调用按 `cfg.redis_url()` 建连接（`ConnectionManager` 内部可重连），之后复用；连接失败返回 `ApiError::internal("redis 连接失败: …")`，**服务启动不因 Redis 不可达而失败**（既有 admin 测试不受影响）。
  - `redis_ext::connect(url: &str) -> Result<redis::aio::ConnectionManager, redis::RedisError>`。

- [ ] **Step 1: 写配置解析失败测试（在 `admin/src/config/tests.rs` 追加）**

```rust
#[test]
fn parses_platform_sections_with_defaults() {
    let conf = "\
[app]
name = t
http_addr = 127.0.0.1:0
hashids_salt = s
hashids_min_len = 8
encrypt_key = base64:YmVlLWFkbWluLXRlc3Qta2V5LTMyLWJ5dGVzLW9rISE=
[db]
dsn = mysql://u:p@127.0.0.1:3306/t_test
[jwt]
secret = test-secret-0123456789abcdefghijklmnop
[redis]
url = redis://127.0.0.1:6399/3
key_prefix = ak:
";
    let cfg = crate::config::AppConfig::from_str_for_test(conf).expect("配置应可解析");
    assert_eq!(cfg.redis_url(), "redis://127.0.0.1:6399/3");
    assert_eq!(cfg.redis_key_prefix(), "ak:");
    assert_eq!(cfg.qdrant_url(), "http://127.0.0.1:6333"); // 缺省值
    assert_eq!(cfg.rag().top_k, 6);
    assert_eq!(cfg.rag().chunk_target_tokens, 500);
    assert_eq!(cfg.app_auth().jwt_expire_hours, 168);
    assert_eq!(cfg.app_auth().jwt_secret, "test-app-secret-0123456789abcdefghij"); // 测试配置提供
    assert_eq!(cfg.queue_worker_concurrency(), 2);
    assert!(!cfg.rag().allow_loopback_fetch);
}
```

并在同一测试文件加一条：`[app_auth] jwt_secret` 与 `[jwt] secret` 相同 / 过短 / 含 `change-me` → `AppConfig` 构造返回 `Err`。

再加一组交叉校验测试（第十五轮复核）：`[rag] chunk_overlap_tokens = 600`（>= target 500）、`chunk_min_tokens = 600`（> target）、`vector_weight = 0` 且 `sparse_weight = 0`、`[queue] reclaim_idle_ms = 1000`（< heartbeat_secs * 1000）→ 构造返回 `Err` 且错误消息包含对应配置键名；合法边界值通过。

（若现有 `AppConfig` 没有 `from_str_for_test`，按 `admin/src/config/tests.rs` 现有构造方式补一个 `#[cfg(test)] pub(crate) fn from_str_for_test`，只供测试。）

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test -p bee_admin --bins parses_platform_sections_with_defaults`
Expected: 编译失败或断言失败（字段/方法尚不存在）。

- [ ] **Step 3: 实现配置段、`redis_ext.rs` 与 `AppState::redis()`**

- 配置段默认值与 [development-plan.md](development-plan.md) §3.3 一致；`[app_auth]` 的 `captcha` 默认 `true`、`max_fail` 5、`lock_minutes` 10、`jwt_expire_hours` 168、`jwt_secret` 必填；`[queue] worker_concurrency` 默认 2。交叉校验集中在 `AppConfig::validate()`，`[rag]` / `[queue]` / `[app_auth]` 任一不变量不满足即返回带配置键名的 `Err`（M2-10 的 `chunk_config` 与 V11-M-19 的 `config check` 复用同一规则）。
- `redis_ext.rs`：`pub async fn connect(url: &str) -> Result<ConnectionManager, redis::RedisError>`（`redis::Client::open(url)` + `ConnectionManager::new(client).await`）；`AppState` 增加 `redis_cell: Arc<tokio::sync::OnceCell<ConnectionManager>>` 字段并在构造处初始化，`redis()` 在 cell 为空时调用 `connect`。
- `conf/app.conf.example` 与 `conf/app.conf.test` 新增 §3.3 的段落；测试配置 `[app_auth] captcha = false`、`[app_auth] jwt_secret = test-app-secret-0123456789abcdefghij`、`[redis] url = redis://127.0.0.1:6379/15`、`[rag] allow_loopback_fetch = true`。

- [ ] **Step 4: 跑测试与整包编译**

Run: `cargo test -p bee_admin --bins parses_platform_sections_with_defaults && cargo check -p bee_admin`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add admin/Cargo.toml admin/conf admin/src/config.rs admin/src/config/tests.rs admin/src/state.rs admin/src/redis_ext.rs
git commit -m "feat: add platform config sections and lazy redis connection"
```

---

### Task M1-3: 平台账号与组织数据模型（`ai_store`）

**Files:**
- Create: `crates/ai_store/src/models/user_account.rs`、`org.rs`、`org_member.rs`、`org_invite.rs`、`app_login_log.rs`
- Create: `crates/ai_store/src/models/mod.rs`
- Create: `crates/ai_store/src/schema.rs`
- Create: `crates/ai_store/src/snowflake.rs`
- Modify: `crates/ai_store/src/lib.rs`
- Modify: `admin/src/seed/schema.rs`（启动时执行 `ai_store::schema::statements()`）
- Modify: `admin/tests/common/mod.rs`（`reset_db` 的 DROP 列表追加新表）
- Create: `admin/tests/platform_schema_test.rs`

**Interfaces:**
- Consumes: `bee_orm::Model` 派生模式（照 `admin/src/models/admin.rs` 的写法）。
- Produces:
  - `ai_store::models::{UserAccount, Org, OrgMember, OrgInvite, AppLoginLog}`
    - `UserAccount`：`id: i64`, `username: String`, `password_hash: String`, `nickname: String`, `status: i8`（1 启用 / 0 禁用）, `token_version: i64`, `last_login_at: Option<NaiveDateTime>`, `created_at: NaiveDateTime`, `updated_at: NaiveDateTime`；表 `user_account`。
    - `Org`：`id`, `kind: i8`（0 personal / 1 enterprise）, `name: String`, `owner_user_id: i64`, `status: i8`（1/0）, `monthly_token_quota: i64`（0 = 不限）, `default_chat_model_id: i64`（0 = 未设）, `default_retrieval_config: String`（JSON）, `created_at`, `updated_at`；表 `org`。
    - `OrgMember`：`id`, `org_id`, `user_id`, `role: String`（`owner`/`admin`/`member`）, `created_at`；表 `org_member`。
    - `OrgInvite`：`id`, `org_id`, `code: String`, `role: String`, `created_by: i64`, `expires_at: Option<NaiveDateTime>`, `used_count: i32`, `max_uses: i32`（0 = 不限）, `status: i8`（1 有效 / 0 撤销）, `created_at`；表 `org_invite`。
    - `AppLoginLog`：`id`, `user_id: i64`（登录失败且用户不存在时为 0）, `username: String`, `status: i8`（0 失败 / 1 成功）, `reason: String`（empty / wrong_password / locked / disabled / logout …）, `ip: String`, `user_agent: String`, `created_at`；表 `app_login_log`，索引 `idx_app_login_username (username, created_at)`。
  - `ai_store::schema::statements() -> Vec<&'static str>`：全部新表 `CREATE TABLE IF NOT EXISTS`；`ai_store::schema::unique_ddls() -> Vec<&'static str>`（或多条含在 `statements` 中）：`UNIQUE KEY uk_user_username (username)`、`UNIQUE KEY uk_org_member (org_id, user_id)`、`UNIQUE KEY uk_org_invite_code (code)`、`KEY idx_org_owner (owner_user_id)`、`KEY idx_org_member_user (user_id)`、`KEY idx_app_login_username (username, created_at)`。
  - `ai_store::snowflake::{init(worker: i64, dc: i64), next_id() -> Result<i64, String>}`：全局发号器 `OnceLock<Shared>`；admin 的 `state.next_id()` 继续走它自己的 `Snowflake`（不改），`ai_store` 的发号器供 worker 与测试辅助用。

- [ ] **Step 1: 写失败的集成测试 `admin/tests/platform_schema_test.rs`**

```rust
mod common;
use common::{dsn, reset_db, start_server};

#[tokio::test]
async fn platform_tables_and_unique_keys_exist() {
    let Some(dsn) = dsn() else { return };
    reset_db(&dsn).await;
    let _ = start_server().await;
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();

    for t in ["user_account", "org", "org_member", "org_invite", "app_login_log"] {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name = ?",
        ).bind(t).fetch_one(&pool).await.unwrap();
        assert_eq!(n, 1, "表 {t} 应存在");
    }

    // 唯一键：同 (org_id, user_id) 插两次必须报 1062
    let org_id = common::new_row_id();
    let user_id = common::new_row_id();
    sqlx::query("INSERT INTO org (id, kind, name, owner_user_id, status, monthly_token_quota, default_chat_model_id, default_retrieval_config, created_at, updated_at) VALUES (?, 1, 't', ?, 1, 0, 0, '{}', NOW(), NOW())")
        .bind(org_id).bind(user_id).execute(&pool).await.unwrap();
    for _ in 0..2 {
        let r = sqlx::query("INSERT INTO org_member (id, org_id, user_id, role, created_at) VALUES (?, ?, ?, 'member', NOW())")
            .bind(common::new_row_id()).bind(org_id).bind(user_id).execute(&pool).await;
        if r.is_ok() { continue; }
        let e = r.unwrap_err();
        assert!(e.to_string().contains("Duplicate") || e.to_string().contains("1062"), "重复成员应被唯一键拒绝: {e}");
    }
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test platform_schema_test`
Expected: 失败（表不存在）。未设置 DSN 时测试直接跳过（返回）。

- [ ] **Step 3: 实现 `ai_store` 模型、DDL，并接入 `seed/schema.rs` 与 `reset_db`**

- 模型按 bee_orm 既有写法实现（派生 `Model`，表名与字段对应上表）。
- `admin/src/seed/schema.rs` 在既有建表流程中补执行 `ai_store::schema::statements()`（幂等 `IF NOT EXISTS`）。
- `admin/tests/common/mod.rs` 的 `reset_db` DROP 列表追加 `user_account, org, org_member, org_invite, app_login_log`（后续任务继续追加新表）。
- `admin/Cargo.toml` 增加 `ai_store = { path = "../crates/ai_store" }`。

- [ ] **Step 4: 跑测试确认通过并编译**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test platform_schema_test && cargo check --workspace`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_store admin/Cargo.toml admin/src/seed/schema.rs admin/tests/common/mod.rs admin/tests/platform_schema_test.rs
git commit -m "feat: add platform account and org schema"
```

---

### Task M1-4: 平台用户注册 / 登录 / JWT 鉴权（验证码 + Redis 限流）

**Files:**
- Create: `admin/src/app_auth.rs`
- Create: `admin/src/api/v1/app/mod.rs`、`admin/src/api/v1/app/auth.rs`
- Modify: `admin/src/main.rs`（`mod app_auth; mod redis_ext;` + 挂载 `/api/v1/app` 路由）
- Modify: `admin/src/state.rs`（`app_jwt: Arc<jwt_rust::Jwt>`、`app_captcha: Option<poster::Guard>`）
- Modify: `admin/src/redis_ext.rs`（`RedisThrottleStore` 实现 `security_rust::throttle::ThrottleStore`）
- Modify: `admin/Cargo.toml`（若 `poster-rust` 需开启 `redis` 特性或升级版本，按 crate 文档对齐既有用点；加 `ai_store` 已在 M1-3）
- Create: `admin/tests/platform_auth_test.rs`

**Interfaces:**
- Consumes: `AppState::redis()`（M1-2）、`ai_store::models::{UserAccount, Org, OrgMember}`（M1-3）、admin 既有的 `hid`、`error::ApiError`、argon2 用法（照 `api/v1/auth/login.rs`）。
- Produces:
  - `app_auth::AppUser { pub user_id: i64, pub username: String, pub token_version: i64 }`；`AppAuth` 实现 axum `FromRequestParts<AppState>`：读 `Authorization: Bearer`，用**独立的 `state.app_jwt`**（由 `[app_auth] jwt_secret` 构造，**不是** admin 的 `state.jwt`）验签，claims 含 `sub`（user id 字符串）、`ver`、`exp`、`typ:"app"`，必须校验 `typ == "app"`；查 `user_account`：不存在 / `status != 1` / `token_version != ver` → 401。admin 的 JWT（`[jwt] secret` 签发、无 `typ:"app"`）在本提取器下必须 401。
  - `api::v1::app::{require_member, require_admin}`：`pub async fn require_member(state: &AppState, user: &AppUser, org_id: i64) -> Result<String, ApiError>`（返回 role；org 不存在或非成员 → 404 `common.not_found`）；`require_admin` 要求 `owner|admin`，否则 403 `org.role_denied`。
  - 路由：`GET /api/v1/app/captcha/new` → `{enabled:false}` 或 `{enabled:true, captcha_id, image}`；`POST /api/v1/app/auth/register`、`POST /api/v1/app/auth/login`、`POST /api/v1/app/auth/logout`、`GET /api/v1/app/me`、`PUT /api/v1/app/me`、`PUT /api/v1/app/me/password`。
  - 注册/登录响应：`{token, user:{id, username, nickname}}`；`GET /api/v1/app/me` 响应：`{user:{id, username, nickname}, orgs:[{id, name, kind, role}], default_org_id}`（默认组织 = 用户的 personal org）。

- [ ] **Step 1: 写失败的集成测试 `admin/tests/platform_auth_test.rs`**

```rust
mod common;
use common::{dsn, reset_db, start_server};

fn app_client() -> reqwest::Client { reqwest::Client::new() }

#[tokio::test]
async fn register_login_me_logout_and_revocation() {
    let Some(dsn) = dsn() else { return };
    reset_db(&dsn).await;
    let (_s, base) = start_server().await;
    let c = app_client();

    // 测试配置 [app_auth] captcha = false → 验证码接口返回 enabled:false
    let v: serde_json::Value = c.get(format!("{base}/api/v1/app/captcha/new")).send().await.unwrap().json().await.unwrap();
    assert_eq!(v["data"]["enabled"], false);

    // 注册：自动建个人组织
    let v: serde_json::Value = c.post(format!("{base}/api/v1/app/auth/register"))
        .json(&serde_json::json!({"username":"alice","password":"password123","captcha_id":"","captcha":""}))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(v["code"], 0, "{v}");
    let token = v["data"]["token"].as_str().unwrap().to_string();

    // 重复用户名 → 409 auth.username_taken
    let r = c.post(format!("{base}/api/v1/app/auth/register"))
        .json(&serde_json::json!({"username":"alice","password":"password123","captcha_id":"","captcha":""}))
        .send().await.unwrap();
    assert_eq!(r.status(), 409);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["err"], "auth.username_taken");

    // me：带个人组织
    let v: serde_json::Value = c.get(format!("{base}/api/v1/app/me")).bearer_auth(&token).send().await.unwrap().json().await.unwrap();
    assert_eq!(v["data"]["orgs"].as_array().unwrap().len(), 1);
    assert_eq!(v["data"]["orgs"][0]["kind"], 0);
    assert_eq!(v["data"]["orgs"][0]["role"], "owner");

    // 无 token → 401
    let r = c.get(format!("{base}/api/v1/app/me")).send().await.unwrap();
    assert_eq!(r.status(), 401);

    // 错密码 → 400 auth.invalid_credentials
    let r = c.post(format!("{base}/api/v1/app/auth/login"))
        .json(&serde_json::json!({"username":"alice","password":"wrongpass1","captcha_id":"","captcha":""}))
        .send().await.unwrap();
    assert_eq!(r.status(), 400);
    let v: serde_json::Value = r.json().await.unwrap();
    assert_eq!(v["err"], "auth.invalid_credentials");

    // 登出 → 旧 token 立即失效
    let r = c.post(format!("{base}/api/v1/app/auth/logout")).bearer_auth(&token).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let r = c.get(format!("{base}/api/v1/app/me")).bearer_auth(&token).send().await.unwrap();
    assert_eq!(r.status(), 401);

    // 重新登录 + 改密 → 旧 token 失效、新密码可登录
    let v: serde_json::Value = c.post(format!("{base}/api/v1/app/auth/login"))
        .json(&serde_json::json!({"username":"alice","password":"password123","captcha_id":"","captcha":""}))
        .send().await.unwrap().json().await.unwrap();
    let token2 = v["data"]["token"].as_str().unwrap().to_string();
    let r = c.put(format!("{base}/api/v1/app/me/password")).bearer_auth(&token2)
        .json(&serde_json::json!({"old_password":"password123","new_password":"newpassword456"}))
        .send().await.unwrap();
    assert_eq!(r.status(), 200);
    let r = c.get(format!("{base}/api/v1/app/me")).bearer_auth(&token2).send().await.unwrap();
    assert_eq!(r.status(), 401);

    // 登录日志：成功与失败都要留痕
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();
    let ok: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_login_log WHERE username='alice' AND status=1")
        .fetch_one(&pool).await.unwrap();
    let fail: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_login_log WHERE username='alice' AND status=0 AND reason='wrong_password'")
        .fetch_one(&pool).await.unwrap();
    assert!(ok >= 2 && fail >= 1, "ok={ok} fail={fail}");

    // 类型隔离：拿 admin 的 JWT 调平台接口必须 401
    let admin_token = common::login(&base, "admin", "admin123").await.unwrap(); // 复用 common 既有登录辅助
    let r = c.get(format!("{base}/api/v1/app/me")).bearer_auth(&admin_token).send().await.unwrap();
    assert_eq!(r.status(), 401, "admin 令牌不得通过 AppAuth");
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test platform_auth_test`
Expected: 失败（路由不存在 / 404）。

- [ ] **Step 3: 实现 `app_auth.rs`、验证码（Redis 存储）、Redis 限流与 auth 路由**

- `app_auth.rs`：`AppJwtClaims { sub: String, ver: i64, exp: i64, typ: String }`（`typ` 固定 `"app"`）；`AppAuth` 提取器；`sign_app_token(state, user_id, ver) -> Result<String, ApiError>`（用 `jwt_rust::Jwt` 按 admin 现有签发方式，但**密钥取 `[app_auth] jwt_secret`**，`state.app_jwt` 与 admin 的 `state.jwt` 是两个独立实例；TTL = `cfg.app_auth().jwt_expire_hours`）。
- 登录日志：登录成功 / 失败（wrong_password / locked / disabled / captcha_invalid 等）/ 退出各写一条 `app_login_log`（IP 取 `X-Real-IP`，UA 截断 255 字符）；写日志失败不阻断登录流程（`tracing::warn`）。
- 验证码：`[app_auth] captcha = true` 时启动构造 `poster::Guard`（存储用 Redis，键带 `redis_key_prefix`）；`false` 时 `app_captcha = None`；`GET /api/v1/app/captcha/new` 按 §3.1 返回。登录/注册校验验证码（一次性；验证码错误 → 400 `auth.captcha_invalid`，不计入密码失败次数，沿用 admin 既有口径）。
- 限流：`RedisThrottleStore` 实现 `security_rust::throttle::ThrottleStore` trait（以 crate 实际 trait 名为准；键 `{prefix}throttle:{key}`，按 trait 语义递增/读取/设置过期）；注册按 IP、登录按用户名 + IP 各一道；超限 → 429 `auth.throttled`。
- 注册：校验 `username` 3–64 字符（`check_len`）、密码 8–1024；argon2id 哈希；事务内插 `user_account`（`token_version = 1`）、`org(kind=0, name="{username} 的个人空间", owner_user_id, default_retrieval_config = cfg.rag() 序列化 JSON)`、`org_member(role=owner)`；用户名冲突（1062）→ 409 `auth.username_taken`。
- 登录：查 `user_account` → 禁用 403/`auth.locked`？禁用返回 403 `auth.locked` 语义改为 `auth.locked` 用于锁定；禁用用 403 `auth.forbidden`；密码错 → 400 `auth.invalid_credentials`；成功更新 `last_login_at`，返回 `{token, user}`。
- `/me`：返回用户 + 成员组织列表（`org.kind`、`org_member.role`、id 均 hashid）；`default_org_id` 优先 personal org，否则首个组织。
- 路由挂载在 `main.rs`：`.ns("/api/v1/app", |ns| ns.get("/captcha/new", ...).ns(...))` 或按现有 Router 组合方式挂载；前后端约定前缀 `/api/v1/app`，CORS 暂按 admin 现有配置（Flutter 移动端无跨域）。
- 测试配置 `[app_auth]` 需在 `admin/src/config.rs` 已解析（M1-2）。

- [ ] **Step 4: 跑测试确认通过 + 既有登录测试不回归**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test platform_auth_test && BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test api_core_test`
Expected: 两个测试都 PASS。

- [ ] **Step 5: Commit**

```bash
git add admin/Cargo.toml admin/src admin/tests/platform_auth_test.rs
git commit -m "feat: add app user auth with captcha, redis throttle and jwt"
```

---

### Task M1-5: 组织、成员、邀请码与组织设置

**Files:**
- Create: `admin/src/api/v1/app/orgs.rs`
- Modify: `admin/src/api/v1/app/mod.rs`、`admin/src/main.rs`（路由）
- Create: `admin/tests/platform_org_test.rs`

**Interfaces:**
- Consumes: `AppAuth`、`require_member` / `require_admin`（M1-4）、`ai_store::models::{Org, OrgMember, OrgInvite}`。
- Produces: 路由与响应按 [development-plan.md](development-plan.md) §3.1 的 `orgs` 段；邀请码 8 位大写字母数字（去易混字符），`expires_in_hours` 默认 168。

- [ ] **Step 1: 写失败的集成测试 `admin/tests/platform_org_test.rs`**

覆盖（全部通过 HTTP，fixture 用注册接口造两个用户）：
1. A 创建企业组织 → 返回 org id（hashid），`kind=1`，A 为 owner；`GET /api/v1/app/orgs` 对 A 有 2 个组织（个人 + 企业）。
2. A 生成邀请码（role=member，`expires_in_hours=1`）→ B `POST /api/v1/app/orgs/join {code}` → 200；`GET /orgs/{id}/members` 有 2 人。
3. B（member）调 `POST /orgs/{id}/invites` → 403 `org.role_denied`。
4. A 把 B 设为 admin → B 再生成邀请码 → 200。
5. 无效邀请码 → 400 `org.invite_invalid`；过期邀请码（用 sqlx 把 `expires_at` 改成过去）→ 400 `org.invite_expired`。
5b. 单次邀请码并发加入两次 → 只有一次成功（另一请求 400 `org.invite_invalid`）；`max_uses=0` 时可多次使用。
6. A 是唯一 owner 时不能移除/降级自己 → 409 `org.last_owner`。
7. 非成员 C 访问 `GET /orgs/{id}/members` → 404；非法 hashid → 400。
8. `PUT /orgs/{id}/settings {default_retrieval_config:{"top_k":3}}` → `GET` 回读 top_k=3 且未提供的字段保持默认（与 `[rag]` 默认合并后存回）；member 改设置 → 403。
9. 角色防呆（第十五轮复核）：创建邀请码 `role="owner"` → 400；admin 将成员设为 admin → 403，owner 操作 → 200。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test platform_org_test`
Expected: FAIL。

- [ ] **Step 3: 实现 `api/v1/app/orgs.rs` 与路由**

- 角色判定一律经 `require_member` / `require_admin`；`owner` 才能改成员角色到 owner / 移除 admin？简化为：`require_admin` 可管理普通成员与邀请码；只有 owner 能设置/移除 admin 角色；最后一个 owner 不可降级 / 移除（`org.last_owner` 409）。
- 角色防呆（第十五轮复核）：创建邀请码 `role` 只接受 `admin` / `member`，传 `owner` 返回 400（所有权只能经 V11-B-04 转让）；`PUT /orgs/{id}/members/{uid}` 改角色时只有 owner 能授予 / 收回 `admin` 与 `owner`（admin 操作 403）；所有角色变更写审计。
- 邀请码生成：8 位随机串（使用 `rand` 或 admin 既有随机源），唯一键冲突时重试 3 次。
- 邀请码使用策略（第六轮复核）：`max_uses` 默认 1（仅显式传 0 表示不限次）、`expires_at` 必填（默认 168 小时）；加入时用条件更新 `UPDATE org_invite SET used_count = used_count + 1 WHERE id = ? AND status = 1 AND (expires_at IS NULL OR expires_at > NOW()) AND (max_uses = 0 OR used_count < max_uses)` 原子消费，受影响 0 行按过期 / 无效返回 `org.invite_expired` / `org.invite_invalid`；`POST /api/v1/app/orgs/join` 失败按用户名 + IP 计数（M4-1 接入限流与短时锁定）。
- 组织设置：`PUT` 时 `default_retrieval_config` 用 `ai_core::RetrievalConfig`（M2-5 才定义——**本任务先以 `serde_json::Value` 原样校验为对象并合并默认值存储**，M2-5 落地后改为强类型校验，见 M2-5 Step 的衔接说明）；`default_chat_model_id` 接受 hashid 或 0（M3-3 起校验模型存在且启用）。

- [ ] **Step 4: 跑测试确认通过**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test platform_org_test`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add admin/src/api/v1/app admin/src/main.rs admin/tests/platform_org_test.rs
git commit -m "feat: add org, member, invite and org settings APIs"
```

---

### Task M1-6: 管理后台租户与平台用户 API + 菜单种子

**Files:**
- Create: `admin/src/api/v1/tenant.rs`、`admin/src/api/v1/app_user.rs`
- Modify: `admin/src/api/v1/mod.rs`、`admin/src/main.rs`（挂 `/api/v1/tenants`、`/api/v1/app-users`）
- Modify: `admin/src/seed/menus.rs`（新增两个菜单 + 按钮权限码，数组长度从 13 改为 15，遵循该文件既有条目结构）
- Create: `admin/tests/api_platform_admin_test.rs`

**Interfaces:**
- Consumes: admin 既有的 `Auth`、`auth.require("kb:tenant:list")`、`datascope`、`hid`、审计中间件；`ai_store::models::{Org, UserAccount}`。
- Produces: 路由按 [development-plan.md](development-plan.md) §3.2 的 `tenants` / `app-users` 段（含 `PUT /api/v1/app-users/{id}/password` 重置密码）；权限码 `kb:tenant:list`、`kb:tenant:edit`、`kb:user:list`、`kb:user:edit`；菜单：`租户管理`（`/kb/tenant`，组件 `kb/tenant/index`）、`平台用户`（`/kb/user`，组件 `kb/user/index`）。高危操作入参校验（第十五轮复核：防呆）：重置密码请求体为 `{new_password, confirm_username}`，`confirm_username` 必须与目标用户名完全一致（否则 400 且不重置）；`PUT /tenants/{id}/quota` 拒绝 `monthly_token_quota < 0`（400，`0` = 不限并写进文档）与超过 i64 上限；`PUT /tenants/{id}/status` 与 `PUT /app-users/{id}/status` 只接受 `0/1`（其他 400）。

- [ ] **Step 1: 写失败的集成测试 `admin/tests/api_platform_admin_test.rs`**

1. 超管登录（沿用 `common::login`）→ `GET /api/v1/auth/menus`（或菜单树接口）包含 `kb:tenant:list`、`kb:user:list`。
2. 先用注册接口造两个平台用户/组织 → `GET /api/v1/tenants` 返回 2 条，id 为 hashid，含 `kind/name/status/monthly_token_quota/owner`。
3. `PUT /api/v1/tenants/{id}/quota {monthly_token_quota: 1000}` → `GET /api/v1/tenants/{id}` 回读 1000。
4. `PUT /api/v1/tenants/{id}/status {status: 0}` → 该组织 owner 访问 `/api/v1/app/me` 仍可（用户级禁用独立）；`PUT /api/v1/app-users/{uid}/status {status:0}` → 该用户 `/api/v1/app/me` 返回 401；再启用可恢复。
5. `GET /api/v1/app-users` 分页 + 关键字筛选。
6. **管理员重置密码**：`PUT /api/v1/app-users/{uid}/password {new_password:"resetpass123", confirm_username:"<目标用户名>"}` → 200；该用户旧 token 访问 `/api/v1/app/me` → 401；用新密码走 `/api/v1/app/auth/login` → 200；审计日志有该操作记录（不含明文密码）。
6b. **高危入参防误（第十五轮复核）**：`confirm_username` 不匹配 → 400 且旧密码仍可登录、旧 token 仍有效；`monthly_token_quota: -1` → 400；`status: 9` → 400。
7. 未登录 → 401；删除/非法 id → 400。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test api_platform_admin_test`
Expected: FAIL。

- [ ] **Step 3: 实现两个 v1 模块与菜单种子**

- 列表分页沿用 `api::page_size` + `PagingExt::fetch_page`；id 用 `hid` 序列化为短串；写操作自动进审计（现有中间件即可）。
- `PUT /api/v1/app-users/{id}/password`：请求体 `{new_password, confirm_username}`，先比对 `confirm_username == 目标用户名` 否则 400；长度规则与注册一致（8–1024）；argon2id 重哈希；`token_version += 1`；不把新密码写入响应或审计摘要。
- 租户配额 / 状态校验：`monthly_token_quota < 0` 返回 400 `common.bad_request`；status 非 0/1 返回 400；更新前读取当前值用于审计摘要。
- `seed/menus.rs` 按现有结构追加两条（注意数组长度与 `permissions` 后缀）；菜单图标用 AntD 已有图标名（如 `ShopOutlined` / `UserSwitchOutlined`）。

- [ ] **Step 4: 跑测试 + 既有菜单测试**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test api_platform_admin_test && BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test api_core_test`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add admin/src/api/v1 admin/src/main.rs admin/src/seed/menus.rs admin/tests/api_platform_admin_test.rs
git commit -m "feat: add admin tenant and app-user management APIs"
```

---

### Task M1-7: Flutter 工程初始化与登录 / 注册 / 组织切换壳

**Files:**
- Create: `app/pubspec.yaml`、`app/lib/main.dart`
- Create: `app/lib/core/api_client.dart`、`app/lib/core/session.dart`、`app/lib/core/router.dart`
- Create: `app/lib/features/auth/{auth_repository.dart,login_page.dart,register_page.dart}`
- Create: `app/lib/features/home/home_page.dart`、`app/lib/features/org/org_switch.dart`
- Create: `app/test/api_client_test.dart`、`app/test/login_page_test.dart`

**Interfaces:**
- Consumes: `/api/v1/app/*` 契约（[development-plan.md](development-plan.md) §3.1）。
- Produces:
  - `ApiClient({required String baseUrl, required Session session})`：`baseUrl = const String.fromEnvironment('API_BASE_URL', defaultValue: 'http://127.0.0.1:8080')`；发送 `Authorization: Bearer`；解析统一信封 `{code,msg,data}`，`code != 0` 抛 `ApiException(code, err, msg, args)`；401 时清会话并跳登录。
  - `Session`：token 存 `flutter_secure_storage`；`currentOrgId` 存内存 + 本地（shared_preferences 可省，v1 内存即可）。
  - 路由：`/login`、`/register`、`/`（首页：显示组织列表与切换、登出、占位文案「知识库即将上线」）。

- [ ] **Step 1: 创建 Flutter 工程并加依赖**

```bash
cd /home/wwwroot/open-project/ai-knowledge
flutter create --project-name ai_knowledge --org com.erik --platforms=android,ios app
cd app
flutter pub add flutter_riverpod go_router dio flutter_secure_storage flutter_markdown file_picker crypto
```

- [ ] **Step 2: 写失败的测试**

`app/test/api_client_test.dart`：用 `dio` 的 `HttpClientAdapter` 拦截（或注入自定义 `Dio`）模拟三种响应——`{"code":0,"data":{"x":1}}` 返回 data；`{"code":400,"msg":"无效的 id","err":"x","args":null}` 抛 `ApiException`（`err == "x"`）；401 触发会话清理。`app/test/login_page_test.dart`：pump 登录页，空用户名校验失败提示；mock repository 登录成功后跳转首页；注册页两次密码不一致时拦截提交，连续点击登录按钮只发一次请求。

- [ ] **Step 3: 运行确认失败**

Run: `cd app && flutter test`
Expected: FAIL（文件/实现缺失）。

- [ ] **Step 4: 实现 core 与登录注册页面**

- 登录页：用户名/密码；进入页面先 `GET /api/v1/app/captcha/new`：`enabled=true` 时展示 `image`（data URL）并提交 `captcha_id`+`captcha`，`enabled=false` 时不显示验证码字段（测试配置即此情形）。
- 注册页：用户名/密码/确认密码 + 同上验证码逻辑；注册成功即存 token 进入首页。
- 表单防呆（第十五轮复核）：注册页两次密码输入并校验一致；用户名提交前 trim；密码显隐切换与 Caps Lock 提示；请求中禁用提交按钮并显示 loading（防连点）；错误按字段内联展示（`auth.*` 错误码映射为可读文案）；密码不写入日志。
- 首页：展示 `GET /api/v1/app/me` 的组织列表，可切换当前组织（仅切换客户端当前上下文，v1 首页展示当前组织名）。
- 状态管理用 Riverpod Provider；路由用 go_router 重定向（未登录 → `/login`）。

- [ ] **Step 5: 验证**

Run: `cd app && flutter analyze && flutter test`
Expected: 0 issues / All tests passed。

- [ ] **Step 6: Commit**

```bash
git add app
git commit -m "feat: add flutter app shell with login, register and org switch"
```

---

### Task M1-8: 单机基础设施 compose（MySQL / Redis / Qdrant）

**Files:**
- Create: `deploy/docker-compose.yml`
- Create: `deploy/.env.example`
- Create: `deploy/README.md`（启动/停止/重置说明）

**Interfaces:**
- Consumes: —
- Produces: 本地开发基础设施：`mysql:8.4`（`utf8mb4_0900_ai_ci`，root 密码来自 env，`MYSQL_DATABASE=bee_admin_test` 可选建库；端口 3306）、`redis:7`（端口 6379，appendonly）、`qdrant/qdrant`（端口 6333/6334，volume 持久化）。网络 `ak-net`。

- [ ] **Step 1: 编写 compose 文件**

三个服务都带 healthcheck（mysql `mysqladmin ping`、redis `redis-cli ping`、qdrant `curl -sf http://localhost:6333/readyz || exit 1` 或 bash 内 `/dev/tcp` 探测；镜像内无 curl 时用 `/bin/sh -c 'cat < /dev/null > /dev/tcp/127.0.0.1/6333'`），volume 命名卷 `mysql-data`、`redis-data`、`qdrant-data`，`restart: unless-stopped`。Qdrant 先用 `qdrant/qdrant:latest`，M4-7 发布前固定 tag。

- [ ] **Step 2: 验证配置与启动**

```bash
cd deploy && cp .env.example .env
docker compose config >/dev/null && echo config-ok
docker compose up -d
docker compose ps
docker compose exec redis redis-cli ping            # 期望 PONG
curl -sf http://127.0.0.1:6333/collections           # 期望 JSON {"result":{"collections":...}}
```

Expected: mysql/redis/qdrant 均 healthy，两条探测成功。

- [ ] **Step 3: Commit**

```bash
git add deploy
git commit -m "chore: add local dev compose for mysql, redis and qdrant"
```

---

### Task M1-9: M1 回归与平台负向测试

**Files:**
- Create: `admin/tests/platform_isolation_test.rs`
- Modify: `admin/tests/common/mod.rs`（如需要：`app_login(username,password)` 辅助）

**Interfaces:**
- Consumes: M1-3 ~ M1-6 的接口与模型。
- Produces: M1 验收用例集合；无新生产代码（除非测试暴露缺陷）。

- [ ] **Step 1: 写负向测试 `platform_isolation_test.rs`**

1. **跨组织**：A 建企业组织 org1，B 建 org2；B 访问 `GET /api/v1/app/orgs/{org1}/members`、`PUT /api/v1/app/orgs/{org1}/settings`、`POST /api/v1/app/orgs/{org1}/invites` → 全部 404（不泄露存在性）。
2. **禁用用户**：管理后台 `PUT /api/v1/app-users/{uid}/status {status:0}`（超管 token）→ 该用户既有 token 访问 `/api/v1/app/me` → 401。
3. **token_version**：改密后旧 token 401（M1-4 已覆盖，此处用管理后台封禁路径再验一次）。
4. **唯一键**：同名注册 409（已有覆盖，保持）。
5. **非法 id**：`/api/v1/app/orgs/not-a-hashid/members` → 400。

- [ ] **Step 2: 运行新测试 + 全量 Rust 测试**

```bash
export BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test'
cargo test -p bee_admin --test platform_isolation_test
cargo test -p bee_admin        # 既有 admin 测试全部保持通过
cargo test --workspace
```

Expected: 全部 PASS（需库的测试在设置 DSN 后执行，未设置则跳过）。

- [ ] **Step 3: Commit**

```bash
git add admin/tests
git commit -m "test: add M1 platform isolation and regression checks"
```
