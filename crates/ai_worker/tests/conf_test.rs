//! `WorkerConf::from_ini`：worker 读与 admin 同源的配置文本。
use ai_worker::conf::WorkerConf;

/// 与 `admin/conf/app.conf.test` 同构的完整段落（无 `[queue]` / `[storage]` / `[rag] parse_timeout_secs`，
/// 用来验证缺省值）。
const TEST_INI: &str = r#"
[app]
name = bee-rust-admin-test
http_addr = 127.0.0.1:0
log_level = warn
upload_dir = target/test-uploads
hashids_salt = bee-admin-test-salt
hashids_min_len = 8
snowflake_worker = 1
snowflake_dc = 1
encrypt_key = base64:YmVlLWFkbWluLXRlc3Qta2V5LTMyLWJ5dGVzLW9rISE=

[db]
dsn = mysql://root:placeholder@127.0.0.1:3306/bee_admin_test

[jwt]
secret = test-secret-0123456789abcdefghijklmnop
expire_hours = 1

[auth]
max_fail = 5
lock_minutes = 10
captcha = false

[seed]
initial_admin_password = admin123

[attach]
quota_mb = 50

[redis]
url = redis://127.0.0.1:6379/15

[qdrant]
url = http://127.0.0.1:6333

[rag]
allow_loopback_fetch = true

[app_auth]
captcha = false
max_fail = 0
jwt_secret = test-app-secret-0123456789abcdefghij
"#;

fn parse_err(text: &str) -> String {
    match WorkerConf::from_ini(text) {
        Ok(_) => panic!("应当解析失败"),
        Err(e) => e,
    }
}

#[test]
fn parses_complete_test_ini_with_defaults() {
    let c = WorkerConf::from_ini(TEST_INI).expect("解析测试配置");
    assert_eq!(
        c.db_dsn,
        "mysql://root:placeholder@127.0.0.1:3306/bee_admin_test"
    );
    assert_eq!(c.redis_url, "redis://127.0.0.1:6379/15");
    assert_eq!(c.redis_key_prefix, "ak:");
    assert_eq!(c.qdrant_url, "http://127.0.0.1:6333");
    assert_eq!(c.storage_driver, "local");
    assert_eq!(c.storage_dir, "uploads/kb");
    assert_eq!(c.stream, "kb:jobs");
    assert_eq!(c.group, "kb-workers");
    assert_eq!(c.max_retries, 3);
    assert_eq!(c.worker_concurrency, 2);
    assert_eq!(c.heartbeat_secs, 60);
    assert_eq!(c.reclaim_idle_ms, 900_000);
    assert_eq!(c.retry_backoff_secs, vec![5, 30, 120]);
    assert_eq!(c.stream_trim_secs, 86_400);
    assert!(c.worker_enabled, "缺省 worker_enabled=true");
    assert_eq!(c.parse_timeout_secs, 120);
    assert_eq!(c.qdrant_timeout_ms, 1500);
    assert_eq!(c.max_chunks_per_doc, 2000);
    assert_eq!(c.max_doc_tokens, 2_000_000);
    assert_eq!(c.pdf_max_pages, 2000);
    assert_eq!(c.db_max_connections, 10);
    assert_eq!(c.snowflake_worker, 1);
    assert_eq!(c.snowflake_dc, 1);
    assert_eq!(
        c.encrypt_key,
        "base64:YmVlLWFkbWluLXRlc3Qta2V5LTMyLWJ5dGVzLW9rISE="
    );
    assert!(!c.encrypt_key.is_empty());
}

#[test]
fn parses_explicit_values_and_comments() {
    const CUSTOM: &str = r#"
# 注释行
[db]
dsn = mysql://u:p@127.0.0.1:3306/kb
; 另一种注释
[app]
snowflake_worker = 3
snowflake_dc = 2
encrypt_key = base64:abc

[redis]
url = redis://127.0.0.1:6380/2
key_prefix = kbx:

[qdrant]
url = http://127.0.0.1:6334

[storage]
driver = s3
dir = bucket/kb

[queue]
stream = kb:jobs:custom
group = kb-workers-2
max_retries = 5
worker_concurrency = 4
heartbeat_secs = 30
reclaim_idle_ms = 60000
retry_backoff_secs = 1, 10, 60, 300
stream_trim_secs = 3600
worker_enabled = false

[rag]
parse_timeout_secs = 90
qdrant_timeout_ms = 800
max_chunks_per_doc = 100
max_doc_tokens = 12345
pdf_max_pages = 7
"#;
    let c = WorkerConf::from_ini(CUSTOM).expect("解析自定义配置");
    assert_eq!(c.db_dsn, "mysql://u:p@127.0.0.1:3306/kb");
    assert_eq!(c.redis_url, "redis://127.0.0.1:6380/2");
    assert_eq!(c.redis_key_prefix, "kbx:");
    assert_eq!(c.qdrant_url, "http://127.0.0.1:6334");
    assert_eq!(c.storage_driver, "s3");
    assert_eq!(c.storage_dir, "bucket/kb");
    assert_eq!(c.stream, "kb:jobs:custom");
    assert_eq!(c.group, "kb-workers-2");
    assert_eq!(c.max_retries, 5);
    assert_eq!(c.worker_concurrency, 4);
    assert_eq!(c.heartbeat_secs, 30);
    assert_eq!(c.reclaim_idle_ms, 60_000);
    assert_eq!(c.retry_backoff_secs, vec![1, 10, 60, 300]);
    assert_eq!(c.stream_trim_secs, 3_600);
    assert!(!c.worker_enabled, "显式 false 生效");
    assert_eq!(c.parse_timeout_secs, 90);
    assert_eq!(c.qdrant_timeout_ms, 800);
    assert_eq!(c.max_chunks_per_doc, 100);
    assert_eq!(c.max_doc_tokens, 12_345);
    assert_eq!(c.pdf_max_pages, 7);
    assert_eq!(c.snowflake_worker, 3);
    assert_eq!(c.snowflake_dc, 2);
    assert_eq!(c.encrypt_key, "base64:abc");
}

#[test]
fn missing_or_empty_db_dsn_is_error() {
    let err = parse_err("[redis]\nurl = redis://127.0.0.1:6379/0\n");
    assert!(err.contains("dsn"), "错误信息应提到 dsn: {err}");
    let err = parse_err("[db]\ndsn =   \n");
    assert!(err.contains("dsn"), "空 dsn 也应报错: {err}");
}

#[test]
fn queue_heartbeat_and_reclaim_are_validated() {
    let base = "[db]\ndsn = mysql://u:p@127.0.0.1:3306/kb\n[queue]\n";
    let err = parse_err(&format!("{base}heartbeat_secs = 0\n"));
    assert!(err.contains("heartbeat_secs"), "{err}");
    let err = parse_err(&format!("{base}heartbeat_secs = 600\n"));
    assert!(
        err.contains("heartbeat_secs") && err.contains("600000"),
        "{err}"
    );
    let err = parse_err(&format!(
        "{base}heartbeat_secs = 60\nreclaim_idle_ms = 60000\n"
    ));
    assert!(err.contains("reclaim_idle_ms"), "{err}");
    let c = WorkerConf::from_ini(&format!(
        "{base}heartbeat_secs = 599\nreclaim_idle_ms = 599001\n"
    ))
    .expect("边界值应合法");
    assert_eq!(c.heartbeat_secs, 599);
    assert_eq!(c.reclaim_idle_ms, 599_001);
}

#[test]
fn db_max_connections_validates_and_env_overrides_snowflake() {
    let err = parse_err("[db]\ndsn = mysql://u:p@127.0.0.1:3306/kb\nmax_connections = 0\n");
    assert!(err.contains("max_connections"), "{err}");

    let mut c = WorkerConf::from_ini(TEST_INI).expect("解析测试配置");
    c.apply_env_overrides(|k| match k {
        "AK_SNOWFLAKE_WORKER" => Some("2".to_string()),
        "AK_SNOWFLAKE_DC" => Some("3".to_string()),
        _ => None,
    })
    .expect("环境变量覆盖");
    assert_eq!((c.snowflake_worker, c.snowflake_dc), (2, 3));

    let mut c = WorkerConf::from_ini(TEST_INI).expect("解析测试配置");
    let err = c
        .apply_env_overrides(|k| (k == "AK_SNOWFLAKE_WORKER").then(|| "bad".to_string()))
        .expect_err("非法节点号应拒绝");
    assert!(err.contains("AK_SNOWFLAKE_WORKER"), "{err}");
}
