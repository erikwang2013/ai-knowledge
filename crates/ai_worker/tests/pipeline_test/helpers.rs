#![allow(dead_code)]
//! ingest pipeline 集成测试脚手架：真实 MySQL / Redis / Qdrant + 本地对象存储 + mock 嵌入服务。

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ai_index::qdrant::QdrantIndex;
use ai_index::storage::{LocalStore, ObjectStore};
use ai_llm::Gateway;
use ai_worker::conf::WorkerConf;
use ai_worker::pipeline::WorkerCtx;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use bee_orm::Row;
use bee_orm::Value;
use bee_orm::pool::mysql::Pool;
use chrono::NaiveDateTime;
use encryptable::config::ArrayConfig;
use encryptable::guard::Guard;
use redis::aio::ConnectionManager;
use serde_json::{Value as JsonValue, json};
use tempfile::TempDir;
use tokio::sync::watch;
use tokio::task::JoinHandle;

pub static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub const ORG_ID: i64 = 9_100_000_000_000_001;
pub const USER_ID: i64 = 9_100_000_000_000_002;
pub const KB_ID: i64 = 9_100_000_000_000_003;
pub const MODEL_ID: i64 = 9_100_000_000_000_004;
pub const MODEL2_ID: i64 = 9_100_000_000_000_005;
pub const PROVIDER_ID: i64 = 9_100_000_000_000_006;
pub const DIM: usize = 4;
pub const FIXED_VEC: [f32; DIM] = [0.1, 0.2, 0.3, 0.4];
pub const GROUP: &str = "kb-workers-test";
pub const ENCRYPT_KEY: &str = "base64:YmVlLWFkbWluLXRlc3Qta2V5LTMyLWJ5dGVzLW9rISE=";
pub const SMALL_CHUNK_CONFIG: &str = r#"{"target_tokens":60,"overlap_tokens":0,"min_tokens":10,"max_tokens":100,"strategy":"structural"}"#;

const DROP_TABLES: [&str; 14] = [
    "erik_usage_daily",
    "erik_usage_log",
    "erik_kb_job",
    "erik_kb_chunk",
    "erik_kb_document",
    "erik_knowledge_base",
    "erik_parse_cache",
    "erik_llm_model",
    "erik_llm_provider",
    "erik_org",
    "erik_org_member",
    "erik_org_invite",
    "erik_user_account",
    "erik_app_login_log",
];

pub struct EnvVars {
    pub dsn: String,
    pub redis_url: String,
    pub qdrant_url: String,
}

/// 三个环境变量缺任一返回 None；DSN 指到非 `*_test` 库直接 panic（测试会 DROP 全部表）。
pub fn require_env() -> Option<EnvVars> {
    let need = |key: &str| -> Option<String> {
        match std::env::var(key).ok().filter(|s| !s.is_empty()) {
            Some(v) => Some(v),
            None => {
                if std::env::var("CI").is_ok() || std::env::var("AK_TEST_STRICT").is_ok() {
                    panic!("CI / AK_TEST_STRICT 下必须设置 {key}，集成测试不允许静默跳过");
                }
                eprintln!("跳过：未设置 {key}");
                None
            }
        }
    };
    let dsn = need("BEE_ADMIN_DB_DSN");
    if let Some(d) = &dsn {
        let db = d
            .split("://")
            .nth(1)
            .and_then(|r| r.split('/').nth(1))
            .map(|s| s.split('?').next().unwrap_or(""))
            .unwrap_or("");
        assert!(
            db.ends_with("_test"),
            "拒绝执行：BEE_ADMIN_DB_DSN 指向的库 `{db}` 不是 *_test 库（测试会 DROP 全部表）"
        );
    }
    let redis_url = need("AK_TEST_REDIS_URL")?;
    let qdrant_url = need("AK_TEST_QDRANT_URL")?;
    Some(EnvVars {
        dsn: dsn?,
        redis_url,
        qdrant_url,
    })
}

#[derive(Clone)]
struct MockState {
    requests: Arc<AtomicUsize>,
    batches: Arc<StdMutex<Vec<usize>>>,
    inputs: Arc<StdMutex<Vec<String>>>,
    delay_ms: Arc<AtomicU64>,
    fail: Arc<AtomicBool>,
    started: watch::Sender<usize>,
}

pub struct MockEmbed {
    base_url: String,
    state: MockState,
    handle: JoinHandle<()>,
}

impl Drop for MockEmbed {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn embed_handler(
    State(st): State<MockState>,
    Json(body): Json<JsonValue>,
) -> (StatusCode, Json<JsonValue>) {
    st.requests.fetch_add(1, Ordering::SeqCst);
    st.started.send_modify(|v| *v += 1);
    let inputs: Vec<String> = body["input"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    st.batches.lock().unwrap().push(inputs.len());
    st.inputs.lock().unwrap().extend(inputs.iter().cloned());
    let delay = st.delay_ms.load(Ordering::SeqCst);
    if delay > 0 {
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }
    if st.fail.load(Ordering::SeqCst) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "mock embedding failure"})),
        );
    }
    let data: Vec<JsonValue> = inputs
        .iter()
        .enumerate()
        .map(|(i, _)| json!({"index": i, "embedding": FIXED_VEC}))
        .collect();
    (
        StatusCode::OK,
        Json(json!({"data": data, "model": body["model"]})),
    )
}

impl MockEmbed {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("绑定 mock 端口");
        let addr = listener.local_addr().expect("mock 地址");
        let (started, _) = watch::channel(0usize);
        let state = MockState {
            requests: Arc::new(AtomicUsize::new(0)),
            batches: Arc::new(StdMutex::new(Vec::new())),
            inputs: Arc::new(StdMutex::new(Vec::new())),
            delay_ms: Arc::new(AtomicU64::new(0)),
            fail: Arc::new(AtomicBool::new(false)),
            started,
        };
        let app = Router::new()
            .route("/v1/embeddings", post(embed_handler))
            .with_state(state.clone());
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self {
            base_url: format!("http://{addr}/v1"),
            state,
            handle,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn requests(&self) -> usize {
        self.state.requests.load(Ordering::SeqCst)
    }

    pub fn reset(&self) {
        self.state.requests.store(0, Ordering::SeqCst);
        self.state.batches.lock().unwrap().clear();
        self.state.inputs.lock().unwrap().clear();
    }

    pub fn set_fail(&self, fail: bool) {
        self.state.fail.store(fail, Ordering::SeqCst);
    }

    pub fn set_delay_ms(&self, ms: u64) {
        self.state.delay_ms.store(ms, Ordering::SeqCst);
    }

    pub fn batches(&self) -> Vec<usize> {
        self.state.batches.lock().unwrap().clone()
    }

    pub fn inputs(&self) -> Vec<String> {
        self.state.inputs.lock().unwrap().clone()
    }

    pub async fn wait_requests(&self, at_least: usize) {
        let mut rx = self.state.started.subscribe();
        let _ = tokio::time::timeout(Duration::from_secs(10), rx.wait_for(|v| *v >= at_least))
            .await
            .expect("等待嵌入请求超时");
    }
}

pub struct TestEnv {
    pub ctx: Arc<WorkerCtx>,
    pub mock: MockEmbed,
    pub tmp: TempDir,
    pub prefix: String,
    pub stream: String,
    pub group: String,
    pub qdrant_url: String,
    pub redis_url: String,
}

impl TestEnv {
    pub async fn setup() -> Self {
        Self::setup_with(|_| {}).await
    }

    pub async fn setup_with(modify: impl FnOnce(&mut WorkerConf)) -> Self {
        let vars = require_env().expect("环境变量已检查");
        ai_store::snowflake::init(1, 1).ok();
        delete_collection(&vars.qdrant_url, MODEL_ID).await;
        delete_collection(&vars.qdrant_url, MODEL2_ID).await;

        let pool = Pool::connect(&vars.dsn, 10).expect("mysql 连接");
        for table in DROP_TABLES {
            let _ = pool
                .execute(&format!("DROP TABLE IF EXISTS {table}"), &[])
                .await;
        }
        for stmt in ai_store::schema::statements() {
            pool.execute(stmt, &[]).await.expect("建表");
        }

        let mock = MockEmbed::start().await;
        let client = redis::Client::open(vars.redis_url.as_str()).expect("redis url");
        let redis = ConnectionManager::new(client).await.expect("redis 连接");
        let tmp = tempfile::tempdir().expect("tempdir");
        let store: Arc<dyn ObjectStore> =
            Arc::new(LocalStore::new(tmp.path().to_path_buf()).expect("local store"));

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = format!("akpt:{}:{}", std::process::id(), nanos);
        let prefix = format!("{base}:");
        let stream = format!("{base}:stream");
        let mut conf = WorkerConf {
            db_dsn: vars.dsn.clone(),
            db_max_connections: 10,
            redis_url: vars.redis_url.clone(),
            redis_key_prefix: prefix.clone(),
            qdrant_url: vars.qdrant_url.clone(),
            storage_driver: "local".to_string(),
            storage_dir: tmp.path().to_string_lossy().to_string(),
            stream: stream.clone(),
            group: GROUP.to_string(),
            max_retries: 3,
            worker_concurrency: 2,
            heartbeat_secs: 0,
            reclaim_idle_ms: 1000,
            retry_backoff_secs: vec![5, 30, 120],
            stream_trim_secs: 86_400,
            worker_enabled: true,
            parse_timeout_secs: 30,
            snowflake_worker: 1,
            snowflake_dc: 1,
            encrypt_key: ENCRYPT_KEY.to_string(),
            qdrant_timeout_ms: 1500,
            max_chunks_per_doc: 2000,
            max_doc_tokens: 2_000_000,
            pdf_max_pages: 2000,
        };
        modify(&mut conf);

        let guard = Guard::new(&ArrayConfig::new(ENCRYPT_KEY)).expect("encrypt guard");
        let api_key_enc = guard.encrypt("sk-test").expect("加密测试 api key");
        pool.execute(
            "INSERT INTO erik_llm_provider (id, name, kind, base_url, api_key_enc, enabled, config, created_at, updated_at) \
             VALUES (?, 'mock', 'openai_compatible', ?, ?, 1, '{}', NOW(), NOW())",
            &[
                Value::from(PROVIDER_ID),
                Value::from(mock.base_url()),
                Value::from(api_key_enc.as_str()),
            ],
        )
        .await
        .expect("seed llm_provider");
        for (model_id, name) in [(MODEL_ID, "mock-embed"), (MODEL2_ID, "mock-embed-2")] {
            pool.execute(
                "INSERT INTO erik_llm_model (id, provider_id, model_name, kind, dimension, context_length, \
                 max_output, is_default, enabled, created_at, updated_at) \
                 VALUES (?, ?, ?, 'embedding', ?, 0, 0, 1, 1, NOW(), NOW())",
                &[
                    Value::from(model_id),
                    Value::from(PROVIDER_ID),
                    Value::from(name),
                    Value::from(DIM as i32),
                ],
            )
            .await
            .expect("seed llm_model");
        }
        pool.execute(
            "INSERT INTO erik_knowledge_base (id, org_id, name, description, embedding_model_id, chunk_config, \
             status, created_by, created_at, updated_at) VALUES (?, ?, '测试知识库', '', ?, ?, 1, ?, NOW(), NOW())",
            &[
                Value::from(KB_ID),
                Value::from(ORG_ID),
                Value::from(MODEL_ID),
                Value::from(SMALL_CHUNK_CONFIG),
                Value::from(USER_ID),
            ],
        )
        .await
        .expect("seed knowledge_base");

        let ctx = Arc::new(WorkerCtx {
            db: pool,
            redis,
            gateway: Gateway::new(reqwest::Client::new()),
            index: QdrantIndex::new(vars.qdrant_url.clone()),
            store,
            conf,
        });
        Self {
            ctx,
            mock,
            tmp,
            prefix,
            stream,
            group: GROUP.to_string(),
            qdrant_url: vars.qdrant_url,
            redis_url: vars.redis_url,
        }
    }

    pub async fn finish(&self) {
        delete_collection(&self.qdrant_url, MODEL_ID).await;
        delete_collection(&self.qdrant_url, MODEL2_ID).await;
        self.cleanup_redis().await;
        for table in DROP_TABLES {
            let _ = self
                .ctx
                .db
                .execute(&format!("DROP TABLE IF EXISTS {table}"), &[])
                .await;
        }
    }

    pub async fn cleanup_redis(&self) {
        let mut conn = self.ctx.redis.clone();
        let keys: Vec<String> = redis::cmd("KEYS")
            .arg(format!("{}*", self.prefix))
            .query_async(&mut conn)
            .await
            .unwrap_or_default();
        if !keys.is_empty() {
            let _: Result<i64, _> = redis::cmd("DEL").arg(&keys).query_async(&mut conn).await;
        }
    }

    pub async fn xlen(&self, stream: &str) -> i64 {
        let mut conn = self.ctx.redis.clone();
        redis::cmd("XLEN")
            .arg(stream)
            .query_async(&mut conn)
            .await
            .expect("XLEN")
    }

    pub async fn pending_ids(&self, stream: &str) -> Vec<String> {
        let mut conn = self.ctx.redis.clone();
        let reply: redis::Value = redis::cmd("XPENDING")
            .arg(stream)
            .arg(&self.group)
            .arg("-")
            .arg("+")
            .arg(100)
            .query_async(&mut conn)
            .await
            .expect("XPENDING");
        let mut ids = Vec::new();
        if let redis::Value::Array(items) = reply {
            for item in items {
                if let redis::Value::Array(parts) = item
                    && let Some(redis::Value::BulkString(b)) = parts.first()
                    && let Ok(s) = String::from_utf8(b.clone())
                {
                    ids.push(s);
                }
            }
        }
        ids
    }

    pub async fn pttl(&self, key: &str) -> i64 {
        let mut conn = self.ctx.redis.clone();
        redis::cmd("PTTL")
            .arg(key)
            .query_async(&mut conn)
            .await
            .expect("PTTL")
    }

    pub async fn lock_pttl(&self, scope: &str, ref_id: i64) -> i64 {
        self.pttl(&format!("{}lock:{scope}:{ref_id}", self.prefix))
            .await
    }

    pub async fn doc(&self, doc_id: i64) -> Row {
        let rows = self
            .ctx
            .db
            .query(
                "SELECT * FROM erik_kb_document WHERE id = ?",
                &[Value::from(doc_id)],
            )
            .await
            .expect("查 kb_document");
        rows.into_iter().next().expect("kb_document 行不存在")
    }

    pub async fn doc_chunks(&self, doc_id: i64) -> Vec<Row> {
        self.ctx
            .db
            .query(
                "SELECT * FROM erik_kb_chunk WHERE doc_id = ? ORDER BY ordinal ASC",
                &[Value::from(doc_id)],
            )
            .await
            .expect("查 kb_chunk")
    }

    pub async fn job(&self, job_id: i64) -> Option<Row> {
        let rows = self
            .ctx
            .db
            .query(
                "SELECT * FROM erik_kb_job WHERE id = ?",
                &[Value::from(job_id)],
            )
            .await
            .expect("查 kb_job");
        rows.into_iter().next()
    }

    pub async fn parse_cache(&self, md5: &str) -> Option<Row> {
        let rows = self
            .ctx
            .db
            .query(
                "SELECT * FROM erik_parse_cache WHERE org_id = ? AND content_md5 = ?",
                &[Value::from(ORG_ID), Value::from(md5)],
            )
            .await
            .expect("查 parse_cache");
        rows.into_iter().next()
    }

    pub async fn scalar(&self, sql: &str, binds: &[Value]) -> i64 {
        let rows = self.ctx.db.query(sql, binds).await.expect("scalar 查询");
        rows.first()
            .and_then(|r| r.get("c"))
            .and_then(JsonValue::as_i64)
            .unwrap_or(0)
    }

    pub async fn db_now(&self) -> NaiveDateTime {
        let rows = self.ctx.db.query("SELECT NOW() AS now", &[]).await.unwrap();
        let s = rows[0]
            .get("now")
            .and_then(JsonValue::as_str)
            .expect("DB NOW()");
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").expect("解析 DB NOW()")
    }

    pub async fn set_provider_base_url(&self, url: &str) {
        self.ctx
            .db
            .execute(
                "UPDATE erik_llm_provider SET base_url = ? WHERE id = ?",
                &[Value::from(url), Value::from(PROVIDER_ID)],
            )
            .await
            .expect("更新 provider base_url");
    }

    pub async fn set_kb_model(&self, model_id: i64) {
        self.ctx
            .db
            .execute(
                "UPDATE erik_knowledge_base SET embedding_model_id = ? WHERE id = ?",
                &[Value::from(model_id), Value::from(KB_ID)],
            )
            .await
            .expect("更新 KB 嵌入模型");
    }

    pub async fn set_model_enabled(&self, model_id: i64, enabled: bool) {
        self.ctx
            .db
            .execute(
                "UPDATE erik_llm_model SET enabled = ? WHERE id = ?",
                &[
                    Value::from(if enabled { 1i8 } else { 0i8 }),
                    Value::from(model_id),
                ],
            )
            .await
            .expect("更新模型启用状态");
    }

    pub async fn set_model_context_length(&self, model_id: i64, len: i32) {
        self.ctx
            .db
            .execute(
                "UPDATE erik_llm_model SET context_length = ? WHERE id = ?",
                &[Value::from(len), Value::from(model_id)],
            )
            .await
            .expect("更新模型上下文长度");
    }

    pub fn uploads_path(&self, key: &str) -> std::path::PathBuf {
        self.tmp.path().join(key)
    }
}

#[path = "fixtures.rs"]
mod fixtures;
pub use fixtures::*;
