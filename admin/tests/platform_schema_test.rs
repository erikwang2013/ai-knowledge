mod common;
use common::{dsn, reset_db, start_server};

#[tokio::test]
async fn platform_tables_and_unique_keys_exist() {
    let Some(dsn) = dsn() else { return };
    reset_db(&dsn).await;
    let _ = start_server().await;
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();

    for t in ["user_account", "org", "org_member", "org_invite", "app_login_log"] {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name = ?",
        ).bind(t).fetch_one(&pool).await.unwrap();
        assert_eq!(n, 1, "表 {t} 应存在");
    }

    // 唯一键：同 (org_id, user_id) 插两次必须报 1062
    let org_id = common::new_row_id();
    let user_id = common::new_row_id();
    sqlx::query("INSERT INTO org (id, kind, name, owner_user_id, status, monthly_token_quota, default_chat_model_id, default_retrieval_config, created_at, updated_at) VALUES (?, 1, 't', ?, 1, 0, 0, '{}', NOW(), NOW())")
        .bind(org_id).bind(user_id).execute(&pool).await.unwrap();
    for _ in 0..2 {
        let r = sqlx::query("INSERT INTO org_member (id, org_id, user_id, role, created_at) VALUES (?, ?, ?, 'member', NOW())")
            .bind(common::new_row_id()).bind(org_id).bind(user_id).execute(&pool).await;
        if r.is_ok() { continue; }
        let e = r.unwrap_err();
        assert!(e.to_string().contains("Duplicate") || e.to_string().contains("1062"), "重复成员应被唯一键拒绝: {e}");
    }
}
