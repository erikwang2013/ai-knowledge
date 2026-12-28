//! ai_worker ingest pipeline 附加用例：孤儿对象清扫（brief 用例 15）、ChunkReembed、
//! 嵌入分批与按模型上下文长度截断。

use std::time::{Duration, SystemTime};

use crate::helpers::*;
use ai_worker::pipeline;
use ai_worker::queue::QueueConsumer;
use bee_orm::Value;

#[tokio::test]
async fn sweep_orphans_respects_grace_and_references() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;
    assert_eq!(pipeline::ORPHAN_GRACE_SECS, 86_400);

    let old = SystemTime::now() - Duration::from_secs(2 * 86_400);
    let fresh = SystemTime::now();

    // ── 用例 15：旧且无引用的 raw / parsed / kb 最终资源各 1 个应被删除 ──
    let raw_old = format!("raw/{ORG_ID}/orphan-old.txt");
    let parsed_old = format!("parsed/{ORG_ID}/orphan-old.md");
    let kb_old = "kb/202501/0123456789abcdef0123456789abcdef.pdf".to_string();
    for key in [&raw_old, &parsed_old, &kb_old] {
        env.ctx
            .store
            .put(key, b"orphan")
            .await
            .expect("写入孤儿对象");
        set_mtime(&env.uploads_path(key), old);
    }

    // 保留项：新鲜对象、.part 临时文件、kb 非最终命名、_header 内部文件
    let raw_fresh = format!("raw/{ORG_ID}/fresh.txt");
    env.ctx.store.put(&raw_fresh, b"fresh").await.unwrap();
    set_mtime(&env.uploads_path(&raw_fresh), fresh);
    let kb_part = format!("{kb_old}.part");
    env.ctx.store.put(&kb_part, b"part").await.unwrap();
    set_mtime(&env.uploads_path(&kb_part), old);
    let kb_nonfinal = "kb/202501/not-a-final-resource.txt".to_string();
    env.ctx.store.put(&kb_nonfinal, b"other").await.unwrap();
    set_mtime(&env.uploads_path(&kb_nonfinal), old);
    let header = "_header/old-header-file".to_string();
    env.ctx.store.put(&header, b"hdr").await.unwrap();
    set_mtime(&env.uploads_path(&header), old);

    // 保留项：被 kb_document / parse_cache 引用的旧对象
    let raw_ref = format!("raw/{ORG_ID}/referenced.txt");
    env.ctx.store.put(&raw_ref, b"ref").await.unwrap();
    set_mtime(&env.uploads_path(&raw_ref), old);
    let kb_ref = "kb/202501/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.pdf".to_string();
    env.ctx.store.put(&kb_ref, b"ref").await.unwrap();
    set_mtime(&env.uploads_path(&kb_ref), old);
    let parsed_ref = format!("parsed/{ORG_ID}/referenced.md");
    env.ctx.store.put(&parsed_ref, b"# ref").await.unwrap();
    set_mtime(&env.uploads_path(&parsed_ref), old);

    let doc_ref_raw = ai_store::snowflake::next_id().unwrap();
    insert_doc(
        &env,
        doc_ref_raw,
        "ref-note",
        "note",
        &raw_ref,
        "",
        "11111111111111111111111111111111",
        "text/plain",
        3,
    )
    .await;
    let doc_ref_kb = ai_store::snowflake::next_id().unwrap();
    insert_doc(
        &env,
        doc_ref_kb,
        "ref-kb.pdf",
        "file",
        &kb_ref,
        "",
        "22222222222222222222222222222222",
        "application/pdf",
        3,
    )
    .await;
    insert_parse_cache(&env, "33333333333333333333333333333333", &parsed_ref, 1).await;

    let deleted = pipeline::sweep_orphans_with_grace(&env.ctx, 60)
        .await
        .expect("孤儿清扫");
    assert_eq!(deleted, 3, "只应删除 3 个旧且无引用的最终对象");
    for key in [&raw_old, &parsed_old, &kb_old] {
        assert!(!env.uploads_path(key).exists(), "应删除 {key}");
    }
    for key in [
        &raw_fresh,
        &kb_part,
        &kb_nonfinal,
        &header,
        &raw_ref,
        &kb_ref,
        &parsed_ref,
    ] {
        assert!(env.uploads_path(key).exists(), "应保留 {key}");
    }
    assert_eq!(
        r_i64(&env.doc(doc_ref_raw).await, "status"),
        0,
        "引用文档不应受影响"
    );
    let again = pipeline::sweep_orphans_with_grace(&env.ctx, 60)
        .await
        .expect("再次清扫");
    assert_eq!(again, 0, "重复清扫应返回 0");

    env.finish().await;
}

#[tokio::test]
async fn chunk_reembed_updates_payload_and_guards_version() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;

    let (doc_id, _) = insert_note(&env, "分块重嵌入测试内容，包含足够文字构成一个完整分块。").await;
    run_handle(&env, &ingest_job(doc_id, next_job_id()))
        .await
        .expect("ingest");
    let chunks = env.doc_chunks(doc_id).await;
    assert_eq!(chunks.len(), 1);
    let chunk_id = r_i64(&chunks[0], "id");
    let content_hash = r_str(&chunks[0], "content_hash").to_string();
    let orig_tokens = r_i64(&chunks[0], "token_count");
    assert_eq!(env.mock.requests(), 1);

    // 关闭分块并清 emb 缓存 → 重嵌入必须真正请求 mock
    env.ctx
        .db
        .execute(
            "UPDATE erik_kb_chunk SET enabled = 0 WHERE id = ?",
            &[Value::from(chunk_id)],
        )
        .await
        .unwrap();
    let mut rconn = env.ctx.redis.clone();
    let cache_key = format!("{}emb:{MODEL_ID}:0:{content_hash}", env.prefix);
    let _: i64 = redis::cmd("DEL")
        .arg(&cache_key)
        .query_async(&mut rconn)
        .await
        .unwrap();

    let job1 = chunk_reembed_job(chunk_id, next_job_id());
    let entry1 = enqueue_job(&env, &job1).await;
    let mut c1 = QueueConsumer::new(env.ctx.redis.clone(), &env.stream, &env.group, "reemb-c1")
        .await
        .expect("建消费组");
    let (got_entry1, got1) = c1
        .read_next(1000)
        .await
        .expect("读重嵌入")
        .expect("重嵌入消息");
    assert_eq!(got_entry1, entry1);
    pipeline::execute_job(&env.ctx, &mut c1, &entry1, &got1)
        .await
        .expect("ChunkReembed 应成功");
    assert_eq!(r_i64(&env.job(job1.id).await.unwrap(), "status"), 2);
    assert!(env.pending_ids(&env.stream).await.is_empty());
    assert_eq!(env.mock.requests(), 2, "清缓存后应重新请求嵌入");
    let points = scroll_points(&env, MODEL_ID, Some(doc_id)).await;
    let point = points
        .iter()
        .find(|p| p["id"].as_i64() == Some(chunk_id))
        .expect("分块点应存在");
    assert_eq!(
        point["payload"]["enabled"], false,
        "payload.enabled 应同步为 0"
    );
    assert_eq!(point["payload"]["org_id"], ORG_ID);
    assert_eq!(point["payload"]["kb_id"], KB_ID);
    assert_eq!(point["payload"]["doc_id"], doc_id);
    assert_eq!(point["payload"]["chunk_id"], chunk_id);
    assert_eq!(
        point["payload"]["content_hash"].as_str(),
        Some(content_hash.as_str())
    );
    let logs = env
        .ctx
        .db
        .query(
            "SELECT * FROM erik_usage_log WHERE org_id = ? AND kind = 'embedding' AND ref_id = ?",
            &[Value::from(ORG_ID), Value::from(chunk_id)],
        )
        .await
        .expect("查 usage_log");
    assert_eq!(logs.len(), 1);
    assert_eq!(r_i64(&logs[0], "prompt_tokens"), orig_tokens);
    assert_eq!(r_i64(&logs[0], "completion_tokens"), 0);
    assert_eq!(r_i64(&logs[0], "model_id"), MODEL_ID);
    assert_eq!(r_i64(&logs[0], "user_id"), USER_ID);

    // 守卫：处理期间 doc.version 变化 → 跳过回写，kb_job 仍标记 done
    env.ctx
        .db
        .execute(
            "UPDATE erik_kb_chunk SET enabled = 1 WHERE id = ?",
            &[Value::from(chunk_id)],
        )
        .await
        .unwrap();
    let _: i64 = redis::cmd("DEL")
        .arg(&cache_key)
        .query_async(&mut rconn)
        .await
        .unwrap();
    env.mock.set_delay_ms(300);
    let job2 = chunk_reembed_job(chunk_id, next_job_id());
    let entry2 = enqueue_job(&env, &job2).await;
    let mut c2 = QueueConsumer::new(env.ctx.redis.clone(), &env.stream, &env.group, "reemb-c2")
        .await
        .expect("建消费组2");
    let (got_entry2, got2) = c2
        .read_next(1000)
        .await
        .expect("读重嵌入2")
        .expect("重嵌入消息2");
    assert_eq!(got_entry2, entry2);
    let ctx2 = env.ctx.clone();
    let e2 = entry2.clone();
    let base_reqs = env.mock.requests();
    let task = tokio::spawn(async move { pipeline::execute_job(&ctx2, &mut c2, &e2, &got2).await });
    env.mock.wait_requests(base_reqs + 1).await;
    env.ctx
        .db
        .execute(
            "UPDATE erik_kb_document SET version = version + 1 WHERE id = ?",
            &[Value::from(doc_id)],
        )
        .await
        .unwrap();
    task.await.expect("join").expect("版本变化应安静跳过并 Ok");
    assert_eq!(
        r_i64(&env.job(job2.id).await.unwrap(), "status"),
        2,
        "守卫跳过应标记 done"
    );
    assert_eq!(env.mock.requests(), 3);
    let point_after = scroll_points(&env, MODEL_ID, Some(doc_id))
        .await
        .into_iter()
        .find(|p| p["id"].as_i64() == Some(chunk_id))
        .expect("分块点仍在");
    assert_eq!(
        point_after["payload"]["enabled"], false,
        "版本变化后不应回写 enabled=true"
    );
    let doc = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc, "version"), 2);
    assert_eq!(r_i64(&doc, "status"), 3);
    let log_count = env
        .ctx
        .db
        .query(
            "SELECT id FROM erik_usage_log WHERE org_id = ? AND kind = 'embedding' AND ref_id = ?",
            &[Value::from(ORG_ID), Value::from(chunk_id)],
        )
        .await
        .unwrap()
        .len();
    assert_eq!(log_count, 1, "版本变化跳过回写不应记用量");
    assert!(env.pending_ids(&env.stream).await.is_empty());

    env.finish().await;
}

#[tokio::test]
async fn embedding_batches_and_truncates_to_context_length() {
    let Some(_) = require_env() else { return };
    let _g = LOCK.lock().await;
    let env = TestEnv::setup().await;

    // 上下文长度 5：40 个分块全部超出，需要截断后再嵌入；按 32 条分批 → [32, 8]
    env.set_model_context_length(MODEL_ID, 5).await;
    env.ctx
        .db
        .execute(
            "UPDATE erik_knowledge_base SET chunk_config = ? WHERE id = ?",
            &[
                Value::from(r#"{"target_tokens":20,"overlap_tokens":0,"min_tokens":5,"max_tokens":40,"strategy":"structural"}"#),
                Value::from(KB_ID),
            ],
        )
        .await
        .unwrap();
    let text: String = (0..40)
        .map(|n| format!("这是第{n:02}段用于测试截断的长段落内容需要超过五个token。"))
        .collect::<Vec<_>>()
        .join("\n\n");
    let (doc_id, _) = insert_note(&env, &text).await;
    run_handle(&env, &ingest_job(doc_id, next_job_id()))
        .await
        .expect("ingest");

    let doc = env.doc(doc_id).await;
    assert_eq!(r_i64(&doc, "status"), 3);
    assert_eq!(r_i64(&doc, "chunk_count"), 40, "应得到 40 个分块");
    let chunks = env.doc_chunks(doc_id).await;
    assert_eq!(chunks.len(), 40);
    let mut orig_tokens_total = 0i64;
    for c in &chunks {
        let content = r_str(c, "content");
        let est = ai_core::chunk::estimate_tokens(content) as i64;
        assert_eq!(r_i64(c, "token_count"), est);
        assert!(est > 5, "原文分块应超上下文长度 5，实际 {est}");
        assert_eq!(r_str(c, "content_hash"), md5_hex(content.as_bytes()));
        orig_tokens_total += est;
    }
    assert_eq!(r_i64(&doc, "token_count"), orig_tokens_total);

    assert_eq!(env.mock.batches(), vec![32, 8], "嵌入应按 32 条分批");
    let inputs = env.mock.inputs();
    assert_eq!(inputs.len(), 40);
    let mut truncated_total = 0i64;
    for input in &inputs {
        let est = ai_core::chunk::estimate_tokens(input) as i64;
        assert!(
            est <= 5 && est > 0,
            "截断后输入 token 应 <=5 且非空，实际 {est}: {input:?}"
        );
        truncated_total += est;
    }
    assert_eq!(scroll_points(&env, MODEL_ID, Some(doc_id)).await.len(), 40);

    let logs = env
        .ctx
        .db
        .query(
            "SELECT * FROM erik_usage_log WHERE org_id = ? AND kind = 'embedding' AND ref_id = ?",
            &[Value::from(ORG_ID), Value::from(doc_id)],
        )
        .await
        .expect("查 usage_log");
    assert_eq!(logs.len(), 1);
    assert_eq!(
        r_i64(&logs[0], "prompt_tokens"),
        truncated_total,
        "usage 应记录截断后的估算 token 之和"
    );
    assert_eq!(r_i64(&logs[0], "completion_tokens"), 0);
    assert!(
        truncated_total < orig_tokens_total,
        "截断后 token 应小于原文总量"
    );

    env.finish().await;
}
