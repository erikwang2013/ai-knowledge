//! 稀疏向量编码：jieba 分词 + xxh3 词哈希 + log TF。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use xxhash_rust::xxh3::xxh3_64;

/// 稀疏向量：`indices` 升序且唯一，`values > 0`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SparseVector {
    pub indices: Vec<u32>,
    pub values: Vec<f32>,
}

fn jieba() -> &'static Mutex<jieba_rs::Jieba> {
    static JIEBA: OnceLock<Mutex<jieba_rs::Jieba>> = OnceLock::new();
    JIEBA.get_or_init(|| Mutex::new(jieba_rs::Jieba::new()))
}

/// 对文本做稀疏词袋编码：词小写、丢弃纯空白/纯标点词、按词哈希聚合 `1 + ln(tf)`。
pub fn sparse_encode(text: &str) -> SparseVector {
    let mut tf: HashMap<String, u32> = HashMap::new();
    {
        let jieba = jieba().lock().unwrap_or_else(|e| e.into_inner());
        for token in jieba.cut(text, true) {
            let term = token.word.trim().to_lowercase();
            if !term.chars().any(|c| c.is_alphanumeric()) {
                continue;
            }
            *tf.entry(term).or_insert(0) += 1;
        }
    }
    let mut by_idx: HashMap<u32, f32> = HashMap::new();
    for (term, count) in tf {
        let idx = (xxh3_64(term.as_bytes()) as u32) & 0x7FFF_FFFF;
        *by_idx.entry(idx).or_insert(0.0) += 1.0 + (count as f32).ln();
    }
    let mut pairs: Vec<(u32, f32)> = by_idx.into_iter().collect();
    pairs.sort_unstable_by_key(|(idx, _)| *idx);
    SparseVector {
        indices: pairs.iter().map(|(idx, _)| *idx).collect(),
        values: pairs.iter().map(|(_, value)| *value).collect(),
    }
}
