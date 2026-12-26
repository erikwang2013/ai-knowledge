//! ai_worker ingest pipeline 进阶用例：模型切换旧任务、慢任务心跳/回收、解析超时、
//! 退避与死信、用量累计、解析 panic 隔离（brief 用例 11–14 与 panic 隔离、14 用量）。

use std::collections::HashSet;
use std::time::Duration;

use crate::helpers::*;
use ai_worker::pipeline::{self, JobError};
use ai_worker::queue::{self, QueueConsumer};
use bee_orm::Value;
use chrono::Duration as ChronoDuration;

#[tokio::test]
async fn old_model_job_late_does_not_touch_old_collection() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;

    // ── 用例 11：KB 切换嵌入模型并重建后，旧模型/旧版本任务晚到不改写旧集合与状态 ──
    let (doc_id, _) = insert_note(&env, "旧模型时代的文档内容。").await;
    run_handle(&env, &ingest_job(doc_id, next_job_id()))
        .await
        .expect("v1 ingest");
    let old_points = scroll_points(&env, MODEL_ID, Some(doc_id)).await;
    assert!(!old_points.is_empty(), "旧模型集合应有 v1 点");
    let old_point_ids: HashSet<i64> = old_points
        .iter()
        .filter_map(|p| p["payload"]["chunk_id"].as_i64())
        .collect();

    // 切换 KB 到 MODEL2_ID + 改写内容 + v2 Reindex
    env.set_kb_model(MODEL2_ID).await;
    rewrite_doc_source(&env, doc_id, "新模型时代全新内容，用于切换后的重建索引。").await;
    let v2 = bump_doc_version(&env, doc_id).await;
    run_handle(&env, &reindex_job(doc_id, v2, next_job_id()))
        .await
        .expect("v2 reindex under new model");
    let new_points = scroll_points(&env, MODEL2_ID, Some(doc_id)).await;
    assert!(!new_points.is_empty(), "新模型集合应有 v2 点");
    let new_point_ids: HashSet<i64> = new_points
        .iter()
        .filter_map(|p| p["payload"]["chunk_id"].as_i64())
        .collect();
    let doc_v2 = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc_v2, "status"), 3);
    assert_eq!(r_i64(&doc_v2, "version"), 2);
    let chunks_v2: Vec<i64> = env
        .doc_chunks(doc_id)
        .await
        .iter()
        .map(|c| r_i64(c, "id"))
        .collect();
    let reqs_before = env.mock.requests();

    // 旧模型/旧版本任务晚到：必须不改写旧集合、不改变状态
    let stale = reindex_job(doc_id, 1, next_job_id());
    let entry = enqueue_job(&env, &stale).await;
    let mut consumer =
        QueueConsumer::new(env.ctx.redis.clone(), &env.stream, &env.group, "m-switch")
            .await
            .expect("建消费组");
    let (got_entry, got_job) = consumer
        .read_next(1000)
        .await
        .expect("读旧任务")
        .expect("应有旧任务");
    assert_eq!(got_entry, entry);
    pipeline::execute_job(&env.ctx, &mut consumer, &entry, &got_job)
        .await
        .expect("旧任务应安静完成");

    let old_after = scroll_points(&env, MODEL_ID, Some(doc_id)).await;
    let old_ids_after: HashSet<i64> = old_after
        .iter()
        .filter_map(|p| p["payload"]["chunk_id"].as_i64())
        .collect();
    assert_eq!(old_ids_after, old_point_ids, "旧模型集合不应被回写或删改");
    let new_after = scroll_points(&env, MODEL2_ID, Some(doc_id)).await;
    let new_ids_after: HashSet<i64> = new_after
        .iter()
        .filter_map(|p| p["payload"]["chunk_id"].as_i64())
        .collect();
    assert_eq!(new_ids_after, new_point_ids, "新模型集合不应被旧任务改写");
    let doc_after = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc_after, "status"), 3, "文档状态不应被旧任务改写");
    assert_eq!(r_i64(&doc_after, "version"), 2, "文档版本不应被旧任务改写");
    let chunk_ids_after: Vec<i64> = env
        .doc_chunks(doc_id)
        .await
        .iter()
        .map(|c| r_i64(c, "id"))
        .collect();
    assert_eq!(chunk_ids_after, chunks_v2, "kb_chunk 不应被旧任务替换");
    assert_eq!(env.mock.requests(), reqs_before, "旧任务不应发起嵌入请求");
    assert_eq!(
        r_i64(&env.job(stale.id).await.unwrap(), "status"),
        2,
        "旧任务标记 done"
    );
    assert!(env.pending_ids(&env.stream).await.is_empty());

    env.finish().await;
}

#[tokio::test]
async fn slow_job_heartbeat_renews_lock_and_lock_busy_requeue() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup_with(|c| {
        c.heartbeat_secs = 1;
        c.reclaim_idle_ms = 50;
    })
    .await;

    // ── 用例 12：慢任务心跳续锁/刷新 updated_at；重复投递拿不到锁且不 ACK ──
    let (doc_id, _) = insert_note(&env, "慢任务心跳测试内容。").await;
    env.mock.set_delay_ms(2500);
    let job1 = ingest_job(doc_id, next_job_id());
    let entry1 = enqueue_job(&env, &job1).await;
    let mut c1 = QueueConsumer::new(env.ctx.redis.clone(), &env.stream, &env.group, "hb-c1")
        .await
        .expect("建消费组");
    let (got_entry1, got1) = c1
        .read_next(1000)
        .await
        .expect("读首任务")
        .expect("首任务消息");
    assert_eq!(got_entry1, entry1);
    let ctx1 = env.ctx.clone();
    let e1 = entry1.clone();
    let base_reqs = env.mock.requests();
    let first =
        tokio::spawn(async move { pipeline::execute_job(&ctx1, &mut c1, &e1, &got1).await });
    env.mock.wait_requests(base_reqs + 1).await;

    let row_t0 = env.job(job1.id).await.expect("kb_job 行");
    assert_eq!(r_i64(&row_t0, "status"), 1, "处理中 kb_job 应为 running");
    let t0 = r_dt(&row_t0, "updated_at").expect("updated_at");
    // 缩短锁 TTL 到 4s，观察心跳是否续期
    let lock_key = format!("{}lock:doc:{doc_id}", env.prefix);
    let mut rconn = env.ctx.redis.clone();
    let _: Result<i64, _> = redis::cmd("PEXPIRE")
        .arg(&lock_key)
        .arg(4000)
        .query_async(&mut rconn)
        .await;
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let pttl = env.lock_pttl("doc", doc_id).await;
    assert!(pttl > 590_000, "心跳应把锁续期到约 600s，实际 PTTL={pttl}");
    let row_t1 = env.job(job1.id).await.expect("kb_job 行");
    assert_eq!(r_i64(&row_t1, "status"), 1);
    let t1 = r_dt(&row_t1, "updated_at").expect("updated_at");
    assert!(t1 > t0, "心跳应刷新 kb_job.updated_at: t0={t0}, t1={t1}");

    // 同一任务的重复投递（status=1）：拿不到锁 → 不调度，消息留在 pending
    let dup_entry = queue::enqueue(&mut rconn, &env.stream, &job1)
        .await
        .expect("重复 XADD");
    let mut c_dup = QueueConsumer::new(env.ctx.redis.clone(), &env.stream, &env.group, "hb-dup")
        .await
        .expect("建重复投递消费组");
    let (got_dup_entry, got_dup) = c_dup
        .read_next(1000)
        .await
        .expect("读重复投递")
        .expect("重复投递消息");
    assert_eq!(got_dup_entry, dup_entry);
    pipeline::execute_job(&env.ctx, &mut c_dup, &dup_entry, &got_dup)
        .await
        .expect("running 重复投递应返回 Ok");
    let row_dup = env.job(job1.id).await.expect("kb_job 行");
    assert_eq!(
        r_i64(&row_dup, "status"),
        1,
        "running 任务不应被重复投递改写"
    );
    assert_eq!(
        r_dt(&row_dup, "next_attempt_at"),
        None,
        "running 不应安排延迟重投"
    );
    let pending = env.pending_ids(&env.stream).await;
    assert!(
        pending.contains(&dup_entry),
        "running 重复消息应留在 pending（未 ACK）: {pending:?}"
    );

    // 另一个 queued（status=0）任务同文档：锁忙 → 置约 now+5s 延迟重投并 ACK 当前消息
    let job2 = ingest_job(doc_id, next_job_id());
    let entry2 = enqueue_job(&env, &job2).await;
    let mut c2 = QueueConsumer::new(env.ctx.redis.clone(), &env.stream, &env.group, "hb-c2")
        .await
        .expect("建第二任务消费组");
    let (got_entry2, got2) = c2
        .read_next(1000)
        .await
        .expect("读第二任务")
        .expect("第二任务消息");
    assert_eq!(got_entry2, entry2);
    let before_scan = env.db_now().await;
    pipeline::execute_job(&env.ctx, &mut c2, &entry2, &got2)
        .await
        .expect("queued 锁忙 execute_job 应返回 Ok");
    let after_scan = env.db_now().await;
    let row_j2 = env.job(job2.id).await.expect("job2 行");
    assert_eq!(r_i64(&row_j2, "status"), 0, "锁忙 queued 任务保持 queued");
    let next_at = r_dt(&row_j2, "next_attempt_at").expect("锁忙 queued 应写 next_attempt_at");
    let lo = before_scan + ChronoDuration::seconds(5) - ChronoDuration::seconds(2);
    let hi = after_scan + ChronoDuration::seconds(5) + ChronoDuration::seconds(2);
    assert!(
        next_at >= lo && next_at <= hi,
        "next_attempt_at 应约 now+5s: next={next_at} ({lo}..{hi})"
    );
    let pending = env.pending_ids(&env.stream).await;
    assert!(
        !pending.contains(&entry2),
        "queued 锁忙消息应 ACK（等 due 重投）: {pending:?}"
    );

    // 首任务成功收尾
    first.await.expect("首任务 join").expect("首任务应成功");
    assert_eq!(
        r_i64(&env.job(job1.id).await.unwrap(), "status"),
        2,
        "首任务应标记 done"
    );
    assert!(!env.pending_ids(&env.stream).await.contains(&entry1));
    assert_eq!(env.lock_pttl("doc", doc_id).await, -2, "任务结束锁应释放");
    assert_eq!(r_i64(&env.doc(doc_id).await, "status"), 3);

    // 拨回退避时间 → due 扫描重投 job2；文档已就绪，任务直接收尾不重复嵌入
    env.ctx
        .db
        .execute(
            "UPDATE erik_kb_job SET next_attempt_at = DATE_SUB(NOW(), INTERVAL 1 SECOND) WHERE id = ?",
            &[Value::from(job2.id)],
        )
        .await
        .expect("拨回过期时间");
    let n = queue::enqueue_due_delayed(&env.ctx.db, &mut rconn, &env.stream)
        .await
        .expect("due scan");
    assert_eq!(n, 1, "到期应重投 job2");
    let (entry_j2, got_j2) = c2.read_next(1000).await.expect("读重投").expect("重投消息");
    assert_eq!(got_j2.id, job2.id);
    let reqs_before_replay = env.mock.requests();
    pipeline::execute_job(&env.ctx, &mut c2, &entry_j2, &got_j2)
        .await
        .expect("到期重投应成功");
    assert_eq!(
        r_i64(&env.job(job2.id).await.unwrap(), "status"),
        2,
        "重投后 job2 应完成"
    );
    assert_eq!(
        env.mock.requests(),
        reqs_before_replay,
        "文档已就绪不应重新嵌入"
    );
    assert_eq!(r_i64(&env.doc(doc_id).await, "status"), 3);

    env.finish().await;
}

#[tokio::test]
async fn parse_timeout_marks_doc_failed() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup_with(|c| c.parse_timeout_secs = 0).await;

    // ── 用例 13：解析超时（parse_timeout_secs=0 视为立即超时）→ 文档 failed ──
    let (doc_id, _) = insert_file(
        &env,
        "sample.pdf",
        "application/pdf",
        &fixture("sample.pdf"),
    )
    .await;
    let job = ingest_job(doc_id, next_job_id());
    let err = run_handle(&env, &job).await.expect_err("解析超时应 Fatal");
    let JobError::Fatal(msg) = err else {
        panic!("应返回 Fatal，实际 {err:?}")
    };
    assert!(msg.contains("解析超时"), "错误应包含解析超时: {msg}");
    let doc = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc, "status"), 4);
    assert!(
        r_str(&doc, "error").contains("解析超时"),
        "doc.error={:?}",
        r_str(&doc, "error")
    );
    assert!(env.doc_chunks(doc_id).await.is_empty());
    assert!(scroll_points(&env, MODEL_ID, Some(doc_id)).await.is_empty());
    assert_eq!(env.mock.requests(), 0);
    assert_eq!(env.lock_pttl("doc", doc_id).await, -2);

    env.finish().await;
}

#[tokio::test]
async fn retry_backoff_due_scan_and_dead_letter() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup_with(|c| {
        c.max_retries = 1;
        c.retry_backoff_secs = vec![5, 30];
    })
    .await;

    // ── 用例 14a：退避重试 → 到期扫描重投 → 重试耗尽进死信 ──
    let (doc_id, _) = insert_note(&env, "退避重试测试文档。").await;
    env.mock.set_fail(true);
    let job = ingest_job(doc_id, next_job_id());
    let entry1 = enqueue_job(&env, &job).await;
    let mut consumer =
        QueueConsumer::new(env.ctx.redis.clone(), &env.stream, &env.group, "retry-c")
            .await
            .expect("建消费组");
    let (got_entry1, got1) = consumer
        .read_next(1000)
        .await
        .expect("读首任务")
        .expect("首任务消息");
    assert_eq!(got_entry1, entry1);

    let before = env.db_now().await;
    let res1 = pipeline::execute_job(&env.ctx, &mut consumer, &entry1, &got1).await;
    let after = env.db_now().await;
    assert!(
        matches!(res1, Err(JobError::Retry(_))),
        "应返回 Retry，实际 {res1:?}"
    );
    let row1 = env.job(job.id).await.expect("kb_job 行");
    assert_eq!(r_i64(&row1, "status"), 0, "退避中应回 pending");
    assert_eq!(r_i64(&row1, "attempts"), 1);
    assert!(!r_str(&row1, "error").is_empty(), "应记录错误信息");
    assert_eq!(
        r_i64(&env.doc(doc_id).await, "status"),
        2,
        "Retry 应保留 indexing 状态"
    );
    let next_at = r_dt(&row1, "next_attempt_at").expect("next_attempt_at");
    let lo = before + ChronoDuration::seconds(5) - ChronoDuration::seconds(2);
    let hi = after + ChronoDuration::seconds(5) + ChronoDuration::seconds(2);
    assert!(
        next_at >= lo && next_at <= hi,
        "next_attempt_at 应约 now+5s: next={next_at} ({lo}..{hi})"
    );
    assert!(
        env.pending_ids(&env.stream).await.is_empty(),
        "退避后原消息应 XACK"
    );

    // 退避窗口内 due 扫描不重投
    let mut rconn = env.ctx.redis.clone();
    let n = queue::enqueue_due_delayed(&env.ctx.db, &mut rconn, &env.stream)
        .await
        .expect("due scan");
    assert_eq!(n, 0, "未到期不应重投");
    assert!(consumer.read_next(50).await.expect("空读").is_none());

    // 拨到过去 → due 扫描重新入队，带库里 attempts=1
    env.ctx
        .db
        .execute(
            "UPDATE erik_kb_job SET next_attempt_at = DATE_SUB(NOW(), INTERVAL 1 SECOND) WHERE id = ?",
            &[Value::from(job.id)],
        )
        .await
        .expect("拨回过期时间");
    let n = queue::enqueue_due_delayed(&env.ctx.db, &mut rconn, &env.stream)
        .await
        .expect("due scan");
    assert_eq!(n, 1, "到期应重投 1 条");
    let (entry2, got2) = consumer
        .read_next(1000)
        .await
        .expect("读重投")
        .expect("重投消息");
    assert_eq!(got2.attempts, 1);
    let row2 = env.job(job.id).await.expect("kb_job 行");
    assert_eq!(
        r_dt(&row2, "next_attempt_at"),
        None,
        "重投后应清 next_attempt_at"
    );
    assert_eq!(
        row2.get("stream_entry_id").and_then(|v| v.as_str()),
        Some(entry2.as_str()),
        "重投后应回写 stream_entry_id"
    );

    // 第二次失败：attempts_new=2 > max_retries=1 → Dead
    let res2 = pipeline::execute_job(&env.ctx, &mut consumer, &entry2, &got2).await;
    assert!(matches!(res2, Err(JobError::Retry(_))));
    let row3 = env.job(job.id).await.expect("kb_job 行");
    assert_eq!(r_i64(&row3, "status"), 3, "耗尽应置 failed");
    assert_eq!(r_i64(&row3, "attempts"), 2);
    assert!(!r_str(&row3, "error").is_empty());
    assert!(
        env.pending_ids(&env.stream).await.is_empty(),
        "死信路径也要 ACK"
    );
    let dead = format!("{}:dead", env.stream);
    assert_eq!(env.xlen(&dead).await, 1, "死信流应有 1 条记录");
    let mut dead_consumer = QueueConsumer::new(env.ctx.redis.clone(), &dead, "dead-g", "dc")
        .await
        .expect("死信建组");
    let (_, dead_job) = dead_consumer
        .read_next(1000)
        .await
        .expect("读死信")
        .expect("死信消息");
    assert_eq!(dead_job.id, job.id);
    assert_eq!(dead_job.attempts, 2);

    // 重试耗尽后文档也必须收尾为 failed（带可读错误），不再停在 indexing
    let doc_dead = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc_dead, "status"), 4, "重试耗尽后文档应置 failed");
    assert_eq!(r_i64(&doc_dead, "version"), 1, "版本守卫不应改写版本");
    let doc_err = r_str(&doc_dead, "error");
    assert!(!doc_err.is_empty(), "文档 error 应为重试错误信息");
    assert!(
        !env.doc_chunks(doc_id).await.is_empty(),
        "重试耗尽不清理已写分块"
    );
    assert!(
        scroll_points(&env, MODEL_ID, Some(doc_id)).await.is_empty(),
        "重试耗尽后应无 Qdrant 点"
    );

    env.finish().await;
}

#[tokio::test]
async fn embedding_usage_accumulates_across_reindex() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;

    // ── 用例 14：usage_log / usage_daily 记账；同内容重建（缓存命中）也累计 ──
    let (doc_id, _) =
        insert_note(&env, "嵌入用量统计测试文档，包含若干个汉字用于估算 token。").await;
    run_handle(&env, &ingest_job(doc_id, next_job_id()))
        .await
        .expect("ingest");
    let chunks = env.doc_chunks(doc_id).await;
    let expected: i64 = chunks.iter().map(|c| r_i64(c, "token_count")).sum();
    assert!(expected > 0);
    assert_eq!(r_i64(&env.doc(doc_id).await, "token_count"), expected);

    let logs = env
        .ctx
        .db
        .query(
            "SELECT * FROM erik_usage_log WHERE org_id = ? AND kind = 'embedding'",
            &[Value::from(ORG_ID)],
        )
        .await
        .expect("查 usage_log");
    assert_eq!(logs.len(), 1);
    let log = &logs[0];
    assert_eq!(r_str(log, "kind"), "embedding");
    assert_eq!(
        r_i64(log, "prompt_tokens"),
        expected,
        "prompt_tokens 应为分块估算 token 之和"
    );
    assert_eq!(r_i64(log, "completion_tokens"), 0);
    assert_eq!(r_i64(log, "model_id"), MODEL_ID);
    assert_eq!(r_i64(log, "org_id"), ORG_ID);
    assert_eq!(r_i64(log, "user_id"), USER_ID);
    assert_eq!(r_i64(log, "ref_id"), doc_id);

    let daily = env
        .ctx
        .db
        .query(
            "SELECT * FROM erik_usage_daily WHERE org_id = ? AND model_id = ? AND kind = 'embedding'",
            &[Value::from(ORG_ID), Value::from(MODEL_ID)],
        )
        .await
        .expect("查 usage_daily");
    assert_eq!(daily.len(), 1);
    assert_eq!(r_i64(&daily[0], "requests"), 1);
    assert_eq!(r_i64(&daily[0], "prompt_tokens"), expected);
    assert_eq!(r_i64(&daily[0], "completion_tokens"), 0);

    // 同内容 Reindex：缓存命中（不再请求 mock），用量仍累计
    let reqs_before = env.mock.requests();
    let v2 = bump_doc_version(&env, doc_id).await;
    run_handle(&env, &reindex_job(doc_id, v2, next_job_id()))
        .await
        .expect("reindex");
    assert_eq!(env.mock.requests(), reqs_before, "同内容应命中嵌入缓存");
    let logs = env
        .ctx
        .db
        .query(
            "SELECT * FROM erik_usage_log WHERE org_id = ? AND kind = 'embedding'",
            &[Value::from(ORG_ID)],
        )
        .await
        .expect("查 usage_log");
    assert_eq!(logs.len(), 2, "每次文档尝试记一条 embedding 用量");
    for log in &logs {
        assert_eq!(r_i64(log, "prompt_tokens"), expected);
        assert_eq!(r_i64(log, "ref_id"), doc_id);
        assert_eq!(r_i64(log, "user_id"), USER_ID);
    }
    let daily = env
        .ctx
        .db
        .query(
            "SELECT * FROM erik_usage_daily WHERE org_id = ? AND model_id = ? AND kind = 'embedding'",
            &[Value::from(ORG_ID), Value::from(MODEL_ID)],
        )
        .await
        .expect("查 usage_daily");
    assert_eq!(r_i64(&daily[0], "requests"), 2);
    assert_eq!(r_i64(&daily[0], "prompt_tokens"), expected * 2);

    env.finish().await;
}

#[tokio::test]
async fn panic_in_parse_is_retried_and_worker_continues() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup_with(|c| {
        c.max_retries = 2;
        c.retry_backoff_secs = vec![5, 30];
    })
    .await;

    // 缺 /MediaBox 的合法 PDF 会让 pdf-extract 在解析线程 panic
    let (doc_id, _) = insert_file(&env, "panic.pdf", "application/pdf", &panicking_pdf()).await;
    let job = ingest_job(doc_id, next_job_id());
    let entry1 = enqueue_job(&env, &job).await;
    let mut consumer =
        QueueConsumer::new(env.ctx.redis.clone(), &env.stream, &env.group, "panic-c")
            .await
            .expect("建消费组");
    let (got_entry1, got1) = consumer
        .read_next(1000)
        .await
        .expect("读任务")
        .expect("任务消息");
    assert_eq!(got_entry1, entry1);

    let res = pipeline::execute_job(&env.ctx, &mut consumer, &entry1, &got1).await;
    assert!(
        matches!(res, Err(JobError::Retry(_))),
        "解析 panic 应隔离为 Retry，实际 {res:?}"
    );
    let row = env.job(job.id).await.expect("kb_job 行");
    assert_eq!(r_i64(&row, "status"), 0, "panic 后应回到待重试（pending）");
    assert_eq!(r_i64(&row, "attempts"), 1);
    let err = r_str(&row, "error");
    assert!(
        err.contains("panic") || err.contains("MediaBox"),
        "kb_job.error 应记录 panic: {err}"
    );
    assert!(
        r_dt(&row, "next_attempt_at").is_some(),
        "panic 重试应写入退避时间"
    );
    assert!(
        env.pending_ids(&env.stream).await.is_empty(),
        "panic 任务消息应已 XACK 待延迟重投"
    );
    assert_eq!(env.lock_pttl("doc", doc_id).await, -2, "panic 后锁应释放");
    assert_eq!(env.mock.requests(), 0, "解析阶段 panic 不应调用嵌入");

    // worker 继续处理后续正常任务
    let (doc2, _) = insert_note(&env, "panic 之后的正常任务内容。").await;
    let job2 = ingest_job(doc2, next_job_id());
    let entry2 = enqueue_job(&env, &job2).await;
    let (got_entry2, got2) = consumer
        .read_next(1000)
        .await
        .expect("读正常任务")
        .expect("正常任务消息");
    assert_eq!(got_entry2, entry2);
    pipeline::execute_job(&env.ctx, &mut consumer, &entry2, &got2)
        .await
        .expect("后续正常任务应成功");
    assert_eq!(r_i64(&env.job(job2.id).await.unwrap(), "status"), 2);
    assert_eq!(r_i64(&env.doc(doc2).await, "status"), 3);
    assert_eq!(env.mock.requests(), 1);
    assert!(env.pending_ids(&env.stream).await.is_empty());

    env.finish().await;
}
