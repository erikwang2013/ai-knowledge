//! 入队失败补偿（M2-10 用例 9e + M2-9 enqueue 覆盖）：Redis 不可达 → 500，文档 failed，
//! kb_job failed，对象保留且被 kb_document 引用；正常服务 retry 恢复并清旧失败任务。
mod common;
mod platform_kb_common;

use platform_kb_common::*;
use reqwest::Method;
use serde_json::json;

#[tokio::test]
async fn kb_enqueue_failure_compensation_and_retry_recovery() {
    let Some((env, server, base)) = setup().await else {
        return;
    };
    let Env {
        c,
        pool,
        mut rconn,
        qurl,
        tok_a,
        org_a,
        org_a_num,
        emb1_id,
        ..
    } = env;
    let (kb_a, kb_a_num) = create_kb(&c, &base, &tok_a, &org_a, "默认库", &emb1_id).await;

    // 9e. 入队失败补偿：Redis 不可达 → 500，文档 failed，kb_job failed，对象仍被引用；retry 恢复
    let (s_br, base_br) = common::start_server_conf(|conf| {
        patch_qdrant(conf, &qurl).replace("redis://127.0.0.1:6379/15", "redis://127.0.0.1:1/0")
    })
    .await;
    let content_br = "坏Redis笔记内容";
    let md5_br = md5_hex(content_br);
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base_br, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": content_br})),
    )
    .await;
    assert_eq!(s, 500, "{v}");
    assert!(
        v["err"].as_str().is_some_and(|e| !e.is_empty()),
        "错误信封应有 err: {v}"
    );
    assert!(v["msg"].as_str().is_some_and(|m| !m.is_empty()), "{v}");
    let (doc_br, st_br, err_br): (i64, i8, String) = sqlx::query_as(
        "SELECT id, status, error FROM erik_kb_document WHERE kb_id = ? AND content_md5 = ?",
    )
    .bind(kb_a_num)
    .bind(&md5_br)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(st_br, 4, "文档应置 failed");
    assert!(!err_br.is_empty(), "文档 error 应非空");
    let key_br = format!("raw/{org_a_num}/{md5_br}.txt");
    assert!(object_path(&key_br).exists(), "对象应保留（被文档引用）");
    assert!(
        source_key_refs(&pool, org_a_num, &key_br).await >= 1,
        "对象必须被 kb_document 引用"
    );
    let (jbr_status, jbr_err): (i8, String) = sqlx::query_as(
        "SELECT status, error FROM erik_kb_job WHERE ref_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(doc_br)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(jbr_status, 3, "kb_job 应置 failed");
    assert!(!jbr_err.is_empty());
    // QA 同样补偿
    let q_br = "坏Redis问题?";
    let a_br = "坏Redis回答";
    let md5_qbr = md5_hex(&format!("{q_br}\n{a_br}"));
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base_br, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "qa", "question": q_br, "answer": a_br})),
    )
    .await;
    assert_eq!(s, 500, "{v}");
    assert!(v["err"].as_str().is_some_and(|e| !e.is_empty()), "{v}");
    let (doc_qbr, st_qbr, err_qbr): (i64, i8, String) = sqlx::query_as(
        "SELECT id, status, error FROM erik_kb_document WHERE kb_id = ? AND content_md5 = ?",
    )
    .bind(kb_a_num)
    .bind(&md5_qbr)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(st_qbr, 4);
    assert!(!err_qbr.is_empty());
    let key_qbr = format!("raw/{org_a_num}/{md5_qbr}.json");
    assert!(object_path(&key_qbr).exists(), "QA 对象应保留");
    let (jqbr_status, jqbr_err): (i8, String) = sqlx::query_as(
        "SELECT status, error FROM erik_kb_job WHERE ref_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(doc_qbr)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(jqbr_status, 3);
    assert!(!jqbr_err.is_empty());

    // 正常服务上 retry 恢复：清旧失败任务、重新入队、stream 有条目
    for doc_id in [doc_br, doc_qbr] {
        let h_id = enc_id(doc_id as u64);
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, &format!("/documents/{h_id}/retry")),
            Some(&tok_a),
            None,
        )
        .await;
        assert_eq!(s, 200, "retry {h_id}: {v}");
        assert_eq!(doc_state(&pool, doc_id).await, (0, 1, String::new()));
        assert_eq!(
            db_count(
                &pool,
                "SELECT COUNT(*) FROM erik_kb_job WHERE ref_id = ? AND status = 3",
                &[doc_id]
            )
            .await,
            0,
            "旧失败 kb_job 应清除"
        );
        let (js, jkind, jkey, jentry): (i8, String, String, Option<String>) = sqlx::query_as(
            "SELECT status, kind, idempotency_key, stream_entry_id FROM erik_kb_job WHERE ref_id = ? ORDER BY id DESC LIMIT 1",
        )
        .bind(doc_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(js, 0);
        assert_eq!(jkind, "ingest");
        assert_eq!(jkey, format!("doc:{doc_id}:v1"));
        assert!(xmember(&mut rconn, &jentry.expect("retry entry")).await);
    }

    // ── 分块新增：入队失败回滚行并返回 500 ──
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": "分块入队失败测试文档"})),
    )
    .await;
    assert_eq!(s, 200, "提交分块测试文档: {v}");
    let chunk_doc = dec_id(v["data"]["id"].as_str().unwrap());
    sqlx::query("UPDATE erik_kb_document SET status = 3 WHERE id = ?")
        .bind(chunk_doc)
        .execute(&pool)
        .await
        .unwrap();
    let chunks_br = api(
        &base_br,
        &format!("/documents/{}/chunks", enc_id(chunk_doc as u64)),
    );
    let (s, v) = call(
        &c,
        Method::POST,
        &chunks_br,
        Some(&tok_a),
        Some(json!({"content": "坏Redis新增分块"})),
    )
    .await;
    assert_eq!(s, 500, "新增分块入队失败应 500: {v}");
    assert!(v["err"].as_str().is_some_and(|e| !e.is_empty()), "{v}");
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_chunk WHERE doc_id = ?",
            &[chunk_doc]
        )
        .await,
        0,
        "入队失败应回滚刚插入的分块行"
    );

    // ── 分块编辑：入队失败 CAS 回滚旧内容/哈希/词数/时间并返回 500 ──
    let chunks_ok = api(
        &base,
        &format!("/documents/{}/chunks", enc_id(chunk_doc as u64)),
    );
    let (s, v) = call(
        &c,
        Method::POST,
        &chunks_ok,
        Some(&tok_a),
        Some(json!({"content": "原始分块内容"})),
    )
    .await;
    assert_eq!(s, 200, "正常新增分块: {v}");
    let chunk_id = dec_id(v["data"]["id"].as_str().unwrap());
    let old_hash = md5_hex("原始分块内容");
    let (old_content, old_hash_db, old_tokens, old_updated_at): (
        String,
        String,
        i32,
        chrono::NaiveDateTime,
    ) = sqlx::query_as(
        "SELECT content, content_hash, token_count, updated_at FROM erik_kb_chunk WHERE id = ?",
    )
    .bind(chunk_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(old_content, "原始分块内容");
    assert_eq!(old_hash_db, old_hash);
    let chunk_br = api(&base_br, &format!("/chunks/{}", enc_id(chunk_id as u64)));
    let (s, v) = call(
        &c,
        Method::PUT,
        &chunk_br,
        Some(&tok_a),
        Some(json!({"content": "修改后的分块内容", "expected_content_hash": old_hash})),
    )
    .await;
    assert_eq!(s, 500, "编辑分块入队失败应 500: {v}");
    assert!(v["err"].as_str().is_some_and(|e| !e.is_empty()), "{v}");
    let (content_after, hash_after, tokens_after, updated_after): (
        String,
        String,
        i32,
        chrono::NaiveDateTime,
    ) = sqlx::query_as(
        "SELECT content, content_hash, token_count, updated_at FROM erik_kb_chunk WHERE id = ?",
    )
    .bind(chunk_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(content_after, old_content, "入队失败应回滚旧内容");
    assert_eq!(hash_after, old_hash_db, "入队失败应回滚旧哈希");
    assert_eq!(tokens_after, old_tokens, "入队失败应回滚旧词数");
    assert_eq!(updated_after, old_updated_at, "入队失败应回滚 updated_at");
    // 回滚后旧 expected_content_hash 仍可正常编辑成功
    let chunk_ok = api(&base, &format!("/chunks/{}", enc_id(chunk_id as u64)));
    let (s, v) = call(
        &c,
        Method::PUT,
        &chunk_ok,
        Some(&tok_a),
        Some(json!({"content": "修改后的分块内容", "expected_content_hash": old_hash})),
    )
    .await;
    assert_eq!(s, 200, "回滚后旧 expected hash 重试编辑应成功: {v}");
    assert_eq!(v["data"]["content"], "修改后的分块内容");

    // ── KB 重建：入队失败把 ready 文档按版本守卫置 failed（可 retry 恢复） ──
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base_br, &format!("/kbs/{kb_a}/reindex")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "reindex 接口入队失败仍应响应: {v}");
    assert_eq!(v["data"]["queued"], 0, "入队失败 queued 应为 0: {v}");
    let (st_reidx, ver_reidx, err_reidx) = doc_state(&pool, chunk_doc).await;
    assert_eq!(st_reidx, 4, "入队失败文档应置 failed");
    assert_eq!(ver_reidx, 2, "版本应已 +1");
    assert_eq!(err_reidx, "任务入队失败");
    let (js, jkey, _jpayload, jentry) = latest_job(&pool, chunk_doc, "reindex").await;
    assert_eq!(js, 3, "kb_job 应 failed");
    assert_eq!(jkey, format!("doc:{chunk_doc}:v2"));
    assert!(
        jentry.is_none(),
        "入队失败不应回写 stream_entry_id: {jentry:?}"
    );
    // 正常服务 retry 恢复：清旧失败任务，按最新 reindex kind 重新入队
    let (s, v) = call(
        &c,
        Method::POST,
        &api(
            &base,
            &format!("/documents/{}/retry", enc_id(chunk_doc as u64)),
        ),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "retry 恢复: {v}");
    assert_eq!(doc_state(&pool, chunk_doc).await, (0, 2, String::new()));
    let (js, jkey, _jpayload, jentry) = latest_job(&pool, chunk_doc, "reindex").await;
    assert_eq!(js, 0, "retry 后 reindex 任务应 queued");
    assert_eq!(jkey, format!("doc:{chunk_doc}:v2"));
    assert!(xmember(&mut rconn, &jentry.expect("retry reindex entry")).await);

    drop(s_br);
    drop(server);
    finish(&c, &qurl, &mut rconn).await;
}
