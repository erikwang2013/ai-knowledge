//! Redis Streams 队列 + kb_job 重试退避 / 到期重投 / 安全裁剪测试。
//! 需要 Redis（`AK_TEST_REDIS_URL`）与 MySQL（`BEE_ADMIN_DB_DSN`）同时可用，缺一跳过。
//! 所有用例共享同一个测试库与 Redis db：进程内互斥串行，stream 名带随机后缀，结束时 DEL。
use std::time::{SystemTime, UNIX_EPOCH};

use ai_store::schema;
use ai_worker::queue::{
    JOB_FIELD, Job, JobKind, QueueConsumer, RetryOutcome, enqueue, enqueue_due_delayed,
    job_from_json, job_to_json, trim_stream_safe,
};
use bee_orm::Value;
use bee_orm::pool::mysql::Pool;
use chrono::{Duration as ChronoDuration, NaiveDateTime};
use redis::aio::ConnectionManager;
use serde_json::json;

static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn env() -> Option<(String, String)> {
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
    let redis = need("AK_TEST_REDIS_URL")?;
    let dsn = need("BEE_ADMIN_DB_DSN")?;
    Some((redis, dsn))
}

fn uniq(tag: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("ak_test:{tag}:{}:{nanos}", std::process::id())
}

async fn setup(url: &str, dsn: &str) -> (ConnectionManager, Pool) {
    let client = redis::Client::open(url).expect("redis url");
    let conn = ConnectionManager::new(client).await.expect("redis 连接");
    let pool = Pool::connect(dsn, 4).expect("mysql 连接");
    for stmt in schema::statements() {
        pool.execute(stmt, &[]).await.expect("建表");
    }
    (conn, pool)
}

async fn cleanup_stream(conn: &mut ConnectionManager, stream: &str) {
    let dead = format!("{stream}:dead");
    let _: Result<i64, _> = redis::cmd("DEL")
        .arg(stream)
        .arg(dead)
        .query_async(conn)
        .await;
}

fn sample_job(id: i64, attempts: u32) -> Job {
    Job {
        id,
        org_id: 7,
        kind: JobKind::Ingest,
        payload: json!({"doc_id": 42, "kb_id": 3}),
        idempotency_key: format!("doc:42:v1:{id}"),
        attempts,
    }
}

async fn insert_kb_job(pool: &Pool, job: &Job, status: i8, next: Option<NaiveDateTime>) {
    pool.execute(
        "INSERT INTO erik_kb_job (id, org_id, kind, ref_id, status, attempts, error, payload, \
         idempotency_key, next_attempt_at, stream_entry_id, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, NOW(), NOW())",
        &[
            Value::from(job.id),
            Value::from(job.org_id),
            Value::from(job.kind.as_str()),
            Value::from(42i64),
            Value::from(status),
            Value::from(job.attempts as i32),
            Value::from(""),
            Value::from(job.payload.to_string()),
            Value::from(job.idempotency_key.as_str()),
            Value::from(next),
        ],
    )
    .await
    .expect("插 kb_job");
}

/// DB 时钟（`SELECT NOW()`），用于断言 `next_attempt_at` 与 `updated_at` 同帧。
async fn db_now(pool: &Pool) -> NaiveDateTime {
    let rows = pool.query("SELECT NOW() AS now", &[]).await.unwrap();
    let s = rows[0]
        .get("now")
        .and_then(|v| v.as_str())
        .expect("DB NOW()");
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").expect("解析 DB NOW()")
}

async fn delete_kb_job(pool: &Pool, id: i64) {
    let _ = pool
        .execute("DELETE FROM erik_kb_job WHERE id = ?", &[Value::from(id)])
        .await;
}

/// due 扫描按表全量查，共享测试库其他用例留下的行（next_attempt_at 可能在别的时钟帧）
/// 会混进计数；每个用例开头清空 kb_job（进程内已串行）。
async fn clear_kb_job(pool: &Pool) {
    pool.execute("DELETE FROM erik_kb_job", &[])
        .await
        .expect("清空 kb_job");
}

async fn kb_row(pool: &Pool, id: i64) -> serde_json::Map<String, serde_json::Value> {
    let rows = pool
        .query("SELECT * FROM erik_kb_job WHERE id = ?", &[Value::from(id)])
        .await
        .unwrap();
    rows.into_iter().next().expect("kb_job 行不存在")
}

fn row_i64(row: &serde_json::Map<String, serde_json::Value>, col: &str) -> Option<i64> {
    row.get(col).and_then(|v| v.as_i64())
}

fn row_dt(row: &serde_json::Map<String, serde_json::Value>, col: &str) -> Option<NaiveDateTime> {
    let s = row.get(col)?.as_str()?;
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").ok()
}

fn assert_near(next: NaiveDateTime, before: NaiveDateTime, after: NaiveDateTime, secs: i64) {
    let margin = ChronoDuration::seconds(2);
    let lo = before + ChronoDuration::seconds(secs) - margin;
    let hi = after + ChronoDuration::seconds(secs) + margin;
    assert!(
        next >= lo && next <= hi,
        "next_attempt_at {next} 应约为 now+{secs}s（窗口 {lo}..{hi}）"
    );
}

async fn xlen(conn: &mut ConnectionManager, stream: &str) -> i64 {
    redis::cmd("XLEN")
        .arg(stream)
        .query_async(conn)
        .await
        .unwrap()
}

async fn pending_count(conn: &mut ConnectionManager, stream: &str, group: &str) -> i64 {
    let v: redis::Value = redis::cmd("XPENDING")
        .arg(stream)
        .arg(group)
        .query_async(conn)
        .await
        .unwrap();
    match v {
        redis::Value::Array(a) => match a.first() {
            Some(redis::Value::Int(n)) => *n,
            other => panic!("XPENDING 摘要形态异常: {other:?}"),
        },
        other => panic!("XPENDING 响应形态异常: {other:?}"),
    }
}

async fn raw_xadd(conn: &mut ConnectionManager, stream: &str, id: &str, job: &Job) -> String {
    let body = job_to_json(job).unwrap();
    redis::cmd("XADD")
        .arg(stream)
        .arg(id)
        .arg(JOB_FIELD)
        .arg(body)
        .query_async(conn)
        .await
        .unwrap()
}

#[tokio::test]
async fn enqueue_read_ack_and_timeout() {
    let Some((url, dsn)) = env() else { return };
    let _g = LOCK.lock().await;
    let (mut conn, _pool) = setup(&url, &dsn).await;
    let stream = uniq("basic");
    let mut consumer = QueueConsumer::new(conn.clone(), &stream, "g1", "c1")
        .await
        .expect("建消费组");

    // 空流 block 短超时 → Ok(None)，不是报错
    assert!(consumer.read_next(50).await.expect("空读").is_none());

    let job = sample_job(1001, 0);
    let entry_id = enqueue(&mut conn, &stream, &job).await.expect("enqueue");
    let (got_id, got) = consumer
        .read_next(1000)
        .await
        .expect("读")
        .expect("拿到消息");
    assert_eq!(got_id, entry_id);
    assert_eq!(got, job);
    assert_eq!(job_from_json(&job_to_json(&job).unwrap()).unwrap(), job);

    consumer.ack(&entry_id).await.expect("ack");
    assert!(
        consumer.read_next(100).await.expect("ack 后读").is_none(),
        "ACK 后不应再被读到"
    );
    assert_eq!(pending_count(&mut conn, &stream, "g1").await, 0);

    cleanup_stream(&mut conn, &stream).await;
}

#[tokio::test]
async fn reclaim_stale_returns_unacked_entry_once() {
    let Some((url, dsn)) = env() else { return };
    let _g = LOCK.lock().await;
    let (mut conn, _pool) = setup(&url, &dsn).await;
    let stream = uniq("reclaim");

    let mut a = QueueConsumer::new(conn.clone(), &stream, "g", "a")
        .await
        .expect("建组 A");
    let job = sample_job(2001, 0);
    enqueue(&mut conn, &stream, &job).await.expect("enqueue");
    let (entry_id, got) = a.read_next(1000).await.expect("A 读").expect("A 拿到消息");
    assert_eq!(got, job);

    // B 接管：A 拿到的消息仍在 PEL，阈值 0ms 能立即收归 B
    let mut b = QueueConsumer::new(conn.clone(), &stream, "g", "b")
        .await
        .expect("建组 B");
    assert!(
        b.reclaim_stale_limit(0, 0)
            .await
            .expect("limit 0")
            .is_empty(),
        "并发槽位为 0 时不应回收"
    );
    let reclaimed = b.reclaim_stale(0).await.expect("reclaim");
    assert_eq!(reclaimed.len(), 1, "应恰好回收一条: {reclaimed:?}");
    assert_eq!(reclaimed[0].0, entry_id);
    assert_eq!(reclaimed[0].1, job);

    b.ack(&entry_id).await.expect("ack");
    assert!(
        b.reclaim_stale(0).await.expect("再 reclaim").is_empty(),
        "ACK 后不该再回收"
    );
    assert!(
        a.read_next(100).await.expect("A 读").is_none(),
        "已被 B 处理并 ACK 的消息不该出现在 A 面前"
    );
    assert_eq!(xlen(&mut conn, &stream).await, 1, "回收不产生重复消息");

    cleanup_stream(&mut conn, &stream).await;
}

#[tokio::test]
async fn retry_backoff_then_due_scan_then_dead() {
    let Some((url, dsn)) = env() else { return };
    let _g = LOCK.lock().await;
    let (mut conn, pool) = setup(&url, &dsn).await;
    let stream = uniq("retry");
    let dead = format!("{stream}:dead");
    let backoff = [5u64, 30, 120];
    let max_retries = 2;
    clear_kb_job(&pool).await;

    let job = sample_job(3001, 0);
    insert_kb_job(&pool, &job, 0, None).await;
    let mut consumer = QueueConsumer::new(conn.clone(), &stream, "g", "c")
        .await
        .expect("建组");
    enqueue(&mut conn, &stream, &job).await.expect("enqueue");
    let (entry1, got) = consumer.read_next(1000).await.expect("读").expect("首条");
    assert_eq!(got, job);
    // 第一次：attempts 0 → 1，Delayed ≈ DB now+5s，不重新 XADD
    let before = db_now(&pool).await;
    let out1 = consumer
        .retry_or_dead(&pool, &entry1, &got, max_retries, "boom-1", &backoff)
        .await
        .expect("retry 1");
    let after = db_now(&pool).await;
    match out1 {
        RetryOutcome::Delayed { next_attempt_at } => assert_near(next_attempt_at, before, after, 5),
        other => panic!("第一次重试应 Delayed: {other:?}"),
    }
    let row = kb_row(&pool, job.id).await;
    assert_eq!(row_i64(&row, "status"), Some(0));
    assert_eq!(row_i64(&row, "attempts"), Some(1));
    assert_eq!(row.get("error").and_then(|v| v.as_str()), Some("boom-1"));
    let row_next = row_dt(&row, "next_attempt_at").expect("next_attempt_at");
    let row_upd = row_dt(&row, "updated_at").expect("updated_at");
    assert_near(row_next, before, after, 5);
    assert_near(row_next, row_upd, row_upd, 5); // 与 updated_at=DB NOW() 同帧
    assert_eq!(
        xlen(&mut conn, &stream).await,
        1,
        "退避期间不应立即重新入队"
    );
    assert!(consumer.read_next(50).await.expect("退避空读").is_none());
    assert_eq!(
        pending_count(&mut conn, &stream, "g").await,
        0,
        "XACK 后无 pending"
    );
    // 未到期扫描不投递
    let n = enqueue_due_delayed(&pool, &mut conn, &stream)
        .await
        .expect("due scan");
    assert_eq!(n, 0, "未到期不应重投");
    // 把 next_attempt_at 拨到过去（DB 时钟）→ 到期扫描重新 XADD（带库里的 attempts=1）
    pool.execute(
        "UPDATE erik_kb_job SET next_attempt_at = DATE_SUB(NOW(), INTERVAL 1 SECOND) WHERE id = ?",
        &[Value::from(job.id)],
    )
    .await
    .unwrap();
    let n = enqueue_due_delayed(&pool, &mut conn, &stream)
        .await
        .expect("due scan");
    assert_eq!(n, 1, "到期应重投 1 条");
    let (entry2, got2) = consumer
        .read_next(1000)
        .await
        .expect("读")
        .expect("重投消息");
    assert_eq!(got2.attempts, 1);
    assert_eq!(got2.id, job.id);
    assert_eq!(got2.payload, job.payload);
    assert_eq!(got2.idempotency_key, job.idempotency_key);
    let row = kb_row(&pool, job.id).await;
    assert_eq!(
        row_dt(&row, "next_attempt_at"),
        None,
        "重投后应清 next_attempt_at"
    );
    assert_eq!(
        row.get("stream_entry_id").and_then(|v| v.as_str()),
        Some(entry2.as_str()),
        "重投后应回写新的 stream_entry_id"
    );
    // 第二次：attempts 1 → 2，Delayed ≈ DB now+30s（backoff[1]）
    let before = db_now(&pool).await;
    let out2 = consumer
        .retry_or_dead(&pool, &entry2, &got2, max_retries, "boom-2", &backoff)
        .await
        .expect("retry 2");
    let after = db_now(&pool).await;
    match out2 {
        RetryOutcome::Delayed { next_attempt_at } => {
            assert_near(next_attempt_at, before, after, 30)
        }
        other => panic!("第二次重试应 Delayed: {other:?}"),
    }
    let row = kb_row(&pool, job.id).await;
    assert_eq!(row_i64(&row, "attempts"), Some(2));
    let row_next = row_dt(&row, "next_attempt_at").expect("next_attempt_at");
    let row_upd = row_dt(&row, "updated_at").expect("updated_at");
    assert_near(row_next, before, after, 30);
    assert_near(row_next, row_upd, row_upd, 30);
    assert_eq!(xlen(&mut conn, &stream).await, 2, "第二次退避也不立即 XADD");
    assert!(consumer.read_next(50).await.expect("退避空读").is_none());
    // 再次拨到过期 → 第 3 次处理时 attempts 2 → 3 > max_retries=2：Dead
    pool.execute(
        "UPDATE erik_kb_job SET next_attempt_at = DATE_SUB(NOW(), INTERVAL 1 SECOND) WHERE id = ?",
        &[Value::from(job.id)],
    )
    .await
    .unwrap();
    let n = enqueue_due_delayed(&pool, &mut conn, &stream)
        .await
        .expect("due scan");
    assert_eq!(n, 1);
    let (entry3, got3) = consumer
        .read_next(1000)
        .await
        .expect("读")
        .expect("重投消息");
    assert_eq!(got3.attempts, 2);
    let out3 = consumer
        .retry_or_dead(&pool, &entry3, &got3, max_retries, "boom-3", &backoff)
        .await
        .expect("retry 3");
    assert_eq!(out3, RetryOutcome::Dead);
    let row = kb_row(&pool, job.id).await;
    assert_eq!(row_i64(&row, "status"), Some(3), "耗尽应置 failed");
    assert_eq!(row_i64(&row, "attempts"), Some(3));
    assert_eq!(row.get("error").and_then(|v| v.as_str()), Some("boom-3"));
    assert_eq!(row_dt(&row, "next_attempt_at"), None);
    assert_eq!(
        pending_count(&mut conn, &stream, "g").await,
        0,
        "死信路径也要 ACK 原消息"
    );

    let mut dead_consumer = QueueConsumer::new(conn.clone(), &dead, "dead-g", "dc")
        .await
        .expect("死信建组");
    let (_, dead_job) = dead_consumer
        .read_next(1000)
        .await
        .expect("读死信")
        .expect("死信流应有消息");
    assert_eq!(dead_job.id, job.id);
    assert_eq!(dead_job.attempts, 3);
    assert_eq!(dead_job.kind, JobKind::Ingest);
    assert_eq!(dead_job.payload, job.payload);
    assert_eq!(dead_job.idempotency_key, job.idempotency_key);
    // 退避表短于 max_retries：索引越界取最后一项（30s），不能掉成 0s
    clear_kb_job(&pool).await;
    let sat = sample_job(3002, 2);
    insert_kb_job(&pool, &sat, 0, None).await;
    enqueue(&mut conn, &stream, &sat)
        .await
        .expect("enqueue sat");
    let (entry_s, got_s) = consumer
        .read_next(1000)
        .await
        .expect("读")
        .expect("饱和消息");
    let before = db_now(&pool).await;
    let out_s = consumer
        .retry_or_dead(&pool, &entry_s, &got_s, 3, "boom-sat", &[1, 30])
        .await
        .expect("retry sat");
    let after = db_now(&pool).await;
    match out_s {
        RetryOutcome::Delayed { next_attempt_at } => assert!(
            next_attempt_at >= before + ChronoDuration::seconds(30)
                && next_attempt_at <= after + ChronoDuration::seconds(30),
            "应取最后一项 30s（0s/1s 都是 bug），实际 {next_attempt_at}"
        ),
        other => panic!("饱和应 Delayed: {other:?}"),
    }
    assert_eq!(row_i64(&kb_row(&pool, sat.id).await, "attempts"), Some(3));
    cleanup_stream(&mut conn, &stream).await;
    for id in [job.id, sat.id] {
        delete_kb_job(&pool, id).await;
    }
}
#[tokio::test]
async fn enqueue_due_delayed_skips_disabled_and_keeps_row_on_xadd_failure() {
    let Some((url, dsn)) = env() else { return };
    let _g = LOCK.lock().await;
    let (mut conn, pool) = setup(&url, &dsn).await;
    let stream = uniq("due");
    clear_kb_job(&pool).await;

    let db = db_now(&pool).await;
    let due = Job {
        attempts: 2,
        payload: json!({"doc_id": 7}),
        idempotency_key: "doc:7:v1".into(),
        ..sample_job(4001, 2)
    };
    let future = sample_job(4002, 0);
    let nodate = sample_job(4003, 0);
    insert_kb_job(&pool, &due, 0, Some(db - ChronoDuration::seconds(10))).await;
    insert_kb_job(&pool, &future, 0, Some(db + ChronoDuration::seconds(3600))).await;
    insert_kb_job(&pool, &nodate, 0, None).await;

    let mut consumer = QueueConsumer::new(conn.clone(), &stream, "g", "c")
        .await
        .expect("建组");
    let n = enqueue_due_delayed(&pool, &mut conn, &stream)
        .await
        .expect("due scan");
    assert_eq!(n, 1, "只应重投到期的那一条");
    let (entry_id, got) = consumer
        .read_next(1000)
        .await
        .expect("读")
        .expect("到期任务已入队");
    assert_eq!(got.id, due.id);
    assert_eq!(got.attempts, 2, "应按库里存的 attempts 原样投递");
    assert_eq!(got.payload, due.payload);
    assert_eq!(got.idempotency_key, due.idempotency_key);

    let row = kb_row(&pool, due.id).await;
    assert_eq!(row_dt(&row, "next_attempt_at"), None);
    assert_eq!(
        row.get("stream_entry_id").and_then(|v| v.as_str()),
        Some(entry_id.as_str())
    );

    let row = kb_row(&pool, future.id).await;
    assert_eq!(row.get("stream_entry_id").and_then(|v| v.as_str()), None);
    assert!(
        row_dt(&row, "next_attempt_at").is_some(),
        "未到期行应保持原样"
    );
    let row = kb_row(&pool, nodate.id).await;
    assert_eq!(row.get("stream_entry_id").and_then(|v| v.as_str()), None);
    assert_eq!(row_i64(&row, "attempts"), Some(0));

    // XADD 失败（key 类型错）：返回 0，行保持 next_attempt_at / stream_entry_id 不动
    let bad = uniq("due-bad");
    let _: String = redis::cmd("SET")
        .arg(&bad)
        .arg("not-a-stream")
        .query_async(&mut conn)
        .await
        .unwrap();
    pool.execute(
        "UPDATE erik_kb_job SET next_attempt_at = DATE_SUB(NOW(), INTERVAL 5 SECOND), stream_entry_id = NULL \
         WHERE id = ?",
        &[Value::from(due.id)],
    )
    .await
    .unwrap();
    let n = enqueue_due_delayed(&pool, &mut conn, &bad)
        .await
        .expect("XADD 失败按行跳过");
    assert_eq!(n, 0);
    let row = kb_row(&pool, due.id).await;
    assert_eq!(row.get("stream_entry_id").and_then(|v| v.as_str()), None);
    assert!(
        row_dt(&row, "next_attempt_at").is_some(),
        "XADD 失败不应清 next_attempt_at"
    );

    let _: Result<i64, _> = redis::cmd("DEL")
        .arg(&stream)
        .arg(format!("{stream}:dead"))
        .arg(&bad)
        .query_async(&mut conn)
        .await;
    for id in [due.id, future.id, nodate.id] {
        delete_kb_job(&pool, id).await;
    }
}

#[tokio::test]
async fn trim_stream_safe_trims_old_acked_and_preserves_pending() {
    let Some((url, dsn)) = env() else { return };
    let _g = LOCK.lock().await;
    let (mut conn, _pool) = setup(&url, &dsn).await;
    let stream = uniq("trim");
    let dead = format!("{stream}:dead");

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let old_base = now_ms - 20_000;
    let pending_ms = now_ms - 10_000;
    let new_ms = now_ms - 1_000;

    let mut consumer = QueueConsumer::new(conn.clone(), &stream, "g", "c")
        .await
        .expect("建组");

    // 100 条旧消息（一个完整的 stream 宏节点）+ 全部 ACK：近似裁剪会整包清掉
    for i in 0..100u64 {
        let job = sample_job(5000 + i as i64, 0);
        let id = format!("{}-0", old_base + i);
        assert_eq!(raw_xadd(&mut conn, &stream, &id, &job).await, id);
    }
    for i in 0..100 {
        let (id, _) = consumer
            .read_next(1000)
            .await
            .expect("读旧消息")
            .unwrap_or_else(|| panic!("第 {i} 条旧消息没读到"));
        consumer.ack(&id).await.expect("ack 旧消息");
    }

    // 未 ACK 的 pending 消息（位于旧消息与最新消息之间）
    let pending_id = format!("{pending_ms}-0");
    raw_xadd(&mut conn, &stream, &pending_id, &sample_job(6001, 0)).await;
    let (read_pending, _) = consumer
        .read_next(1000)
        .await
        .expect("读 pending")
        .expect("pending 消息");
    assert_eq!(read_pending, pending_id);

    // 最新消息 ACK
    let new_id = format!("{new_ms}-0");
    raw_xadd(&mut conn, &stream, &new_id, &sample_job(6002, 0)).await;
    let (read_new, _) = consumer
        .read_next(1000)
        .await
        .expect("读新消息")
        .expect("新消息");
    assert_eq!(read_new, new_id);
    consumer.ack(&new_id).await.expect("ack 新消息");

    // 安全窗口 5s ≈ now-5s：在 pending（now-10s）与 new（now-1s）之间；
    // 阈值被 pending 的最老 id 封顶。~ 是近似裁剪：只整包清掉阈值之前的宏节点
    // （受 stream-node-max-bytes 限制，首包可能不足 100 条）。
    let trimmed = trim_stream_safe(&mut conn, &stream, Some("g"), 5_000)
        .await
        .expect("trim");
    assert!(
        trimmed > 0 && trimmed <= 100,
        "应裁掉至少一个旧宏节点，实际 {trimmed}"
    );
    assert_eq!(xlen(&mut conn, &stream).await, 102 - trimmed as i64);
    let ids = range_ids(&mut conn, &stream).await;
    assert_eq!(
        ids.first().map(String::as_str),
        Some(format!("{}-0", old_base + trimmed as u64).as_str())
    );
    assert_eq!(
        ids.last().map(String::as_str),
        Some(new_id.as_str()),
        "最新消息必须保留"
    );
    assert!(ids.contains(&pending_id), "最老 pending 条目不能被裁");
    assert_eq!(pending_count(&mut conn, &stream, "g").await, 1);

    // 即使窗口放很大（older_than_ms=0），阈值仍被 pending 封顶，不会误裁
    let len_before = xlen(&mut conn, &stream).await;
    let trimmed2 = trim_stream_safe(&mut conn, &stream, Some("g"), 0)
        .await
        .expect("trim 2");
    assert_eq!(trimmed2, 0);
    assert_eq!(xlen(&mut conn, &stream).await, len_before);
    assert!(range_ids(&mut conn, &stream).await.contains(&pending_id));

    // 死信流没有消费组：按时间窗口裁旧留新
    for i in 0..100u64 {
        let job = sample_job(7000 + i as i64, 0);
        let id = format!("{}-0", old_base + i);
        raw_xadd(&mut conn, &dead, &id, &job).await;
    }
    raw_xadd(&mut conn, &dead, &new_id, &sample_job(7100, 0)).await;
    let trimmed = trim_stream_safe(&mut conn, &dead, None, 5_000)
        .await
        .expect("trim dead");
    assert!(
        trimmed > 0 && trimmed <= 100,
        "死信流应裁掉旧消息，实际 {trimmed}"
    );
    assert_eq!(xlen(&mut conn, &dead).await, 101 - trimmed as i64);
    let dead_ids = range_ids(&mut conn, &dead).await;
    assert_eq!(
        dead_ids.last().map(String::as_str),
        Some(new_id.as_str()),
        "新消息应保留"
    );
    assert!(
        dead_ids
            .iter()
            .all(|id| id.as_str() >= format!("{}-0", old_base + trimmed as u64).as_str())
    );

    cleanup_stream(&mut conn, &stream).await;
}

async fn range_ids(conn: &mut ConnectionManager, stream: &str) -> Vec<String> {
    let range: redis::Value = redis::cmd("XRANGE")
        .arg(stream)
        .arg("-")
        .arg("+")
        .query_async(conn)
        .await
        .unwrap();
    let redis::Value::Array(entries) = range else {
        panic!("XRANGE 形态异常: {range:?}")
    };
    entries
        .iter()
        .map(|entry| match entry {
            redis::Value::Array(pair) => match pair.first() {
                Some(redis::Value::BulkString(b)) => String::from_utf8(b.clone()).unwrap(),
                other => panic!("XRANGE 条目形态异常: {other:?}"),
            },
            other => panic!("XRANGE 条目形态异常: {other:?}"),
        })
        .collect()
}
