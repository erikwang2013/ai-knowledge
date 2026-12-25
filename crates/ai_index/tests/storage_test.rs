use ai_index::storage::{LocalStore, ObjectStore};
use std::sync::Arc;

#[tokio::test]
async fn local_store_roundtrip_and_traversal_guard() {
    let dir = tempfile::tempdir().unwrap();
    let s = LocalStore::new(dir.path()).unwrap();
    s.put("parsed/1/abc.md", b"hello").await.unwrap();
    assert_eq!(s.get("parsed/1/abc.md").await.unwrap(), b"hello");
    assert!(s.put("../escape", b"x").await.is_err());
    let metas = s.list_prefix("parsed/").await.unwrap();
    assert_eq!(metas.len(), 1);
    assert_eq!(metas[0].key, "parsed/1/abc.md");
    assert!(s.list_prefix("/").await.is_err());
    assert!(s.list_prefix("//").await.is_err());
    s.delete("parsed/1/abc.md").await.unwrap();
    assert!(s.get("parsed/1/abc.md").await.is_err());
    let _obj: Arc<dyn ObjectStore> = Arc::new(s);
}
