//! M2-11：文件分片上传（aetherupload 内核）与 URL 提交（SSRF 防护、parse_cache、补偿）。
//! 需要 MySQL（`BEE_ADMIN_DB_DSN`，*_test）+ Redis（`AK_TEST_REDIS_URL`）+ Qdrant，缺一跳过。
mod common;
#[path = "platform_submit_test/helpers.rs"]
mod helpers;
mod platform_kb_common;

use helpers::*;
use platform_kb_common::*;
use reqwest::Method;
use serde_json::{Value, json};

#[tokio::test]
async fn chunked_upload_url_submit_and_compensation() {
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
        ..
    } = env;
    let (kb_a, kb_a_num) = create_kb(&c, &base, &tok_a, &org_a, "上传库", &emb1_id).await;
    let port = fake_site().await;
    let page_url = format!("http://127.0.0.1:{port}/page");
    let page2_url = format!("http://127.0.0.1:{port}/page2");
    let post_doc = |base: &str, body: Value| {
        let c = &c;
        let url = api(base, &format!("/kbs/{kb_a}/documents"));
        let tok = tok_a.as_str();
        async move { call(c, Method::POST, &url, Some(tok), Some(body)).await }
    };

    // 1. URL 成功：抓取解析 → parse_cache ready + parsed 对象 → 文档 pending + Ingest 入队
    let xlen0 = xlen(&mut rconn).await;
    let (s, v) = post_doc(&base, json!({"source_type": "url", "url": page_url})).await;
    assert_eq!(s, 200, "{v}");
    let url_doc_id = v["data"]["id"].as_str().unwrap().to_string();
    let url_doc_num = dec_id(&url_doc_id);
    assert_eq!(v["data"]["source_type"], "url");
    assert_eq!(v["data"]["source_key"], "");
    assert_eq!(v["data"]["source_uri"], page_url.as_str());
    assert_eq!(v["data"]["title"], "测试文章");
    assert_eq!(v["data"]["status"], 0);
    assert_eq!(v["data"]["mime"], "text/markdown");
    assert_eq!(v["data"]["version"], 1);
    let url_md5 = v["data"]["content_md5"].as_str().unwrap().to_string();
    assert_eq!(url_md5.len(), 32);
    let parsed_key = format!("parsed/{org_a_num}/{url_md5}.md");
    let parsed_path = object_path(&parsed_key);
    let parsed_md = std::fs::read_to_string(&parsed_path).expect("parsed 对象应落盘");
    assert!(parsed_md.contains("文章正文内容"), "{parsed_md}");
    assert_eq!(
        md5_hex(&parsed_md),
        url_md5,
        "content_md5 应为 markdown 的 md5"
    );
    assert_eq!(v["data"]["size"], parsed_md.len() as i64);
    let pc: (String, i8) = sqlx::query_as(
        "SELECT parsed_object_key, status FROM erik_parse_cache WHERE org_id = ? AND content_md5 = ?",
    )
    .bind(org_a_num)
    .bind(&url_md5)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(pc, (parsed_key.clone(), 1));
    let (js, jkey, jpayload, jentry) = latest_job(&pool, url_doc_num, "ingest").await;
    assert_eq!(js, 0);
    assert_eq!(jkey, format!("doc:{url_doc_num}:v1"));
    assert_eq!(
        serde_json::from_str::<Value>(&jpayload).unwrap(),
        json!({"doc_id": url_doc_num})
    );
    assert!(xmember(&mut rconn, &jentry.expect("url stream entry")).await);
    assert_eq!(xlen(&mut rconn).await, xlen0 + 1);

    // URL 同 KB 重复提交 → 409，不新增文档/任务，parse_cache 与 parsed 对象保留
    let docs_after_url = db_count(&pool, "SELECT COUNT(*) FROM erik_kb_document", &[]).await;
    let jobs_after_url = total_jobs(&pool).await;
    let (s, v) = post_doc(&base, json!({"source_type": "url", "url": page_url})).await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["err"], "kb.duplicate_document", "{v}");
    assert_eq!(
        db_count(&pool, "SELECT COUNT(*) FROM erik_kb_document", &[]).await,
        docs_after_url
    );
    assert_eq!(total_jobs(&pool).await, jobs_after_url);
    assert_eq!(parse_cache_count(&pool, org_a_num, &url_md5).await, 1);
    assert!(parsed_path.exists());

    // 2. 重定向 → 400 doc.url_blocked；不落文档
    let (s, v) = post_doc(
        &base,
        json!({"source_type": "url", "url": format!("http://127.0.0.1:{port}/redir")}),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "doc.url_blocked", "{v}");
    assert_eq!(
        db_count(&pool, "SELECT COUNT(*) FROM erik_kb_document", &[]).await,
        docs_after_url
    );

    // 3. 关闭 allow_loopback_fetch 的服务：回环地址被挡 → 400 doc.url_blocked，不写 parse_cache
    let (server_no_loop, base_no_loop) = common::start_server_conf(|conf| {
        patch_qdrant(conf, &qurl).replace(
            "allow_loopback_fetch = true",
            "allow_loopback_fetch = false",
        )
    })
    .await;
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base_no_loop, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "url", "url": page2_url})),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "doc.url_blocked", "{v}");
    drop(server_no_loop);
    assert_eq!(
        db_count(&pool, "SELECT COUNT(*) FROM erik_kb_document", &[]).await,
        docs_after_url
    );

    // 4. 分片上传：preprocess → chunk → saved_path；提交 file 文档 → 200
    let content = "# 标题\n\n正文内容。";
    let fbytes = content.as_bytes().to_vec();
    let fmd5 = md5_hex(content);
    let fsize = fbytes.len();
    let (s, v) = post_form(
        &c,
        api(&base, "/kb-upload/preprocess"),
        Some(&tok_a),
        kb_preprocess_form(&kb_a, "doc.md", fsize, &fmd5),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let pre = &v["data"];
    let chunk_size = pre["chunk_size"].as_u64().expect("chunk_size");
    assert!(
        chunk_size >= fsize as u64,
        "单片上限应覆盖本测试文件: {chunk_size}"
    );
    let temp = pre["resource_temp_base_name"].as_str().unwrap().to_string();
    let subdir = pre["group_sub_dir"].as_str().unwrap().to_string();
    let ext = pre["resource_ext"].as_str().unwrap().to_string();
    assert_eq!(ext, "md");
    assert_eq!(pre["saved_path"], "");
    let (s, v) = post_form(
        &c,
        api(&base, "/kb-upload/chunk"),
        Some(&tok_a),
        kb_chunk_form(&kb_a, &temp, &ext, &subdir, &fmd5, fbytes.clone()),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let saved = v["data"]["saved_path"]
        .as_str()
        .expect("saved_path")
        .to_string();
    assert!(saved.starts_with(&format!("kb_{subdir}_")), "{saved}");
    let skey = upload_key(&saved);
    assert_eq!(skey, format!("kb/{subdir}/{fmd5}.md"));
    assert_eq!(
        std::fs::read(object_path(&skey)).unwrap(),
        fbytes,
        "落盘字节应与上传一致"
    );
    // 客户端谎报 size：服务端按真实字节算
    let (s, v) = post_doc(
        &base,
        json!({"source_type": "file", "upload": {
            "resource_key": saved.as_str(), "filename": "doc.md",
            "mime": "text/markdown", "size": 1
        }}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let file_doc_id = v["data"]["id"].as_str().unwrap().to_string();
    let file_doc_num = dec_id(&file_doc_id);
    assert_eq!(v["data"]["source_type"], "file");
    assert_eq!(v["data"]["source_key"], skey.as_str());
    assert_eq!(v["data"]["source_uri"], "");
    assert_eq!(v["data"]["title"], "doc.md");
    assert_eq!(v["data"]["content_md5"], fmd5.as_str());
    assert_eq!(v["data"]["mime"], "text/markdown");
    assert_eq!(v["data"]["size"], fsize as i64);
    assert_eq!(v["data"]["status"], 0);
    let (js, jkey, jpayload, jentry) = latest_job(&pool, file_doc_num, "ingest").await;
    assert_eq!(js, 0);
    assert_eq!(jkey, format!("doc:{file_doc_num}:v1"));
    assert_eq!(
        serde_json::from_str::<Value>(&jpayload).unwrap(),
        json!({"doc_id": file_doc_num})
    );
    assert!(xmember(&mut rconn, &jentry.expect("file stream entry")).await);
    // 重复提交同内容 file → 409，原上传资源保留（仍被引用）
    let docs_after_file = db_count(&pool, "SELECT COUNT(*) FROM erik_kb_document", &[]).await;
    let jobs_after_file = total_jobs(&pool).await;
    let (s, v) = post_doc(
        &base,
        json!({"source_type": "file", "upload": {
            "resource_key": saved.as_str(), "filename": "again.md", "mime": "text/markdown"
        }}),
    )
    .await;
    assert_eq!(s, 409, "{v}");
    assert_eq!(v["err"], "kb.duplicate_document", "{v}");
    assert!(
        object_path(&skey).exists(),
        "重复提交不得删除仍被引用的上传资源"
    );
    assert_eq!(
        db_count(&pool, "SELECT COUNT(*) FROM erik_kb_document", &[]).await,
        docs_after_file
    );
    assert_eq!(total_jobs(&pool).await, jobs_after_file);
    // 非法 file 入参：空文件名 / 路径穿越 resource_key / 不存在的 resource_key → 400
    for upload in [
        json!({"resource_key": saved.as_str(), "filename": "  ", "mime": "text/markdown"}),
        json!({"resource_key": "../secret", "filename": "a.md", "mime": "text/markdown"}),
        json!({"resource_key": format!("kb_202001_{fmd5}.md"), "filename": "a.md", "mime": "text/markdown"}),
    ] {
        let (s, v) = post_doc(&base, json!({"source_type": "file", "upload": upload})).await;
        assert_eq!(s, 400, "{v}");
        assert!(
            v["msg"].as_str().is_some_and(|m| !m.is_empty()),
            "应带可读文案: {v}"
        );
    }
    let (s, v) = post_doc(
        &base,
        json!({"source_type": "file", "upload": {
            "resource_key": format!("kb_202001_{fmd5}.exe"), "filename": "a.exe",
            "mime": "text/markdown"
        }}),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "doc.unsupported_type", "{v}");
    assert_eq!(
        db_count(&pool, "SELECT COUNT(*) FROM erik_kb_document", &[]).await,
        docs_after_file
    );

    // 5. 上传闸门：非白名单扩展名 400 doc.unsupported_type；大写扩展名放行；非成员/非法 kb_id
    let (s, v) = post_form(
        &c,
        api(&base, "/kb-upload/preprocess"),
        Some(&tok_a),
        kb_preprocess_form(&kb_a, "evil.exe", 4, "e2fc714c4727ee9395f324cd2e7f331f"),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "doc.unsupported_type", "{v}");
    let (s, v) = post_form(
        &c,
        api(&base, "/kb-upload/preprocess"),
        Some(&tok_a),
        kb_preprocess_form(&kb_a, "UPPER.MD", 5, &md5_hex("hello")),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["resource_ext"], "md");
    let (s, v) = post_form(
        &c,
        api(&base, "/kb-upload/preprocess"),
        Some(&tok_a),
        kb_preprocess_form(&kb_a, "doc.md", 50 * 1024 * 1024 + 1, &fmd5),
    )
    .await;
    assert_eq!(s, 400, "超 50MB 应 400: {v}");
    let bob_md5 = md5_hex("bob-content");
    let (s, v) = post_form(
        &c,
        api(&base, "/kb-upload/preprocess"),
        Some(&tok_b),
        kb_preprocess_form(&kb_a, "doc.md", fsize, &bob_md5),
    )
    .await;
    assert_eq!(s, 404, "非成员预检应 404: {v}");
    let (s, v) = post_form(
        &c,
        api(&base, "/kb-upload/chunk"),
        Some(&tok_b),
        kb_chunk_form(&kb_a, &temp, &ext, &subdir, &bob_md5, b"bob".to_vec()),
    )
    .await;
    assert_eq!(s, 404, "非成员分片应 404: {v}");
    let (s, v) = post_form(
        &c,
        api(&base, "/kb-upload/preprocess"),
        Some(&tok_a),
        kb_preprocess_form("!!!", "doc.md", fsize, &fmd5),
    )
    .await;
    assert_eq!(s, 400, "非法 kb_id 应 400: {v}");
    let no_kb_form = reqwest::multipart::Form::new()
        .text("resource_name", "doc.md")
        .text("resource_size", "10")
        .text("resource_hash", md5_hex("no-kb-id"));
    let (s, v) = post_form(
        &c,
        api(&base, "/kb-upload/preprocess"),
        Some(&tok_a),
        no_kb_form,
    )
    .await;
    assert_eq!(s, 400, "缺 kb_id 应 400: {v}");
    assert_eq!(
        db_count(&pool, "SELECT COUNT(*) FROM erik_kb_document", &[]).await,
        docs_after_file
    );

    // 6. 入队失败补偿：Redis 不可达的新服务 → 500、文档 failed，资源保留且被引用、无无引用对象
    let (server_fail, base_fail) = common::start_server_conf(|conf| {
        patch_qdrant(conf, &qurl).replace("redis://127.0.0.1:6379/15", "redis://127.0.0.1:1/0")
    })
    .await;
    let fail_content = "# 入队失败\n\n新上传内容。";
    let fail_bytes = fail_content.as_bytes().to_vec();
    let fail_md5 = md5_hex(fail_content);
    let (s, v) = post_form(
        &c,
        api(&base_fail, "/kb-upload/preprocess"),
        Some(&tok_a),
        kb_preprocess_form(&kb_a, "fail.md", fail_bytes.len(), &fail_md5),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let (temp2, subdir2, ext2) = (
        v["data"]["resource_temp_base_name"]
            .as_str()
            .unwrap()
            .to_string(),
        v["data"]["group_sub_dir"].as_str().unwrap().to_string(),
        v["data"]["resource_ext"].as_str().unwrap().to_string(),
    );
    let (s, v) = post_form(
        &c,
        api(&base_fail, "/kb-upload/chunk"),
        Some(&tok_a),
        kb_chunk_form(
            &kb_a,
            &temp2,
            &ext2,
            &subdir2,
            &fail_md5,
            fail_bytes.clone(),
        ),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let saved2 = v["data"]["saved_path"].as_str().unwrap().to_string();
    let skey2 = upload_key(&saved2);
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base_fail, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "file", "upload": {
            "resource_key": saved2.as_str(), "filename": "fail.md",
            "mime": "text/markdown", "size": fail_bytes.len()
        }})),
    )
    .await;
    assert_eq!(s, 500, "{v}");
    assert!(v["err"].as_str().is_some_and(|e| !e.is_empty()), "{v}");
    let (f_doc, f_status, f_err): (i64, i8, String) = sqlx::query_as(
        "SELECT id, status, error FROM erik_kb_document WHERE kb_id = ? AND content_md5 = ?",
    )
    .bind(kb_a_num)
    .bind(&fail_md5)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(f_status, 4, "入队失败文档应置 failed");
    assert!(!f_err.is_empty());
    assert!(
        object_path(&skey2).exists(),
        "failed 文档仍引用上传资源，不应删除"
    );
    assert!(source_key_refs(&pool, org_a_num, &skey2).await >= 1);

    // URL 入队失败：新内容 page2 → 500、文档 failed，parse_cache/parsed 保留（文档引用 content_md5）
    let (s, v) = call(
        &c,
        Method::POST,
        &api(&base_fail, &format!("/kbs/{kb_a}/documents")),
        Some(&tok_a),
        Some(json!({"source_type": "url", "url": page2_url})),
    )
    .await;
    assert_eq!(s, 500, "{v}");
    assert!(v["err"].as_str().is_some_and(|e| !e.is_empty()), "{v}");
    let (u2_doc, u2_status, u2_err, u2_md5): (i64, i8, String, String) = sqlx::query_as(
        "SELECT id, status, error, content_md5 FROM erik_kb_document WHERE kb_id = ? AND source_type = 'url' AND source_uri = ?",
    )
    .bind(kb_a_num)
    .bind(&page2_url)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(u2_status, 4, "URL 入队失败文档应置 failed");
    assert!(!u2_err.is_empty());
    let pk2 = format!("parsed/{org_a_num}/{u2_md5}.md");
    assert!(
        object_path(&pk2).exists(),
        "URL failed 文档引用 parse_cache，parsed 对象应保留"
    );
    assert_eq!(parse_cache_count(&pool, org_a_num, &u2_md5).await, 1);
    assert_eq!(
        unreferenced_store_files(&pool, org_a_num).await,
        Vec::<String>::new()
    );
    let orphan_pc: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM erik_parse_cache pc WHERE pc.org_id = ? AND NOT EXISTS (\
         SELECT 1 FROM erik_kb_document d WHERE d.org_id = pc.org_id AND d.content_md5 = pc.content_md5)",
    )
    .bind(org_a_num)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(orphan_pc, 0, "不应存在无文档引用的 parse_cache");
    drop(server_fail);

    // 正常服务 retry 恢复：文档回到 pending 并重新入队
    for doc_id in [f_doc, u2_doc] {
        let h = enc_id(doc_id as u64);
        let (s, v) = call(
            &c,
            Method::POST,
            &api(&base, &format!("/documents/{h}/retry")),
            Some(&tok_a),
            None,
        )
        .await;
        assert_eq!(s, 200, "retry {h}: {v}");
        assert_eq!(doc_state(&pool, doc_id).await, (0, 1, String::new()));
        let (js, jkey, _payload, jentry) = latest_job(&pool, doc_id, "ingest").await;
        assert_eq!(js, 0);
        assert_eq!(jkey, format!("doc:{doc_id}:v1"));
        assert!(xmember(&mut rconn, &jentry.expect("retry entry")).await);
    }

    // 7. 跨组织共享上传资源：kb/... 命名空间无组织，source_key 引用计数必须全局
    let (org_b, _org_b_num) = personal_org(&c, &base, &tok_b).await;
    let (kb_b, kb_b_num) = create_kb(&c, &base, &tok_b, &org_b, "B上传库", &emb1_id).await;
    // org B 提交 org A 上传的同一资源（不同 KB 不算重复）→ 两个组织的文档引用同一文件 skey
    let (s, v) = submit_upload_doc(&c, &base, &tok_b, &kb_b, &saved, "b.md").await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["data"]["source_key"], skey.as_str());
    // 7a. 删除 org A 文档：全局仍有 org B 文档引用 → 文件保留
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base, &format!("/documents/{file_doc_id}")),
        Some(&tok_a),
        None,
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert!(
        object_path(&skey).exists(),
        "别的组织仍引用，删文档不得删文件"
    );

    // 7b. org B 提交 org A 仍引用的 skey2 时 INSERT 失败：全局引用计数 > 0 → 文件保留
    sqlx::raw_sql(
        "CREATE TRIGGER kb_document_force_insert_fail BEFORE INSERT ON erik_kb_document \
         FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'forced insert failure'",
    )
    .execute(&pool)
    .await
    .expect("创建故障注入触发器");
    let (s, v) = submit_upload_doc(&c, &base, &tok_b, &kb_b, &saved2, "fail-insert.md").await;
    let _ = sqlx::raw_sql("DROP TRIGGER IF EXISTS kb_document_force_insert_fail")
        .execute(&pool)
        .await;
    assert_eq!(s, 500, "{v}");
    assert!(
        object_path(&skey2).exists(),
        "插入失败补偿不得删除别的组织仍引用的文件"
    );
    let b_docs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM erik_kb_document WHERE kb_id = ? AND content_md5 = ?",
    )
    .bind(kb_b_num)
    .bind(&fail_md5)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(b_docs, 0, "INSERT 失败不应留下文档行");

    // 7c. 正常提交 skey2 → 两个组织都引用；删 org B 的 KB：skey 已无全局引用被清，
    //     skey2 仍被 org A 的 f_doc 引用必须保留
    let (s, v) = submit_upload_doc(&c, &base, &tok_b, &kb_b, &saved2, "b2.md").await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = call(
        &c,
        Method::DELETE,
        &api(&base, &format!("/kbs/{kb_b}")),
        Some(&tok_b),
        Some(json!({"confirm_name": "B上传库"})),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    assert!(
        object_path(&skey2).exists(),
        "别的组织文档仍引用 skey2，删 KB 不得删文件"
    );
    assert!(
        !object_path(&skey).exists(),
        "最后一个引用随 KB 删除后应清理文件"
    );
    let b_left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erik_kb_document WHERE kb_id = ?")
        .bind(kb_b_num)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(b_left, 0);
    assert_eq!(doc_state(&pool, f_doc).await.0, 0, "org A 文档应不受影响");

    drop(server);
    finish(&c, &qurl, &mut rconn).await;
}
