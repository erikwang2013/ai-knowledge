//! ai_worker 收尾守卫用例：终态任务重投不再执行、重试耗尽文档置 failed（含版本守卫）、
//! 文档分块/token/PDF 页数上限。

use crate::helpers::*;
use ai_worker::pipeline::{self, JobError};
use ai_worker::queue::{self, QueueConsumer};
use bee_orm::Value;

#[tokio::test]
async fn terminal_job_redelivery_acks_without_rerun() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;
    let mut rconn = env.ctx.redis.clone();
    let mut consumer = QueueConsumer::new(env.ctx.redis.clone(), &env.stream, &env.group, "term-c")
        .await
        .expect("建消费组");

    // done（status=2）任务重投：ACK 且不重跑（无用量/分块/点/嵌入请求变化）
    let (doc_id, _) = insert_note(&env, "终态任务重投测试内容。").await;
    let job_done = ingest_job(doc_id, next_job_id());
    let entry = enqueue_job(&env, &job_done).await;
    let (got_entry, got_job) = consumer
        .read_next(1000)
        .await
        .expect("读任务")
        .expect("任务消息");
    assert_eq!(got_entry, entry);
    pipeline::execute_job(&env.ctx, &mut consumer, &entry, &got_job)
        .await
        .expect("首次执行");
    assert_eq!(r_i64(&env.job(job_done.id).await.unwrap(), "status"), 2);
    let doc_ready = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc_ready, "status"), 3);
    let chunks_before: Vec<i64> = env
        .doc_chunks(doc_id)
        .await
        .iter()
        .map(|c| r_i64(c, "id"))
        .collect();
    let points_before = scroll_points(&env, MODEL_ID, Some(doc_id)).await.len();
    let reqs_before = env.mock.requests();
    let usage_sql =
        "SELECT COUNT(*) AS c FROM erik_usage_log WHERE org_id = ? AND kind = 'embedding'";
    let logs_before = env.scalar(usage_sql, &[Value::from(ORG_ID)]).await;

    let re_entry = queue::enqueue(&mut rconn, &env.stream, &job_done)
        .await
        .expect("重投 XADD");
    let (got_re_entry, got_re) = consumer
        .read_next(1000)
        .await
        .expect("读重投")
        .expect("重投消息");
    assert_eq!(got_re_entry, re_entry);
    pipeline::execute_job(&env.ctx, &mut consumer, &re_entry, &got_re)
        .await
        .expect("终态重投应 OK");
    assert!(
        env.pending_ids(&env.stream).await.is_empty(),
        "done 重投应 ACK"
    );
    assert_eq!(
        r_i64(&env.job(job_done.id).await.unwrap(), "status"),
        2,
        "仍为 done"
    );
    let doc_after = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc_after, "status"), 3, "文档状态不变");
    assert_eq!(r_str(&doc_after, "error"), "");
    let chunks_after: Vec<i64> = env
        .doc_chunks(doc_id)
        .await
        .iter()
        .map(|c| r_i64(c, "id"))
        .collect();
    assert_eq!(chunks_after, chunks_before, "分块不应重建");
    assert_eq!(
        scroll_points(&env, MODEL_ID, Some(doc_id)).await.len(),
        points_before,
        "点数不变"
    );
    assert_eq!(env.mock.requests(), reqs_before, "不应重新嵌入");
    assert_eq!(
        env.scalar(usage_sql, &[Value::from(ORG_ID)]).await,
        logs_before,
        "用量不累计"
    );

    // failed（status=3）任务重投：ACK 且不重跑
    let (bad_doc, _) = insert_file(
        &env,
        "scanned.pdf",
        "application/pdf",
        &fixture("scanned.pdf"),
    )
    .await;
    let job_failed = ingest_job(bad_doc, next_job_id());
    let f_entry = enqueue_job(&env, &job_failed).await;
    let (got_f_entry, got_f) = consumer
        .read_next(1000)
        .await
        .expect("读失败任务")
        .expect("失败任务消息");
    assert_eq!(got_f_entry, f_entry);
    let res = pipeline::execute_job(&env.ctx, &mut consumer, &f_entry, &got_f).await;
    assert!(matches!(res, Err(JobError::Fatal(_))), "扫描 PDF 应 Fatal");
    assert_eq!(r_i64(&env.job(job_failed.id).await.unwrap(), "status"), 3);
    let failed_doc_before = env.doc(bad_doc).await;
    assert_eq!(r_i64(&failed_doc_before, "status"), 4);
    let failed_err = r_str(&failed_doc_before, "error").to_string();
    let reqs_before_f = env.mock.requests();

    let f_re_entry = queue::enqueue(&mut rconn, &env.stream, &job_failed)
        .await
        .expect("失败重投 XADD");
    let (got_f_re_entry, got_f_re) = consumer
        .read_next(1000)
        .await
        .expect("读失败重投")
        .expect("失败重投消息");
    assert_eq!(got_f_re_entry, f_re_entry);
    let res = pipeline::execute_job(&env.ctx, &mut consumer, &f_re_entry, &got_f_re).await;
    assert!(res.is_ok(), "failed 终态重投应 OK，实际 {res:?}");
    assert!(
        env.pending_ids(&env.stream).await.is_empty(),
        "failed 重投应 ACK"
    );
    assert_eq!(
        r_i64(&env.job(job_failed.id).await.unwrap(), "status"),
        3,
        "仍为 failed"
    );
    let failed_doc_after = env.doc(bad_doc).await;
    assert_eq!(r_i64(&failed_doc_after, "status"), 4);
    assert_eq!(
        r_str(&failed_doc_after, "error"),
        failed_err,
        "文档 error 不变"
    );
    assert!(env.doc_chunks(bad_doc).await.is_empty());
    assert_eq!(env.mock.requests(), reqs_before_f, "不应重新嵌入");
    assert_eq!(env.lock_pttl("doc", bad_doc).await, -2, "终态重投不应加锁");

    env.finish().await;
}

#[tokio::test]
async fn reindex_dead_uses_payload_version() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup_with(|c| {
        c.max_retries = 0;
    })
    .await;

    // Reindex payload 的 version 分支：重试耗尽后文档置 failed，版本保持不变
    let (doc_id, _) = insert_note(&env, "Reindex 死信版本测试文档内容。").await;
    run_handle(&env, &ingest_job(doc_id, next_job_id()))
        .await
        .expect("v1 ingest");
    assert_eq!(r_i64(&env.doc(doc_id).await, "status"), 3);
    rewrite_doc_source(
        &env,
        doc_id,
        "Reindex 死信版本测试的新版内容，避免命中嵌入缓存。",
    )
    .await;
    let v2 = bump_doc_version(&env, doc_id).await;
    env.mock.set_fail(true);
    let job = reindex_job(doc_id, v2, next_job_id());
    let entry = enqueue_job(&env, &job).await;
    let mut consumer =
        QueueConsumer::new(env.ctx.redis.clone(), &env.stream, &env.group, "dead-reidx")
            .await
            .expect("建消费组");
    let (got_entry, got_job) = consumer
        .read_next(1000)
        .await
        .expect("读任务")
        .expect("任务消息");
    assert_eq!(got_entry, entry);

    let res = pipeline::execute_job(&env.ctx, &mut consumer, &entry, &got_job).await;
    assert!(
        matches!(res, Err(JobError::Retry(_))),
        "重试耗尽仍返回 Retry，实际 {res:?}"
    );
    let row = env.job(job.id).await.expect("kb_job 行");
    assert_eq!(r_i64(&row, "status"), 3, "kb_job 应置 failed");
    let doc = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc, "status"), 4, "文档应置 failed");
    assert_eq!(r_i64(&doc, "version"), v2, "版本不应被改写");
    assert!(
        !r_str(&doc, "error").is_empty(),
        "文档 error 应为重试错误信息"
    );
    assert_eq!(
        env.xlen(&format!("{}:dead", env.stream)).await,
        1,
        "死信流应有 1 条"
    );

    env.finish().await;
}

#[tokio::test]
async fn document_limits_fail_with_readable_reason() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;

    // 分块数上限：max_chunks_per_doc=1 + 长段落拆成多个分块 → Fatal
    let env = TestEnv::setup_with(|c| c.max_chunks_per_doc = 1).await;
    let para = "这是用于触发分块数上限校验的长段落内容，保证单个段落本身就超过最大分块长度限制，从而产生多个分块。".repeat(3);
    let (doc_id, _) = insert_note(&env, &para).await;
    let err = run_handle(&env, &ingest_job(doc_id, next_job_id()))
        .await
        .expect_err("超过分块数上限应 Fatal");
    let JobError::Fatal(msg) = err else {
        panic!("应返回 Fatal，实际 {err:?}")
    };
    assert!(
        msg.contains("超过大小上限"),
        "错误应可读说明超过上限: {msg}"
    );
    let doc = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc, "status"), 4);
    assert!(
        r_str(&doc, "error").contains("超过大小上限"),
        "doc.error={:?}",
        r_str(&doc, "error")
    );
    assert!(env.doc_chunks(doc_id).await.is_empty(), "超限不应写分块");
    assert!(scroll_points(&env, MODEL_ID, Some(doc_id)).await.is_empty());
    assert_eq!(env.mock.requests(), 0, "超限不应调用嵌入");
    env.finish().await;

    // token 总数上限
    let env = TestEnv::setup_with(|c| c.max_doc_tokens = 1).await;
    let (doc2, _) = insert_note(&env, "超过 token 总数上限的文档内容。").await;
    let err = run_handle(&env, &ingest_job(doc2, next_job_id()))
        .await
        .expect_err("超过 token 上限应 Fatal");
    let JobError::Fatal(msg) = err else {
        panic!("应返回 Fatal，实际 {err:?}")
    };
    assert!(msg.contains("超过大小上限"), "{msg}");
    assert_eq!(r_i64(&env.doc(doc2).await, "status"), 4);
    assert!(env.doc_chunks(doc2).await.is_empty());
    assert_eq!(env.mock.requests(), 0);
    env.finish().await;

    // PDF 页数上限：pdf_max_pages=1 → 2 页 PDF Fatal + 可读原因
    let env = TestEnv::setup_with(|c| c.pdf_max_pages = 1).await;
    let (pdf_doc, _) = insert_file(&env, "two-pages.pdf", "application/pdf", &blank_pdf(2)).await;
    let err = run_handle(&env, &ingest_job(pdf_doc, next_job_id()))
        .await
        .expect_err("超过页数上限应 Fatal");
    let JobError::Fatal(msg) = err else {
        panic!("应返回 Fatal，实际 {err:?}")
    };
    assert!(msg.contains("页数"), "错误应说明 PDF 页数超过上限: {msg}");
    let doc = env.doc(pdf_doc).await;
    assert_eq!(r_i64(&doc, "status"), 4);
    assert!(
        r_str(&doc, "error").contains("页数"),
        "doc.error={:?}",
        r_str(&doc, "error")
    );
    assert!(env.doc_chunks(pdf_doc).await.is_empty());
    assert_eq!(env.mock.requests(), 0);
    env.finish().await;
}
