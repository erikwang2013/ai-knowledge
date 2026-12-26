// Copyright (c) 2026 erik <erik@erik.xyz> — https://erik.xyz
//! pipeline 公共辅助：DB 行读取、模型/供应商加载、嵌入缓存与分批、token 截断。

use ai_core::chunk::ChunkConfig;
use ai_index::error::IndexError;
use ai_index::qdrant::SearchFilter;
use ai_llm::LlmError;
use ai_llm::types::{ProviderConfig, ProviderKind};
use bee_orm::Row;
use bee_orm::Value;
use encryptable::config::ArrayConfig;
use encryptable::guard::Guard;
use serde_json::Value as JsonValue;

use super::{JobError, WorkerCtx};

pub const EMBED_BATCH: usize = 32;
pub const EMBED_CACHE_TTL_SECS: u64 = 7 * 86_400;

pub fn row_i64(row: &Row, key: &str) -> i64 {
    row.get(key).and_then(JsonValue::as_i64).unwrap_or(0)
}

pub fn row_str<'a>(row: &'a Row, key: &str) -> &'a str {
    row.get(key).and_then(JsonValue::as_str).unwrap_or("")
}

pub fn md5_hex(bytes: &[u8]) -> String {
    use md5::{Digest, Md5};
    format!("{:x}", Md5::digest(bytes))
}

#[derive(Debug, Clone)]
pub struct DocRow {
    pub id: i64,
    pub org_id: i64,
    pub kb_id: i64,
    pub title: String,
    pub source_type: String,
    pub source_key: String,
    pub content_md5: String,
    pub mime: String,
    pub version: i64,
    pub created_by: i64,
}

#[derive(Debug, Clone)]
pub struct KbRow {
    pub embedding_model_id: i64,
    pub chunk_config: String,
}

#[derive(Debug, Clone)]
pub struct ChunkRow {
    pub org_id: i64,
    pub kb_id: i64,
    pub doc_id: i64,
    pub content: String,
    pub enabled: i64,
    pub content_hash: String,
}

#[derive(Debug, Clone)]
pub struct ParseCacheRow {
    pub parsed_object_key: String,
    pub status: i64,
}

pub struct EmbedModel {
    pub model_id: i64,
    pub model_name: String,
    pub dimension: usize,
    pub context_length: usize,
    pub provider: ProviderConfig,
}

pub async fn load_doc(ctx: &WorkerCtx, doc_id: i64) -> Result<Option<DocRow>, JobError> {
    let rows = ctx
        .db
        .query("SELECT * FROM kb_document WHERE id = ?", &[Value::from(doc_id)])
        .await
        .map_err(|e| JobError::Retry(format!("查询文档失败: {e}")))?;
    let Some(row) = rows.first() else { return Ok(None) };
    Ok(Some(DocRow {
        id: row_i64(row, "id"),
        org_id: row_i64(row, "org_id"),
        kb_id: row_i64(row, "kb_id"),
        title: row_str(row, "title").to_string(),
        source_type: row_str(row, "source_type").to_string(),
        source_key: row_str(row, "source_key").to_string(),
        content_md5: row_str(row, "content_md5").to_string(),
        mime: row_str(row, "mime").to_string(),
        version: row_i64(row, "version"),
        created_by: row_i64(row, "created_by"),
    }))
}

pub async fn load_kb(ctx: &WorkerCtx, kb_id: i64) -> Result<Option<KbRow>, JobError> {
    let rows = ctx
        .db
        .query("SELECT * FROM knowledge_base WHERE id = ?", &[Value::from(kb_id)])
        .await
        .map_err(|e| JobError::Retry(format!("查询知识库失败: {e}")))?;
    let Some(row) = rows.first() else { return Ok(None) };
    Ok(Some(KbRow {
        embedding_model_id: row_i64(row, "embedding_model_id"),
        chunk_config: row_str(row, "chunk_config").to_string(),
    }))
}

pub async fn load_chunk(ctx: &WorkerCtx, chunk_id: i64) -> Result<Option<ChunkRow>, JobError> {
    let rows = ctx
        .db
        .query("SELECT * FROM kb_chunk WHERE id = ?", &[Value::from(chunk_id)])
        .await
        .map_err(|e| JobError::Retry(format!("查询分块失败: {e}")))?;
    let Some(row) = rows.first() else { return Ok(None) };
    Ok(Some(ChunkRow {
        org_id: row_i64(row, "org_id"),
        kb_id: row_i64(row, "kb_id"),
        doc_id: row_i64(row, "doc_id"),
        content: row_str(row, "content").to_string(),
        enabled: row_i64(row, "enabled"),
        content_hash: row_str(row, "content_hash").to_string(),
    }))
}

pub async fn load_parse_cache(
    ctx: &WorkerCtx,
    org_id: i64,
    content_md5: &str,
) -> Result<Option<ParseCacheRow>, JobError> {
    let rows = ctx
        .db
        .query(
            "SELECT * FROM parse_cache WHERE org_id = ? AND content_md5 = ?",
            &[Value::from(org_id), Value::from(content_md5)],
        )
        .await
        .map_err(|e| JobError::Retry(format!("查询解析缓存失败: {e}")))?;
    let Some(row) = rows.first() else { return Ok(None) };
    Ok(Some(ParseCacheRow {
        parsed_object_key: row_str(row, "parsed_object_key").to_string(),
        status: row_i64(row, "status"),
    }))
}

/// 加载嵌入模型与供应商；模型缺失/禁用/维度非法、供应商缺失/禁用、类型非法均 Fatal。
pub async fn load_embed_config(ctx: &WorkerCtx, model_id: i64) -> Result<EmbedModel, JobError> {
    let rows = ctx
        .db
        .query("SELECT * FROM llm_model WHERE id = ?", &[Value::from(model_id)])
        .await
        .map_err(|e| JobError::Retry(format!("查询嵌入模型失败: {e}")))?;
    let Some(model) = rows.first() else {
        return Err(JobError::Fatal("嵌入模型不存在或不可用".into()));
    };
    if row_i64(model, "enabled") != 1 || row_str(model, "kind") != "embedding" {
        return Err(JobError::Fatal("嵌入模型不存在或不可用".into()));
    }
    let dimension = row_i64(model, "dimension");
    if dimension <= 0 {
        return Err(JobError::Fatal("嵌入模型维度未配置".into()));
    }
    let model_name = row_str(model, "model_name").to_string();
    let provider_id = row_i64(model, "provider_id");
    let context_length = row_i64(model, "context_length").max(0) as usize;

    let prows = ctx
        .db
        .query("SELECT * FROM llm_provider WHERE id = ?", &[Value::from(provider_id)])
        .await
        .map_err(|e| JobError::Retry(format!("查询模型供应商失败: {e}")))?;
    let Some(provider) = prows.first() else {
        return Err(JobError::Fatal("嵌入模型供应商不存在或已禁用".into()));
    };
    if row_i64(provider, "enabled") != 1 {
        return Err(JobError::Fatal("嵌入模型供应商不存在或已禁用".into()));
    }
    let kind = match row_str(provider, "kind") {
        "openai_compatible" => ProviderKind::OpenAiCompatible,
        "ollama" => ProviderKind::Ollama,
        "anthropic" => ProviderKind::Anthropic,
        other => return Err(JobError::Fatal(format!("不支持的供应商类型: {other}"))),
    };
    let base_url = row_str(provider, "base_url").trim().to_string();
    if base_url.is_empty() {
        return Err(JobError::Fatal("嵌入模型供应商 base_url 未配置".into()));
    }
    let api_key_enc = row_str(provider, "api_key_enc");
    let api_key = if api_key_enc.is_empty() {
        String::new()
    } else {
        let guard = Guard::new(&ArrayConfig::new(&ctx.conf.encrypt_key))
            .map_err(|e| JobError::Fatal(format!("encrypt_key 不可用: {e}")))?;
        if guard.is_encrypted(api_key_enc) {
            guard
                .decrypt_text(api_key_enc)
                .map_err(|e| JobError::Fatal(format!("解密模型 api_key 失败: {e}")))?
        } else {
            api_key_enc.to_string()
        }
    };

    Ok(EmbedModel {
        model_id,
        model_name,
        dimension: dimension as usize,
        context_length,
        provider: ProviderConfig {
            id: provider_id,
            kind,
            base_url,
            api_key,
            rate_limit_rps: 0,
            max_concurrency: 0,
        },
    })
}

/// KB `chunk_config` 解析失败或校验不通过时回退默认值。
pub fn parse_chunk_config(raw: &str) -> ChunkConfig {
    match serde_json::from_str::<ChunkConfig>(raw) {
        Ok(cfg) => match cfg.validate() {
            Ok(()) => cfg,
            Err(e) => {
                tracing::warn!("知识库 chunk_config 校验失败，回退默认值: {e}");
                ChunkConfig::default()
            }
        },
        Err(e) => {
            tracing::warn!("知识库 chunk_config 解析失败，回退默认值: {e}");
            ChunkConfig::default()
        }
    }
}


pub async fn cache_get(
    ctx: &WorkerCtx,
    model_id: i64,
    content_hash: &str,
) -> Result<Option<Vec<f32>>, JobError> {
    let key = format!("{}emb:{}:{}", ctx.conf.redis_key_prefix, model_id, content_hash);
    let mut conn = ctx.redis.clone();
    let raw: Result<Option<String>, redis::RedisError> =
        redis::cmd("GET").arg(&key).query_async(&mut conn).await;
    let raw = raw.map_err(|e| JobError::Retry(format!("读取嵌入缓存失败: {e}")))?;
    let Some(body) = raw else { return Ok(None) };
    match serde_json::from_str::<Vec<f32>>(&body) {
        Ok(v) => Ok(Some(v)),
        Err(e) => {
            tracing::warn!("嵌入缓存 {key} 非法，按未命中处理: {e}");
            Ok(None)
        }
    }
}

pub async fn cache_set(
    ctx: &WorkerCtx,
    model_id: i64,
    content_hash: &str,
    vector: &[f32],
) -> Result<(), JobError> {
    let key = format!("{}emb:{}:{}", ctx.conf.redis_key_prefix, model_id, content_hash);
    let body = serde_json::to_string(vector)
        .map_err(|e| JobError::Retry(format!("序列化嵌入向量失败: {e}")))?;
    let mut conn = ctx.redis.clone();
    let res: Result<redis::Value, redis::RedisError> = redis::cmd("SET")
        .arg(&key)
        .arg(body)
        .arg("EX")
        .arg(EMBED_CACHE_TTL_SECS)
        .query_async(&mut conn)
        .await;
    res.map_err(|e| JobError::Retry(format!("写入嵌入缓存失败: {e}")))?;
    Ok(())
}

/// 单次网关调用（调用方负责按 32 条分批）；配置类错误 Fatal，其余 Retry。
pub async fn embed_batch(
    ctx: &WorkerCtx,
    provider: &ProviderConfig,
    model_name: &str,
    inputs: &[String],
    dim: usize,
) -> Result<Vec<Vec<f32>>, JobError> {
    let vectors = ctx
        .gateway
        .embed(provider, model_name, inputs)
        .await
        .map_err(|e| match e {
            LlmError::Config(msg) => JobError::Fatal(format!("嵌入配置错误: {msg}")),
            other => JobError::Retry(format!("嵌入调用失败: {other}")),
        })?;
    if vectors.len() != inputs.len() {
        return Err(JobError::Retry(format!(
            "嵌入向量数量不匹配: 期望 {} 实际 {}",
            inputs.len(),
            vectors.len()
        )));
    }
    for (i, v) in vectors.iter().enumerate() {
        if v.len() != dim {
            return Err(JobError::Retry(format!(
                "嵌入向量维度不匹配: 第 {i} 条为 {}，期望 {dim}",
                v.len()
            )));
        }
    }
    Ok(vectors)
}

pub async fn delete_points_ignore_404(
    ctx: &WorkerCtx,
    model_id: i64,
    filter: &SearchFilter,
) -> Result<(), JobError> {
    match ctx.index.delete_points(model_id, filter).await {
        Ok(()) => Ok(()),
        Err(IndexError::Status(404, _)) => Ok(()),
        Err(e) => Err(JobError::Retry(format!("删除向量索引失败: {e}"))),
    }
}

pub fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

pub fn join_error(e: tokio::task::JoinError, what: &str) -> JobError {
    if e.is_panic() {
        JobError::Retry(format!("任务 panic: {}", panic_message(e.into_panic())))
    } else {
        JobError::Retry(format!("{what}任务异常: {e}"))
    }
}

pub async fn sparse_encode_all(texts: Vec<String>) -> Result<Vec<ai_core::sparse::SparseVector>, JobError> {
    tokio::task::spawn_blocking(move || {
        texts.iter().map(|t| ai_core::sparse::sparse_encode(t)).collect::<Vec<_>>()
    })
    .await
    .map_err(|e| join_error(e, "稀疏编码"))
}

fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
    )
}

/// 按 `estimate_tokens` 同一口径截断到不超过 `max_tokens`（至少保留 1 个字符）。
pub fn truncate_to_tokens(text: &str, max_tokens: usize) -> String {
    if max_tokens == 0 {
        return String::new();
    }
    let mut out = String::new();
    let (mut cjk, mut other) = (0usize, 0usize);
    for ch in text.chars() {
        let is = is_cjk(ch);
        let ncjk = cjk + usize::from(is);
        let nother = other + usize::from(!is);
        if ncjk + nother.div_ceil(4) > max_tokens {
            break;
        }
        cjk = ncjk;
        other = nother;
        out.push(ch);
    }
    out
}
