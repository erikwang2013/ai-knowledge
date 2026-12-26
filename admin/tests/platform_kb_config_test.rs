//! 平台 KB 配置变更（M2-10 用例 8/9c）：预览 409、确认重建、模型切换 / chunk_config 校验、
//! KB reindex 与旧 Qdrant collection 点位清理。
mod common;
mod platform_kb_common;

use platform_kb_common::*;
use reqwest::Method;
use serde_json::{Value, json};

#[tokio::test]
async fn kb_config_preview_confirm_and_reindex() {
    let Some((env, server, base)) = setup().await else {
        return;
    };
    let Env {
        c,
        pool,
        mut rconn,
        qurl,
        q,
        tok_a,
        tok_b,
        org_a,
        org_a_num,
        emb1_id,
        emb2_id,
        chat_id,
        ..
    } = env;
    let missing_model = enc_id(999_999_999u64);
    invite_member(&c, &base, &tok_a, &org_a, &tok_b).await;

    // 8/9c. 配置变更：构造 ready 文档 + 分块 + Qdrant 点（目标 KB 与另一 KB）
    let (kb_cfg, kb_cfg_num) = create_kb(&c, &base, &tok_a, &org_a, "配置库", &emb1_id).await;
    let (_kb_a, kb_a_num) = create_kb(&c, &base, &tok_a, &org_a, "默认库", &emb1_id).await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_cfg}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": "配置库文档内容"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let d_cfg = dec_id(v["data"]["id"].as_str().unwrap());
    sqlx::query(
        "UPDATE erik_kb_document SET status = 3, chunk_count = 2, token_count = 10 WHERE id = ?",
    )
    .bind(d_cfg)
    .execute(&pool)
    .await
    .unwrap();
    insert_chunk(&pool, org_a_num, kb_cfg_num, d_cfg, 0, "cfg-h1").await;
    insert_chunk(&pool, org_a_num, kb_cfg_num, d_cfg, 1, "cfg-h2").await;
    put_point(&q, EMB1, org_a_num, kb_cfg_num, d_cfg, new_row_id()).await;
    put_point(&q, EMB1, org_a_num, kb_a_num, new_row_id(), new_row_id()).await;
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_cfg_num).await,
        1
    );

    // 无变化 PUT → 200 不触发重建
    let jobs_before = total_jobs(&pool).await;
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_a),
        Some(json!({"chunk_config": {"target_tokens": 500}})),
    )
    .await;
    assert_eq!(s, 200, "无变化应 200: {v}");
    assert_eq!(v["data"]["queued"], 0);
    assert_eq!(total_jobs(&pool).await, jobs_before);
    assert_eq!(doc_state(&pool, d_cfg).await, (3, 1, String::new()));

    // chunk_config 变更（confirm_reindex=true）→ ready 文档 version+1/pending + Reindex 任务
    let xlen_before = xlen(&mut rconn).await;
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_a),
        Some(json!({"chunk_config": {"target_tokens": 300}, "confirm_reindex": true})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["queued"], 1, "{v}");
    assert_eq!(doc_state(&pool, d_cfg).await, (0, 2, String::new()));
    let (js, jkey, jpayload, jentry) = latest_job(&pool, d_cfg, "reindex").await;
    assert_eq!(js, 0);
    assert_eq!(jkey, format!("doc:{d_cfg}:v2"));
    assert_eq!(
        serde_json::from_str::<Value>(&jpayload).unwrap(),
        json!({"doc_id": d_cfg, "version": 2})
    );
    assert!(xmember(&mut rconn, &jentry.expect("cfg reindex entry")).await);
    assert_eq!(xlen(&mut rconn).await, xlen_before + 1);
    let (_, cfg_str): (i64, String) = sqlx::query_as(
        "SELECT embedding_model_id, chunk_config FROM erik_knowledge_base WHERE id = ?",
    )
    .bind(kb_cfg_num)
    .fetch_one(&pool)
    .await
    .unwrap();
    let cfg_json: Value = serde_json::from_str(&cfg_str).unwrap();
    assert_eq!(cfg_json["target_tokens"], 300);
    assert_eq!(cfg_json["min_tokens"], 100);
    assert_eq!(cfg_json["max_tokens"], 1000);
    assert_eq!(cfg_json["overlap_tokens"], 50);

    // KB reindex：重置 ready 后 queued=1，version+1
    sqlx::query("UPDATE erik_kb_document SET status = 3 WHERE id = ?")
        .bind(d_cfg)
        .execute(&pool)
        .await
        .unwrap();
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_cfg}/reindex")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["queued"], 1, "{v}");
    assert_eq!(doc_state(&pool, d_cfg).await, (0, 3, String::new()));
    let (js, jkey, jpayload, _) = latest_job(&pool, d_cfg, "reindex").await;
    assert_eq!(js, 0);
    assert_eq!(jkey, format!("doc:{d_cfg}:v3"));
    assert_eq!(
        serde_json::from_str::<Value>(&jpayload).unwrap(),
        json!({"doc_id": d_cfg, "version": 3})
    );

    // 非法嵌入模型 / 成员无权限 → 400 / 403
    for bad in [chat_id.as_str(), missing_model.as_str()] {
        let (s, v) = call(
            &c,
            Method::PUT,
            &api(&base, &format!("/kbs/{kb_cfg}/config")),
            Some(&tok_a),
            Some(json!({"embedding_model_id": bad, "confirm_reindex": true})),
        )
        .await;
        assert_eq!(s, 400, "{v}");
        assert_eq!(v["err"], "kb.embedding_model_invalid", "{v}");
    }
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_b),
        Some(json!({"chunk_config": {"target_tokens": 310}, "confirm_reindex": true})),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied", "{v}");

    // 9c. 未确认变更 → 409 kb.reindex_confirm_required，带预览且不改任何数据/队列/Qdrant
    sqlx::query("UPDATE erik_kb_document SET status = 3 WHERE id = ?")
        .bind(d_cfg)
        .execute(&pool)
        .await
        .unwrap();
    let kb_row_before: (i64, String) = sqlx::query_as(
        "SELECT embedding_model_id, chunk_config FROM erik_knowledge_base WHERE id = ?",
    )
    .bind(kb_cfg_num)
    .fetch_one(&pool)
    .await
    .unwrap();
    let jobs_before = total_jobs(&pool).await;
    let xlen_before = xlen(&mut rconn).await;
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_a),
        Some(json!({"embedding_model_id": emb2_id})),
    )
    .await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["err"], "kb.reindex_confirm_required", "{v}");
    assert_eq!(v["data"]["ready_docs"], 1, "{v}");
    assert_eq!(v["data"]["total_chunks"], 2, "{v}");
    assert_eq!(v["data"]["embedding_model_changed"], true);
    assert_eq!(v["data"]["chunk_config_changed"], false);
    assert_eq!(
        sqlx::query_as::<_, (i64, String)>(
            "SELECT embedding_model_id, chunk_config FROM erik_knowledge_base WHERE id = ?"
        )
        .bind(kb_cfg_num)
        .fetch_one(&pool)
        .await
        .unwrap(),
        kb_row_before
    );
    assert_eq!(doc_state(&pool, d_cfg).await, (3, 3, String::new()));
    assert_eq!(total_jobs(&pool).await, jobs_before);
    assert_eq!(xlen(&mut rconn).await, xlen_before);
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_cfg_num).await,
        1
    );

    // chunk_config 预览与非法值 400
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_a),
        Some(json!({"chunk_config": {"target_tokens": 350}})),
    )
    .await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["err"], "kb.reindex_confirm_required", "{v}");
    assert_eq!(v["data"]["embedding_model_changed"], false);
    assert_eq!(v["data"]["chunk_config_changed"], true);
    assert_eq!(v["data"]["ready_docs"], 1);
    assert_eq!(v["data"]["total_chunks"], 2);
    for bad in [
        json!({"overlap_tokens": 300}),
        json!({"min_tokens": 900}),
        json!({"max_tokens": 200}),
        json!({"strategy": "bad"}),
    ] {
        let (s, v) = call(
            &c,
            Method::PUT,
            &api(&base, &format!("/kbs/{kb_cfg}/config")),
            Some(&tok_a),
            Some(json!({"chunk_config": bad, "confirm_reindex": true})),
        )
        .await;
        assert_eq!(s, 400, "非法 chunk_config {bad}: {v}");
        assert_eq!(v["err"], "kb.invalid_chunk_config", "{v}");
    }
    assert_eq!(
        sqlx::query_as::<_, (i64, String)>(
            "SELECT embedding_model_id, chunk_config FROM erik_knowledge_base WHERE id = ?"
        )
        .bind(kb_cfg_num)
        .fetch_one(&pool)
        .await
        .unwrap(),
        kb_row_before
    );
    assert_eq!(total_jobs(&pool).await, jobs_before);

    // 更新名称/描述：空名称 400 kb.invalid_chunk_config；合法更新 200
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}")),
        Some(&tok_a),
        Some(json!({"name": "   "})),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "kb.invalid_chunk_config", "{v}");
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}")),
        Some(&tok_a),
        Some(json!({"name": "配置库改", "description": "新描述"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["name"], "配置库改");
    assert_eq!(v["data"]["description"], "新描述");
    assert_eq!(
        sqlx::query_as::<_, (String, String)>(
            "SELECT name, description FROM erik_knowledge_base WHERE id = ?"
        )
        .bind(kb_cfg_num)
        .fetch_one(&pool)
        .await
        .unwrap(),
        ("配置库改".to_string(), "新描述".to_string())
    );

    // 确认换嵌入模型：旧 collection 该 KB 点清空、其他 KB 点保留
    let (s, v) = call(
        &c,
        Method::PUT,
        &api(&base, &format!("/kbs/{kb_cfg}/config")),
        Some(&tok_a),
        Some(json!({"embedding_model_id": emb2_id, "confirm_reindex": true})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["queued"], 1, "{v}");
    assert_eq!(doc_state(&pool, d_cfg).await, (0, 4, String::new()));
    let (model_db, _): (i64, String) = sqlx::query_as(
        "SELECT embedding_model_id, chunk_config FROM erik_knowledge_base WHERE id = ?",
    )
    .bind(kb_cfg_num)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(model_db, EMB2);
    let (js, jkey, jpayload, _) = latest_job(&pool, d_cfg, "reindex").await;
    assert_eq!(js, 0);
    assert_eq!(jkey, format!("doc:{d_cfg}:v4"));
    assert_eq!(
        serde_json::from_str::<Value>(&jpayload).unwrap(),
        json!({"doc_id": d_cfg, "version": 4})
    );
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_cfg_num).await,
        0,
        "旧 collection 该 KB 点应清空"
    );
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_a_num).await,
        1,
        "其他 KB 点应保留"
    );

    drop(server);
    finish(&c, &qurl, &mut rconn).await;
}
