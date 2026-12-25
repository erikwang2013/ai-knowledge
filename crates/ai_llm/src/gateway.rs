//! 模型调用网关：按供应商类型分发。

use crate::error::LlmError;
use crate::openai;
use crate::types::{ProviderConfig, ProviderKind};

/// 单次嵌入请求的最大输入条数。
pub const EMBED_BATCH_SIZE: usize = 32;

pub struct Gateway {
    client: reqwest::Client,
}

impl Gateway {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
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
                    let vectors = openai::embed_batch(&self.client, provider, model, batch).await?;
                    out.extend(vectors);
                }
                Ok(out)
            }
            ProviderKind::Anthropic => Err(LlmError::Config(
                "anthropic 不提供 embedding 接口".to_string(),
            )),
        }
    }
}
