//! 平台知识库删除（M2-10 用例 9b/9d/9）：文档 / KB 删除顺序（Qdrant 先删）、
//! Redis emb 缓存、parse_cache 与共享对象引用计数、确认名称、跨 KB 去重。
mod common;
mod platform_kb_common;

use platform_kb_common::*;
use reqwest::Method;
use serde_json::json;

#[tokio::test]
async fn kb_delete_cleanup_and_shared_resources() {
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
        ..
    } = env;

    // 9b. 删除文档：清分块 / Qdrant 点 / Redis emb 缓存 / parse_cache 与对象
    invite_member(&c, &base, &tok_a, &org_a, &tok_b).await;
    let (kb_del, kb_del_num) = create_kb(&c, &base, &tok_a, &org_a, "删除库", &emb1_id).await;
    let content_u = "删除文档独有内容";
    let long_title = "标".repeat(140);
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_del}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": content_u, "title": long_title})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let custom_title128 = "标".repeat(128);
    assert_eq!(v["data"]["title"].as_str().unwrap(), custom_title128);
    let d_u_id = v["data"]["id"].as_str().unwrap().to_string();
    let d_u = dec_id(&d_u_id);
    let md5_u = md5_hex(content_u);
    sqlx::query("UPDATE erik_kb_document SET status = 3 WHERE id = ?")
        .bind(d_u)
        .execute(&pool)
        .await
        .unwrap();
    insert_chunk(&pool, org_a_num, kb_del_num, d_u, 0, "del-h1").await;
    insert_chunk(&pool, org_a_num, kb_del_num, d_u, 1, "del-h2").await;
    let parsed_u = format!("parsed/{org_a_num}/{md5_u}.md");
    insert_parse_cache(&pool, org_a_num, &md5_u, &parsed_u).await;
    write_object(&parsed_u, b"parsed-u");
    put_point(&q, EMB1, org_a_num, kb_del_num, d_u, new_row_id()).await;
    let emb_key1 = format!("{PREFIX}emb:{EMB1}:0:del-h1");
    let emb_key2 = format!("{PREFIX}emb:{EMB1}:0:del-h2");
    let _: String = redis::cmd("SET")
        .arg(&emb_key1)
        .arg("x")
        .query_async(&mut rconn)
        .await
        .unwrap();
    let _: String = redis::cmd("SET")
        .arg(&emb_key2)
        .arg("x")
        .query_async(&mut rconn)
        .await
        .unwrap();
    assert!(object_path(&format!("raw/{org_a_num}/{md5_u}.txt")).exists());
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base, &format!("/documents/{d_u_id}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_chunk WHERE doc_id = ?",
            &[d_u]
        )
        .await,
        0
    );
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_document WHERE id = ?",
            &[d_u]
        )
        .await,
        0
    );
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_u).await, 0);
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_del_num).await,
        0
    );
    assert_eq!(
        r_exists(&mut rconn, &emb_key1).await,
        0,
        "Redis emb 缓存应删除"
    );
    assert_eq!(
        r_exists(&mut rconn, &emb_key2).await,
        0,
        "Redis emb 缓存应删除"
    );
    assert!(
        !object_path(&format!("raw/{org_a_num}/{md5_u}.txt")).exists(),
        "raw 对象应删除"
    );
    assert!(!object_path(&parsed_u).exists(), "parsed 对象应删除");

    // 9b 去重清理：同 org 两文档共享 content_md5/source_key，删第一个保留缓存与对象，删第二个全清
    let (kb_del2, _kb_del2_num) = create_kb(&c, &base, &tok_a, &org_a, "删除库二", &emb1_id).await;
    let content_s = "共享内容S\n第二行";
    let md5_s = md5_hex(content_s);
    let mut shared_docs = Vec::new();
    for kb in [&kb_del, &kb_del2] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, &format!("/kbs/{kb}/documents")),
            Some(&tok_a),
            Some(json!({"source_type": "note", "content": content_s})),
        )
        .await;
        assert_eq!(s, 200, "{v}");
        assert_eq!(v["data"]["title"], "共享内容S");
        shared_docs.push((
            v["data"]["id"].as_str().unwrap().to_string(),
            dec_id(v["data"]["id"].as_str().unwrap()),
        ));
    }
    let (s1_id, s1) = &shared_docs[0];
    let (s2_id, s2) = &shared_docs[1];
    let parsed_s = format!("parsed/{org_a_num}/{md5_s}.md");
    insert_parse_cache(&pool, org_a_num, &md5_s, &parsed_s).await;
    write_object(&parsed_s, b"parsed-s");
    insert_chunk(&pool, org_a_num, kb_del_num, *s1, 0, "del-hs").await;
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base, &format!("/documents/{s1_id}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_s).await, 1);
    assert!(
        object_path(&format!("raw/{org_a_num}/{md5_s}.txt")).exists(),
        "共享 raw 对象应保留"
    );
    assert!(object_path(&parsed_s).exists(), "共享 parsed 对象应保留");
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_document WHERE id = ?",
            &[*s2]
        )
        .await,
        1
    );
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base, &format!("/documents/{s2_id}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_s).await, 0);
    assert!(
        !object_path(&format!("raw/{org_a_num}/{md5_s}.txt")).exists(),
        "无引用 raw 对象应删除"
    );
    assert!(!object_path(&parsed_s).exists(), "无引用 parsed 对象应删除");

    // 9b Qdrant 不可用：删文档 500 且不删库行
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_del}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": "向量故障删除文档"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let d_down_id = v["data"]["id"].as_str().unwrap().to_string();
    let d_down = dec_id(&d_down_id);
    insert_chunk(&pool, org_a_num, kb_del_num, d_down, 0, "down-h").await;
    put_point(&q, EMB1, org_a_num, kb_del_num, d_down, new_row_id()).await;
    let (s_qd, base_qd) =
        common::start_server_conf(|conf| patch_qdrant(conf, "http://127.0.0.1:1")).await;
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base_qd, &format!("/documents/{d_down_id}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 500, "{v}");
    assert!(v["err"].as_str().is_some_and(|e| !e.is_empty()), "{v}");
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_document WHERE id = ?",
            &[d_down]
        )
        .await,
        1,
        "Qdrant 失败不应删文档"
    );
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_chunk WHERE doc_id = ?",
            &[d_down]
        )
        .await,
        1,
        "Qdrant 失败不应删分块"
    );
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_del_num).await,
        1
    );
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base, &format!("/documents/{d_down_id}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_document WHERE id = ?",
            &[d_down]
        )
        .await,
        0
    );
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_del_num).await,
        0
    );

    // 9d. 删库确认 + 共享资源保留 + Qdrant 点清理 / Redis 缓存清理
    let (kb_kdel, kb_kdel_num) = create_kb(&c, &base, &tok_a, &org_a, "删库测试", &emb1_id).await;
    let (kb_kdel2, kb_kdel2_num) = create_kb(&c, &base, &tok_a, &org_a, "删库保留", &emb1_id).await;
    // kb_kdel 独有文档
    let content_ku = "删库独有内容";
    let md5_ku = md5_hex(content_ku);
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_kdel}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": content_ku})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let ku = dec_id(v["data"]["id"].as_str().unwrap());
    insert_chunk(&pool, org_a_num, kb_kdel_num, ku, 0, "kdel-h-u").await;
    let parsed_ku = format!("parsed/{org_a_num}/{md5_ku}.md");
    insert_parse_cache(&pool, org_a_num, &md5_ku, &parsed_ku).await;
    write_object(&parsed_ku, b"parsed-ku");
    put_point(&q, EMB1, org_a_num, kb_kdel_num, ku, new_row_id()).await;
    let emb_key_u = format!("{PREFIX}emb:{EMB1}:0:kdel-h-u");
    let _: String = redis::cmd("SET")
        .arg(&emb_key_u)
        .arg("x")
        .query_async(&mut rconn)
        .await
        .unwrap();
    // 共享文档：kb_kdel 与 kb_kdel2 各一份同内容
    let content_ks = "删库共享内容\n第二行";
    let md5_ks = md5_hex(content_ks);
    for (kb, kb_num) in [(&kb_kdel, kb_kdel_num), (&kb_kdel2, kb_kdel2_num)] {
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, &format!("/kbs/{kb}/documents")),
            Some(&tok_a),
            Some(json!({"source_type": "note", "content": content_ks})),
        )
        .await;
        assert_eq!(s, 200, "{v}");
        let d = dec_id(v["data"]["id"].as_str().unwrap());
        insert_chunk(&pool, org_a_num, kb_num, d, 0, "kdel-h-s").await;
        if kb_num == kb_kdel2_num {
            put_point(&q, EMB1, org_a_num, kb_num, d, new_row_id()).await;
        }
    }
    let parsed_ks = format!("parsed/{org_a_num}/{md5_ks}.md");
    insert_parse_cache(&pool, org_a_num, &md5_ks, &parsed_ks).await;
    write_object(&parsed_ks, b"parsed-ks");
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_kdel_num).await,
        1
    );
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_kdel2_num).await,
        1
    );

    let kb_kdel_path = api(&base, &format!("/kbs/{kb_kdel}"));
    for (body, label) in [
        (None, "缺 body"),
        (Some(json!({})), "缺 confirm_name"),
        (Some(json!({"confirm_name": "错误名称"})), "错 confirm_name"),
    ] {
        let (s, v) = call(&c, Method::DELETE, &kb_kdel_path, Some(&tok_a), body).await;
        assert_eq!(s, 400, "{label}: {v}");
        assert_eq!(v["err"], "kb.confirm_mismatch", "{label}: {v}");
    }
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_knowledge_base WHERE id = ?",
            &[kb_kdel_num]
        )
        .await,
        1
    );
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_chunk WHERE kb_id = ?",
            &[kb_kdel_num]
        )
        .await,
        2
    );
    let (s, v) = call(
        &c,
        Method::DELETE,
        &kb_kdel_path,
        Some(&tok_b),
        Some(json!({"confirm_name": "删库测试"})),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    assert_eq!(v["err"], "org.role_denied", "{v}");
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_knowledge_base WHERE id = ?",
            &[kb_kdel_num]
        )
        .await,
        1
    );
    let (s, v) = call(
        &c,
        Method::DELETE,
        &kb_kdel_path,
        Some(&tok_a),
        Some(json!({"confirm_name": "删库测试"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_knowledge_base WHERE id = ?",
            &[kb_kdel_num]
        )
        .await,
        0
    );
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_document WHERE kb_id = ?",
            &[kb_kdel_num]
        )
        .await,
        0
    );
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_chunk WHERE kb_id = ?",
            &[kb_kdel_num]
        )
        .await,
        0
    );
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_document WHERE kb_id = ?",
            &[kb_kdel2_num]
        )
        .await,
        1
    );
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_ks).await, 1);
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_ku).await, 0);
    assert!(
        !object_path(&format!("raw/{org_a_num}/{md5_ku}.txt")).exists(),
        "独有 raw 应删"
    );
    assert!(!object_path(&parsed_ku).exists(), "独有 parsed 应删");
    assert!(
        object_path(&format!("raw/{org_a_num}/{md5_ks}.txt")).exists(),
        "共享 raw 应保留"
    );
    assert!(object_path(&parsed_ks).exists(), "共享 parsed 应保留");
    assert_eq!(
        r_exists(&mut rconn, &emb_key_u).await,
        0,
        "删库应清 Redis emb 缓存"
    );
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_kdel_num).await,
        0
    );
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_kdel2_num).await,
        1
    );
    // 删除 kb_kdel2 后共享资源全清
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base, &format!("/kbs/{kb_kdel2}")),
        Some(&tok_a),
        Some(json!({"confirm_name": "删库保留"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(parse_cache_count(&pool, org_a_num, &md5_ks).await, 0);
    assert!(
        !object_path(&format!("raw/{org_a_num}/{md5_ks}.txt")).exists(),
        "共享 raw 最后引用消失应删"
    );
    assert!(
        !object_path(&parsed_ks).exists(),
        "共享 parsed 最后引用消失应删"
    );
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_kdel2_num).await,
        0
    );

    // 9. Qdrant 不可用：删库 500 且不删库行/分块
    let (kb_qdown, kb_qdown_num) =
        create_kb(&c, &base, &tok_a, &org_a, "向量故障库", &emb1_id).await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base, &format!("/kbs/{kb_qdown}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "note", "content": "向量故障库内容"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let dq = dec_id(v["data"]["id"].as_str().unwrap());
    insert_chunk(&pool, org_a_num, kb_qdown_num, dq, 0, "qdown-h").await;
    put_point(&q, EMB1, org_a_num, kb_qdown_num, dq, new_row_id()).await;
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base_qd, &format!("/kbs/{kb_qdown}")),
        Some(&tok_a),
        Some(json!({"confirm_name": "向量故障库"})),
    )
    .await;
    assert_eq!(s, 500, "{v}");
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_knowledge_base WHERE id = ?",
            &[kb_qdown_num]
        )
        .await,
        1
    );
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_chunk WHERE kb_id = ?",
            &[kb_qdown_num]
        )
        .await,
        1
    );
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_qdown_num).await,
        1
    );
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base, &format!("/kbs/{kb_qdown}")),
        Some(&tok_a),
        Some(json!({"confirm_name": "向量故障库"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_knowledge_base WHERE id = ?",
            &[kb_qdown_num]
        )
        .await,
        0
    );
    assert_eq!(
        db_count(
            &pool,
            "SELECT COUNT(*) FROM erik_kb_chunk WHERE kb_id = ?",
            &[kb_qdown_num]
        )
        .await,
        0
    );
    assert_eq!(
        qdrant_count(&c, &qurl, EMB1, org_a_num, kb_qdown_num).await,
        0
    );

    drop(server);
    drop(s_qd);
    finish(&c, &qurl, &mut rconn).await;
}
