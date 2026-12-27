//! QA / 笔记提交内容长度上限：超限 400 common.too_long，边界值放行。
//! 需要 MySQL（`BEE_ADMIN_DB_DSN`，*_test）+ Redis（`AK_TEST_REDIS_URL`）+ Qdrant，缺一跳过。
mod common;
mod platform_kb_common;

use platform_kb_common::*;
use reqwest::Method;
use serde_json::{Value, json};

#[tokio::test]
async fn qa_and_note_content_length_limits() {
    let Some((env, server, base)) = setup().await else {
        return;
    };
    let Env {
        c,
        pool,
        mut rconn,
        qurl,
        tok_a,
        org_a,
        emb1_id,
        ..
    } = env;
    let (kb_a, _) = create_kb(&c, &base, &tok_a, &org_a, "内容上限库", &emb1_id).await;
    let url = api(&base, &format!("/kbs/{kb_a}/documents"));

    let docs_before = db_count(&pool, "SELECT COUNT(*) FROM erik_kb_document", &[]).await;

    // 超限：400 + common.too_long + field/max（按字符计，不是字节）。
    // question 上限 2000
    let (s, v) = post(
        &c,
        &url,
        &tok_a,
        json!({
            "source_type": "qa",
            "question": "问".repeat(2001),
            "answer": "答"
        }),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "common.too_long", "{v}");
    assert_eq!(v["args"]["field"], "question", "{v}");
    assert_eq!(v["args"]["max"], 2000, "{v}");

    // answer 上限 20000
    let (s, v) = post(
        &c,
        &url,
        &tok_a,
        json!({
            "source_type": "qa",
            "question": "问",
            "answer": "答".repeat(20001)
        }),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "common.too_long", "{v}");
    assert_eq!(v["args"]["field"], "answer", "{v}");
    assert_eq!(v["args"]["max"], 20000, "{v}");

    // note content 上限 100000
    let (s, v) = post(
        &c,
        &url,
        &tok_a,
        json!({
            "source_type": "note",
            "title": "超长笔记",
            "content": "字".repeat(100001)
        }),
    )
    .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["err"], "common.too_long", "{v}");
    assert_eq!(v["args"]["field"], "content", "{v}");
    assert_eq!(v["args"]["max"], 100000, "{v}");

    assert_eq!(
        db_count(&pool, "SELECT COUNT(*) FROM erik_kb_document", &[]).await,
        docs_before,
        "超限请求不得落库"
    );

    // 边界值（恰好等于上限）放行
    let question = "问".repeat(2000);
    let answer = "答".repeat(20000);
    let (s, v) = post(
        &c,
        &url,
        &tok_a,
        json!({
            "source_type": "qa",
            "question": question,
            "answer": answer
        }),
    )
    .await;
    assert_eq!(s, 200, "QA 边界值应放行: {v}");
    assert_eq!(v["data"]["source_type"], "qa");
    assert_eq!(
        v["data"]["title"].as_str().unwrap().chars().count(),
        128,
        "标题仍截断到 128"
    );

    let note = "字".repeat(100000);
    let (s, v) = post(
        &c,
        &url,
        &tok_a,
        json!({
            "source_type": "note",
            "title": "边界笔记",
            "content": note
        }),
    )
    .await;
    assert_eq!(s, 200, "笔记边界值应放行: {v}");
    assert_eq!(v["data"]["source_type"], "note");
    assert_eq!(v["data"]["size"], note.len() as i64);

    drop(server);
    finish(&c, &qurl, &mut rconn).await;
}

async fn post(c: &reqwest::Client, url: &str, token: &str, body: Value) -> (u16, Value) {
    call(c, Method::POST, url, Some(token), Some(body)).await
}
