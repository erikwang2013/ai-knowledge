// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! 入队失败补偿（M2-10 用例 9e + M2-9 enqueue 覆盖）：Redis 不可达 → 500，文档 failed，
//! kb_job failed，对象保留且被 kb_document 引用；正常服务 retry 恢复并清旧失败任务。
mod common;
mod platform_kb_common;

use platform_kb_common::*;
use reqwest::Method;
use serde_json::json;

#[tokio::test]
async fn kb_enqueue_failure_compensation_and_retry_recovery() {
    let Some((env, server, base)) = setup().await else { return };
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
    assert!(v["err"].as_str().is_some_and(|e| !e.is_empty()), "错误信封应有 err: {v}");
    assert!(v["msg"].as_str().is_some_and(|m| !m.is_empty()), "{v}");
    let (doc_br, st_br, err_br): (i64, i8, String) = sqlx::query_as(
        "SELECT id, status, error FROM kb_document WHERE kb_id = ? AND content_md5 = ?",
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
        "SELECT status, error FROM kb_job WHERE ref_id = ? ORDER BY id DESC LIMIT 1",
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
        "SELECT id, status, error FROM kb_document WHERE kb_id = ? AND content_md5 = ?",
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
        "SELECT status, error FROM kb_job WHERE ref_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(doc_qbr)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(jqbr_status, 3);
    assert!(!jqbr_err.is_empty());
    drop(s_br);

    // 正常服务上 retry 恢复：清旧失败任务、重新入队、stream 有条目
    for doc_id in [doc_br, doc_qbr] {
        let h_id = enc_id(doc_id as u64);
        let (s, v) = call(&c, Method::POST, &api(&base, &format!("/documents/{h_id}/retry")), Some(&tok_a), None).await;
        assert_eq!(s, 200, "retry {h_id}: {v}");
        assert_eq!(doc_state(&pool, doc_id).await, (0, 1, String::new()));
        assert_eq!(
            db_count(&pool, "SELECT COUNT(*) FROM kb_job WHERE ref_id = ? AND status = 3", &[doc_id]).await,
            0,
            "旧失败 kb_job 应清除"
        );
        let (js, jkind, jkey, jentry): (i8, String, String, Option<String>) = sqlx::query_as(
            "SELECT status, kind, idempotency_key, stream_entry_id FROM kb_job WHERE ref_id = ? ORDER BY id DESC LIMIT 1",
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

    drop(server);
    finish(&c, &qurl, &mut rconn).await;
}
