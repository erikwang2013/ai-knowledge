//! 平台任务队列：queued 补偿扫描（`kb_requeue_stuck` 任务）端到端测试。
//! 需要 MySQL（`BEE_ADMIN_DB_DSN`，*_test 库）+ Redis（`AK_TEST_REDIS_URL`），缺一跳过。
mod common;

use ai_worker::queue::{JobKind, QueueConsumer};
use serde_json::Value;

const CODE: &str = "kb_requeue_stuck";

async fn find_job_id(c: &reqwest::Client, base: &str, token: &str) -> String {
    let v: Value = c
        .get(format!("{base}/api/v1/jobs?size=100"))
        .bearer_auth(token)
        .send()
        .await
        .expect("任务列表请求失败")
        .json()
        .await
        .expect("任务列表不是 JSON");
    v["data"]["list"]
        .as_array()
        .and_then(|l| l.iter().find(|j| j["code"] == CODE))
        .map(|j| j["id"].as_str().unwrap_or_default().to_string())
        .unwrap_or_else(|| panic!("任务列表里应有 {CODE}: {v}"))
}

async fn trigger_and_wait(
    c: &reqwest::Client,
    base: &str,
    token: &str,
    job_id: &str,
    pool: &sqlx::MySqlPool,
) -> (i8, String) {
    let mark = common::last_log_id(pool, CODE).await;
    common::trigger(c, base, job_id, token).await;
    let (status, msg, _ms) = common::wait_job_log(pool, CODE, mark).await;
    (status, msg)
}

async fn insert_stale_job(pool: &sqlx::MySqlPool, id: i64, payload: &str, key: &str) {
    sqlx::query(
        "INSERT INTO erik_kb_job (id, org_id, kind, ref_id, status, attempts, error, payload, \
         idempotency_key, next_attempt_at, stream_entry_id, created_at, updated_at) \
         VALUES (?, 1, 'ingest', 55, 0, 0, '', ?, ?, NULL, NULL, \
         NOW() - INTERVAL 3 MINUTE, NOW() - INTERVAL 3 MINUTE)",
    )
    .bind(id)
    .bind(payload)
    .bind(key)
    .execute(pool)
    .await
    .expect("插 kb_job 陈旧行");
}

#[tokio::test]
async fn requeue_stuck_queued_end_to_end() {
    let Some(dsn) = common::dsn() else { return };
    let redis_url = match std::env::var("AK_TEST_REDIS_URL") {
        Ok(v) if !v.is_empty() => v,
        _ => {
            if common::strict_tests() {
                panic!("CI / AK_TEST_STRICT 下必须设置 AK_TEST_REDIS_URL，集成测试不允许静默跳过");
            }
            eprintln!("跳过：未设置 AK_TEST_REDIS_URL");
            return;
        }
    };
    common::reset_db(&dsn).await;
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();
    let c = reqwest::Client::new();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let stream = format!("ak_test:platform:{}:{nanos}", std::process::id());
    let dead = format!("{stream}:dead");

    let (server, base) = common::start_server_conf(|conf| {
        format!(
            "{conf}\n[queue]\nstream = {stream}\ngroup = ak_test-platform-group\n[job]\nenabled = false\n"
        )
    })
    .await;
    // 启动时的一次性补偿在后台跑：等它扫完空表，再塞夹具
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;

    let client = redis::Client::open(redis_url.as_str()).expect("redis url");
    let mut conn = redis::aio::ConnectionManager::new(client)
        .await
        .expect("redis 连接");
    let token = common::login(&base, "admin", "admin123")
        .await
        .expect("超管登录");
    let job_id = find_job_id(&c, &base, &token).await;

    // (a) 陈旧 queued 行（写入后 XADD 前崩溃）→ 补偿入队一次，回写 stream_entry_id / updated_at
    let stale = common::new_row_id();
    insert_stale_job(&pool, stale, r#"{"doc_id":55}"#, "doc:55:v1").await;
    let (status, msg) = trigger_and_wait(&c, &base, &token, &job_id, &pool).await;
    assert_eq!(status, 1, "补偿任务应成功: {msg}");
    assert_eq!(msg, "补偿入队 1 条");

    let mut consumer = QueueConsumer::new(conn.clone(), &stream, "platform-g", "c1")
        .await
        .expect("建消费组");
    let (entry_id, job) = consumer
        .read_next(1000)
        .await
        .expect("读 stream")
        .expect("stream 应有补偿入队的 Job");
    assert_eq!(job.id, stale);
    assert_eq!(job.org_id, 1);
    assert_eq!(job.kind, JobKind::Ingest);
    assert_eq!(job.payload, serde_json::json!({"doc_id": 55}));
    assert_eq!(job.idempotency_key, "doc:55:v1");
    assert_eq!(job.attempts, 0);

    let (stream_entry_id, age): (Option<String>, i64) = sqlx::query_as(
        "SELECT stream_entry_id, TIMESTAMPDIFF(SECOND, updated_at, NOW()) FROM erik_kb_job WHERE id = ?",
    )
    .bind(stale)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stream_entry_id.as_deref(), Some(entry_id.as_str()));
    assert!(
        (0..60).contains(&age),
        "updated_at 应已刷新，实际相差 {age}s"
    );

    let (status, msg) = trigger_and_wait(&c, &base, &token, &job_id, &pool).await;
    assert_eq!(status, 1, "第二次补偿任务应成功: {msg}");
    assert_eq!(
        msg, "补偿入队 0 条",
        "已回写 stream_entry_id 的行不应重复入队"
    );
    let len: i64 = redis::cmd("XLEN")
        .arg(&stream)
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(len, 1, "stream 不应出现重复消息");

    // (b) 未超时 / 已有 stream_entry_id / 延迟重投中的行都不扫
    let fresh = common::new_row_id();
    sqlx::query(
        "INSERT INTO erik_kb_job (id, org_id, kind, ref_id, status, attempts, error, payload, \
         idempotency_key, next_attempt_at, stream_entry_id, created_at, updated_at) \
         VALUES (?, 1, 'ingest', 56, 0, 0, '', '{\"doc_id\":56}', 'doc:56:v1', NULL, NULL, NOW(), NOW())",
    )
    .bind(fresh)
    .execute(&pool)
    .await
    .unwrap();
    let with_entry = common::new_row_id();
    sqlx::query(
        "INSERT INTO erik_kb_job (id, org_id, kind, ref_id, status, attempts, error, payload, \
         idempotency_key, next_attempt_at, stream_entry_id, created_at, updated_at) \
         VALUES (?, 1, 'ingest', 57, 0, 0, '', '{\"doc_id\":57}', 'doc:57:v1', NULL, 'existing-entry', \
         NOW() - INTERVAL 3 MINUTE, NOW() - INTERVAL 3 MINUTE)",
    )
    .bind(with_entry)
    .execute(&pool)
    .await
    .unwrap();
    let delayed = common::new_row_id();
    sqlx::query(
        "INSERT INTO erik_kb_job (id, org_id, kind, ref_id, status, attempts, error, payload, \
         idempotency_key, next_attempt_at, stream_entry_id, created_at, updated_at) \
         VALUES (?, 1, 'ingest', 58, 0, 0, '', '{\"doc_id\":58}', 'doc:58:v1', \
         NOW() + INTERVAL 10 MINUTE, NULL, NOW() - INTERVAL 3 MINUTE, NOW() - INTERVAL 3 MINUTE)",
    )
    .bind(delayed)
    .execute(&pool)
    .await
    .unwrap();

    let (status, msg) = trigger_and_wait(&c, &base, &token, &job_id, &pool).await;
    assert_eq!(status, 1, "补偿任务应成功: {msg}");
    assert_eq!(msg, "补偿入队 0 条");
    let fresh_ok: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM erik_kb_job WHERE id = ? AND stream_entry_id IS NULL AND next_attempt_at IS NULL",
    )
    .bind(fresh)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fresh_ok, 1, "未超时的新行不应被扫");
    let entry_ok: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM erik_kb_job WHERE id = ? AND stream_entry_id = 'existing-entry'",
    )
    .bind(with_entry)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(entry_ok, 1, "已有 stream_entry_id 的行不应被扫");
    let delayed_ok: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM erik_kb_job WHERE id = ? AND stream_entry_id IS NULL AND next_attempt_at IS NOT NULL",
    )
    .bind(delayed)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(delayed_ok, 1, "延迟重投中的行不应被扫");
    let len: i64 = redis::cmd("XLEN")
        .arg(&stream)
        .query_async(&mut conn)
        .await
        .unwrap();
    assert_eq!(len, 1, "未到期的行不应产生新消息");

    // (c) Redis 不可达：补偿任务返回失败（job_log status=0），行保持原样等待下轮
    drop(server);
    let stream_c = format!("{stream}:c");
    let (_server_c, base_c) = common::start_server_conf(|conf| {
        format!(
            "{conf}\n[queue]\nstream = {stream_c}\ngroup = ak_test-platform-group-c\n[job]\nenabled = false\n"
        )
        .replace("redis://127.0.0.1:6379/15", "redis://127.0.0.1:1/0")
    })
    .await;
    let stale_c = common::new_row_id();
    insert_stale_job(&pool, stale_c, r#"{"doc_id":66}"#, "doc:66:v1").await;
    let token_c = common::login(&base_c, "admin", "admin123")
        .await
        .expect("超管登录");
    let job_id_c = find_job_id(&c, &base_c, &token_c).await;
    let (status, msg) = trigger_and_wait(&c, &base_c, &token_c, &job_id_c, &pool).await;
    assert_eq!(status, 0, "Redis 不可达时补偿任务应失败: {msg}");
    let untouched: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM erik_kb_job WHERE id = ? AND stream_entry_id IS NULL AND next_attempt_at IS NULL AND status = 0",
    )
    .bind(stale_c)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(untouched, 1, "XADD 失败时行应保持未回写");

    let _: Result<i64, _> = redis::cmd("DEL")
        .arg(&stream)
        .arg(&dead)
        .arg(&stream_c)
        .query_async(&mut conn)
        .await;
}
