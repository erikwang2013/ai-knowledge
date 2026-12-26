// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! M2-11 提交测试辅助：本地假网页、multipart 表单、saved_path 归一化与孤儿对象扫描。

use axum::Router;
use axum::http::{StatusCode, header};
use axum::routing::get;
use serde_json::Value;
use tokio::net::TcpListener;

pub async fn post_form(
    c: &reqwest::Client,
    url: String,
    token: Option<&str>,
    form: reqwest::multipart::Form,
) -> (u16, Value) {
    let mut rb = c.post(url).multipart(form);
    if let Some(t) = token {
        rb = rb.bearer_auth(t);
    }
    let r = rb.send().await.expect("请求发送失败");
    let status = r.status().as_u16();
    let v = r.json().await.unwrap_or(Value::Null);
    (status, v)
}

/// 本地假站点：`/page`、`/page2` 返回固定 HTML，`/redir` 302 → `/page`。
pub async fn fake_site() -> u16 {
    let app = Router::new()
        .route(
            "/page",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    "<html><head><title>测试文章</title></head><body><article><p>文章正文内容。</p></article></body></html>",
                )
            }),
        )
        .route(
            "/page2",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    "<html><head><title>第二篇</title></head><body><article><p>第二篇正文内容。</p></article></body></html>",
                )
            }),
        )
        .route(
            "/redir",
            get(|| async { (StatusCode::FOUND, [(header::LOCATION, "/page")]) }),
        );
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(l, app).await;
    });
    port
}

pub fn kb_preprocess_form(
    kb_id: &str,
    name: &str,
    size: usize,
    hash: &str,
) -> reqwest::multipart::Form {
    reqwest::multipart::Form::new()
        .text("kb_id", kb_id.to_string())
        .text("resource_name", name.to_string())
        .text("resource_size", size.to_string())
        .text("resource_hash", hash.to_string())
        .text("group", "kb".to_string())
        .text("locale", "zh".to_string())
}

pub fn kb_chunk_form(
    kb_id: &str,
    temp_base: &str,
    ext: &str,
    subdir: &str,
    hash: &str,
    bytes: Vec<u8>,
) -> reqwest::multipart::Form {
    reqwest::multipart::Form::new()
        .text("kb_id", kb_id.to_string())
        .text("chunk_total", "1".to_string())
        .text("chunk_index", "1".to_string())
        .text("resource_temp_basename", temp_base.to_string())
        .text("resource_ext", ext.to_string())
        .text("group_subdir", subdir.to_string())
        .text("resource_hash", hash.to_string())
        .text("group", "kb".to_string())
        .text("locale", "zh".to_string())
        .part(
            "resource_chunk",
            reqwest::multipart::Part::bytes(bytes).file_name("blob"),
        )
}

/// 以指定用户 / 知识库提交已上传资源（`saved_path` 作 `resource_key`），返回 (status, body)。
pub async fn submit_upload_doc(
    c: &reqwest::Client,
    base: &str,
    token: &str,
    kb_id: &str,
    saved: &str,
    filename: &str,
) -> (u16, Value) {
    let body = serde_json::json!({"source_type": "file", "upload": {
        "resource_key": saved, "filename": filename, "mime": "text/markdown"
    }});
    let r = c
        .post(format!("{base}/api/v1/app/kbs/{kb_id}/documents"))
        .bearer_auth(token)
        .json(&body)
        .send()
        .await
        .expect("提交失败");
    let status = r.status().as_u16();
    (status, r.json().await.unwrap_or(Value::Null))
}

/// 插件 `saved_path`（`kb_<subdir>_<name>`）→ 对象存储键（`kb/<subdir>/<name>`）。
pub fn upload_key(saved_path: &str) -> String {
    let mut p = saved_path.splitn(3, '_');
    let (Some(g), Some(sub), Some(name)) = (p.next(), p.next(), p.next()) else {
        panic!("非法 saved_path: {saved_path}");
    };
    assert_eq!(g, "kb", "saved_path 分组应为 kb: {saved_path}");
    format!("kb/{sub}/{name}")
}

/// 扫 `uploads/kb/{kb,raw}` 下的成品文件（跳过 `.part` 临时片），返回无 `kb_document`
/// 引用的存储键（按 org 范围查，与提交补偿同一口径）。
pub async fn unreferenced_store_files(pool: &sqlx::MySqlPool, org_id: i64) -> Vec<String> {
    let root = std::path::Path::new("uploads/kb");
    let mut stack = vec![root.join("kb"), root.join("raw")];
    let mut out = Vec::new();
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if rel.ends_with(".part") {
                continue;
            }
            let refs: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM kb_document WHERE org_id = ? AND source_key = ?",
            )
            .bind(org_id)
            .bind(&rel)
            .fetch_one(pool)
            .await
            .unwrap();
            if refs == 0 {
                out.push(rel);
            }
        }
    }
    out.sort();
    out
}
