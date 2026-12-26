//! Qdrant REST 适配。

use std::time::Duration;

use crate::error::IndexError;
use ai_core::sparse::SparseVector;
use serde_json::{Value, json};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

const PAYLOAD_INDEXES: [(&str, &str); 5] = [
    ("org_id", "integer"),
    ("kb_id", "integer"),
    ("doc_id", "integer"),
    ("chunk_id", "integer"),
    ("enabled", "bool"),
];

#[derive(Debug, Clone)]
pub struct Point {
    pub id: i64,
    pub dense: Vec<f32>,
    pub sparse: SparseVector,
    pub payload: Value,
}

#[derive(Debug, Clone)]
pub struct SearchFilter {
    pub org_id: i64,
    /// KB 范围；为空表示 org 内全部 KB（delete_points 需配合 doc_id/chunk_id 才允许执行）。
    pub kb_ids: Vec<i64>,
    pub doc_id: Option<i64>,
    pub chunk_id: Option<i64>,
    pub enabled_only: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QdrantHit {
    pub chunk_id: i64,
    pub score: f32,
}

#[derive(Clone)]
pub struct QdrantIndex {
    base_url: String,
    client: reqwest::Client,
}

fn collection(model_id: i64) -> String {
    format!("emb_{model_id}")
}

fn build_filter(filter: &SearchFilter) -> Value {
    let mut must = vec![json!({"key": "org_id", "match": {"value": filter.org_id}})];
    if !filter.kb_ids.is_empty() {
        must.push(json!({"key": "kb_id", "match": {"any": filter.kb_ids}}));
    }
    if let Some(doc_id) = filter.doc_id {
        must.push(json!({"key": "doc_id", "match": {"value": doc_id}}));
    }
    if let Some(chunk_id) = filter.chunk_id {
        must.push(json!({"key": "chunk_id", "match": {"value": chunk_id}}));
    }
    if filter.enabled_only {
        must.push(json!({"key": "enabled", "match": {"value": true}}));
    }
    json!({"must": must})
}

impl QdrantIndex {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self::with_timeout(base_url, DEFAULT_TIMEOUT)
    }

    /// 以指定连接/请求超时构建（来源：`[rag] qdrant_timeout_ms`）。
    pub fn with_timeout(base_url: impl Into<String>, timeout: Duration) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(timeout)
            .timeout(timeout)
            .build()
            .expect("构建 Qdrant HTTP 客户端失败");
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            client,
        }
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, IndexError> {
        let url = format!("{}{path}", self.base_url);
        let mut req = self.client.request(method, url);
        if let Some(body) = body {
            req = req.json(&body);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| IndexError::Http(e.to_string()))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| IndexError::Http(e.to_string()))?;
        if !status.is_success() {
            let snippet: String = text.chars().take(300).collect();
            return Err(IndexError::Status(status.as_u16(), snippet));
        }
        if text.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text).map_err(|e| IndexError::Http(e.to_string()))
    }

    async fn get_collection(&self, name: &str) -> Result<Option<Value>, IndexError> {
        match self
            .send(reqwest::Method::GET, &format!("/collections/{name}"), None)
            .await
        {
            Ok(v) => Ok(Some(v)),
            Err(IndexError::Status(404, _)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn ensure_collection(&self, model_id: i64, dim: usize) -> Result<(), IndexError> {
        let name = collection(model_id);
        match self.get_collection(&name).await? {
            Some(existing) => {
                let existing_dim =
                    existing["result"]["config"]["params"]["vectors"]["dense"]["size"]
                        .as_u64()
                        .ok_or_else(|| IndexError::Http("unexpected collection config".into()))?;
                if existing_dim != dim as u64 {
                    return Err(IndexError::DimensionMismatch(format!(
                        "collection {name} has dim {existing_dim}, expected {dim}"
                    )));
                }
            }
            None => {
                let body = json!({
                    "vectors": {"dense": {"size": dim, "distance": "Cosine"}},
                    "sparse_vectors": {"sparse": {}}
                });
                self.send(
                    reqwest::Method::PUT,
                    &format!("/collections/{name}"),
                    Some(body),
                )
                .await?;
            }
        }
        let existing = self
            .get_collection(&name)
            .await?
            .ok_or_else(|| IndexError::Http(format!("collection {name} missing after ensure")))?;
        let schema = existing["result"]["payload_schema"].as_object();
        for (field, field_schema) in PAYLOAD_INDEXES {
            if schema.is_some_and(|s| s.contains_key(field)) {
                continue;
            }
            let body = json!({"field_name": field, "field_schema": field_schema});
            self.send(
                reqwest::Method::PUT,
                &format!("/collections/{name}/index?wait=true"),
                Some(body),
            )
            .await?;
        }
        Ok(())
    }

    pub async fn count_points(&self, model_id: i64) -> Result<u64, IndexError> {
        let name = collection(model_id);
        match self
            .send(
                reqwest::Method::POST,
                &format!("/collections/{name}/points/count"),
                Some(json!({"exact": true})),
            )
            .await
        {
            Ok(v) => Ok(v["result"]["count"].as_u64().unwrap_or(0)),
            Err(IndexError::Status(404, _)) => Ok(0),
            Err(e) => Err(e),
        }
    }

    pub async fn delete_collection(&self, model_id: i64) -> Result<(), IndexError> {
        let name = collection(model_id);
        match self
            .send(
                reqwest::Method::DELETE,
                &format!("/collections/{name}"),
                None,
            )
            .await
        {
            Ok(_) => Ok(()),
            Err(IndexError::Status(404, _)) => Ok(()),
            Err(e) => Err(e),
        }
    }

    pub async fn upsert(&self, model_id: i64, points: &[Point]) -> Result<(), IndexError> {
        if points.is_empty() {
            return Ok(());
        }
        let name = collection(model_id);
        let pts: Vec<Value> = points
            .iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "vector": {
                        "dense": p.dense,
                        "sparse": {"indices": p.sparse.indices, "values": p.sparse.values},
                    },
                    "payload": p.payload,
                })
            })
            .collect();
        self.send(
            reqwest::Method::PUT,
            &format!("/collections/{name}/points?wait=true"),
            Some(json!({"points": pts})),
        )
        .await?;
        Ok(())
    }

    pub async fn delete_points(
        &self,
        model_id: i64,
        filter: &SearchFilter,
    ) -> Result<(), IndexError> {
        if filter.kb_ids.is_empty() && filter.doc_id.is_none() && filter.chunk_id.is_none() {
            return Err(IndexError::Http(
                "refusing delete_points without kb_ids, doc_id, or chunk_id".into(),
            ));
        }
        let name = collection(model_id);
        self.send(
            reqwest::Method::POST,
            &format!("/collections/{name}/points/delete?wait=true"),
            Some(json!({"filter": build_filter(filter)})),
        )
        .await?;
        Ok(())
    }

    pub async fn set_chunk_enabled(
        &self,
        model_id: i64,
        chunk_id: i64,
        enabled: bool,
    ) -> Result<(), IndexError> {
        let name = collection(model_id);
        let body = json!({
            "payload": {"enabled": enabled},
            "filter": {"must": [{"key": "chunk_id", "match": {"value": chunk_id}}]},
        });
        self.send(
            reqwest::Method::POST,
            &format!("/collections/{name}/points/payload?wait=true"),
            Some(body),
        )
        .await?;
        Ok(())
    }

    async fn search(
        &self,
        model_id: i64,
        vector: Value,
        filter: &SearchFilter,
        limit: usize,
    ) -> Result<Vec<QdrantHit>, IndexError> {
        let name = collection(model_id);
        let body = json!({
            "vector": vector,
            "filter": build_filter(filter),
            "limit": limit,
            "with_payload": false,
        });
        let resp = self
            .send(
                reqwest::Method::POST,
                &format!("/collections/{name}/points/search"),
                Some(body),
            )
            .await?;
        let hits = resp["result"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|h| {
                        Some(QdrantHit {
                            chunk_id: h["id"].as_i64()?,
                            score: h["score"].as_f64()? as f32,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(hits)
    }

    pub async fn search_dense(
        &self,
        model_id: i64,
        vector: &[f32],
        filter: &SearchFilter,
        limit: usize,
    ) -> Result<Vec<QdrantHit>, IndexError> {
        self.search(
            model_id,
            json!({"name": "dense", "vector": vector}),
            filter,
            limit,
        )
        .await
    }

    pub async fn search_sparse(
        &self,
        model_id: i64,
        vector: &SparseVector,
        filter: &SearchFilter,
        limit: usize,
    ) -> Result<Vec<QdrantHit>, IndexError> {
        self.search(
            model_id,
            json!({
                "name": "sparse",
                "vector": {"indices": vector.indices, "values": vector.values},
            }),
            filter,
            limit,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[tokio::test]
    async fn with_timeout_times_out_slow_response() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            // 接受连接后不回响应，触发客户端请求超时
            if let Ok((stream, _)) = listener.accept() {
                std::thread::sleep(Duration::from_secs(5));
                drop(stream);
            }
        });
        let idx = QdrantIndex::with_timeout(format!("http://{addr}"), Duration::from_millis(100));
        let filter = SearchFilter {
            org_id: 1,
            kb_ids: vec![1],
            doc_id: None,
            chunk_id: None,
            enabled_only: false,
        };
        let started = Instant::now();
        let err = idx
            .search_dense(1, &[0.1; 4], &filter, 1)
            .await
            .expect_err("超时应失败");
        assert!(
            matches!(err, IndexError::Http(_)),
            "超时应为 Http 错误: {err:?}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "应在超时附近返回: {:?}",
            started.elapsed()
        );
    }
}
