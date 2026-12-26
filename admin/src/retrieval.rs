// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! 知识库混合检索（M2 版）：嵌入查询 → 稠密 / 稀疏召回 → RRF 融合 → 回表。

use crate::error::ApiError;
use crate::llm_gate::load_embedding_model;
use crate::state::AppState;
use ai_core::fusion::{Scored, rrf_merge};
use ai_core::retrieval::RetrievalConfig;
use ai_core::sparse::sparse_encode;
use ai_index::error::IndexError;
use ai_index::qdrant::{QdrantHit, SearchFilter};
use ai_llm::{Gateway, LlmError};
use ai_store::models::KnowledgeBase;
use axum::http::StatusCode;
use bee_orm::Row;
use bee_orm::Value as DbValue;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Instant;

#[derive(Debug, Serialize)]
pub struct Timings {
    pub embed_ms: u64,
    pub search_ms: u64,
    pub fetch_ms: u64,
    pub total_ms: u64,
}

#[derive(Debug, Serialize)]
pub struct ScoredChunk {
    pub chunk_id: i64,
    pub doc_id: i64,
    pub doc_title: String,
    pub content: String,
    pub heading_path: String,
    pub score: f32,
}

fn map_llm_error(e: LlmError) -> ApiError {
    let (err, msg) = match &e {
        LlmError::Upstream(_) => ("llm.upstream", "模型服务调用失败"),
        LlmError::Timeout => ("llm.timeout", "模型服务调用超时"),
        LlmError::RateLimited => ("llm.rate_limited", "模型服务限流"),
        LlmError::Config(_) => ("llm.config", "模型服务配置错误"),
    };
    ApiError::Coded {
        status: StatusCode::BAD_GATEWAY,
        err,
        msg: format!("{msg}: {e}"),
        args: Value::Null,
    }
}

fn index_error(e: IndexError) -> ApiError {
    ApiError::Coded {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        err: "common.dependency_unavailable",
        msg: format!("向量检索失败: {e}"),
        args: Value::Null,
    }
}

fn col_i64(row: &Row, key: &str) -> i64 {
    row.get(key).and_then(|v| v.as_i64()).unwrap_or(0)
}

fn col_str(row: &Row, key: &str) -> String {
    row.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn to_scored(hits: Vec<QdrantHit>) -> Vec<Scored> {
    hits.into_iter()
        .map(|h| Scored {
            chunk_id: h.chunk_id,
            score: h.score,
        })
        .collect()
}

pub async fn hybrid_search_kb(
    state: &AppState,
    kb: &KnowledgeBase,
    query: &str,
    cfg: &RetrievalConfig,
) -> Result<(Vec<ScoredChunk>, Timings), ApiError> {
    let start = Instant::now();

    let (model, _provider, provider_cfg) =
        load_embedding_model(state, kb.embedding_model_id).await?;
    let embed_start = Instant::now();
    let vectors = Gateway::new(reqwest::Client::new())
        .embed(&provider_cfg, &model.model_name, &[query.to_string()])
        .await
        .map_err(map_llm_error)?;
    let embed_ms = embed_start.elapsed().as_millis() as u64;
    let vector = vectors
        .into_iter()
        .next()
        .ok_or_else(|| ApiError::internal("嵌入服务未返回查询向量"))?;

    let limit = cfg.top_k.saturating_mul(4).max(20);
    let filter = SearchFilter {
        org_id: kb.org_id,
        kb_ids: vec![kb.id],
        doc_id: None,
        chunk_id: None,
        enabled_only: true,
    };
    let search_start = Instant::now();
    let dense = state
        .qdrant
        .search_dense(kb.embedding_model_id, &vector, &filter, limit)
        .await
        .map_err(index_error)?;
    let sparse = state
        .qdrant
        .search_sparse(kb.embedding_model_id, &sparse_encode(query), &filter, limit)
        .await
        .map_err(index_error)?;
    let search_ms = search_start.elapsed().as_millis() as u64;

    let merged: Vec<Scored> = rrf_merge(
        &[to_scored(dense), to_scored(sparse)],
        cfg.rrf_k as f32,
        &[cfg.vector_weight as f32, cfg.sparse_weight as f32],
    )
    .into_iter()
    .filter(|s| s.score >= cfg.score_threshold as f32)
    .take(cfg.top_k)
    .collect();

    let fetch_start = Instant::now();
    let mut out = Vec::new();
    if !merged.is_empty() {
        let ids: Vec<i64> = merged.iter().map(|s| s.chunk_id).collect();
        let placeholders = vec!["?"; ids.len()].join(",");
        let sql = format!(
            "SELECT c.id, c.doc_id, c.content, c.heading_path, COALESCE(d.title, '') AS doc_title \
             FROM kb_chunk c LEFT JOIN kb_document d ON d.id = c.doc_id \
             WHERE c.org_id = ? AND c.kb_id = ? AND c.enabled = 1 AND c.id IN ({placeholders})"
        );
        let mut binds: Vec<DbValue> = vec![DbValue::from(kb.org_id), DbValue::from(kb.id)];
        binds.extend(ids.iter().map(|id| DbValue::from(*id)));
        let rows = state.db.query(&sql, &binds).await.map_err(ApiError::from)?;
        let mut by_id: HashMap<i64, (i64, String, String, String)> = HashMap::new();
        for row in &rows {
            by_id.insert(
                col_i64(row, "id"),
                (
                    col_i64(row, "doc_id"),
                    col_str(row, "doc_title"),
                    col_str(row, "content"),
                    col_str(row, "heading_path"),
                ),
            );
        }
        for s in &merged {
            if let Some((doc_id, doc_title, content, heading_path)) = by_id.remove(&s.chunk_id) {
                out.push(ScoredChunk {
                    chunk_id: s.chunk_id,
                    doc_id,
                    doc_title,
                    content,
                    heading_path,
                    score: s.score,
                });
            }
        }
    }
    let fetch_ms = fetch_start.elapsed().as_millis() as u64;
    let timings = Timings {
        embed_ms,
        search_ms,
        fetch_ms,
        total_ms: start.elapsed().as_millis() as u64,
    };
    Ok((out, timings))
}
