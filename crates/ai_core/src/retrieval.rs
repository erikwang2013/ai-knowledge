//! 检索配置：`[rag]` 默认值、局部覆盖与校验。

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 无命中模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoHitMode {
    Strict,
    General,
}

/// 检索配置；默认值与 `[rag]` 一致。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RetrievalConfig {
    pub top_k: usize,
    pub score_threshold: f64,
    pub rrf_k: f64,
    pub vector_weight: f64,
    pub sparse_weight: f64,
    pub rerank_enabled: bool,
    pub rewrite_enabled: bool,
    pub max_context_tokens: usize,
    pub no_hit_mode: NoHitMode,
}

impl Default for RetrievalConfig {
    fn default() -> Self {
        Self {
            top_k: 6,
            score_threshold: 0.0,
            rrf_k: 60.0,
            vector_weight: 1.0,
            sparse_weight: 1.0,
            rerank_enabled: false,
            rewrite_enabled: false,
            max_context_tokens: 6000,
            no_hit_mode: NoHitMode::Strict,
        }
    }
}

impl RetrievalConfig {
    /// 从 JSON 字符串解析；空串、`{}` 或非法内容回落默认值。
    pub fn from_json_or_default(s: &str) -> Self {
        serde_json::from_str(s).unwrap_or_default()
    }

    /// 用 patch 中出现的字段覆盖当前配置；非对象或非法字段保持原配置。
    pub fn overlay(&self, patch: &Value) -> Self {
        let Some(patch) = patch.as_object() else {
            return self.clone();
        };
        let mut base = serde_json::to_value(self).unwrap_or(Value::Null);
        let Some(obj) = base.as_object_mut() else {
            return self.clone();
        };
        for (k, v) in patch {
            obj.insert(k.clone(), v.clone());
        }
        serde_json::from_value(base).unwrap_or_else(|_| self.clone())
    }

    /// 校验：top_k ≥ 1、rrf_k > 0、权重非负且不同时为 0、max_context_tokens > 0。
    pub fn validate(&self) -> Result<(), String> {
        if self.top_k < 1 {
            return Err("top_k 必须 >= 1".to_string());
        }
        if self.rrf_k.is_nan() || self.rrf_k <= 0.0 {
            return Err("rrf_k 必须 > 0".to_string());
        }
        if self.vector_weight.is_nan() || self.vector_weight < 0.0 {
            return Err("vector_weight 必须 >= 0".to_string());
        }
        if self.sparse_weight.is_nan() || self.sparse_weight < 0.0 {
            return Err("sparse_weight 必须 >= 0".to_string());
        }
        if self.vector_weight == 0.0 && self.sparse_weight == 0.0 {
            return Err("vector_weight 与 sparse_weight 不能同时为 0".to_string());
        }
        if self.max_context_tokens == 0 {
            return Err("max_context_tokens 必须 > 0".to_string());
        }
        Ok(())
    }
}
