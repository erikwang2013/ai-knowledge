//! 索引层错误。

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("http error: {0}")]
    Http(String),
    #[error("status {0}: {1}")]
    Status(u16, String),
    #[error("dimension mismatch: {0}")]
    DimensionMismatch(String),
    #[error("io error: {0}")]
    Io(String),
}
