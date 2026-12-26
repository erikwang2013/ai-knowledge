//! 运维加固验证：表前缀 `erik_` 迁移后新任务（用量/任务历史清理）、备份校验文件、
//! `/metrics` 数据库表大小指标。
mod common;
use reqwest::Method;
use serde_json::Value;

async fn call(
    c: &reqwest::Client,
    method: Method,
    url: String,
    token: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let mut rb = c.request(method, url);
    if let Some(t) = token {
        rb = rb.bearer_auth(t);
    }
    if let Some(b) = body {
        rb = rb.json(&b);
    }
    let r = rb.send().await.expect("请求发送失败");
    let status = r.status().as_u16();
    let v = r.json().await.unwrap_or(Value::Null);
    (status, v)
}

#[tokio::test]
async fn usage_kb_job_cleanup_backup_checksum_and_db_metrics() {
    let Some(dsn) = common::dsn() else { return };
    common::reset_db(&dsn).await;
    let backup_dir = "target/test-uploads/backup-ops";
    let _ = std::fs::remove_dir_all(backup_dir);
    let (_server, base) = common::start_server_conf(|c| {
        c.replace(
            "uploads = false",
            &format!("uploads = false\ndir = {backup_dir}"),
        )
    })
    .await;
    let c = reqwest::Client::new();
    let api = |p: &str| format!("{base}/api/v1{p}");
    let pool = sqlx::MySqlPool::connect(&dsn).await.unwrap();
    let admin = common::login(&base, "admin", "admin123")
        .await
        .expect("超管登录");

    // ── 新任务已注册并通过 jobs 接口可见 ──
    let (st, v) = call(&c, Method::GET, api("/jobs?size=100"), Some(&admin), None).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["data"]["total"], 13, "内置任务数: {v}");
    let jobs = v["data"]["list"].as_array().unwrap();
    let job_id = |code: &str| -> String {
        jobs.iter()
            .find(|j| j["code"] == code)
            .unwrap_or_else(|| panic!("缺任务 {code}: {v}"))["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let usage_job = job_id("usage_log_clean");
    let kb_job = job_id("kb_job_clean");
    let db_job = job_id("db_backup");
    assert!(jobs.iter().any(|j| j["code"] == "uploads_backup"));
    assert!(jobs.iter().any(|j| j["code"] == "backup_verify"));

    // ── 用量明细保留：超过 180 天的旧行被清，新行保留 ──
    let old_usage = common::new_row_id();
    let fresh_usage = common::new_row_id();
    for (id, days_ago) in [(old_usage, 200i64), (fresh_usage, 0i64)] {
        sqlx::query(
            "INSERT INTO erik_usage_log (id, org_id, user_id, model_id, kind, prompt_tokens, \
             completion_tokens, ref_id, created_at) VALUES (?, 1, 1, 1, 'chat', 1, 1, 1, DATE_SUB(NOW(), INTERVAL ? DAY))",
        )
        .bind(id)
        .bind(days_ago)
        .execute(&pool)
        .await
        .unwrap();
    }
    let mark = common::last_log_id(&pool, "usage_log_clean").await;
    let (st, v) = call(
        &c,
        Method::POST,
        api(&format!("/jobs/{usage_job}/run")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (status, msg, _) = common::wait_job_log(&pool, "usage_log_clean", mark).await;
    assert_eq!(status, 1, "{msg}");
    assert!(msg.contains("用量明细"), "{msg}");
    let old_left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erik_usage_log WHERE id = ?")
        .bind(old_usage)
        .fetch_one(&pool)
        .await
        .unwrap();
    let fresh_left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erik_usage_log WHERE id = ?")
        .bind(fresh_usage)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((old_left, fresh_left), (0, 1), "只清超期用量明细");

    // ── 任务历史保留：只清终态（done/failed）旧行，queued 与新行保留 ──
    let mut ids = Vec::new();
    for (status, days_ago) in [(2i64, 60i64), (3, 60), (0, 60), (2, 0)] {
        let id = common::new_row_id();
        ids.push(id);
        sqlx::query(
            "INSERT INTO erik_kb_job (id, org_id, kind, ref_id, status, attempts, error, payload, \
             idempotency_key, next_attempt_at, stream_entry_id, created_at, updated_at) \
             VALUES (?, 1, 'ingest', 1, ?, 0, '', '{}', '', NULL, NULL, \
             DATE_SUB(NOW(), INTERVAL ? DAY), DATE_SUB(NOW(), INTERVAL ? DAY))",
        )
        .bind(id)
        .bind(status)
        .bind(days_ago)
        .bind(days_ago)
        .execute(&pool)
        .await
        .unwrap();
    }
    let mark = common::last_log_id(&pool, "kb_job_clean").await;
    let (st, v) = call(
        &c,
        Method::POST,
        api(&format!("/jobs/{kb_job}/run")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (status, msg, _) = common::wait_job_log(&pool, "kb_job_clean", mark).await;
    assert_eq!(status, 1, "{msg}");
    assert!(msg.contains("任务记录"), "{msg}");
    let mut left = Vec::new();
    for id in ids {
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM erik_kb_job WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        left.push(n);
    }
    assert_eq!(left, vec![0, 0, 1, 1], "旧终态删除，queued 与新终态保留");

    // ── 数据库备份产出 .sql + .sha256 ──
    let mark = common::last_log_id(&pool, "db_backup").await;
    // 若启动 tick 已跑过，手动再触发一次也走同一个执行体
    let (st, v) = call(
        &c,
        Method::POST,
        api(&format!("/jobs/{db_job}/run")),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, 200, "{v}");
    let (status, msg, _) = common::wait_job_log(&pool, "db_backup", mark).await;
    assert_eq!(status, 1, "{msg}");
    assert!(msg.contains("sha256"), "备份摘要应含校验值: {msg}");
    let dir = std::path::Path::new(backup_dir);
    let mut sqls: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("sql"))
        .collect();
    sqls.sort();
    let latest = sqls.last().expect("应生成 .sql 备份");
    assert!(std::fs::metadata(latest).unwrap().len() > 0);
    let sidecar = format!("{}.sha256", latest.display());
    let text = std::fs::read_to_string(&sidecar).expect("应有 .sha256");
    let hash = text.split_whitespace().next().unwrap();
    assert_eq!(hash.len(), 64, "sha256 长度: {hash}");
    assert!(hash.chars().all(|ch| ch.is_ascii_hexdigit()), "{hash}");

    // ── /metrics 暴露数据库表大小 / 行数估计 ──
    let (st, _) = call(&c, Method::GET, format!("{base}/metrics"), None, None).await;
    assert_eq!(st, 200);
    let text = c
        .get(format!("{base}/metrics"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        text.contains("db_table_size_bytes{table=\"erik_kb_chunk\"}"),
        "{text}"
    );
    assert!(
        text.contains("db_table_rows_est{table=\"erik_usage_log\"}"),
        "{text}"
    );
}
