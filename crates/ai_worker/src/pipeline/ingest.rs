//! Ingest / Reindex：解析缓存 → 分块 → 嵌入（Redis 缓存 + usage）→ Qdrant 写入。

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use ai_core::chunk::{Chunk, estimate_tokens};
use ai_core::parse::{
    ParseError, ParsedDoc, SourceKind, kind_from_filename, parse_bytes_with_limits,
};
use ai_index::error::IndexError;
use ai_index::qdrant::{Point, SearchFilter};
use bee_orm::Value;
use std::collections::HashMap;
use std::time::Instant;
use tokio::sync::Semaphore;

use super::common::{self, DocRow, EMBED_BATCH, EmbedModel};
use super::lock;
use super::{JobError, WorkerCtx};
use crate::queue::Job;

struct Attempt {
    ids: Vec<i64>,
    model_id: Option<i64>,
}

struct NewChunk {
    id: i64,
    ordinal: usize,
    content: String,
    token_count: usize,
    heading_path: String,
    content_hash: String,
}

pub async fn run(ctx: &WorkerCtx, job: &Job) -> Result<(), JobError> {
    let doc_id = job
        .payload
        .get("doc_id")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| JobError::Fatal("任务 payload 缺少 doc_id".into()))?;
    let Some(doc) = common::load_doc(ctx, doc_id).await? else {
        return Ok(());
    };
    let expected_version = job
        .payload
        .get("version")
        .and_then(|v| v.as_i64())
        .unwrap_or(doc.version);
    if doc.version != expected_version {
        return Ok(());
    }
    let updated = ctx
        .db
        .execute(
            "UPDATE erik_kb_document SET status = 1, error = '', updated_at = NOW() \
         WHERE id = ? AND version = ? AND status IN (0, 1, 2)",
            &[Value::from(doc.id), Value::from(expected_version)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("更新文档为解析中失败: {e}")))?;
    // 已就绪（3）/失败（4）或被并发改写：不再进入解析
    if updated == 0 && !lock::doc_active(ctx, doc.id, expected_version).await? {
        return Ok(());
    }

    let mut attempt = Attempt {
        ids: Vec::new(),
        model_id: None,
    };
    match run_inner(ctx, &doc, expected_version, &mut attempt).await {
        Ok(()) => Ok(()),
        Err(JobError::Fatal(msg)) => {
            if let Some(model_id) = attempt.model_id {
                cleanup_attempt(ctx, &doc, model_id, &attempt.ids).await;
            }
            attempt.ids.clear();
            lock::fail_doc(ctx, doc.id, expected_version, &msg).await
        }
        Err(e @ JobError::Retry(_)) => Err(e),
    }
}

async fn run_inner(
    ctx: &WorkerCtx,
    doc: &DocRow,
    expected_version: i64,
    attempt: &mut Attempt,
) -> Result<(), JobError> {
    let Some(kb) = common::load_kb(ctx, doc.kb_id).await? else {
        return Err(JobError::Fatal("知识库不存在".into()));
    };
    let embed = common::load_embed_config(ctx, kb.embedding_model_id).await?;
    attempt.model_id = Some(embed.model_id);

    let chunks: Vec<Chunk> = match doc.source_type.as_str() {
        "qa" => qa_chunks(ctx, doc).await?,
        "note" | "file" => {
            let markdown = obtain_markdown(ctx, doc).await?;
            chunk_markdown(&markdown, &kb.chunk_config).await?
        }
        "url" => {
            let markdown = url_markdown(ctx, doc).await?;
            chunk_markdown(&markdown, &kb.chunk_config).await?
        }
        other => return Err(JobError::Fatal(format!("不支持的文档来源类型: {other}"))),
    };
    if chunks.is_empty() {
        return Err(JobError::Fatal("文档没有可索引的文本".into()));
    }

    // 阶段 5 守卫：解析/分块期间文档可能被删除、改版本或状态被改写
    if !lock::doc_active(ctx, doc.id, expected_version).await? {
        return Ok(());
    }

    // development-plan §3.3 文档大小上限：分块数 / token 总数
    let total_tokens: usize = chunks.iter().map(|c| c.token_count).sum();
    if chunks.len() > ctx.conf.max_chunks_per_doc || total_tokens > ctx.conf.max_doc_tokens {
        return Err(JobError::Fatal(
            "文档超过大小上限：分块数/token 数超出限制".into(),
        ));
    }

    let mut new_chunks = Vec::with_capacity(chunks.len());
    for (ordinal, c) in chunks.into_iter().enumerate() {
        let id = ai_store::snowflake::next_id()
            .map_err(|e| JobError::Retry(format!("生成分块 ID 失败: {e}")))?;
        let content_hash = common::md5_hex(c.content.as_bytes());
        new_chunks.push(NewChunk {
            id,
            ordinal,
            content: c.content,
            token_count: c.token_count,
            heading_path: c.heading_path,
            content_hash,
        });
    }

    // 替换旧索引：先删 Qdrant 点（忽略集合不存在的 404），再事务替换 kb_chunk
    let doc_filter = SearchFilter {
        org_id: doc.org_id,
        kb_ids: vec![doc.kb_id],
        doc_id: Some(doc.id),
        chunk_id: None,
        enabled_only: false,
    };
    common::delete_points_ignore_404(ctx, embed.model_id, &doc_filter).await?;
    replace_chunk_rows(ctx, doc, &new_chunks).await?;
    attempt.ids = new_chunks.iter().map(|c| c.id).collect();

    let updated = ctx
        .db
        .execute(
            "UPDATE erik_kb_document SET status = 2, chunk_count = ?, updated_at = NOW() WHERE id = ? AND version = ? AND status IN (1, 2)",
            &[
                Value::from(new_chunks.len() as i64),
                Value::from(doc.id),
                Value::from(expected_version),
            ],
        )
        .await
        .map_err(|e| JobError::Retry(format!("更新文档为索引中失败: {e}")))?;
    if updated == 0 {
        cleanup_attempt(ctx, doc, embed.model_id, &attempt.ids).await;
        attempt.ids.clear();
        return Ok(());
    }

    let (texts, prompt_tokens) = truncate_inputs(&new_chunks, &embed);
    let vectors = embed_chunks(ctx, &embed, &new_chunks, &texts).await?;

    // 阶段 9 守卫：嵌入期间文档被删除/改版本/状态被改写则不落索引
    if !lock::doc_active(ctx, doc.id, expected_version).await? {
        cleanup_attempt(ctx, doc, embed.model_id, &attempt.ids).await;
        attempt.ids.clear();
        return Ok(());
    }

    match ctx
        .index
        .ensure_collection(embed.model_id, embed.dimension)
        .await
    {
        Ok(()) => {}
        Err(IndexError::DimensionMismatch(msg)) => {
            return Err(JobError::Fatal(format!("向量集合维度不匹配: {msg}")));
        }
        Err(e) => return Err(JobError::Retry(format!("确保向量集合失败: {e}"))),
    }

    let sparse_texts: Vec<String> = new_chunks.iter().map(|c| c.content.clone()).collect();
    let sparse = common::sparse_encode_all(sparse_texts).await?;
    let mut points = Vec::with_capacity(new_chunks.len());
    for ((c, dense), sp) in new_chunks.iter().zip(vectors).zip(sparse) {
        points.push(Point {
            id: c.id,
            dense,
            sparse: sp,
            payload: serde_json::json!({
                "org_id": doc.org_id,
                "kb_id": doc.kb_id,
                "doc_id": doc.id,
                "chunk_id": c.id,
                "enabled": true,
                "content_hash": c.content_hash,
            }),
        });
    }
    for batch in points.chunks(64) {
        ctx.index
            .upsert(embed.model_id, batch)
            .await
            .map_err(|e| JobError::Retry(format!("写入向量索引失败: {e}")))?;
    }

    // 阶段 10 守卫：写入前再次确认文档仍有效
    if !lock::doc_active(ctx, doc.id, expected_version).await? {
        cleanup_attempt(ctx, doc, embed.model_id, &attempt.ids).await;
        attempt.ids.clear();
        return Ok(());
    }
    let total_tokens: i64 = new_chunks.iter().map(|c| c.token_count as i64).sum();
    let updated = ctx
        .db
        .execute(
            "UPDATE erik_kb_document SET status = 3, error = '', chunk_count = ?, token_count = ?, updated_at = NOW() WHERE id = ? AND version = ? AND status IN (1, 2)",
            &[
                Value::from(new_chunks.len() as i64),
                Value::from(total_tokens),
                Value::from(doc.id),
                Value::from(expected_version),
            ],
        )
        .await
        .map_err(|e| JobError::Retry(format!("更新文档就绪状态失败: {e}")))?;
    if updated == 0 {
        cleanup_attempt(ctx, doc, embed.model_id, &attempt.ids).await;
    } else {
        // 仅在最终状态写入成功后记用量：被并发改写/清理的尝试不计费
        ai_store::usage::record_usage(
            &ctx.db,
            doc.org_id,
            doc.created_by,
            embed.model_id,
            "embedding",
            prompt_tokens,
            0,
            doc.id,
        )
        .await
        .map_err(|e| JobError::Retry(format!("记录嵌入用量失败: {e}")))?;
    }
    attempt.ids.clear();
    Ok(())
}

/// 解析产物：优先复用解析缓存，否则解析并回写缓存。note 按纯文本、file 按扩展名/MIME 识别格式。
async fn obtain_markdown(ctx: &WorkerCtx, doc: &DocRow) -> Result<String, JobError> {
    if let Some(pc) = common::load_parse_cache(ctx, doc.org_id, &doc.content_md5).await?
        && pc.status == 1
        && !pc.parsed_object_key.is_empty()
    {
        {
            let bytes = ctx
                .store
                .get(&pc.parsed_object_key)
                .await
                .map_err(|e| JobError::Fatal(format!("读取解析产物失败: {e}")))?;
            return String::from_utf8(bytes)
                .map_err(|e| JobError::Fatal(format!("解析产物不是有效的 UTF-8 文本: {e}")));
        }
    }

    let kind = if doc.source_type == "note" {
        SourceKind::Text
    } else {
        kind_from_filename(&doc.title, &doc.mime)
            .ok_or_else(|| JobError::Fatal("不支持的文档格式".into()))?
    };
    let bytes = ctx
        .store
        .get(&doc.source_key)
        .await
        .map_err(|e| JobError::Fatal(format!("读取源文件失败: {e}")))?;
    let parsed = match parse_source(
        kind,
        bytes,
        ctx.conf.parse_timeout_secs,
        ctx.conf.pdf_max_pages,
    )
    .await
    {
        ParseOutcome::TimedOut => return Err(JobError::Fatal("解析超时".into())),
        ParseOutcome::Panicked(msg) => return Err(JobError::Retry(format!("任务 panic: {msg}"))),
        ParseOutcome::Done(Err(ParseError::NeedsOcr)) => {
            return Err(JobError::Fatal("需要 OCR，v1 不支持".into()));
        }
        ParseOutcome::Done(Err(e)) => return Err(JobError::Fatal(e.to_string())),
        ParseOutcome::Done(Ok(parsed)) => parsed,
    };

    let parsed_key = format!("parsed/{}/{}.md", doc.org_id, doc.content_md5);
    ctx.store
        .put(&parsed_key, parsed.markdown.as_bytes())
        .await
        .map_err(|e| JobError::Retry(format!("写入解析产物失败: {e}")))?;
    let id = ai_store::snowflake::next_id()
        .map_err(|e| JobError::Retry(format!("生成解析缓存 ID 失败: {e}")))?;
    ctx.db
        .execute(
            "INSERT INTO erik_parse_cache (id, org_id, content_md5, parsed_object_key, status, parser_version, error, created_at, updated_at) \
VALUES (?, ?, ?, ?, 1, 1, '', NOW(), NOW()) \
ON DUPLICATE KEY UPDATE parsed_object_key = VALUES(parsed_object_key), status = 1, parser_version = 1, error = '', updated_at = NOW()",
            &[
                Value::from(id),
                Value::from(doc.org_id),
                Value::from(doc.content_md5.as_str()),
                Value::from(parsed_key.as_str()),
            ],
        )
        .await
        .map_err(|e| JobError::Retry(format!("写入解析缓存失败: {e}")))?;
    Ok(parsed.markdown)
}

enum ParseOutcome {
    Done(Result<ParsedDoc, ParseError>),
    TimedOut,
    Panicked(String),
}

/// 进程级解析并发上限：解析在线程池阻塞执行，超时丢弃 JoinHandle 无法中止线程，
/// 必须限制同时在跑的解析数，防止超时/大文档堆积耗尽 blocking 线程池。
static PARSE_SEM: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(4)));

/// `timeout_secs == 0` 视为立即超时；解析 panic 被捕获为 Retry。
async fn parse_source(
    kind: SourceKind,
    bytes: Vec<u8>,
    timeout_secs: u64,
    pdf_max_pages: usize,
) -> ParseOutcome {
    if timeout_secs == 0 {
        return ParseOutcome::TimedOut;
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    let permit = match tokio::time::timeout_at(deadline, PARSE_SEM.clone().acquire_owned()).await {
        Err(_) => return ParseOutcome::TimedOut,
        Ok(Err(_)) => return ParseOutcome::Panicked("解析并发信号量已关闭".into()),
        Ok(Ok(p)) => p,
    };
    let handle = tokio::task::spawn_blocking(move || {
        // permit 移入闭包：即使外层超时丢弃 JoinHandle，也要等解析线程真正结束才释放名额
        let _permit = permit;
        parse_bytes_with_limits(kind, &bytes, pdf_max_pages)
    });
    match tokio::time::timeout_at(deadline, handle).await {
        Err(_) => ParseOutcome::TimedOut,
        Ok(Err(join)) => {
            if join.is_panic() {
                ParseOutcome::Panicked(common::panic_message(join.into_panic()))
            } else {
                ParseOutcome::Panicked(join.to_string())
            }
        }
        Ok(Ok(res)) => ParseOutcome::Done(res),
    }
}

async fn url_markdown(ctx: &WorkerCtx, doc: &DocRow) -> Result<String, JobError> {
    let Some(pc) = common::load_parse_cache(ctx, doc.org_id, &doc.content_md5).await? else {
        return Err(JobError::Fatal("解析缓存不存在，请重新提交链接".into()));
    };
    if pc.status != 1 || pc.parsed_object_key.is_empty() {
        return Err(JobError::Fatal("解析缓存尚未就绪，请稍后重试".into()));
    }
    let bytes = ctx
        .store
        .get(&pc.parsed_object_key)
        .await
        .map_err(|e| JobError::Fatal(format!("读取解析产物失败: {e}")))?;
    String::from_utf8(bytes)
        .map_err(|e| JobError::Fatal(format!("解析产物不是有效的 UTF-8 文本: {e}")))
}

async fn qa_chunks(ctx: &WorkerCtx, doc: &DocRow) -> Result<Vec<Chunk>, JobError> {
    #[derive(serde::Deserialize)]
    struct Qa {
        question: String,
        answer: String,
    }
    let bytes = ctx
        .store
        .get(&doc.source_key)
        .await
        .map_err(|e| JobError::Fatal(format!("读取 QA 对象失败: {e}")))?;
    let qa: Qa = serde_json::from_slice(&bytes)
        .map_err(|e| JobError::Fatal(format!("QA 对象格式非法: {e}")))?;
    tokio::task::spawn_blocking(move || ai_core::chunk::chunk_qa(&qa.question, &qa.answer))
        .await
        .map_err(|e| common::join_error(e, "QA 分块"))
}

async fn chunk_markdown(markdown: &str, raw_cfg: &str) -> Result<Vec<Chunk>, JobError> {
    let cfg = common::parse_chunk_config(raw_cfg);
    let md = markdown.to_string();
    tokio::task::spawn_blocking(move || ai_core::chunk::chunk_document(&md, &cfg))
        .await
        .map_err(|e| common::join_error(e, "分块"))
}

async fn replace_chunk_rows(
    ctx: &WorkerCtx,
    doc: &DocRow,
    chunks: &[NewChunk],
) -> Result<(), JobError> {
    let mut conn = ctx
        .db
        .get()
        .await
        .map_err(|e| JobError::Retry(format!("获取数据库连接失败: {e}")))?;
    conn.begin()
        .await
        .map_err(|e| JobError::Retry(format!("开启分块事务失败: {e}")))?;
    let res: Result<(), bee_orm::OrmError> = async {
        conn.execute(
            "DELETE FROM erik_kb_chunk WHERE org_id = ? AND doc_id = ?",
            &[Value::from(doc.org_id), Value::from(doc.id)],
        )
        .await?;
        for c in chunks {
            conn.execute(
                "INSERT INTO erik_kb_chunk (id, org_id, kb_id, doc_id, ordinal, content, token_count, heading_path, enabled, content_hash, created_at, updated_at) \
VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?, NOW(), NOW())",
                &[
                    Value::from(c.id),
                    Value::from(doc.org_id),
                    Value::from(doc.kb_id),
                    Value::from(doc.id),
                    Value::from(c.ordinal as i64),
                    Value::from(c.content.as_str()),
                    Value::from(c.token_count as i64),
                    Value::from(c.heading_path.as_str()),
                    Value::from(c.content_hash.as_str()),
                ],
            )
            .await?;
        }
        Ok(())
    }
    .await;
    match res {
        Ok(()) => conn
            .commit()
            .await
            .map_err(|e| JobError::Retry(format!("提交分块事务失败: {e}"))),
        Err(e) => {
            let _ = conn.rollback().await;
            Err(JobError::Retry(format!("写入分块失败: {e}")))
        }
    }
}

/// 超出模型上下文长度的分块按 token 截断后嵌入；usage 记录截断后的估算 token 总和。
fn truncate_inputs(chunks: &[NewChunk], embed: &EmbedModel) -> (Vec<String>, i64) {
    let mut texts = Vec::with_capacity(chunks.len());
    let mut prompt_tokens = 0i64;
    for c in chunks {
        let text = if embed.context_length > 0 && estimate_tokens(&c.content) > embed.context_length
        {
            tracing::warn!(
                "分块 {} 超出模型上下文长度 {}，已截断",
                c.id,
                embed.context_length
            );
            common::truncate_to_tokens(&c.content, embed.context_length)
        } else {
            c.content.clone()
        };
        prompt_tokens += estimate_tokens(&text) as i64;
        texts.push(text);
    }
    (texts, prompt_tokens)
}

struct MissEntry {
    hash: String,
    positions: Vec<usize>,
    text: String,
    token: Option<String>,
}

async fn embed_chunks(
    ctx: &WorkerCtx,
    embed: &EmbedModel,
    chunks: &[NewChunk],
    texts: &[String],
) -> Result<Vec<Vec<f32>>, JobError> {
    let n = texts.len();
    let mut vectors: Vec<Option<Vec<f32>>> = (0..n).map(|_| None).collect();
    for start in (0..n).step_by(EMBED_BATCH) {
        let end = (start + EMBED_BATCH).min(n);
        let mut misses: Vec<usize> = Vec::new();
        for pos in start..end {
            match common::cache_get(
                ctx,
                embed.model_id,
                embed.context_length,
                &chunks[pos].content_hash,
            )
            .await?
            {
                Some(v) if v.len() == embed.dimension => vectors[pos] = Some(v),
                _ => misses.push(pos),
            }
        }
        if misses.is_empty() {
            continue;
        }
        // 同批内相同 content_hash 去重（只嵌入一次，再分发到各位置）
        let mut entries: Vec<MissEntry> = Vec::new();
        let mut by_hash: HashMap<String, usize> = HashMap::new();
        for pos in misses {
            let hash = chunks[pos].content_hash.clone();
            if let Some(&idx) = by_hash.get(&hash) {
                entries[idx].positions.push(pos);
            } else {
                by_hash.insert(hash.clone(), entries.len());
                entries.push(MissEntry {
                    hash,
                    positions: vec![pos],
                    text: texts[pos].clone(),
                    token: None,
                });
            }
        }

        // 跨 worker singleflight：对每个唯一内容哈希抢 Redis 锁；持有锁/超时未等到缓存的条目走模型。
        let mut held: Vec<(String, String)> = Vec::new();
        let result: Result<(), JobError> = async {
            for e in &mut entries {
                if let Some(token) =
                    common::embed_lock_acquire(ctx, embed.model_id, embed.context_length, &e.hash)
                        .await?
                {
                    e.token = Some(token.clone());
                    held.push((e.hash.clone(), token));
                }
            }

            // 锁被其他 worker 占用：轮询缓存等待回填（最多 EMBED_WAIT_MAX_MS）
            let mut pending: Vec<usize> = entries
                .iter()
                .enumerate()
                .filter(|(_, e)| {
                    e.token.is_none() && !e.positions.iter().all(|&p| vectors[p].is_some())
                })
                .map(|(i, _)| i)
                .collect();
            let deadline = Instant::now() + Duration::from_millis(common::EMBED_WAIT_MAX_MS);
            while !pending.is_empty() {
                let mut still = Vec::new();
                for idx in pending {
                    let e = &entries[idx];
                    match common::cache_get(ctx, embed.model_id, embed.context_length, &e.hash)
                        .await?
                    {
                        Some(v) if v.len() == embed.dimension => {
                            for &pos in &e.positions {
                                vectors[pos] = Some(v.clone());
                            }
                        }
                        _ => still.push(idx),
                    }
                }
                if still.is_empty() || Instant::now() >= deadline {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(common::EMBED_WAIT_STEP_MS)).await;
                pending = still;
            }

            // 仍有缺失的条目（持锁者或等待超时者）：先复查一次缓存，再批量调模型
            let mut need: Vec<usize> = Vec::new();
            for (idx, e) in entries.iter().enumerate() {
                if e.positions.iter().all(|&p| vectors[p].is_some()) {
                    continue;
                }
                match common::cache_get(ctx, embed.model_id, embed.context_length, &e.hash).await? {
                    Some(v) if v.len() == embed.dimension => {
                        for &pos in &e.positions {
                            vectors[pos] = Some(v.clone());
                        }
                    }
                    _ => need.push(idx),
                }
            }
            for group in need.chunks(EMBED_BATCH) {
                let inputs: Vec<String> = group.iter().map(|&i| entries[i].text.clone()).collect();
                let out = common::embed_batch(
                    ctx,
                    &embed.provider,
                    &embed.model_name,
                    &inputs,
                    embed.dimension,
                )
                .await?;
                for (k, v) in out.into_iter().enumerate() {
                    let idx = group[k];
                    for &pos in &entries[idx].positions {
                        vectors[pos] = Some(v.clone());
                    }
                    common::cache_set(
                        ctx,
                        embed.model_id,
                        embed.context_length,
                        &entries[idx].hash,
                        &v,
                    )
                    .await?;
                }
            }
            Ok(())
        }
        .await;
        for (hash, token) in &held {
            common::embed_lock_release(ctx, embed.model_id, embed.context_length, hash, token)
                .await;
        }
        result?;
    }
    vectors
        .into_iter()
        .map(|v| v.ok_or_else(|| JobError::Retry("嵌入向量缺失".into())))
        .collect()
}

/// 清理本次尝试写入的分块行与 Qdrant 点（按单分块过滤，避免误删其它尝试的数据）。
async fn cleanup_attempt(ctx: &WorkerCtx, doc: &DocRow, model_id: i64, ids: &[i64]) {
    for &id in ids {
        if let Err(e) = ctx
            .db
            .execute(
                "DELETE FROM erik_kb_chunk WHERE id = ? AND doc_id = ?",
                &[Value::from(id), Value::from(doc.id)],
            )
            .await
        {
            tracing::warn!("清理分块 {id} 失败: {e}");
        }
        let filter = SearchFilter {
            org_id: doc.org_id,
            kb_ids: vec![doc.kb_id],
            doc_id: Some(doc.id),
            chunk_id: Some(id),
            enabled_only: false,
        };
        if let Err(e) = ctx.index.delete_points(model_id, &filter).await
            && !matches!(e, IndexError::Status(404, _))
        {
            tracing::warn!("清理向量点 {id} 失败: {e}");
        }
    }
}
