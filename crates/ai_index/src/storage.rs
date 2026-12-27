//! 对象存储抽象与本地实现。

use crate::error::IndexError;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectMeta {
    pub key: String,
    pub size: u64,
    pub last_modified: SystemTime,
}

#[async_trait::async_trait]
pub trait ObjectStore: Send + Sync {
    async fn put(&self, key: &str, bytes: &[u8]) -> Result<(), IndexError>;
    async fn get(&self, key: &str) -> Result<Vec<u8>, IndexError>;
    async fn delete(&self, key: &str) -> Result<(), IndexError>;
    async fn list_prefix(&self, prefix: &str) -> Result<Vec<ObjectMeta>, IndexError>;
}

pub struct LocalStore {
    root: PathBuf,
}

fn validate_key(key: &str) -> Result<(), IndexError> {
    if key.is_empty()
        || Path::new(key).is_absolute()
        || Path::new(key).components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(IndexError::Io(format!("invalid key: {key}")));
    }
    Ok(())
}

impl LocalStore {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, IndexError> {
        let root = root.into();
        std::fs::create_dir_all(&root).map_err(io_err)?;
        Ok(Self { root })
    }

    fn path_for(&self, key: &str) -> Result<PathBuf, IndexError> {
        validate_key(key)?;
        Ok(self.root.join(key))
    }
}

fn io_err(e: std::io::Error) -> IndexError {
    IndexError::Io(e.to_string())
}

#[async_trait::async_trait]
impl ObjectStore for LocalStore {
    async fn put(&self, key: &str, bytes: &[u8]) -> Result<(), IndexError> {
        let path = self.path_for(key)?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(io_err)?;
        }
        tokio::fs::write(&path, bytes).await.map_err(io_err)
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>, IndexError> {
        let path = self.path_for(key)?;
        tokio::fs::read(&path).await.map_err(io_err)
    }

    async fn delete(&self, key: &str) -> Result<(), IndexError> {
        let path = self.path_for(key)?;
        tokio::fs::remove_file(&path).await.map_err(io_err)
    }

    async fn list_prefix(&self, prefix: &str) -> Result<Vec<ObjectMeta>, IndexError> {
        if prefix.starts_with('/') {
            return Err(IndexError::Io(format!("invalid prefix: {prefix}")));
        }
        let trimmed = prefix.trim_end_matches('/');
        if !trimmed.is_empty() {
            validate_key(trimmed)?;
        }
        let start = match Path::new(trimmed).parent() {
            Some(p) if !p.as_os_str().is_empty() => self.root.join(p),
            _ => self.root.clone(),
        };
        let mut metas = Vec::new();
        let mut stack = vec![start];
        while let Some(dir) = stack.pop() {
            let mut entries = match tokio::fs::read_dir(&dir).await {
                Ok(entries) => entries,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(io_err(e)),
            };
            while let Some(entry) = entries.next_entry().await.map_err(io_err)? {
                let path = entry.path();
                // 与原先 path.is_dir() 同口径（跟随符号链接；读失败按非目录处理）
                let is_dir = tokio::fs::metadata(&path).await.is_ok_and(|m| m.is_dir());
                if is_dir {
                    stack.push(path);
                    continue;
                }
                let key = path
                    .strip_prefix(&self.root)
                    .map_err(|e| IndexError::Io(e.to_string()))?
                    .to_string_lossy()
                    .replace('\\', "/");
                if !key.starts_with(prefix) {
                    continue;
                }
                let meta = entry.metadata().await.map_err(io_err)?;
                metas.push(ObjectMeta {
                    key,
                    size: meta.len(),
                    last_modified: meta.modified().unwrap_or(UNIX_EPOCH),
                });
            }
        }
        metas.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(metas)
    }
}
