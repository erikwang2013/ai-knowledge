//! RRF 融合：多路召回按名次加权合并。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 单路召回结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scored {
    pub chunk_id: i64,
    pub score: f32,
}

/// 按 `weights[i] / (k + rank)`（rank 从 1 起）累加各路得分；按 score 降序、同分按 chunk_id 升序。
pub fn rrf_merge(lists: &[Vec<Scored>], k: f32, weights: &[f32]) -> Vec<Scored> {
    let mut acc: HashMap<i64, f32> = HashMap::new();
    for (i, list) in lists.iter().enumerate() {
        let weight = weights.get(i).copied().unwrap_or(1.0);
        for (rank0, item) in list.iter().enumerate() {
            *acc.entry(item.chunk_id).or_insert(0.0) += weight / (k + rank0 as f32 + 1.0);
        }
    }
    let mut out: Vec<Scored> = acc
        .into_iter()
        .map(|(chunk_id, score)| Scored { chunk_id, score })
        .collect();
    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.chunk_id.cmp(&b.chunk_id))
    });
    out
}
