use ai_core::sparse::SparseVector;
use ai_index::error::IndexError;
use ai_index::qdrant::{Point, QdrantIndex, SearchFilter};
use serde_json::json;

const MODEL_ID: i64 = 9_000_000_000_000_009_001;
const DIM: usize = 4;

fn base_url() -> Option<String> {
    match std::env::var("AK_TEST_QDRANT_URL")
        .ok()
        .filter(|s| !s.is_empty())
    {
        Some(v) => Some(v),
        None => {
            if std::env::var("CI").is_ok() || std::env::var("AK_TEST_STRICT").is_ok() {
                panic!("CI / AK_TEST_STRICT 下必须设置 AK_TEST_QDRANT_URL，集成测试不允许静默跳过");
            }
            None
        }
    }
}

async fn delete_collection(base: &str, name: &str) {
    let _ = reqwest::Client::new()
        .delete(format!("{base}/collections/{name}"))
        .send()
        .await;
}

fn filter() -> SearchFilter {
    SearchFilter {
        org_id: 1,
        kb_ids: vec![10],
        doc_id: None,
        chunk_id: None,
        enabled_only: false,
    }
}

#[tokio::test]
async fn qdrant_collection_points_search_filter_and_dimension_guard() {
    let Some(base) = base_url() else {
        return;
    };
    let name = format!("emb_{MODEL_ID}");
    // Clear any leftover state from an aborted prior run.
    delete_collection(&base, &name).await;

    let idx = QdrantIndex::new(base.clone());
    idx.ensure_collection(MODEL_ID, DIM).await.unwrap();
    idx.ensure_collection(MODEL_ID, DIM).await.unwrap();

    let coll: serde_json::Value = reqwest::Client::new()
        .get(format!("{base}/collections/{name}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let schema = coll["result"]["payload_schema"].as_object().unwrap();
    for field in ["org_id", "kb_id", "doc_id", "chunk_id", "enabled"] {
        assert!(schema.contains_key(field), "missing payload index: {field}");
    }

    let points = vec![
        Point {
            id: 101,
            dense: vec![1.0, 0.0, 0.0, 0.0],
            sparse: SparseVector {
                indices: vec![1, 2],
                values: vec![1.0, 1.0],
            },
            payload: json!({
                "org_id": 1, "kb_id": 10, "doc_id": 100, "chunk_id": 101, "enabled": true
            }),
        },
        Point {
            id: 102,
            dense: vec![0.0, 1.0, 0.0, 0.0],
            sparse: SparseVector {
                indices: vec![3, 4],
                values: vec![1.0, 1.0],
            },
            payload: json!({
                "org_id": 1, "kb_id": 10, "doc_id": 100, "chunk_id": 102, "enabled": true
            }),
        },
    ];
    idx.upsert(MODEL_ID, &points).await.unwrap();

    let dense_hits = idx
        .search_dense(MODEL_ID, &[1.0, 0.0, 0.0, 0.0], &filter(), 10)
        .await
        .unwrap();
    assert_eq!(dense_hits[0].chunk_id, 101);
    assert!(dense_hits[0].score > 0.9);

    let sparse_hits = idx
        .search_sparse(
            MODEL_ID,
            &SparseVector {
                indices: vec![1, 2],
                values: vec![1.0, 1.0],
            },
            &filter(),
            10,
        )
        .await
        .unwrap();
    assert_eq!(sparse_hits[0].chunk_id, 101);

    idx.set_chunk_enabled(MODEL_ID, 101, false).await.unwrap();
    let enabled_filter = SearchFilter {
        enabled_only: true,
        ..filter()
    };
    let hits = idx
        .search_dense(MODEL_ID, &[1.0, 0.0, 0.0, 0.0], &enabled_filter, 10)
        .await
        .unwrap();
    assert!(hits.iter().all(|h| h.chunk_id != 101));

    let all_hits = idx
        .search_dense(MODEL_ID, &[1.0, 0.0, 0.0, 0.0], &filter(), 10)
        .await
        .unwrap();
    assert!(all_hits.iter().any(|h| h.chunk_id == 101));

    let doc_filter = SearchFilter {
        doc_id: Some(100),
        ..filter()
    };
    idx.delete_points(MODEL_ID, &doc_filter).await.unwrap();
    let hits = idx
        .search_dense(MODEL_ID, &[1.0, 0.0, 0.0, 0.0], &filter(), 10)
        .await
        .unwrap();
    assert!(hits.is_empty());

    let err = idx.ensure_collection(MODEL_ID, DIM + 1).await.unwrap_err();
    assert!(matches!(err, IndexError::DimensionMismatch(_)));

    delete_collection(&base, &name).await;
}

#[tokio::test]
async fn delete_points_rejects_unscoped_filter() {
    let idx = QdrantIndex::new("http://127.0.0.1:1");
    let filter = SearchFilter {
        org_id: 1,
        kb_ids: Vec::new(),
        doc_id: None,
        chunk_id: None,
        enabled_only: false,
    };
    let err = idx.delete_points(MODEL_ID, &filter).await.unwrap_err();
    match err {
        IndexError::Http(msg) => assert!(msg.contains("refusing"), "unexpected message: {msg}"),
        other => panic!("unexpected error: {other:?}"),
    }
}
