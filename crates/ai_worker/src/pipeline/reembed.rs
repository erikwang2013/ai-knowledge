// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! ChunkReembed：单分块重嵌入并回写 Qdrant 点（payload 取最新分块行）。

use ai_core::chunk::estimate_tokens;
use ai_index::error::IndexError;
use ai_index::qdrant::Point;

use super::common;
use super::{JobError, WorkerCtx};
use crate::queue::Job;

pub async fn run(ctx: &WorkerCtx, job: &Job) -> Result<(), JobError> {
    let chunk_id = job
        .payload
        .get("chunk_id")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| JobError::Fatal("任务 payload 缺少 chunk_id".into()))?;
    let Some(chunk) = common::load_chunk(ctx, chunk_id).await? else { return Ok(()) };
    let Some(doc) = common::load_doc(ctx, chunk.doc_id).await? else { return Ok(()) };
    let initial_version = doc.version;
    let Some(kb) = common::load_kb(ctx, chunk.kb_id).await? else {
        return Err(JobError::Fatal("知识库不存在".into()));
    };
    let embed = common::load_embed_config(ctx, kb.embedding_model_id).await?;

    let text = if embed.context_length > 0 && estimate_tokens(&chunk.content) > embed.context_length {
        tracing::warn!("分块 {chunk_id} 超出模型上下文长度 {}，已截断", embed.context_length);
        common::truncate_to_tokens(&chunk.content, embed.context_length)
    } else {
        chunk.content.clone()
    };
    let prompt_tokens = estimate_tokens(&text) as i64;

    let dense = match common::cache_get(ctx, embed.model_id, &chunk.content_hash).await? {
        Some(v) if v.len() == embed.dimension => v,
        _ => {
            let out = common::embed_batch(
                ctx,
                &embed.provider,
                &embed.model_name,
                std::slice::from_ref(&text),
                embed.dimension,
            )
            .await?;
            let v = out
                .into_iter()
                .next()
                .ok_or_else(|| JobError::Retry("嵌入向量缺失".into()))?;
            common::cache_set(ctx, embed.model_id, &chunk.content_hash, &v).await?;
            v
        }
    };

    ai_store::usage::record_usage(
        &ctx.db,
        chunk.org_id,
        doc.created_by,
        embed.model_id,
        "embedding",
        prompt_tokens,
        0,
        chunk_id,
    )
    .await
    .map_err(|e| JobError::Retry(format!("记录嵌入用量失败: {e}")))?;

    // 写入前守卫：分块可能已删除，或文档已被新版本取代
    let Some(fresh) = common::load_chunk(ctx, chunk_id).await? else { return Ok(()) };
    let Some(fresh_doc) = common::load_doc(ctx, chunk.doc_id).await? else { return Ok(()) };
    if fresh_doc.version != initial_version {
        return Ok(());
    }

    match ctx.index.ensure_collection(embed.model_id, embed.dimension).await {
        Ok(()) => {}
        Err(IndexError::DimensionMismatch(msg)) => {
            return Err(JobError::Fatal(format!("向量集合维度不匹配: {msg}")));
        }
        Err(e) => return Err(JobError::Retry(format!("确保向量集合失败: {e}"))),
    }
    let sparse = common::sparse_encode_all(vec![fresh.content.clone()]).await?;
    let sparse = sparse
        .into_iter()
        .next()
        .ok_or_else(|| JobError::Retry("稀疏向量缺失".into()))?;
    let point = Point {
        id: chunk_id,
        dense,
        sparse,
        payload: serde_json::json!({
            "org_id": fresh.org_id,
            "kb_id": fresh.kb_id,
            "doc_id": fresh.doc_id,
            "chunk_id": chunk_id,
            "enabled": fresh.enabled != 0,
            "content_hash": fresh.content_hash,
        }),
    };
    ctx.index
        .upsert(embed.model_id, std::slice::from_ref(&point))
        .await
        .map_err(|e| JobError::Retry(format!("写入向量索引失败: {e}")))?;
    Ok(())
}
