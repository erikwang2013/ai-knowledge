//! 平台知识库 / 文档 / QA / 笔记 API（M2-10）：模型列表、KB CRUD、ACL、提交、去重、retry、reindex。
//! 需要 MySQL（`BEE_ADMIN_DB_DSN`，*_test 库）+ Redis（`AK_TEST_REDIS_URL`）+ Qdrant，缺一跳过。
mod common;
mod platform_kb_common;

use platform_kb_common::*;
use reqwest::Method;
use serde_json::{Value, json};

#[tokio::test]
async fn kb_crud_acl_submit_retry_reindex() {
    let Some((env, server, base)) = setup().await else {
        return;
    };
    let Env {
        c,
        pool,
        mut rconn,
        qurl,
        tok_a,
        tok_b,
        org_a,
        org_a_num,
        emb1_id,
        emb2_id,
        chat_id,
        emb_off_id,
        ..
    } = env;

    // 1. /models + 创建 KB + 列表/详情
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&base, &format!("/models?org_id={org_a}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let models = v["data"].as_array().unwrap();
    assert_eq!(models.len(), 3, "enabled=1 模型应 3 个: {v}");
    assert!(models.iter().any(|m| m["id"] == emb1_id.as_str()
        && m["model_name"] == "emb-1"
        && m["kind"] == "embedding"
        && m["dimension"] == 4
        && m["is_default"] == 1));
    assert!(
        models
            .iter()
            .any(|m| m["id"] == emb2_id.as_str() && m["kind"] == "embedding")
    );
    assert!(
        !models.iter().any(|m| m["id"] == emb_off_id.as_str()),
        "disabled 不应返回"
    );

    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, "/kbs"),
        Some(&tok_a),
        Some(json!({"org_id": org_a, "name": "默认库", "description": "测试知识库", "embedding_model_id": emb1_id})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let kb_a = v["data"]["id"].as_str().unwrap().to_string();
    let kb_a_num = dec_id(&kb_a);
    assert_eq!(v["data"]["org_id"], org_a.as_str());
    assert_eq!(v["data"]["name"], "默认库");
    assert_eq!(v["data"]["description"], "测试知识库");
    assert_eq!(v["data"]["embedding_model_id"], emb1_id.as_str());
    assert_eq!(v["data"]["chunk_config"]["target_tokens"], 500);
    assert_eq!(v["data"]["chunk_config"]["overlap_tokens"], 50);
    assert_eq!(v["data"]["chunk_config"]["min_tokens"], 100);
    assert_eq!(v["data"]["chunk_config"]["max_tokens"], 1000);
    assert_eq!(v["data"]["chunk_config"]["strategy"], "structural");
    assert_eq!(v["data"]["status"], 1);
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&base, &format!("/kbs?org_id={org_a}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"].as_array().unwrap().len(), 1, "{v}");
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&base, &format!("/kbs/{kb_a}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["id"], kb_a.as_str());

    // 2. 非法嵌入模型 / 非法 chunk_config / 空名称 / 缺 org_id → 400 且不落库
    let kb_before = db_count(&pool, "SELECT COUNT(*) FROM erik_knowledge_base", &[]).await;
    let missing_model = enc_id(999_999_999u64);
    for bad_model in [
        chat_id.as_str(),
        missing_model.as_str(),
        emb_off_id.as_str(),
    ] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, "/kbs"),
            Some(&tok_a),
            Some(json!({"org_id": org_a, "name": "坏模型库", "embedding_model_id": bad_model})),
        )
        .await;
        assert_eq!(s, 400, "{v}");
        assert_eq!(v["err"], "kb.embedding_model_invalid", "{v}");
    }
    for body in [
        json!({"org_id": org_a, "name": "坏配置库", "embedding_model_id": emb1_id, "chunk_config": {"overlap_tokens": 500}}),
        json!({"org_id": org_a, "name": "坏配置库", "embedding_model_id": emb1_id, "chunk_config": {"min_tokens": 900}}),
        json!({"org_id": org_a, "name": "   ", "embedding_model_id": emb1_id}),
    ] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, "/kbs"),
            Some(&tok_a),
            Some(body),
        )
        .await;
        assert_eq!(s, 400, "{v}");
        assert_eq!(v["err"], "kb.invalid_chunk_config", "{v}");
    }
    for body in [
        json!({"name": "缺组织库", "embedding_model_id": emb1_id}),
        json!({"org_id": "", "name": "空组织库", "embedding_model_id": emb1_id}),
    ] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, "/kbs"),
            Some(&tok_a),
            Some(body),
        )
        .await;
        assert_eq!(s, 400, "{v}");
    }
    assert_eq!(
        db_count(&pool, "SELECT COUNT(*) FROM erik_knowledge_base", &[]).await,
        kb_before
    );

    // 3. 非成员 B 访问 → 404；未知 kb/doc → 404 kb.not_found / doc.not_found
    for (method, path, body) in [
        (Method::GET, format!("/kbs/{kb_a}"), None),
        (Method::GET, format!("/kbs?org_id={org_a}"), None),
        (Method::GET, format!("/kbs/{kb_a}/documents"), None),
        (Method::GET, format!("/models?org_id={org_a}"), None),
        (
            Method::POST,
            format!("/kbs/{kb_a}/documents"),
            Some(json!({"source_type": "note", "content": "越权"})),
        ),
    ] {
        let (s, v) = call(&c, method, &api(&base, &path), Some(&tok_b), body).await;
        assert_eq!(s, 404, "非成员 {path}: {v}");
    }
    let missing_kb = enc_id(987_654_321_123);
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&base, &format!("/kbs/{missing_kb}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(v["err"], "kb.not_found", "{v}");
    let missing_doc = enc_id(987_654_321_124);
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&base, &format!("/documents/{missing_doc}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(v["err"], "doc.not_found", "{v}");

    // 4. 邀请 B 为 member：可提交，不能建库（403 org.role_denied）
    invite_member(&c, &base, &tok_a, &org_a, &tok_b).await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, "/kbs"),
        Some(&tok_b),
        Some(json!({"org_id": org_a, "name": "B 的库", "embedding_model_id": emb1_id})),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied", "{v}");

    // 5. 提交 note：标题取首行、对象落盘、入队/stream/kb_job 对齐、列表与状态过滤
    let note_content = "第一行标题\n正文：知识库笔记内容";
    let note_md5 = md5_hex(note_content);
    let xlen0 = xlen(&mut rconn).await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": note_content})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let note_id = v["data"]["id"].as_str().unwrap().to_string();
    let note_num = dec_id(&note_id);
    assert_eq!(v["data"]["title"], "第一行标题");
    assert_eq!(v["data"]["source_type"], "note");
    assert_eq!(
        v["data"]["source_key"].as_str().unwrap(),
        format!("raw/{org_a_num}/{note_md5}.txt")
    );
    assert_eq!(v["data"]["content_md5"], note_md5.as_str());
    assert_eq!(v["data"]["size"], note_content.len() as i64);
    assert_eq!(v["data"]["status"], 0);
    assert_eq!(v["data"]["version"], 1);
    assert_eq!(v["data"]["kb_id"], kb_a.as_str());
    let raw_note = object_path(&format!("raw/{org_a_num}/{note_md5}.txt"));
    assert_eq!(std::fs::read_to_string(&raw_note).unwrap(), note_content);
    assert_eq!(
        xlen(&mut rconn).await,
        xlen0 + 1,
        "入队应新增 1 条 stream 消息"
    );
    let (jstatus, jkind, jkey, jpayload, jentry): (i8, String, String, String, Option<String>) =
        sqlx::query_as(
            "SELECT status, kind, idempotency_key, payload, stream_entry_id FROM erik_kb_job \
         WHERE ref_id = ? ORDER BY id DESC LIMIT 1",
        )
        .bind(note_num)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(jstatus, 0);
    assert_eq!(jkind, "ingest");
    assert_eq!(jkey, format!("doc:{note_num}:v1"));
    assert_eq!(
        serde_json::from_str::<Value>(&jpayload).unwrap(),
        json!({"doc_id": note_num})
    );
    let entry = jentry.expect("stream_entry_id 应回写");
    assert!(
        xmember(&mut rconn, &entry).await,
        "entry {entry} 应在 stream 中"
    );
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&base, &format!("/documents/{note_id}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["status"], 0);
    assert_eq!(v["data"]["title"], "第一行标题");
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&base, &format!("/kbs/{kb_a}/documents?page=1&size=10")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["total"], 1);
    assert_eq!(v["data"]["list"].as_array().unwrap().len(), 1);
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&base, &format!("/kbs/{kb_a}/documents?status=4")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["total"], 0, "status 过滤: {v}");

    // 5b. QA 提交（成员 B 可提交）：长问题标题截断 128、JSON 对象落盘
    let question = format!("{}?", "问".repeat(140));
    let answer = "答案内容";
    let qa_md5 = md5_hex(&format!("{question}\n{answer}"));
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_b),
        Some(json!({"source_type": "qa", "question": question.as_str(), "answer": answer})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let qa_id = v["data"]["id"].as_str().unwrap().to_string();
    let qa_num = dec_id(&qa_id);
    let title128: String = question.chars().take(128).collect();
    assert_eq!(v["data"]["title"].as_str().unwrap(), title128);
    assert_eq!(v["data"]["title"].as_str().unwrap().chars().count(), 128);
    assert_eq!(
        v["data"]["source_key"].as_str().unwrap(),
        format!("raw/{org_a_num}/{qa_md5}.json")
    );
    assert_eq!(v["data"]["content_md5"], qa_md5.as_str());
    let raw_qa = object_path(&format!("raw/{org_a_num}/{qa_md5}.json"));
    let qa_obj: Value = serde_json::from_slice(&std::fs::read(&raw_qa).unwrap()).unwrap();
    assert_eq!(qa_obj, json!({"question": question, "answer": answer}));
    let (_, _, jkey, _, jentry): (i8, String, String, String, Option<String>) = sqlx::query_as(
        "SELECT status, kind, idempotency_key, payload, stream_entry_id FROM erik_kb_job WHERE ref_id = ?",
    )
    .bind(qa_num)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(jkey, format!("doc:{qa_num}:v1"));
    assert!(xmember(&mut rconn, &jentry.expect("qa entry")).await);

    // 5c. 空字段 / 缺必填 400；未知 source_type 400 doc.unsupported_type
    // （file/url 已由 M2-11 支持，只在缺 upload / url 空时回 400）
    for body in [
        json!({"source_type": "note", "content": "   "}),
        json!({"source_type": "qa", "question": "Q", "answer": "  "}),
        json!({"source_type": "file"}),
        json!({"source_type": "url", "url": "   "}),
    ] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, &format!("/kbs/{kb_a}/documents")),
            Some(&tok_a),
            Some(body),
        )
        .await;
        assert_eq!(s, 400, "{v}");
    }
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "foo"})),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "doc.unsupported_type", "{v}");

    // 6. 同 KB 同内容重复提交 → 409 kb.duplicate_document，不新增文档/任务，不动对象
    let jobs_before = total_jobs(&pool).await;
    let docs_before = db_count(
        &pool,
        "SELECT COUNT(*) FROM erik_kb_document WHERE kb_id = ?",
        &[kb_a_num],
    )
    .await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": note_content})),
    )
    .await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["err"], "kb.duplicate_document", "{v}");
    assert_eq!(total_jobs(&pool).await, jobs_before);
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_document WHERE kb_id = ?",
            &[kb_a_num]
        )
        .await,
        docs_before
    );
    assert!(raw_note.exists(), "重复提交不应删掉已有对象");

    // 7. retry 非 failed → 400 doc.not_ready；成员无 reindex 权限；admin reindex 版本 +1 并新增任务
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/documents/{note_id}/retry")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "doc.not_ready", "{v}");
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/documents/{note_id}/reindex")),
        Some(&tok_b),
        None,
    )
    .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied", "{v}");
    let xlen_before = xlen(&mut rconn).await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/documents/{note_id}/reindex")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["version"], 2);
    assert_eq!(v["data"]["status"], 0);
    assert_eq!(doc_state(&pool, note_num).await, (0, 2, String::new()));
    let (js, jkey, jpayload, jentry) = latest_job(&pool, note_num, "reindex").await;
    assert_eq!(js, 0);
    assert_eq!(jkey, format!("doc:{note_num}:v2"));
    assert_eq!(
        serde_json::from_str::<Value>(&jpayload).unwrap(),
        json!({"doc_id": note_num, "version": 2})
    );
    assert!(xmember(&mut rconn, &jentry.expect("reindex entry")).await);
    assert_eq!(xlen(&mut rconn).await, xlen_before + 1);

    // 8. 非法 hashid → 400
    for (method, path, body) in [
        (Method::GET, "/kbs/!!!".to_string(), None),
        (Method::GET, "/kbs?org_id=!!!".to_string(), None),
        (Method::GET, "/models?org_id=!!!".to_string(), None),
        (Method::GET, "/documents/!!!".to_string(), None),
        (
            Method::POST,
            "/kbs/!!!/documents".to_string(),
            Some(json!({"source_type": "note", "content": "x"})),
        ),
        (
            Method::PUT,
            "/kbs/!!!/config".to_string(),
            Some(json!({"chunk_config": {}})),
        ),
        (Method::DELETE, "/documents/!!!".to_string(), None),
    ] {
        let (s, v) = call(&c, method, &api(&base, &path), Some(&tok_a), body).await;
        assert_eq!(s, 400, "非法 hashid {path}: {v}");
    }

    drop(server);
    finish(&c, &qurl, &mut rconn).await;
}
