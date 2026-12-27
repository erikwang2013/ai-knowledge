//! M2-13：分块管理 API 与检索测试 API（防呆校验、启停/删除同步索引、ACL、mock 嵌入）。
//! 需要 MySQL（`BEE_ADMIN_DB_DSN`，*_test 库）+ Redis（`AK_TEST_REDIS_URL`）+ Qdrant，缺一跳过。
mod common;
#[path = "platform_retrieval_test/helpers.rs"]
mod helpers;
mod platform_kb_common;

use ai_core::chunk::estimate_tokens;
use helpers::*;
use platform_kb_common::*;
use reqwest::Method;
use serde_json::{Value, json};

fn ids(v: &Value) -> Vec<String> {
    v["data"]["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["chunk_id"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn chunk_management_and_retrieve_test() {
    let Some((env, server, base)) = setup_retrieval().await else {
        return;
    };
    let RetrievalEnv {
        c,
        pool,
        mut rconn,
        qurl,
        tok_alice,
        tok_bob,
        org_id,
        kb_hash,
        doc_hash,
        chunk_a_hash,
        chunk_b_hash,
        llm_hits,
    } = env;

    let chunks_url = api(&base, &format!("/documents/{doc_hash}/chunks"));
    let chunk_a_url = api(&base, &format!("/chunks/{chunk_a_hash}"));
    let chunk_a_enabled = format!("{chunk_a_url}/enabled");
    let chunk_b_url = api(&base, &format!("/chunks/{chunk_b_hash}"));
    let rt_url = api(&base, &format!("/kbs/{kb_hash}/retrieve-test"));

    // 1. GET chunks：分页 + 每项含 content_hash（防呆依据）
    let (s, v) = call(&c, Method::GET, &chunks_url, Some(&tok_alice), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["total"], 2);
    let list = v["data"]["list"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["id"], chunk_a_hash.as_str());
    assert_eq!(list[0]["ordinal"], 0);
    assert_eq!(list[0]["content"], CONTENT_A);
    assert_eq!(list[0]["heading_path"], "第一章");
    assert_eq!(list[0]["token_count"], estimate_tokens(CONTENT_A) as i64);
    assert_eq!(list[0]["enabled"], true);
    assert_eq!(list[0]["content_hash"], md5_hex(CONTENT_A).as_str());
    assert_eq!(list[1]["id"], chunk_b_hash.as_str());
    assert_eq!(list[1]["content_hash"], md5_hex(CONTENT_B).as_str());

    // 2. retrieve-test：A 稠密+稀疏双路命中排前，B 稠密垫底；timings 齐全
    let (s, v) = call(
        &c,
        Method::POST,
        &rt_url,
        Some(&tok_alice),
        Some(json!({"query": "测试查询"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let results = v["data"]["results"].as_array().unwrap();
    assert_eq!(
        ids(&v),
        vec![chunk_a_hash.clone(), chunk_b_hash.clone()],
        "RRF 顺序: {v}"
    );
    assert_eq!(results[0]["doc_id"], doc_hash.as_str());
    assert_eq!(results[0]["doc_title"], DOC_TITLE);
    assert_eq!(results[0]["content"], CONTENT_A);
    assert_eq!(results[0]["heading_path"], "第一章");
    assert!(results[0]["score"].as_f64().unwrap() > 0.0, "{v}");
    for key in ["embed_ms", "search_ms", "fetch_ms", "total_ms"] {
        assert!(
            v["data"]["timings"][key].is_u64(),
            "timings.{key} 应为非负数: {v}"
        );
    }
    assert!(
        llm_hits.load(std::sync::atomic::Ordering::SeqCst) >= 1,
        "应调用 mock 嵌入服务"
    );
    let (s, v) = call(
        &c,
        Method::POST,
        &rt_url,
        Some(&tok_alice),
        Some(json!({"query": "a".repeat(2001)})),
    )
    .await;
    assert_eq!(s, 400, "query 超过 2000 字符应 400: {v}");
    let (s, v) = call(
        &c,
        Method::POST,
        &rt_url,
        Some(&tok_alice),
        Some(json!({"query": "测试查询", "top_k": 1})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        v["data"]["results"].as_array().unwrap().len(),
        1,
        "top_k 覆盖: {v}"
    );
    let (s, v) = call(
        &c,
        Method::POST,
        &rt_url,
        Some(&tok_alice),
        Some(json!({"query": "测试查询", "config_override": {"top_k": 1}})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        v["data"]["results"].as_array().unwrap().len(),
        1,
        "config_override 覆盖: {v}"
    );

    // 3. 启停：Qdrant enabled=false 后检索不含该块，恢复后回到首位
    let (s, v) = call(
        &c,
        Method::PUT,
        &chunk_a_enabled,
        Some(&tok_alice),
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["enabled"], false);
    let en: i8 = sqlx::query_scalar("SELECT enabled FROM erik_kb_chunk WHERE id = ?")
        .bind(CHUNK_A)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(en, 0);
    let (s, v) = call(
        &c,
        Method::POST,
        &rt_url,
        Some(&tok_alice),
        Some(json!({"query": "测试查询"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        ids(&v),
        vec![chunk_b_hash.clone()],
        "禁用 A 后应只剩 B: {v}"
    );
    let (s, v) = call(
        &c,
        Method::PUT,
        &chunk_a_enabled,
        Some(&tok_alice),
        Some(json!({"enabled": true})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["enabled"], true);
    let en: i8 = sqlx::query_scalar("SELECT enabled FROM erik_kb_chunk WHERE id = ?")
        .bind(CHUNK_A)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(en, 1);
    let (s, v) = call(
        &c,
        Method::POST,
        &rt_url,
        Some(&tok_alice),
        Some(json!({"query": "测试查询"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        ids(&v),
        vec![chunk_a_hash.clone(), chunk_b_hash.clone()],
        "恢复后 A 回到首位: {v}"
    );
    // enabled 必填：缺字段 → 400 且不改库
    let (s, v) = call(
        &c,
        Method::PUT,
        &chunk_a_enabled,
        Some(&tok_alice),
        Some(json!({})),
    )
    .await;
    assert_eq!(s, 400, "缺 enabled 字段应 400: {v}");
    let en: i8 = sqlx::query_scalar("SELECT enabled FROM erik_kb_chunk WHERE id = ?")
        .bind(CHUNK_A)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(en, 1, "缺字段不应把分块禁用");

    // 4. 防呆：过期 expected_content_hash → 409 chunk.version_conflict，不写库不入队
    let old_b_hash = md5_hex(CONTENT_B);
    let (s, v) = call(
        &c, Method::PUT, &chunk_b_url, Some(&tok_alice),
        Some(json!({"content": "覆盖内容", "expected_content_hash": "00000000000000000000000000000000"})),
    ).await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["err"], "chunk.version_conflict", "{v}");
    let (content, chash): (String, String) =
        sqlx::query_as("SELECT content, content_hash FROM erik_kb_chunk WHERE id = ?")
            .bind(CHUNK_B)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (content.as_str(), chash.as_str()),
        (CONTENT_B, old_b_hash.as_str()),
        "冲突时内容不得变化"
    );
    assert_eq!(chunk_jobs(&pool, CHUNK_B).await.len(), 0, "冲突不得入队");

    // 5. 编辑：内容/content_hash/token_count 更新 + 入队 chunk_reembed（key=chunk:{id}:{hash}）
    let new_b_content = "新内容";
    let new_b_hash = md5_hex(new_b_content);
    let (s, v) = call(
        &c,
        Method::PUT,
        &chunk_b_url,
        Some(&tok_alice),
        Some(json!({"content": new_b_content, "expected_content_hash": old_b_hash})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["content"], new_b_content);
    assert_eq!(v["data"]["content_hash"], new_b_hash.as_str());
    assert_eq!(
        v["data"]["token_count"],
        estimate_tokens(new_b_content) as i64
    );
    let (content, chash, tokens): (String, String, i32) =
        sqlx::query_as("SELECT content, content_hash, token_count FROM erik_kb_chunk WHERE id = ?")
            .bind(CHUNK_B)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(content, new_b_content);
    assert_eq!(chash, new_b_hash);
    assert_eq!(tokens, estimate_tokens(new_b_content) as i32);
    let jobs = chunk_jobs(&pool, CHUNK_B).await;
    assert_eq!(jobs.len(), 1, "编辑应产生 1 条 chunk_reembed 任务");
    let (status, key, payload, entry) = &jobs[0];
    assert_eq!(*status, 0);
    assert_eq!(*key, format!("chunk:{CHUNK_B}:{new_b_hash}"));
    assert_eq!(
        serde_json::from_str::<Value>(payload).unwrap(),
        json!({"chunk_id": CHUNK_B})
    );
    assert!(
        xmember(
            &mut rconn,
            entry.as_deref().expect("chunk_reembed 应入 stream")
        )
        .await
    );

    // 同内容 → 200 no-op 且不新增任务
    let (s, v) = call(
        &c,
        Method::PUT,
        &chunk_b_url,
        Some(&tok_alice),
        Some(json!({"content": new_b_content, "expected_content_hash": new_b_hash})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["content_hash"], new_b_hash.as_str());
    assert_eq!(
        chunk_jobs(&pool, CHUNK_B).await.len(),
        1,
        "相同内容不应新增任务"
    );

    // 空 / 纯空白 / 超长内容 → 400（POST 与 PUT）
    for bad in ["", "   \n\t "] {
        let (s, v) = call(
            &c,
            Method::PUT,
            &chunk_b_url,
            Some(&tok_alice),
            Some(json!({"content": bad, "expected_content_hash": new_b_hash})),
        )
        .await;
        assert_eq!(s, 400, "PUT 空内容: {v}");
        let (s, v) = call(
            &c,
            Method::POST,
            &chunks_url,
            Some(&tok_alice),
            Some(json!({"content": bad})),
        )
        .await;
        assert_eq!(s, 400, "POST 空内容: {v}");
    }
    let too_long = "a".repeat(100_001);
    let (s, v) = call(
        &c,
        Method::POST,
        &chunks_url,
        Some(&tok_alice),
        Some(json!({"content": too_long})),
    )
    .await;
    assert_eq!(s, 400, "超长内容应 400: {v}");
    let (s, v) = call(&c, Method::GET, &chunks_url, Some(&tok_alice), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["total"], 2, "非法内容不应落库");

    // 6. 新增分块：ordinal = max+1、入队 chunk_reembed、列表 total +1
    let (s, v) = call(
        &c,
        Method::POST,
        &chunks_url,
        Some(&tok_alice),
        Some(json!({"content": "新增分块", "heading_path": "第二章"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let new_chunk_id = v["data"]["id"].as_str().unwrap().to_string();
    let new_chunk_num = dec_id(&new_chunk_id);
    let new_chunk_hash = md5_hex("新增分块");
    assert_eq!(v["data"]["content"], "新增分块");
    assert_eq!(v["data"]["heading_path"], "第二章");
    assert_eq!(v["data"]["ordinal"], 2);
    assert_eq!(v["data"]["enabled"], true);
    assert_eq!(v["data"]["content_hash"], new_chunk_hash.as_str());
    assert_eq!(v["data"]["token_count"], estimate_tokens("新增分块") as i64);
    let (s, v) = call(&c, Method::GET, &chunks_url, Some(&tok_alice), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["total"], 3);
    assert!(
        v["data"]["list"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == new_chunk_id.as_str())
    );
    let jobs = chunk_jobs(&pool, new_chunk_num).await;
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].0, 0);
    assert_eq!(jobs[0].1, format!("chunk:{new_chunk_num}:{new_chunk_hash}"));

    // 6b. 边界：70000 ASCII 字符（>65535 字节、≤100000 字符）POST/PUT 均应落库（MEDIUMTEXT）
    let big_a = "a".repeat(70_000);
    let (s, v) = call(
        &c,
        Method::POST,
        &chunks_url,
        Some(&tok_alice),
        Some(json!({"content": big_a})),
    )
    .await;
    assert_eq!(s, 200, "70000 字符 POST 应成功: {v}");
    assert_eq!(v["data"]["content"].as_str().map(str::len), Some(70_000));
    let big_hash = md5_hex(&big_a);
    assert_eq!(v["data"]["content_hash"], big_hash.as_str());
    assert_eq!(v["data"]["token_count"], estimate_tokens(&big_a) as i64);
    let big_id = dec_id(v["data"]["id"].as_str().unwrap());
    let (stored, stored_hash, stored_tokens): (String, String, i32) =
        sqlx::query_as("SELECT content, content_hash, token_count FROM erik_kb_chunk WHERE id = ?")
            .bind(big_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored.len(), 70_000, "70000 字符应完整落库");
    assert_eq!(stored, big_a);
    assert_eq!(stored_hash, big_hash);
    assert_eq!(stored_tokens, estimate_tokens(&big_a) as i32);
    let big_b = "b".repeat(70_000);
    let big_b_hash = md5_hex(&big_b);
    let big_url = api(&base, &format!("/chunks/{}", enc_id(big_id as u64)));
    let (s, v) = call(
        &c,
        Method::PUT,
        &big_url,
        Some(&tok_alice),
        Some(json!({"content": big_b, "expected_content_hash": big_hash})),
    )
    .await;
    assert_eq!(s, 200, "70000 字符 PUT 应成功: {v}");
    assert_eq!(v["data"]["content_hash"], big_b_hash.as_str());
    let stored: String = sqlx::query_scalar("SELECT content FROM erik_kb_chunk WHERE id = ?")
        .bind(big_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored.len(), 70_000);
    assert_eq!(stored, big_b);
    let (s, v) = call(&c, Method::DELETE, &big_url, Some(&tok_alice), None).await;
    assert_eq!(s, 200, "清理 70000 字符分块: {v}");

    // 7. 删除分块：先删 Qdrant 点再删行，检索不再命中
    assert!(
        qdrant_chunk_points(&c, &qurl, CHUNK_B).await >= 1,
        "删除前 B 应有点"
    );
    let (s, v) = call(&c, Method::DELETE, &chunk_b_url, Some(&tok_alice), None).await;
    assert_eq!(s, 200, "{v}");
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erik_kb_chunk WHERE id = ?")
        .bind(CHUNK_B)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0, "分块行应删除");
    assert_eq!(
        qdrant_chunk_points(&c, &qurl, CHUNK_B).await,
        0,
        "Qdrant 点应删除"
    );
    let (s, v) = call(
        &c,
        Method::POST,
        &rt_url,
        Some(&tok_alice),
        Some(json!({"query": "测试查询"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        ids(&v),
        vec![chunk_a_hash.clone()],
        "删除 B 后只应命中 A: {v}"
    );
    let (s, v) = call(&c, Method::DELETE, &chunk_b_url, Some(&tok_alice), None).await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(v["err"], "chunk.not_found", "{v}");

    // 8. ACL：非成员 404；邀请为 member 后可读/可检索，但写操作 403 org.role_denied
    let (s, v) = call(
        &c,
        Method::POST,
        &rt_url,
        Some(&tok_bob),
        Some(json!({"query": "测试查询"})),
    )
    .await;
    assert_eq!(s, 404, "非成员检索测试应 404: {v}");
    let (s, v) = call(&c, Method::GET, &chunks_url, Some(&tok_bob), None).await;
    assert_eq!(s, 404, "非成员读分块应 404: {v}");
    invite_member(&c, &base, &tok_alice, &org_id, &tok_bob).await;
    let (s, v) = call(
        &c,
        Method::POST,
        &rt_url,
        Some(&tok_bob),
        Some(json!({"query": "测试查询"})),
    )
    .await;
    assert_eq!(s, 200, "成员可检索测试: {v}");
    let (s, v) = call(&c, Method::GET, &chunks_url, Some(&tok_bob), None).await;
    assert_eq!(s, 200, "成员可读分块: {v}");
    let current_a_hash = md5_hex(CONTENT_A);
    for (method, url, body) in [
        (
            Method::PUT,
            chunk_a_url.clone(),
            Some(json!({"content": "越权改", "expected_content_hash": current_a_hash})),
        ),
        (
            Method::PUT,
            chunk_a_enabled.clone(),
            Some(json!({"enabled": false})),
        ),
        (
            Method::POST,
            chunks_url.clone(),
            Some(json!({"content": "越权新增"})),
        ),
        (Method::DELETE, chunk_a_url.clone(), None),
    ] {
        let (s, v) = call(&c, method, &url, Some(&tok_bob), body).await;
        assert_eq!(s, 403, "成员写分块应 403 {url}: {v}");
        assert_eq!(v["err"], "org.role_denied", "{v}");
    }
    let (content, chash): (String, String) =
        sqlx::query_as("SELECT content, content_hash FROM erik_kb_chunk WHERE id = ?")
            .bind(CHUNK_A)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (content.as_str(), chash.as_str()),
        (CONTENT_A, current_a_hash.as_str()),
        "越权写不得生效"
    );

    // 9. 参数校验：非法 hashid 400；未知资源 404；空 query / 非法 override 400
    for (method, path, body) in [
        (Method::GET, "/documents/!!!/chunks".to_string(), None),
        (
            Method::PUT,
            "/chunks/!!!".to_string(),
            Some(json!({"content": "x", "expected_content_hash": "y"})),
        ),
        (
            Method::POST,
            "/kbs/!!!/retrieve-test".to_string(),
            Some(json!({"query": "q"})),
        ),
    ] {
        let (s, v) = call(&c, method, &api(&base, &path), Some(&tok_alice), body).await;
        assert_eq!(s, 400, "非法 hashid {path}: {v}");
    }
    let missing_doc = enc_id(987_654_321_121);
    let (s, v) = call(
        &c,
        Method::GET,
        &api(&base, &format!("/documents/{missing_doc}/chunks")),
        Some(&tok_alice),
        None,
    )
    .await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(v["err"], "doc.not_found", "{v}");
    let missing_chunk = enc_id(987_654_321_122);
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base, &format!("/chunks/{missing_chunk}")),
        Some(&tok_alice),
        None,
    )
    .await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(v["err"], "chunk.not_found", "{v}");
    let missing_kb = enc_id(987_654_321_123);
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{missing_kb}/retrieve-test")),
        Some(&tok_alice),
        Some(json!({"query": "q"})),
    )
    .await;
    assert_eq!(s, 404, "{v}");
    assert_eq!(v["err"], "kb.not_found", "{v}");
    for body in [
        json!({"query": "   "}),
        json!({"query": "测试查询", "config_override": 5}),
        json!({"query": "测试查询", "config_override": {"top_k": 0}}),
        json!({"query": "测试查询", "top_k": 101}),
        json!({"query": "测试查询", "config_override": {"top_k": 101}}),
    ] {
        let (s, v) = call(&c, Method::POST, &rt_url, Some(&tok_alice), Some(body)).await;
        assert_eq!(s, 400, "非法检索参数: {v}");
    }

    // 10. 嵌入模型未启用 → 400 kb.embedding_model_invalid，且不调用上游
    let hits_before = llm_hits.load(std::sync::atomic::Ordering::SeqCst);
    sqlx::query("UPDATE erik_llm_model SET enabled = 0 WHERE id = ?")
        .bind(EMBED_MODEL)
        .execute(&pool)
        .await
        .unwrap();
    let (s, v) = call(
        &c,
        Method::POST,
        &rt_url,
        Some(&tok_alice),
        Some(json!({"query": "测试查询"})),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "kb.embedding_model_invalid", "{v}");
    assert_eq!(
        llm_hits.load(std::sync::atomic::Ordering::SeqCst),
        hits_before,
        "模型停用不应调用上游"
    );
    sqlx::query("UPDATE erik_llm_model SET enabled = 1 WHERE id = ?")
        .bind(EMBED_MODEL)
        .execute(&pool)
        .await
        .unwrap();

    drop(server);
    cleanup(&c, &qurl, &mut rconn).await;
}
