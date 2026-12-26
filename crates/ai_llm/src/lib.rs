//! LLM 接入与调用。

pub mod error;
pub mod gateway;
pub mod openai;
pub mod types;

pub use error::LlmError;
pub use gateway::Gateway;
pub use types::*;
