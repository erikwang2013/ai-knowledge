//! ai_worker ingest pipeline 集成测试（brief 用例 1–10、14 基础 + QA/URL 来源）。
//! 需要 MySQL `BEE_ADMIN_DB_DSN`（*_test）、`AK_TEST_REDIS_URL`、`AK_TEST_QDRANT_URL`，缺一跳过。

#[path = "pipeline_test/advanced.rs"]
mod advanced;
#[path = "pipeline_test/extras.rs"]
mod extras;
#[path = "pipeline_test/guards.rs"]
mod guards;
#[path = "pipeline_test/helpers.rs"]
mod helpers;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use ai_index::qdrant::SearchFilter;
use ai_worker::pipeline::{self, JobError};
use ai_worker::queue::QueueConsumer;
use helpers::*;

#[tokio::test]
async fn ingest_search_idempotent_reindex_and_embed_cache() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;

    // ── 用例 1：笔记 ingest ──
    let text = "第一段内容。\n\n第二段内容。";
    let (doc_id, md5) = insert_note(&env, text).await;
    let job = ingest_job(doc_id, next_job_id());
    run_handle(&env, &job).await.expect("首次 ingest 应成功");

    let doc = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc, "status"), 3, "文档应 ready");
    assert_eq!(r_str(&doc, "error"), "");
    let chunks = env.doc_chunks(doc_id).await;
    assert!(!chunks.is_empty(), "至少应有 1 个分块");
    assert_eq!(r_i64(&doc, "chunk_count"), chunks.len() as i64);
    let mut total_tokens = 0i64;
    for c in &chunks {
        let content = r_str(c, "content");
        let est = ai_core::chunk::estimate_tokens(content) as i64;
        assert_eq!(
            r_i64(c, "token_count"),
            est,
            "token_count 应等于 estimate_tokens(content)"
        );
        assert_eq!(r_str(c, "content_hash"), md5_hex(content.as_bytes()));
        assert_eq!(r_i64(c, "enabled"), 1);
        total_tokens += est;
    }
    assert_eq!(r_i64(&doc, "token_count"), total_tokens);
    let pc = env.parse_cache(&md5).await.expect("parse_cache 应写入");
    assert_eq!(r_i64(&pc, "status"), 1);
    assert_eq!(
        r_str(&pc, "parsed_object_key"),
        format!("parsed/{ORG_ID}/{md5}.md")
    );
    assert_eq!(r_i64(&pc, "parser_version"), 1);
    assert_eq!(
        env.ctx
            .store
            .get(&format!("parsed/{ORG_ID}/{md5}.md"))
            .await
            .unwrap(),
        text.as_bytes()
    );

    // ── 用例 2：Qdrant dense 检索 + payload ──
    let filter = SearchFilter {
        org_id: ORG_ID,
        kb_ids: vec![KB_ID],
        doc_id: Some(doc_id),
        chunk_id: None,
        enabled_only: true,
    };
    let hits = env
        .ctx
        .index
        .search_dense(MODEL_ID, &FIXED_VEC, &filter, 10)
        .await
        .expect("search_dense");
    assert_eq!(hits.len(), chunks.len(), "应检索到全部分块点");
    let hit_ids: HashSet<i64> = hits.iter().map(|h| h.chunk_id).collect();
    for c in &chunks {
        assert!(hit_ids.contains(&r_i64(c, "id")));
    }
    for h in &hits {
        assert!(
            (h.score - 1.0).abs() < 1e-4,
            "同向量相似度应约 1，实际 {}",
            h.score
        );
    }
    let points = scroll_points(&env, MODEL_ID, Some(doc_id)).await;
    assert_eq!(points.len(), chunks.len());
    for p in &points {
        let pl = &p["payload"];
        assert_eq!(pl["enabled"], true);
        assert_eq!(pl["org_id"], ORG_ID);
        assert_eq!(pl["kb_id"], KB_ID);
        assert_eq!(pl["doc_id"], doc_id);
        let cid = pl["chunk_id"].as_i64().expect("payload.chunk_id");
        assert_eq!(p["id"].as_i64(), Some(cid), "point id 应等于 chunk_id");
        let chunk = chunks
            .iter()
            .find(|c| r_i64(c, "id") == cid)
            .expect("payload.chunk_id 应对应 kb_chunk");
        assert_eq!(
            pl["content_hash"].as_str(),
            Some(r_str(chunk, "content_hash"))
        );
    }

    // ── 用例 3 / 7：重复投递幂等 + emb 缓存命中不重复请求 ──
    let reqs_first = env.mock.requests();
    assert!(reqs_first >= 1);
    run_handle(&env, &job).await.expect("重复 handle 应成功");
    assert_eq!(
        env.doc_chunks(doc_id).await.len(),
        chunks.len(),
        "kb_chunk 行数不应增加"
    );
    assert_eq!(
        scroll_points(&env, MODEL_ID, Some(doc_id)).await.len(),
        chunks.len(),
        "Qdrant 点数不应增加"
    );
    assert_eq!(
        env.mock.requests(),
        reqs_first,
        "同内容应命中 emb 缓存，不再请求嵌入服务"
    );
    let hash = r_str(&chunks[0], "content_hash");
    let ttl = env
        .pttl(&format!("{}emb:{MODEL_ID}:0:{hash}", env.prefix))
        .await;
    let base = 7 * 86_400 * 1000i64;
    let jitter = base / 10;
    assert!(
        ttl > base - jitter - 60_000 && ttl <= base + jitter,
        "emb 缓存 TTL 应在 7 天 ±10% 抖动范围内，实际 {ttl}ms"
    );

    // ── 用例 4：改写文本后 Reindex，旧分块/旧点消失 ──
    let new_text = "全新的第一段落用于重建验证。全新的第二段落同样用于内容替换。全新的第三段落补充一点长度。\n\n另一段全新的正文内容在这里展开说明，确保与旧文本完全不同。";
    let new_md5 = rewrite_doc_source(&env, doc_id, new_text).await;
    assert_ne!(new_md5, md5);
    let v2 = bump_doc_version(&env, doc_id).await;
    assert_eq!(v2, 2);
    let reindex = reindex_job(doc_id, v2, next_job_id());
    run_handle(&env, &reindex).await.expect("Reindex 应成功");
    let doc = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc, "status"), 3);
    assert_eq!(r_i64(&doc, "version"), 2);
    let new_chunks = env.doc_chunks(doc_id).await;
    assert!(!new_chunks.is_empty());
    assert_eq!(r_i64(&doc, "chunk_count"), new_chunks.len() as i64);
    let old_ids: HashSet<i64> = chunks.iter().map(|c| r_i64(c, "id")).collect();
    let new_ids: HashSet<i64> = new_chunks.iter().map(|c| r_i64(c, "id")).collect();
    assert!(old_ids.is_disjoint(&new_ids), "旧 kb_chunk 应全部替换");
    for c in &new_chunks {
        assert!(
            r_str(c, "content").contains("全新"),
            "新分块应来自新文本: {}",
            r_str(c, "content")
        );
    }
    let points = scroll_points(&env, MODEL_ID, Some(doc_id)).await;
    assert_eq!(points.len(), new_chunks.len(), "点数量应等于新分块数");
    for p in &points {
        let cid = p["payload"]["chunk_id"].as_i64().unwrap();
        assert!(new_ids.contains(&cid), "不应残留旧 point: {cid}");
    }
    assert!(env.mock.requests() > reqs_first, "新内容应重新发起嵌入请求");
    let pc2 = env
        .parse_cache(&new_md5)
        .await
        .expect("新 md5 的 parse_cache 应写入");
    assert_eq!(r_i64(&pc2, "status"), 1);

    env.finish().await;
}

#[tokio::test]
async fn scanned_pdf_and_disabled_model_fail_document() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;

    // ── 用例 5：扫描版 PDF → NeedsOcr → Fatal + 文档 failed ──
    let (doc_id, _) = insert_file(
        &env,
        "scanned.pdf",
        "application/pdf",
        &fixture("scanned.pdf"),
    )
    .await;
    let job = ingest_job(doc_id, next_job_id());
    let err = run_handle(&env, &job).await.expect_err("扫描 PDF 应 Fatal");
    let JobError::Fatal(msg) = err else {
        panic!("应返回 Fatal，实际 {err:?}")
    };
    assert!(msg.contains("OCR"), "错误信息应说明 OCR: {msg}");
    let doc = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc, "status"), 4, "文档应置 failed");
    assert!(
        r_str(&doc, "error").contains("OCR"),
        "doc.error 应含 OCR: {}",
        r_str(&doc, "error")
    );
    assert!(env.doc_chunks(doc_id).await.is_empty());
    assert!(scroll_points(&env, MODEL_ID, Some(doc_id)).await.is_empty());
    assert_eq!(env.mock.requests(), 0, "解析失败不应调用嵌入");
    assert_eq!(env.lock_pttl("doc", doc_id).await, -2, "失败后锁应释放");

    // 禁用嵌入模型 → Fatal + 可读错误
    let (doc2, _) = insert_note(&env, "模型禁用测试文本。").await;
    env.set_model_enabled(MODEL_ID, false).await;
    let err = run_handle(&env, &ingest_job(doc2, next_job_id()))
        .await
        .expect_err("禁用模型应 Fatal");
    let JobError::Fatal(msg) = err else {
        panic!("应返回 Fatal，实际 {err:?}")
    };
    assert!(msg.contains("模型"), "错误应可读且提及模型: {msg}");
    let doc2_row = env.doc(doc2).await;
    assert_eq!(r_i64(&doc2_row, "status"), 4);
    assert!(!r_str(&doc2_row, "error").is_empty());
    assert!(env.doc_chunks(doc2).await.is_empty());
    assert_eq!(env.mock.requests(), 0);

    env.finish().await;
}

#[tokio::test]
async fn upstream_failure_returns_retry_preserving_doc() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;

    // ── 用例 6：嵌入服务不可达 → Retry，文档保留 indexing 状态与分块 ──
    let (doc_id, _) = insert_note(&env, "上游失败重试测试文本。").await;
    let mock_url = env.mock.base_url().to_string();
    env.set_provider_base_url("http://127.0.0.1:1/v1").await;
    let job = ingest_job(doc_id, next_job_id());
    let err = run_handle(&env, &job).await.expect_err("不可达应 Retry");
    assert!(
        matches!(err, JobError::Retry(_)),
        "应返回 Retry，实际 {err:?}"
    );
    let doc = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc, "status"), 2, "Retry 应保留 indexing 状态");
    assert!(
        !env.doc_chunks(doc_id).await.is_empty(),
        "分块已落库供重试复用替换"
    );
    assert!(scroll_points(&env, MODEL_ID, Some(doc_id)).await.is_empty());
    assert_eq!(env.lock_pttl("doc", doc_id).await, -2, "Retry 后锁应释放");

    // 恢复上游后重试成功
    env.set_provider_base_url(&mock_url).await;
    run_handle(&env, &job).await.expect("恢复后重试应成功");
    assert_eq!(r_i64(&env.doc(doc_id).await, "status"), 3);
    assert!(!scroll_points(&env, MODEL_ID, Some(doc_id)).await.is_empty());

    env.finish().await;
}

#[tokio::test]
async fn concurrent_handle_only_one_runs() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;

    // ── 用例 8：并发处理同一文档，只有持锁者执行 ──
    let (doc_id, _) = insert_note(&env, "第一段内容。\n\n第二段内容。").await;
    env.mock.set_delay_ms(300);
    let job = ingest_job(doc_id, next_job_id());
    insert_job_row(&env, &job).await;
    let ctx1 = env.ctx.clone();
    let job1 = job.clone();
    let base_reqs = env.mock.requests();
    let first = tokio::spawn(async move { pipeline::handle(&ctx1, &job1).await });
    env.mock.wait_requests(base_reqs + 1).await;

    let started = Instant::now();
    run_handle(&env, &job).await.expect("锁忙应返回 Ok");
    assert!(
        started.elapsed() < Duration::from_millis(150),
        "锁忙应快速返回，实际 {:?}",
        started.elapsed()
    );
    first.await.expect("首任务 join").expect("首个任务应成功");

    let chunks = env.doc_chunks(doc_id).await;
    assert!(!chunks.is_empty());
    assert_eq!(r_i64(&env.doc(doc_id).await, "status"), 3);
    assert_eq!(
        scroll_points(&env, MODEL_ID, Some(doc_id)).await.len(),
        chunks.len()
    );
    assert_eq!(env.mock.requests(), 1, "只有持锁者执行一次嵌入批次");
    assert_eq!(env.lock_pttl("doc", doc_id).await, -2, "完成后锁应释放");

    env.finish().await;
}

#[tokio::test]
async fn doc_deleted_during_embedding_cleans_attempt_chunks_and_points() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;

    // ── 用例 9：嵌入阻塞期间删除文档 → 清理本次尝试的分块与点 ──
    let (doc_id, _) = insert_note(&env, "删除竞态测试文档内容。").await;
    env.mock.set_delay_ms(400);
    let job = ingest_job(doc_id, next_job_id());
    insert_job_row(&env, &job).await;
    let ctx1 = env.ctx.clone();
    let base_reqs = env.mock.requests();
    let task = tokio::spawn(async move { pipeline::handle(&ctx1, &job).await });
    env.mock.wait_requests(base_reqs + 1).await;
    assert!(
        !env.doc_chunks(doc_id).await.is_empty(),
        "嵌入前应已写入本次分块"
    );
    assert_eq!(r_i64(&env.doc(doc_id).await, "status"), 2);

    // 模拟管理员删除文档（先删文档行）
    env.ctx
        .db
        .execute(
            "DELETE FROM erik_kb_document WHERE id = ?",
            &[bee_orm::Value::from(doc_id)],
        )
        .await
        .expect("删除文档行");

    task.await
        .expect("任务 join")
        .expect("文档已被删除应安静结束 Ok");
    assert_eq!(
        env.doc_chunks(doc_id).await.len(),
        0,
        "本次尝试插入的分块应被清理"
    );
    assert!(
        scroll_points(&env, MODEL_ID, Some(doc_id)).await.is_empty(),
        "不应残留该文档的 Qdrant 点"
    );
    assert_eq!(env.lock_pttl("doc", doc_id).await, -2, "锁应释放");

    env.finish().await;
}

#[tokio::test]
async fn stale_version_job_is_ignored_and_acked() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;

    // ── 用例 10：旧版本任务晚到，不覆盖新版本结果 ──
    let (doc_id, _) = insert_note(&env, "版本一内容。").await;
    run_handle(&env, &ingest_job(doc_id, next_job_id()))
        .await
        .expect("v1 首次 ingest");
    let stale_job = reindex_job(doc_id, 1, next_job_id());

    rewrite_doc_source(&env, doc_id, "版本二全新内容，用于覆盖旧版本索引结果。").await;
    let v2 = bump_doc_version(&env, doc_id).await;
    assert_eq!(v2, 2);
    run_handle(&env, &reindex_job(doc_id, 2, next_job_id()))
        .await
        .expect("v2 reindex");
    let chunks_v2 = env.doc_chunks(doc_id).await;
    let doc_v2 = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc_v2, "status"), 3);
    assert_eq!(r_i64(&doc_v2, "version"), 2);
    let point_ids_v2: HashSet<i64> = scroll_points(&env, MODEL_ID, Some(doc_id))
        .await
        .iter()
        .filter_map(|p| p["payload"]["chunk_id"].as_i64())
        .collect();
    let reqs_before = env.mock.requests();

    // 旧版本任务经队列投递并执行
    let entry_id = enqueue_job(&env, &stale_job).await;
    let mut consumer =
        QueueConsumer::new(env.ctx.redis.clone(), &env.stream, &env.group, "stale-c")
            .await
            .expect("建消费组");
    let (got_entry, got_job) = consumer
        .read_next(1000)
        .await
        .expect("读旧任务")
        .expect("应有旧任务");
    assert_eq!(got_entry, entry_id);
    pipeline::execute_job(&env.ctx, &mut consumer, &entry_id, &got_job)
        .await
        .expect("旧版本任务应被安静忽略并 ACK");

    let job_row = env.job(stale_job.id).await.expect("kb_job 行");
    assert_eq!(r_i64(&job_row, "status"), 2, "被忽略的旧任务应标记 done");
    assert_eq!(
        env.pending_ids(&env.stream).await.len(),
        0,
        "旧任务消息应已 ACK"
    );

    let doc_after = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc_after, "status"), 3, "新版本状态不应被改写");
    assert_eq!(r_i64(&doc_after, "version"), 2, "版本不应被改写");
    let chunks_after = env.doc_chunks(doc_id).await;
    let ids_after: Vec<i64> = chunks_after.iter().map(|c| r_i64(c, "id")).collect();
    let ids_v2: Vec<i64> = chunks_v2.iter().map(|c| r_i64(c, "id")).collect();
    assert_eq!(ids_after, ids_v2, "新版本分块不应被旧任务替换");
    let point_ids_after: HashSet<i64> = scroll_points(&env, MODEL_ID, Some(doc_id))
        .await
        .iter()
        .filter_map(|p| p["payload"]["chunk_id"].as_i64())
        .collect();
    assert_eq!(point_ids_after, point_ids_v2, "新版本 Qdrant 点不应变化");
    assert_eq!(
        env.mock.requests(),
        reqs_before,
        "旧版本任务不应发起嵌入请求"
    );

    env.finish().await;
}

#[tokio::test]
async fn qa_and_url_sources_ingest() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;

    // QA：不走 parse_cache，单块内容/heading_path 固定格式
    let question = "什么是 Rust？";
    let answer = "一门系统编程语言。";
    let qa_doc = insert_qa(&env, question, answer).await;
    run_handle(&env, &ingest_job(qa_doc, next_job_id()))
        .await
        .expect("QA ingest");
    let qa_chunks = env.doc_chunks(qa_doc).await;
    assert_eq!(qa_chunks.len(), 1);
    let expected = format!("问题：{question}\n答案：{answer}");
    assert_eq!(r_str(&qa_chunks[0], "content"), expected);
    assert_eq!(r_str(&qa_chunks[0], "heading_path"), question);
    assert_eq!(
        r_i64(&qa_chunks[0], "token_count"),
        ai_core::chunk::estimate_tokens(&expected) as i64
    );
    let qa_md5 = md5_hex(format!("{question}\n{answer}").as_bytes());
    assert!(
        env.parse_cache(&qa_md5).await.is_none(),
        "QA 不应写 parse_cache"
    );
    assert_eq!(r_i64(&env.doc(qa_doc).await, "status"), 3);
    assert_eq!(scroll_points(&env, MODEL_ID, Some(qa_doc)).await.len(), 1);
    assert_eq!(env.mock.requests(), 1);

    // URL：复用 parse_cache ready 的 parsed 对象
    let url_doc = insert_url_doc(&env, "# 标题\n\n链接正文内容，直接来自解析产物。", true).await;
    run_handle(&env, &ingest_job(url_doc, next_job_id()))
        .await
        .expect("URL ingest");
    let url_chunks = env.doc_chunks(url_doc).await;
    assert!(!url_chunks.is_empty());
    assert!(
        url_chunks
            .iter()
            .any(|c| r_str(c, "content").contains("链接正文内容"))
    );
    assert_eq!(r_i64(&env.doc(url_doc).await, "status"), 3);
    assert_eq!(
        scroll_points(&env, MODEL_ID, Some(url_doc)).await.len(),
        url_chunks.len()
    );
    let reqs_after_url = env.mock.requests();
    assert!(reqs_after_url > 1);

    // URL：parse_cache 缺失 → Fatal + doc failed 可读原因，不调用嵌入
    let bad_url_doc = insert_url_doc(&env, "没有解析缓存的链接正文。", false).await;
    let err = run_handle(&env, &ingest_job(bad_url_doc, next_job_id()))
        .await
        .expect_err("缺少 parse_cache 应 Fatal");
    let JobError::Fatal(msg) = err else {
        panic!("应返回 Fatal，实际 {err:?}")
    };
    assert!(msg.contains("解析缓存"), "错误应说明解析缓存缺失: {msg}");
    let bad_doc = env.doc(bad_url_doc).await;
    assert_eq!(r_i64(&bad_doc, "status"), 4);
    assert!(r_str(&bad_doc, "error").contains("解析缓存"));
    assert!(env.doc_chunks(bad_url_doc).await.is_empty());
    assert_eq!(env.mock.requests(), reqs_after_url);

    env.finish().await;
}
