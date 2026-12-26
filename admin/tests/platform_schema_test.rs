mod common;
use common::{dsn, reset_db, start_server};

#[tokio::test]
async fn platform_tables_and_unique_keys_exist() {
    let Some(dsn) = dsn() else { return };
    reset_db(&dsn).await;
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();
    // 旧库无前缀表应在启动迁移时改名到 erik_ 前缀并保留数据
    sqlx::query(
        "CREATE TABLE parse_cache ( \
           id BIGINT NOT NULL, org_id BIGINT NOT NULL, content_md5 VARCHAR(32) NOT NULL DEFAULT '', \
           parsed_object_key VARCHAR(512) NOT NULL DEFAULT '', status TINYINT NOT NULL DEFAULT 0, \
           parser_version INT NOT NULL DEFAULT 0, error TEXT NOT NULL, \
           created_at DATETIME NOT NULL, updated_at DATETIME NOT NULL, \
           PRIMARY KEY (id), UNIQUE KEY uk_parse_cache_org_md5 (org_id, content_md5) \
         ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    ).execute(&pool).await.unwrap();
    let legacy_id = common::new_row_id();
    sqlx::query("INSERT INTO parse_cache (id, org_id, content_md5, parsed_object_key, status, parser_version, error, created_at, updated_at) VALUES (?, ?, 'legacy-md5', 'legacy-key', 1, 1, '', NOW(), NOW())")
        .bind(legacy_id).bind(common::new_row_id()).execute(&pool).await.unwrap();
    let _ = start_server().await;
    let old_exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name = 'parse_cache'")
        .fetch_one(&pool).await.unwrap();
    assert_eq!(old_exists, 0, "旧无前缀表应已改名");
    let kept: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erik_parse_cache WHERE id = ?")
        .bind(legacy_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, 1, "改名迁移必须保留旧数据");

    for t in [
        "erik_user_account",
        "erik_org",
        "erik_org_member",
        "erik_org_invite",
        "erik_app_login_log",
        "erik_knowledge_base",
        "erik_kb_document",
        "erik_kb_chunk",
        "erik_parse_cache",
        "erik_llm_provider",
        "erik_llm_model",
        "erik_usage_daily",
        "erik_usage_log",
    ] {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name = ?",
        ).bind(t).fetch_one(&pool).await.unwrap();
        assert_eq!(n, 1, "表 {t} 应存在");
    }

    // 唯一键：同 (org_id, user_id) 插两次必须报 1062
    let org_id = common::new_row_id();
    let user_id = common::new_row_id();
    sqlx::query("INSERT INTO erik_org (id, kind, name, owner_user_id, status, monthly_token_quota, default_chat_model_id, default_retrieval_config, created_at, updated_at) VALUES (?, 1, 't', ?, 1, 0, 0, '{}', NOW(), NOW())")
        .bind(org_id).bind(user_id).execute(&pool).await.unwrap();
    for _ in 0..2 {
        let r = sqlx::query("INSERT INTO erik_org_member (id, org_id, user_id, role, created_at) VALUES (?, ?, ?, 'member', NOW())")
            .bind(common::new_row_id()).bind(org_id).bind(user_id).execute(&pool).await;
        if r.is_ok() {
            continue;
        }
        let e = r.unwrap_err();
        assert!(
            e.to_string().contains("Duplicate") || e.to_string().contains("1062"),
            "重复成员应被唯一键拒绝: {e}"
        );
    }

    // 唯一键：parse_cache (org_id, content_md5)
    let pc_org = common::new_row_id();
    sqlx::query("INSERT INTO erik_parse_cache (id, org_id, content_md5, parsed_object_key, status, parser_version, error, created_at, updated_at) VALUES (?, ?, 'md5-a', 'k', 1, 1, '', NOW(), NOW())")
        .bind(common::new_row_id()).bind(pc_org).execute(&pool).await.unwrap();
    let dup = sqlx::query("INSERT INTO erik_parse_cache (id, org_id, content_md5, parsed_object_key, status, parser_version, error, created_at, updated_at) VALUES (?, ?, 'md5-a', 'k2', 1, 1, '', NOW(), NOW())")
        .bind(common::new_row_id()).bind(pc_org).execute(&pool).await;
    let e = dup.expect_err("重复 parse_cache 应被唯一键拒绝");
    assert!(
        e.to_string().contains("Duplicate") || e.to_string().contains("1062"),
        "parse_cache 唯一键应报 1062: {e}"
    );

    // 唯一键：usage_daily (org_id, stat_date, model_id, kind)
    let ud_org = common::new_row_id();
    let ud_model = common::new_row_id();
    sqlx::query("INSERT INTO erik_usage_daily (id, org_id, stat_date, model_id, kind, requests, prompt_tokens, completion_tokens) VALUES (?, ?, '2026-01-01', ?, 'chat', 1, 2, 3)")
        .bind(common::new_row_id()).bind(ud_org).bind(ud_model).execute(&pool).await.unwrap();
    let dup = sqlx::query("INSERT INTO erik_usage_daily (id, org_id, stat_date, model_id, kind, requests, prompt_tokens, completion_tokens) VALUES (?, ?, '2026-01-01', ?, 'chat', 1, 2, 3)")
        .bind(common::new_row_id()).bind(ud_org).bind(ud_model).execute(&pool).await;
    let e = dup.expect_err("重复 usage_daily 应被唯一键拒绝");
    assert!(
        e.to_string().contains("Duplicate") || e.to_string().contains("1062"),
        "usage_daily 唯一键应报 1062: {e}"
    );

    // 索引：指定名字全部存在于 information_schema.statistics
    for (t, idx) in [
        ("erik_knowledge_base", "idx_kb_org"),
        ("erik_kb_document", "idx_kb_doc_kb"),
        ("erik_kb_document", "idx_kb_doc_hash"),
        ("erik_kb_chunk", "idx_chunk_doc"),
        ("erik_kb_chunk", "idx_chunk_org_kb"),
        ("erik_llm_model", "idx_llm_model_provider"),
        ("erik_llm_model", "idx_llm_model_kind"),
        ("erik_usage_log", "idx_usage_log_org"),
    ] {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(DISTINCT index_name) FROM information_schema.statistics WHERE table_schema = DATABASE() AND table_name = ? AND index_name = ?",
        ).bind(t).bind(idx).fetch_one(&pool).await.unwrap();
        assert_eq!(n, 1, "表 {t} 应有索引 {idx}");
    }

    // record_usage：同事务写 usage_log + upsert usage_daily；usage_daily 写失败时 usage_log 不残留
    let _ = ai_store::snowflake::init(1, 1);
    let orm_pool = bee_orm::pool::mysql::Pool::connect(&dsn, 4).unwrap();
    let ru_org = common::new_row_id();
    let ru_model = common::new_row_id();
    let ref1 = common::new_row_id();
    let ref2 = common::new_row_id();

    ai_store::usage::record_usage(&orm_pool, ru_org, 1, ru_model, "chat", 10, 5, ref1)
        .await
        .unwrap();
    ai_store::usage::record_usage(&orm_pool, ru_org, 1, ru_model, "chat", 20, 7, ref2)
        .await
        .unwrap();

    let log_n: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM erik_usage_log WHERE ref_id IN (?, ?)")
            .bind(ref1)
            .bind(ref2)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(log_n, 2, "两次记账应各写一条 usage_log");

    let (requests, prompt, completion): (i64, i64, i64) = sqlx::query_as(
        "SELECT requests, prompt_tokens, completion_tokens FROM erik_usage_daily WHERE org_id = ? AND model_id = ? AND kind = 'chat'",
    ).bind(ru_org).bind(ru_model).fetch_one(&pool).await.unwrap();
    assert_eq!(
        (requests, prompt, completion),
        (2, 30, 12),
        "同日同模型应累加到一行"
    );

    // 事务性：制造 usage_daily 写入失败
    sqlx::query("DROP TABLE erik_usage_daily")
        .execute(&pool)
        .await
        .unwrap();
    let ref3 = common::new_row_id();
    let failed =
        ai_store::usage::record_usage(&orm_pool, ru_org, 1, ru_model, "chat", 1, 1, ref3).await;
    let leftover: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erik_usage_log WHERE ref_id = ?")
        .bind(ref3)
        .fetch_one(&pool)
        .await
        .unwrap();
    let ddl = ai_store::schema::statements()
        .into_iter()
        .find(|s| s.contains("CREATE TABLE IF NOT EXISTS erik_usage_daily"))
        .expect("schema 应包含 usage_daily DDL");
    sqlx::query(ddl).execute(&pool).await.unwrap();
    assert!(
        failed.is_err(),
        "usage_daily 缺失时 record_usage 应报错: {failed:?}"
    );
    assert_eq!(leftover, 0, "usage_daily 写失败时 usage_log 不得残留");
}
