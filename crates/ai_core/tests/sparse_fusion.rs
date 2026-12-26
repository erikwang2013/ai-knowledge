use ai_core::fusion::{Scored, rrf_merge};
use ai_core::retrieval::{NoHitMode, RetrievalConfig};
use ai_core::sparse::sparse_encode;

#[test]
fn sparse_encode_is_deterministic_and_sorted() {
    let a = sparse_encode("知识库问答系统 based on RAG");
    let b = sparse_encode("知识库问答系统 based on RAG");
    assert_eq!(a.indices, b.indices);
    assert_eq!(a.values, b.values);
    assert!(!a.indices.is_empty());
    assert!(a.indices.windows(2).all(|w| w[0] < w[1]));
    assert!(a.values.iter().all(|v| *v > 0.0));
    assert_ne!(sparse_encode("完全不同").indices, a.indices);
}

#[test]
fn rrf_merge_sums_ranks_with_weights() {
    let dense = vec![
        Scored {
            chunk_id: 1,
            score: 0.9,
        },
        Scored {
            chunk_id: 2,
            score: 0.5,
        },
    ];
    let sparse = vec![
        Scored {
            chunk_id: 2,
            score: 3.0,
        },
        Scored {
            chunk_id: 3,
            score: 1.0,
        },
    ];
    let out = rrf_merge(&[dense, sparse], 60.0, &[1.0, 1.0]);
    // 1: 1/61 ; 2: 1/62 + 1/61 ; 3: 1/62
    assert_eq!(out[0].chunk_id, 2);
    let s2 = 1.0 / 62.0 + 1.0 / 61.0;
    assert!((out[0].score - s2).abs() < 1e-6);
    assert_eq!(out[1].chunk_id, 1);
    assert_eq!(out[2].chunk_id, 3);
}

#[test]
fn rrf_weights_change_order() {
    let dense = vec![Scored {
        chunk_id: 1,
        score: 0.9,
    }];
    let sparse = vec![Scored {
        chunk_id: 2,
        score: 3.0,
    }];
    let out = rrf_merge(&[dense, sparse], 60.0, &[0.1, 1.0]);
    assert_eq!(out[0].chunk_id, 2);
}

#[test]
fn retrieval_config_defaults_and_overlay() {
    let cfg = RetrievalConfig::default();
    assert_eq!(cfg.top_k, 6);
    assert_eq!(cfg.rrf_k, 60.0);
    assert_eq!(cfg.no_hit_mode, NoHitMode::Strict);
    let merged = cfg.overlay(&serde_json::json!({"top_k": 3, "rerank_enabled": true}));
    assert_eq!(merged.top_k, 3);
    assert!(merged.rerank_enabled);
    assert_eq!(merged.max_context_tokens, 6000);
    assert_eq!(RetrievalConfig::from_json_or_default("").top_k, 6);
}
