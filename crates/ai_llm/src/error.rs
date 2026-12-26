//! LLM 调用错误。

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("upstream error: {0}")]
    Upstream(String),
    #[error("request timed out")]
    Timeout,
    #[error("rate limited")]
    RateLimited,
    #[error("config error: {0}")]
    Config(String),
}
