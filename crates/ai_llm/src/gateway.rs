//! 模型调用网关：按供应商类型分发，含重试退避、并发信号量与可选 Redis 限流。

use crate::error::LlmError;
use crate::limiter::Limiter;
use crate::openai;
use crate::sse::ChatStream;
use crate::types::{ChatMessage, ChatParams, ModelKind, ProviderConfig, ProviderKind};
use futures_util::StreamExt;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// 单次嵌入请求的最大输入条数。
pub const EMBED_BATCH_SIZE: usize = 32;

/// 把并发许可绑到流生命周期上：流消费完或 drop 时才释放名额。
fn hold_permit(inner: ChatStream, permit: OwnedSemaphorePermit) -> ChatStream {
    futures_util::stream::unfold((inner, permit), |(mut inner, permit)| async move {
        inner.next().await.map(|item| (item, (inner, permit)))
    })
    .boxed()
}

/// 未配置 `max_concurrency` 时的默认进程内并发上限。
const DEFAULT_CONCURRENCY: usize = 8;

#[derive(Debug, Clone)]
pub struct GatewayOptions {
    pub timeout_ms: u64,
    pub max_retries: u32,
    pub retry_base_ms: u64,
}

impl Default for GatewayOptions {
    fn default() -> Self {
        Self {
            timeout_ms: 60_000,
            max_retries: 2,
            retry_base_ms: 200,
        }
    }
}

pub struct Gateway {
    client: reqwest::Client,
    options: GatewayOptions,
    limiter: Option<Limiter>,
}

/// 进程内按 (provider_id, 并发上限) 共享的信号量：即使每次请求新建 Gateway，
/// 同一供应商的并发上限也生效。
type ProviderSemaphores = Mutex<HashMap<(i64, usize), Arc<Semaphore>>>;

fn provider_semaphore(provider_id: i64, capacity: usize) -> Arc<Semaphore> {
    static SEMAPHORES: OnceLock<ProviderSemaphores> = OnceLock::new();
    let map = SEMAPHORES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry((provider_id, capacity))
        .or_insert_with(|| Arc::new(Semaphore::new(capacity)))
        .clone()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn retryable(e: &LlmError) -> bool {
    matches!(
        e,
        LlmError::Timeout | LlmError::RateLimited | LlmError::Upstream(_)
    )
}

impl Gateway {
    pub fn new(client: reqwest::Client) -> Self {
        Self::with_options(client, GatewayOptions::default())
    }

    pub fn with_options(client: reqwest::Client, options: GatewayOptions) -> Self {
        Self {
            client,
            options,
            limiter: None,
        }
    }

    pub fn with_limiter(mut self, limiter: Limiter) -> Self {
        self.limiter = Some(limiter);
        self
    }

    async fn embed_batch_limited(
        &self,
        provider: &ProviderConfig,
        model: &str,
        batch: &[String],
    ) -> Result<Vec<Vec<f32>>, LlmError> {
        let capacity = if provider.max_concurrency == 0 {
            DEFAULT_CONCURRENCY
        } else {
            provider.max_concurrency as usize
        };
        let sem = provider_semaphore(provider.id, capacity);
        let _permit = sem
            .acquire_owned()
            .await
            .map_err(|_| LlmError::Config("并发信号量已关闭".to_string()))?;

        let mut attempt = 0u32;
        loop {
            if let Some(limiter) = &self.limiter {
                match limiter
                    .try_acquire_at(provider.id, provider.rate_limit_rps, now_secs())
                    .await
                {
                    Ok(()) => {}
                    Err(LlmError::RateLimited) => {
                        if attempt >= self.options.max_retries {
                            return Err(LlmError::RateLimited);
                        }
                        attempt += 1;
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                    Err(e) => return Err(e),
                }
            }
            let timeout = Duration::from_millis(self.options.timeout_ms.max(1));
            match openai::embed_batch(&self.client, provider, model, batch, timeout).await {
                Ok(v) => return Ok(v),
                Err(e) if retryable(&e) && attempt < self.options.max_retries => {
                    let delay = self
                        .options
                        .retry_base_ms
                        .saturating_mul(1u64 << attempt.min(20));
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub async fn embed(
        &self,
        provider: &ProviderConfig,
        model: &str,
        inputs: &[String],
    ) -> Result<Vec<Vec<f32>>, LlmError> {
        match provider.kind {
            ProviderKind::OpenAiCompatible | ProviderKind::Ollama => {
                let mut out = Vec::with_capacity(inputs.len());
                for batch in inputs.chunks(EMBED_BATCH_SIZE) {
                    let vectors = self.embed_batch_limited(provider, model, batch).await?;
                    out.extend(vectors);
                }
                Ok(out)
            }
            ProviderKind::Anthropic => Err(LlmError::Config(
                "anthropic 不提供 embedding 接口".to_string(),
            )),
        }
    }

    async fn limiter_gate(&self, provider: &ProviderConfig) -> Result<(), LlmError> {
        if let Some(limiter) = &self.limiter {
            limiter
                .try_acquire_at(provider.id, provider.rate_limit_rps, now_secs())
                .await
        } else {
            Ok(())
        }
    }

    pub async fn rerank(
        &self,
        provider: &ProviderConfig,
        model: &str,
        query: &str,
        documents: &[String],
    ) -> Result<Vec<f32>, LlmError> {
        let capacity = if provider.max_concurrency == 0 {
            DEFAULT_CONCURRENCY
        } else {
            provider.max_concurrency as usize
        };
        let sem = provider_semaphore(provider.id, capacity);
        let _permit = sem
            .acquire_owned()
            .await
            .map_err(|_| LlmError::Config("并发信号量已关闭".to_string()))?;
        let mut attempt = 0u32;
        loop {
            match self.limiter_gate(provider).await {
                Ok(()) => {}
                Err(LlmError::RateLimited) if attempt < self.options.max_retries => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
                Err(e) => return Err(e),
            }
            let timeout = Duration::from_millis(self.options.timeout_ms.max(1));
            let res = match provider.kind {
                ProviderKind::OpenAiCompatible | ProviderKind::Ollama => {
                    openai::rerank(&self.client, provider, model, query, documents, timeout).await
                }
                ProviderKind::Anthropic => {
                    Err(LlmError::Config("anthropic 不提供 rerank 接口".to_string()))
                }
            };
            match res {
                Ok(v) => return Ok(v),
                Err(e) if retryable(&e) && attempt < self.options.max_retries => {
                    let delay = self
                        .options
                        .retry_base_ms
                        .saturating_mul(1u64 << attempt.min(20));
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub async fn chat_stream(
        &self,
        provider: &ProviderConfig,
        model: &str,
        messages: &[ChatMessage],
        params: &ChatParams,
    ) -> Result<ChatStream, LlmError> {
        let capacity = if provider.max_concurrency == 0 {
            DEFAULT_CONCURRENCY
        } else {
            provider.max_concurrency as usize
        };
        let sem = provider_semaphore(provider.id, capacity);
        let permit = sem
            .acquire_owned()
            .await
            .map_err(|_| LlmError::Config("并发信号量已关闭".to_string()))?;
        let mut attempt = 0u32;
        loop {
            match self.limiter_gate(provider).await {
                Ok(()) => {}
                Err(LlmError::RateLimited) if attempt < self.options.max_retries => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
                Err(e) => return Err(e),
            }
            let timeout = Duration::from_millis(self.options.timeout_ms.max(1));
            let res = match provider.kind {
                ProviderKind::OpenAiCompatible | ProviderKind::Ollama => {
                    openai::chat_stream(&self.client, provider, model, messages, params, timeout)
                        .await
                }
                ProviderKind::Anthropic => {
                    crate::anthropic::chat_stream(
                        &self.client,
                        provider,
                        model,
                        messages,
                        params,
                        timeout,
                    )
                    .await
                }
            };
            match res {
                Ok(s) => return Ok(hold_permit(s, permit)),
                Err(e) if retryable(&e) && attempt < self.options.max_retries => {
                    let delay = self
                        .options
                        .retry_base_ms
                        .saturating_mul(1u64 << attempt.min(20));
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// 嵌入探针：返回 `ping` 向量维度（用于管理后台连通性测试回填 dimension）。
    pub async fn embedding_probe(
        &self,
        provider: &ProviderConfig,
        model: &str,
    ) -> Result<usize, LlmError> {
        let out = self.embed(provider, model, &["ping".to_string()]).await?;
        out.into_iter()
            .next()
            .map(|v| v.len())
            .ok_or_else(|| LlmError::Upstream("空嵌入响应".into()))
    }

    /// 连通性测试：Chat 发一条 ping 并取首个流事件；Embedding / Rerank 走对应探针。
    pub async fn test_connectivity(
        &self,
        provider: &ProviderConfig,
        model: &str,
        kind: ModelKind,
    ) -> Result<(), LlmError> {
        match kind {
            ModelKind::Chat => {
                let msgs = vec![ChatMessage {
                    role: crate::types::ChatRole::User,
                    content: "ping".to_string(),
                }];
                let params = ChatParams {
                    temperature: None,
                    max_tokens: Some(1),
                };
                let mut stream = self.chat_stream(provider, model, &msgs, &params).await?;
                match stream.next().await {
                    Some(Ok(_)) => Ok(()),
                    Some(Err(e)) => Err(e),
                    None => Err(LlmError::Upstream("空流响应".into())),
                }
            }
            ModelKind::Embedding => self.embedding_probe(provider, model).await.map(|_| ()),
            ModelKind::Rerank => self
                .rerank(provider, model, "ping", &["ping".to_string()])
                .await
                .map(|_| ()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ChatDelta;

    #[tokio::test]
    async fn chat_stream_permit_held_until_stream_dropped_or_exhausted() {
        let sem = Arc::new(Semaphore::new(1));
        let permit = sem.clone().acquire_owned().await.unwrap();
        let inner = futures_util::stream::iter(vec![Ok(ChatDelta {
            delta: "x".into(),
            usage: None,
        })])
        .boxed();
        let mut wrapped = hold_permit(inner, permit);
        assert_eq!(sem.available_permits(), 0);
        assert!(wrapped.next().await.is_some());
        assert_eq!(sem.available_permits(), 0, "流未结束时仍占用名额");
        assert!(wrapped.next().await.is_none());
        assert_eq!(sem.available_permits(), 1, "流耗尽后释放名额");

        let permit = sem.clone().acquire_owned().await.unwrap();
        let empty: ChatStream = futures_util::stream::empty().boxed();
        let wrapped = hold_permit(empty, permit);
        assert_eq!(sem.available_permits(), 0);
        drop(wrapped);
        assert_eq!(sem.available_permits(), 1, "提前 drop 流也应释放名额");
    }
}
