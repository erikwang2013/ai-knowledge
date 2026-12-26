# M3 问答与总结 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** 完成「模型管理 → 完整检索（多 KB / 改写 / rerank）→ SSE 带引用问答 → 用量配额 → 总结（同步/异步）→ 管理后台页面 → Flutter 聊天与总结」的闭环。

**Architecture:** `ai_llm` 补齐 chat 流式（OpenAI 兼容 + Anthropic）、rerank、限流重试；`ai_core` 补上下文/引用/提示词；`admin/src/retrieval.rs` 扩展为多 KB 分组 + 改写 + rerank；`admin/src/llm_gate.rs` 统一模型解析、配额与用量；SSE 由后台任务生产、客户端断开即保存 partial 并停止；总结异步走 `summary_task` + worker map-reduce。

**Tech Stack:** `futures-util` · `tokio-stream` · `redis`（令牌桶）· axum SSE（`Body::from_stream`）· OpenRouter/OpenAI 兼容 SSE · Anthropic Messages SSE · React 19 + Ant Design 6 · Flutter（SSE 客户端）。

**Spec:** `docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md`

**继承：** 全局约束与 Review Focus 见 [development-plan.md](development-plan.md)；契约见 §3（SSE 事件、错误码、表结构）。

---

> 进度基线（2026-12-26，v1.3.2）：M3-1、M3-2、M3-3 已在 v1.3.0 交付并勾选；M3-4～M3-12 待开发。

### Task M3-1: `ai_llm` Chat 流式（OpenAI 兼容 + Anthropic）、Rerank 与连通性测试

**Files:**
- Modify: `crates/ai_llm/src/{types.rs,error.rs,gateway.rs,openai.rs}`
- Create: `crates/ai_llm/src/anthropic.rs`
- Modify: `crates/ai_llm/src/lib.rs`
- Create: `crates/ai_llm/tests/chat_stream_test.rs`

**Interfaces:**
- Consumes: `ProviderConfig`、`Gateway`（M2-7）。
- Produces:
  - `types::{ChatRole, ChatMessage { role: ChatRole, content: String }, ChatParams { temperature: Option<f32>, max_tokens: Option<u32> }, ChatDelta { delta: String, usage: Option<TokenUsage> }}`；`ChatRole` serde 小写（system/user/assistant）。
  - `gateway::ChatStream`（`futures_util::Stream<Item = Result<ChatDelta, LlmError>> + Send + Unpin` 的封装，或直接 boxed stream 类型别名）。
  - `Gateway::chat_stream(&self, provider: &ProviderConfig, model: &str, messages: &[ChatMessage], params: &ChatParams) -> Result<ChatStream, LlmError>`：连接 / 非 2xx 在建流前返回 `Err`（429 → `RateLimited`，超时/连接失败 → `Timeout`，其他非 2xx → `Upstream`）。
  - `Gateway::rerank(&self, provider: &ProviderConfig, model: &str, query: &str, documents: &[String]) -> Result<Vec<f32>, LlmError>`：POST `{base_url}/rerank` `{"model","query","documents","top_n":documents.len()}`，解析 `results:[{index,relevance_score}]` 为与 `documents` 对齐的分数数组。
  - `Gateway::test_connectivity(&self, provider: &ProviderConfig, model: &str, kind: ModelKind) -> Result<(), LlmError>`：Chat 用 `chat_stream` 发一条 `ping`（`max_tokens=1`）并取第一个元素；Embedding 用 `embedding_probe`；Rerank 用 `rerank("ping", &["ping"])`。
  - `Gateway::embedding_probe(&self, provider: &ProviderConfig, model: &str) -> Result<usize, LlmError>`：`embed(&["ping"])` 并返回第一个向量的维度（供管理后台连通性测试回填 / 校对 `llm_model.dimension`）。
  - 协议细节：`OpenAiCompatible` 与 `Ollama` 共用 OpenAI 兼容实现（`base_url` 含 `/v1`）：POST `{base_url}/chat/completions`，body `{"model":…,"messages":[…],"stream":true,"stream_options":{"include_usage":true}}` + 可选 `temperature`/`max_tokens`；SSE 行 `data: …`，`[DONE]` 结束；`choices[0].delta.content`；最后一个带 `usage` 的块（`choices` 可为空）产出 `ChatDelta { delta: "", usage: Some(..) }`。流在 `[DONE]` 前 EOF → 产出一次 `Err(LlmError::Upstream("上游流提前结束"))`。`Anthropic`：POST `{base_url}/messages`，头 `x-api-key`、`anthropic-version: 2023-06-01`，body `{"model","messages":[…],"system":…,"max_tokens":params.max_tokens.unwrap_or(1024),"stream":true}`；解析 `content_block_delta`（`delta.text`）、`message_start`（`message.usage.input_tokens`）、`message_delta`（`usage.output_tokens`）、`message_stop`。

- [x] **Step 1: 写失败测试 `chat_stream_test.rs`（本地 axum mock，两个路径：`/v1/chat/completions` 与 `/messages`）**

断言：
1. OpenAI 流：mock 依次输出 `delta.content = "你"`、`delta.content = "好"`、usage 块（prompt=5, completion=2）、`[DONE]` → 收集 `ChatDelta` 拼接文本 == "你好"，最后一个事件 `usage == Some(TokenUsage{5,2})`。
2. 流提前关闭（只发一个 delta 后结束无 `[DONE]`）→ 收集到 `Err(LlmError::Upstream(_))`。
3. mock 返回 429 → `chat_stream(...)` 返回 `Err(LlmError::RateLimited)`；返回 500 → `Err(LlmError::Upstream(_))`。
4. Anthropic 事件序列（`message_start` → `content_block_delta`×2 → `message_delta` → `message_stop`）→ 文本 "你好"、usage 正确、请求头带 `x-api-key` 与 `anthropic-version`。
5. rerank：mock 倒序返回 `{"results":[{"index":1,"relevance_score":0.9},{"index":0,"relevance_score":0.1}]}` → 返回 `[0.1, 0.9]`。
6. `test_connectivity` 三种 kind 各自成功；`embedding_probe` 返回 mock 的维度（4）；base_url 指向未监听端口 → `Err(LlmError::Timeout)`（或 `Upstream`，断言 `is_err` 且非 panic）。

- [x] **Step 2: 跑测试确认失败**

Run: `cargo test -p ai_llm --test chat_stream_test`
Expected: 编译失败。

- [x] **Step 3: 实现 `openai.rs` 的流式解析、`anthropic.rs`、rerank 与 connectivity**

- SSE 解析：按 `\n\n` 切事件块（跨 chunk 缓冲半行）；`data:` 后 JSON；忽略注释行 `:`；`event:` 行在 Anthropic 中决定事件类型。使用 `tokio_stream::StreamExt` 或手写 `async_stream`？不新增 proc-macro 依赖：用 `futures_util::stream::unfold` + `bytes` 归并缓冲 + `reqwest::Response::bytes_stream()`（需 `reqwest` 开启 `stream` 特性）。
- 取消语义：丢弃 `ChatStream` 即丢弃底层 response body 流。

- [x] **Step 4: 跑测试确认通过**

Run: `cargo test -p ai_llm`
Expected: PASS（含 M2-7 的 embed 测试）。

- [x] **Step 5: Commit**

```bash
git add crates/ai_llm
git commit -m "feat(ai_llm): add streaming chat, rerank and connectivity checks"
```

---

### Task M3-2: `ai_llm` 限流（并发信号量 + Redis 令牌桶）、重试退避与超时

**Files:**
- Create: `crates/ai_llm/src/limiter.rs`
- Modify: `crates/ai_llm/src/{types.rs,gateway.rs,lib.rs}`、`crates/ai_llm/Cargo.toml`（加 `redis = { version = "0.27", features = ["tokio-comp"] }`）
- Create: `crates/ai_llm/tests/retry_limit_test.rs`

**Interfaces:**
- Consumes: `Gateway`（M3-1）。
- Produces:
  - `types::ProviderConfig` 增加 `#[serde(default)] pub rate_limit_rps: u32` 与 `#[serde(default)] pub max_concurrency: u32`（0 = 不限 / 用默认并发 8）；旧调用点补 `0, 0` 即可编译。
  - `gateway::GatewayOptions { pub timeout_ms: u64, pub max_retries: u32, pub retry_base_ms: u64 }`（默认 `60_000 / 2 / 200`）；`Gateway::with_options(client, options) -> Self`；`Gateway::new` 等价默认 options。`Gateway` 增加 `with_limiter(self, limiter: limiter::Limiter) -> Self`。
  - `limiter::Limiter::new(redis: ConnectionManager, key_prefix: String) -> Self`；`pub async fn try_acquire_at(&self, provider_id: i64, rps: u32, now_sec: u64) -> Result<(), LlmError>`（rps==0 → Ok；key `{prefix}rl:{provider_id}:{now_sec}` `INCR`，首次 `EXPIRE 2`；计数 > rps → `Err(LlmError::RateLimited)`）。
  - 行为：`embed` / `rerank` / `test_connectivity` 为非流式调用——获取进程内信号量（按 provider_id 共享，容量 `max_concurrency==0 ? 8 : max_concurrency`）+ 若配置了 limiter 则令牌桶（失败 → `RateLimited`，sleep 1s 后重试，最多 `max_retries` 次）；对 `Timeout` / `RateLimited` / `Upstream`（5xx/429 等）按 `retry_base_ms * 2^n` 退避重试，最多 `max_retries` 次；`Config` 不重试。`chat_stream` 只在建流前（尚未有字节）按同样规则重试；流开始后的错误交给调用方。

- [x] **Step 1: 写失败测试 `retry_limit_test.rs`**

1. **重试**：mock `/embeddings` 前两次 500、第三次 200；`GatewayOptions { timeout_ms: 2000, max_retries: 2, retry_base_ms: 1 }` → `embed` 成功且 mock 收到 3 次请求。
2. **不重试**：mock 一直 500 且 `retry_base_ms: 1` → 返回 `Upstream`，请求次数 == 3（1 + 2 次重试）。
3. **并发信号量**：mock `/embeddings` 延迟 150ms，用一个 `AtomicUsize` 记录当前与历史最大并发；`provider.max_concurrency = 1`；并发 `join!` 两个 `embed` → mock 历史最大并发 == 1。
4. **令牌桶**（`AK_TEST_REDIS_URL` 未设置则跳过此段）：`try_acquire_at(7, 2, 1_700_000_000)` 调 3 次 → 前两次 `Ok`，第三次 `Err(RateLimited)`；换 `now_sec = 1_700_000_001` → 再 `Ok`。测试结束 DEL 对应 key。

- [x] **Step 2: 跑测试确认失败**

Run: `cargo test -p ai_llm --test retry_limit_test`
Expected: 编译失败。

- [x] **Step 3: 实现 `limiter.rs` 与网关重试/并发控制**

- 信号量表：`std::sync::Mutex<HashMap<i64, Arc<tokio::sync::Semaphore>>>`；`acquire_owned().await` 持有到请求结束（`let _permit = …`）。
- 限流键要带 `Expire` 仅在 `count == 1` 时设置，避免每次刷新 TTL。

- [x] **Step 4: 跑测试确认通过**

Run: `cargo test -p ai_llm && AK_TEST_REDIS_URL=redis://127.0.0.1:6379/15 cargo test -p ai_llm --test retry_limit_test`
Expected: PASS。

- [x] **Step 5: Commit**

```bash
git add crates/ai_llm
git commit -m "feat(ai_llm): add retry, per-provider concurrency and redis rate limiter"
```

---

### Task M3-3: 管理后台模型供应商与模型管理 API（+ 权限菜单）

**Files:**
- Create: `admin/src/api/v1/llm.rs`
- Modify: `admin/src/llm_gate.rs`（加密/解密 helper、`provider_config_from(&LlmProvider) -> Result<ai_llm::ProviderConfig, ApiError>`：解密 `api_key_enc`、从 `config` JSON 取 `rate_limit_rps` / `max_concurrency`）
- Modify: `admin/src/api/v1/mod.rs`、`admin/src/main.rs`（挂 `/api/v1/llm-providers`、`/api/v1/llm-models`）
- Modify: `admin/src/seed/menus.rs`（模型管理菜单：`kb:model:list/add/edit/remove/test`；数组长度 +1）
- Create: `admin/tests/api_platform_model_test.rs`

**Interfaces:**
- Consumes: admin 既有 `Auth`/`require`/`hid`/`crypto` Guard；`ai_store::models::{LlmProvider, LlmModel}`；`ai_llm::Gateway::test_connectivity`。
- Produces: 路由按 [development-plan.md](development-plan.md) §3.2 的 `llm-providers` / `llm-models` 段。
  - `GET /api/v1/llm-providers` 返回 `{list, total}`，每项含 `api_key_masked`（形如 `"sk-…" + 末 4 位`，无 key 时为 `""`）、`has_key`、`kind`、`base_url`、`enabled`、`config`；**永不返回明文 key**。
  - `POST /api/v1/llm-providers`：`api_key` 用 admin 的 encryptable Guard 加密存 `api_key_enc`；`config` 接受 `{rate_limit_rps?, max_concurrency?}`。
  - `PUT`：`api_key` 缺失或空串表示不改原 key。
  - `POST /api/v1/llm-providers/{id}/test {model, kind?}`（`kind` 缺省 `chat`）：`provider_config_from` → `Gateway::new` → `test_connectivity`（`kind=embedding` 时改走 `embedding_probe` 并返回 `{ok:true, dimension:N}`）；成功 `{ok:true}`，失败 400 `llm.upstream` / `llm.timeout` / `llm.rate_limited`。
  - `DELETE /api/v1/llm-models/{id}`：若被 `knowledge_base.embedding_model_id` 或 `org.default_chat_model_id` 引用 → 409 `llm.model_in_use`（`msg` 带引用数量）；未被引用才允许删除。
  - 模型引用保护（第十五轮复核：防呆）：`PUT /api/v1/llm-models/{id}` 若把 `enabled` 置 0、或修改 `kind` / `dimension`，而被 `knowledge_base.embedding_model_id` 或 `org.default_chat_model_id` 引用 → 409 `llm.model_in_use`，`data:{kb_count,org_count}`；`dimension` 变更还要求旧 collection 无点（有则 409 并提示新建模型）；无引用时才允许。`DELETE /api/v1/llm-providers/{id}`：其下仍有模型（无论启用）→ 409 `llm.provider_in_use`，`data:{model_count}`；仅在无模型时允许删除。模型字段校验：`model_name` trim 后非空；`kind=embedding` 要求 `dimension > 0`；`context_length > 0`（若填）；`max_output > 0` 且 `context_length > 0` 时 `max_output <= context_length`；`is_default=1` 必须 `enabled=1`（否则 400）。
  - `POST/PUT /api/v1/llm-models`：`kind=embedding` 时要求 `dimension > 0`，否则 400 `common.bad_request`；`is_default=1` 时把同 `kind` 的其他模型置 0（事务）；`provider_id` 必须存在。
  - `/api/v1/app/models` 已在 M2-10 实现（enabled 过滤），本任务只保证管理端改动实时反映。

- [x] **Step 1: 写失败的集成测试 `api_platform_model_test.rs`（守卫：DSN；连通性用例需要本地 mock axum）**

前置：`common::login` 拿超管 token。断言：
1. 新增 provider（base_url = mock、api_key = "sk-secret-1234"）→ 200；`GET /llm-providers` 响应序列化文本**不包含** `sk-secret-1234`，且 `api_key_masked` 以 `1234` 结尾。
2. 新增 chat 模型（is_default=1）→ 再建第二个 chat 模型（is_default=1）→ 第一个 `is_default` 变 0。
3. embedding 模型 `dimension=0` → 400。
4. `POST /llm-providers/{id}/test {model}` → mock 收到 `Authorization: Bearer sk-secret-1234`（PUT 只改 name 不改 api_key 之后仍成立）；mock 关闭后测试 → 400 `llm.upstream`；`POST /llm-providers/{id}/test {model: 嵌入模型名, kind:"embedding"}` → 返回 `{ok:true, dimension:4}`。
5. 删除被模型引用的 provider → 409（`common.conflict` 或 `common.bad_request`，按 admin 现有「被引用不可删」惯例）；删无引用 provider → 200。
5b. 删除被引用的 `llm_model`：用 sqlx 插入引用它的 `knowledge_base(embedding_model_id)` 或 `org.default_chat_model_id` → `DELETE /api/v1/llm-models/{id}` 返回 409 `llm.model_in_use`；删除引用后可删。
5c. **启停 / 改维度防误（第十五轮复核）**：对被 KB 引用的 embedding 模型 `PUT enabled:0` / 改 `dimension` → 409 `llm.model_in_use` 且原值不变；对 org 默认 chat 模型停用 → 409；删除仍有模型的 provider → 409 `llm.provider_in_use`；`max_output > context_length` → 400；`is_default=1, enabled=0` → 400；未被引用模型可正常启停。
6. 菜单树含 `kb:model:list` 等权限码。
7. 平台用户调 `GET /api/v1/app/models?org_id=他人org` → 404。

- [x] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test api_platform_model_test`
Expected: FAIL。

- [x] **Step 3: 实现 `api/v1/llm.rs` 与 `llm_gate.rs` 扩展**

- 加密 helper：`pub fn encrypt_secret(state: &AppState, plain: &str) -> Result<String, ApiError>` / `decrypt_secret`，使用 `state.crypto`（参照 `admin/src/crypto.rs` 现有对 admin.email/phone 的加解密写法）。
- `provider_config_from` 解析 `config` JSON：`{"rate_limit_rps": 0, "max_concurrency": 0}` 缺省为 0。
- `test` 端点如 `model` 为空 → 400。

- [x] **Step 4: 跑测试确认通过**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test api_platform_model_test`
Expected: PASS。

- [x] **Step 5: Commit**

```bash
git add admin/src admin/tests/api_platform_model_test.rs
git commit -m "feat: add llm provider and model management APIs"
```

---

### Task M3-4: `ai_core` 上下文组装、引用与提示词

**Files:**
- Create: `crates/ai_core/src/context.rs`、`crates/ai_core/src/prompt.rs`
- Modify: `crates/ai_core/src/lib.rs`
- Create: `crates/ai_core/tests/context_prompt.rs`

**Interfaces:**
- Consumes: `retrieval::NoHitMode`（M2-5）。
- Produces:
  - `context::{RetrievedChunk, Citation, build_context}`（字段与签名见 [development-plan.md](development-plan.md) §3.4）。规则：按输入顺序为每个 chunk 分配 `index`（1 起）；块文本 `[{n}] 《{doc_title}》{heading_path 非空时 " > " + heading_path}\n{content}\n\n`；追加后 token 估算超过 `max_tokens` 即停止（返回已加入的部分）；若第一个块本身超预算，则按字符截断 `content` 使其估算 ≤ `max_tokens - 16` 后仍加入（保证有上下文）；`Citation.snippet` 取 content 前 200 个字符（字符边界截断）。
  - `prompt::{qa_system_prompt, build_user_prompt, build_rewrite_input, summary_map_prompt, summary_reduce_prompt, rewrite_prompt, parse_rewrite_output}`：
    - `qa_system_prompt(NoHitMode::Strict)` 含「只根据给定资料」「知识库中没有找到相关内容」「[1][2]」「用与用户问题相同的语言回答」；`General` 含「非知识库内容」。
    - `build_user_prompt(context, question)` 返回 `"参考资料：\n{context}\n问题：{question}"`（context 为空时用 `"（无相关资料）"`）。
    - `build_rewrite_input(history: &[(String, String)], question: &str) -> String`：历史非空时输出 `"最近对话：\n用户：…\n助手：…\n当前问题：{question}"`（每条内容截断 500 字符），历史为空时等同于仅当前问题；用于多轮对话的指代消解改写。
    - `parse_rewrite_output(raw)`：按行 trim、去 `- ` / `1. ` / `1、` 前缀、去空、去重（保持顺序）、最多 3 条。

- [ ] **Step 1: 写失败测试 `context_prompt.rs`**

1. 3 个 `RetrievedChunk`，预算足够 → `citations.len()==3`、index 1/2/3、内容含 `[1] 《标题》 > 章节`、context 中出现三块文本。
2. 预算只能容纳第一块 → `citations.len()==1`，第二块不出现。
3. 第一块超长 → 仍然返回 1 条 citation 且 `context` 的估算 token ≤ `max_tokens`。
4. snippet 截断：content 300 个汉字 → `snippet.chars().count() == 200`。
5. `qa_system_prompt(Strict)` 含关键词；`General` 含「非知识库内容」。
6. `parse_rewrite_output("1. 问题A\n- 问题B\n问题A\n\n，2、问题C\n问题D")` → `["问题A","问题B","问题C"]`（最多 3 条、去重）。
7. `build_rewrite_input(&[("user","什么是RAG？"),("assistant","RAG 是检索增强生成")], "它的缺点呢？")` → 输出含历史用户与助手内容以及当前问题；空历史 → 输出仅含当前问题；超长历史条目被截断到 500 字符。

- [ ] **Step 2: 跑测试确认失败**

Run: `cargo test -p ai_core --test context_prompt`
Expected: FAIL。

- [ ] **Step 3: 实现 `context.rs` 与 `prompt.rs`**

- 预算判断复用 `chunk::estimate_tokens`；截断按 `chars()` 逐步缩到满足预算（简单二分或逐字符循环均可）。
- 提示词文案固定为中文常量（稳定可测）。

- [ ] **Step 4: 跑测试确认通过**

Run: `cargo test -p ai_core`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_core
git commit -m "feat(ai_core): add context builder, citations and prompts"
```

---

### Task M3-5: 检索扩展——多 KB 分组、查询改写与 rerank（聊天与检索测试共用）

**Files:**
- Modify: `admin/src/retrieval.rs`
- Modify: `admin/src/llm_gate.rs`（增加 `load_chat_model(state, org) -> Result<(LlmModel, LlmProvider, ai_llm::ProviderConfig), ApiError>` 与 `load_rerank_model(state, org)`：优先 `is_default=1` 的启用 rerank 模型，否则任一启用的 rerank 模型，没有则 `Ok(None)`）
- Modify: `admin/tests/platform_retrieval_test.rs`（或新建 `platform_retrieval_advanced_test.rs`）

**Interfaces:**
- Consumes: `retrieval::hybrid_search_kb`（M2-13）、`ai_core::{fusion::rrf_merge, sparse::sparse_encode, prompt::{parse_rewrite_output, build_rewrite_input}, context::{build_context, RetrievedChunk, Citation}}`、`ai_llm::Gateway::{embed, rerank, chat_stream}`。
- Produces:
  - `pub struct Timings { pub rewrite_ms: u64, pub embed_ms: u64, pub search_ms: u64, pub rerank_ms: u64, pub fetch_ms: u64, pub total_ms: u64 }`
  - `pub struct RetrieveOutcome { pub chunks: Vec<RetrievedChunk>, pub citations: Vec<Citation>, pub context: String, pub rewritten: Vec<String>, pub timings: Timings }`
  - `pub async fn search(state: &AppState, org: &Org, kb_ids: &[i64], question: &str, cfg: &RetrievalConfig, history: &[(String, String)], charge_usage: bool) -> Result<RetrieveOutcome, ApiError>`（`history` 为最近对话 `(role, content)`，调用方截取最近 6 条；检索测试端点传 `&[]`）：
    1. 校验 `kb_ids` 非空且都属于 `org.id` 且 `status=1`（否则 404 `kb.not_found`）；按 `embedding_model_id` 分组。
    2. `cfg.rewrite_enabled` 为真：`load_chat_model` → `chat_stream` 收集完整输出（提示词 `rewrite_prompt()`，user 为 `build_rewrite_input(history, question)`）→ `parse_rewrite_output` 得 `rewritten`；`queries = [question] + rewritten`（去重、最多 4 条）。失败时记录 warn 并退化为只用原问题（不阻断问答）。
    3. 对每个模型组：`load_embedding_model` → `gateway.embed(provider, model, &queries)` 批量取查询向量；对每条查询向量分别 `search_dense` 与 `search_sparse`（filter：`org_id`、`kb_ids = 该组 kb 列表`、`enabled_only: true`，limit `max(cfg.top_k * 4, 20)`），每路结果作为独立列表收集。
    4. `rrf_merge(lists, cfg.rrf_k, weights)`：dense 列表权重 `vector_weight`，sparse 列表权重 `sparse_weight`；过滤 `score >= score_threshold`。
    5. `cfg.rerank_enabled` 且 `load_rerank_model` 为 `Some`：取融合后前 20 个候选 → MySQL 取正文 → `gateway.rerank(provider, model, question, &texts)` → 按分数降序重排（分数替换为 rerank 分数）；`charge_usage=true`（聊天路径）时记录 rerank 用量（`llm_gate::record_usage`，`kind='rerank'`，`prompt_tokens=estimate_tokens(query + 各候选文本之和)`，`completion_tokens=0`）；检索测试传 `charge_usage=false` 不计；无 rerank 模型则 warn 并跳过。
    6. 截断 `top_k` → 按 id 批量取 `kb_chunk`（`enabled=1 AND org_id=? AND kb_id IN (…)`）并取 `kb_document.title`（不在结果中的跳过）→ `RetrievedChunk` → `build_context(&chunks, cfg.max_context_tokens)` 得 context + citations；组装 timings。
  - 检索测试端点改为调用 `search`（单 KB；`charge_usage=false`；响应增加 `timings.rewrite_ms` / `rerank_ms` 字段，缺省 0）；聊天路径（M3-7）传 `charge_usage=true`。

- [ ] **Step 1: 写失败的集成测试 `platform_retrieval_advanced_test.rs`（守卫：DSN + Redis + Qdrant + mock provider）**

mock axum 提供 `/embeddings`（按 model 名返回不同维度的向量）、`/v1/chat/completions`（流式返回两行改写结果）、`/rerank`（按文档文本做简单打分：含关键词的文档得高分）。断言：
1. **rerank**：org 设置 `default_retrieval_config = {"rerank_enabled": true}`；插入启用的 rerank 模型（is_default=1）；retrieve-test → `timings.rerank_ms > 0`，结果顺序与 mock rerank 分数一致（构造初始 RRF 顺序与 rerank 顺序相反的数据）。
2. **改写**：org 设置 `rewrite_enabled = true` + 默认 chat 模型；retrieve-test → mock `/embeddings` 收到的 `input` 数量 == 1 + 改写条数；`timings.rewrite_ms > 0`。
3. **改写失败退化**：mock chat 返回 500 → retrieve-test 仍 200（`rewritten == []`，只有原查询参与检索）。
4. 关闭开关（默认配置）→ mock 的 chat/rerank 计数为 0。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN=… AK_TEST_REDIS_URL=… AK_TEST_QDRANT_URL=… cargo test -p bee_admin --test platform_retrieval_advanced_test`
Expected: FAIL。

- [ ] **Step 3: 实现检索扩展与 `llm_gate` 加载函数**

- 并发执行不同模型组的检索（`futures_util::future::join_all`），保持结果合并顺序确定（按组输入顺序）。
- `Gateway` 用 `Gateway::with_options(reqwest::Client::new(), Default::default())`，并在 server 侧配置 `Limiter`（Redis 连接若可用）。

- [ ] **Step 4: 跑测试确认通过 + 旧检索测试回归**

Run: 同上 + `cargo test -p bee_admin --test platform_retrieval_test`
Expected: PASS（旧响应字段向后兼容：新增 timings 字段即可）。

- [ ] **Step 5: Commit**

```bash
git add admin/src admin/tests
git commit -m "feat: extend retrieval with multi-kb grouping, rewrite and rerank"
```

---

### Task M3-6: 用量、配额与用量统计 API

**Files:**
- Modify: `admin/src/llm_gate.rs`（`check_quota`、`record_usage`、`month_usage`）
- Create: `admin/src/api/v1/app/usage.rs`、`admin/src/api/v1/usage.rs`
- Modify: `admin/src/api/v1/app/mod.rs`、`admin/src/api/v1/mod.rs`、`admin/src/main.rs`、`admin/src/seed/menus.rs`（用量统计菜单 `/kb/usage`，权限码 `kb:usage:list`）
- Create: `admin/tests/platform_usage_test.rs`

**Interfaces:**
- Consumes: `ai_llm::TokenUsage`、`ai_store::{Org, LlmModel}`、M2-8 已建的 `usage_daily` / `usage_log` 模型与 `ai_store::usage::record_usage`（第十四轮复核：表与共享事务 helper 前移到 M2-8，保证 M2-12 worker 记账可先用表）、admin `hid`。
- Produces:
  - 表（M2-8 已建）：`usage_daily`：`id, org_id, stat_date: String("YYYY-MM-DD"), model_id: i64, kind: String, requests: i64, prompt_tokens: i64, completion_tokens: i64`，唯一键 `(org_id, stat_date, model_id, kind)`；`usage_log`：`id, org_id, user_id, model_id, kind, prompt_tokens, completion_tokens, ref_id: i64, created_at`，索引 `(org_id, created_at)`。
  - `llm_gate::check_quota(state, org: &Org) -> Result<(), ApiError>`：`monthly_token_quota <= 0` → Ok；当月 `SUM(prompt_tokens+completion_tokens)`（`usage_daily` where `org_id` 且 `stat_date` 以当月 `YYYY-MM` 开头）≥ 配额 → `ApiError::Coded { status: 429, err: "quota.exceeded", … }`。
  - `llm_gate::record_usage(state, org_id, user_id, model_id, kind: &str, usage: &TokenUsage, ref_id: i64) -> Result<(), ApiError>`：委托 `ai_store::usage::record_usage(pool, …, usage.prompt_tokens as i64, usage.completion_tokens as i64, …)`，**在同一 DB 事务内**插 `usage_log` + upsert `usage_daily`（`INSERT … ON DUPLICATE KEY UPDATE requests=requests+1, prompt_tokens=prompt_tokens+VALUES(prompt_tokens), …`），任一失败整体回滚（第十四轮复核：避免用量少计 / 半写入）。
  - `llm_gate::month_usage(state, org_id) -> Result<i64, ApiError>`（当月总 token）。
  - `GET /api/v1/app/usage?org_id=&month=YYYY-MM`（`require_member`；默认当月）：`{month, quota, used, items:[{model_id, model_name, kind, requests, prompt_tokens, completion_tokens}]}`。
  - `GET /api/v1/usage/stats?from&to&org_id&model_id`（`kb:usage:list`，日期 `YYYY-MM-DD`，缺省近 30 天）：`{list:[{stat_date, org_id, org_name, model_id, model_name, kind, requests, prompt_tokens, completion_tokens}], totals:{…}}` 分页。

- [ ] **Step 1: 写失败的集成测试 `platform_usage_test.rs`（守卫：DSN）**

用 sqlx 插入 `org`、`llm_model`、`usage_daily` 两行（不同日期/模型），然后：
1. `GET /api/v1/app/usage?org_id=…&month=YYYY-MM` 返回 `used == 两行 token 之和`、`items` 按模型分组、`quota == org.monthly_token_quota`。
2. 非成员访问 → 404；非法月份格式 → 400。
3. 超管 `GET /api/v1/usage/stats?from=…&to=…` 返回行与 `totals`；非超管无 `kb:usage:list` 的账号 → 403（用既有测试手段造一个无权限角色账号；若成本高，断言菜单种子里权限码存在且超管可读即可）。
4. `record_usage` 的 upsert 由 M3-7 的聊天测试覆盖；另测事务性（第十四轮复核）：`usage_daily` upsert 失败（如模型不存在触发外键 / 约束失败，或语句构造错误 mock）→ `usage_log` 无新增（整体回滚）。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test platform_usage_test`
Expected: FAIL。

- [ ] **Step 3: 实现两表、三个 helper 与两个接口**

- 日期用 admin 的 `util::now().date()` 格式化 `%Y-%m-%d`；月份用 `%Y-%m` 前缀 `LIKE` 或范围查询（`stat_date >= "YYYY-MM-01" AND stat_date < 下月01`）。
- 聚合查询用 `bee_orm` Pool 的 `query`（原生 SQL + 绑定参数）。

- [ ] **Step 4: 跑测试确认通过**

Run: `BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test' cargo test -p bee_admin --test platform_usage_test`
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_store admin/src admin/tests/platform_usage_test.rs
git commit -m "feat: add usage tracking, monthly quota and usage stats APIs"
```

---

### Task M3-7: 聊天会话与 SSE 问答 API

**Files:**
- Create: `crates/ai_store/src/models/chat_session.rs`、`chat_message.rs`（DDL + `reset_db`）
- Create: `admin/src/sse.rs`、`admin/src/api/v1/app/chat.rs`
- Modify: `admin/src/api/v1/app/mod.rs`、`admin/src/main.rs`、`admin/src/llm_gate.rs`（`load_chat_model` 复用 M3-5；补 `chat_total_tokens` 等）
- Modify: `admin/Cargo.toml`（确保有 `tokio-stream`、`futures-util`）
- Create: `admin/tests/platform_chat_test.rs`

**Interfaces:**
- Consumes: `retrieval::search`（M3-5）、`llm_gate::{check_quota, record_usage, load_chat_model}`、`ai_core::{prompt::*, context::Citation}`、`ai_llm::Gateway::chat_stream`。
- Produces:
  - 表：`chat_session`：`id, org_id, user_id, title, kb_ids: String(JSON 数组), created_at, updated_at`；`chat_message`：`id, session_id, org_id, user_id, role: String(user/assistant), content: String(TEXT), citations: String(JSON), model_id: i64, prompt_tokens: i32, completion_tokens: i32, status: String(done/stopped/error/streaming), created_at, updated_at`（`streaming` 为第十四轮复核：流开始即落占位行 + 节流写 partial，硬中断可由定时任务收敛）。
  - 会话仅创建者可见（其他用户即使同组织也 404）。创建时校验 `kb_ids` 都属于该 org 且启用。
  - `admin/src/sse.rs`：`pub fn sse_data(v: &impl Serialize) -> String`（`data: {json}\n\n`，保证 JSON 单行）；`pub fn sse_ping() -> &'static str`（`: ping\n\n` 注释心跳）与 `SSE_HEARTBEAT_MS: u64 = 15_000`；请求头 `content-type: text/event-stream; charset=utf-8`、`cache-control: no-cache`、`x-accel-buffering: no`。
  - `POST /api/v1/app/chat/sessions/{id}/messages {content, kb_ids?, config_override?}`（必须带 `Accept: text/event-stream`；否则 400）：
    1. 鉴权 + 会话归属 + `require_member(org)` + `check_quota` + 配置合并（org 默认 overlay `config_override`）；`kb_ids` 用请求值或会话值；**先读该会话最近 6 条已完成消息**（按 id 升序、单条截断 500 字符）作为 `history`，再保存当前用户消息（`role=user, status=done`）。
    2. `retrieval::search(state, org, &kb_ids, content, &cfg, &history)`（多轮指代消解用 `history`）。
    3. `load_chat_model(state, org)`（org.default_chat_model_id > 0 用之，否则 is_default 的启用 chat 模型，否则 400 `llm.model_not_found`）。
    4. 若检索为空且 `no_hit_mode == Strict`：直接文本 `"知识库中没有找到相关内容"`，发 `citation`（空列表）→ `delta`（该文本）→ 保存 assistant 消息（tokens=0, citations=[]）→ `done`；**不调用 chat 模型、不记用量**。
    5. 否则组装模型消息：`system = qa_system_prompt(mode)`；随后把 `history` 逐条映射为 `ChatMessage`（user / assistant），按 token 预算从最新往前保留（预算 `min(1500, cfg.max_context_tokens / 2)`，超出即停，`estimate_tokens` 估算）；最后一条 user 消息为 `build_user_prompt(&context, content)`（空 context 时 General 模式照常调用）。`params.max_tokens = Some(if model.max_output > 0 { model.max_output.min(2048) } else { 1024 })`；`gateway.chat_stream`；建流失败（非 2xx / 连接失败）→ 普通 JSON 错误（502 `llm.upstream` / 504 `llm.timeout`）。
    6. 建流成功后**先插入 assistant 占位消息**（`status='streaming'`、`seq` 已分配、`content=""`、`citations` 已定，第十四轮复核）再返回 SSE；生产者任务：先发 `citation`（citations 的 id 转 hashid），再逐块发 `delta` 并累计全文；**partial checkpoint**：每 2 秒（节流）把当前累计 `content` 与 `updated_at=NOW()` 写回占位行（`UPDATE … WHERE id=? AND status='streaming'`），进程被硬杀时已生成部分最多丢 2 秒；**截断与 finish_reason（第六轮复核）**：上游结束若带 `finish_reason`（`length` / `stop` 等）→ `done` 事件带 `finish_reason` 字段并随消息落库（`chat_message` 增可空列 `finish_reason`）；测试：mock 上游以 `finish_reason:"length"` 结束 → `done.finish_reason == "length"` 且落库；**等待与流式期间每 15s 用 `tokio::select!` + interval 发一次 `sse_ping()`**；流正常结束 → usage 缺失时用 `estimate_tokens` 估算（prompt = 各消息 content 估算之和，completion = 全文估算），**同一 DB 事务内**把占位行更新为 `status=done`、写 tokens / finish_reason 并 `record_usage`（第十四轮复核：消息与用量同提交，不同提交则重试或日志告警）→ 发 `done {message_id, usage}`；上游流中途错误 → 更新占位行为 partial（`status=error`）并发 `error` 事件、不记用量；接收端断开（`tx.send` 失败）→ 保存 partial（`status=stopped`）、不记用量、任务退出。
  - `GET /api/v1/app/chat/sessions/{id}/messages?cursor=&limit=30`：返回 `{list, next_cursor}`（按 id 升序；`next_cursor` 为更早一页的 hashid，无则 null）；消息项含 `id/role/content/citations/model_id/prompt_tokens/completion_tokens/status/created_at`。
  - **会话并发互斥（第十一轮复核）**：取会话级 Redis 锁 `{prefix}chat:lock:{session_id}`（`SET NX EX 60`，流期间每 15 秒心跳续期，与 SSE ping 同周期；进程崩溃后锁最多 60 秒自动释放；同 `Idempotency-Key` 先走 V11-M-14 重放再抢锁）；抢锁失败返回 409 `chat.session_busy` + `retry_after`；RAII guard 在流结束 / 错误 / 客户端断开时释放；`chat_message` 增 `seq`（锁内取 `MAX(seq)+1`）排序；历史只取 `status=done` 且 `seq <` 当前消息；标题生成只在首轮完成时触发一次。
  - **硬中断收敛（第十四轮复核）**：`chat::sweep_stale_streaming(state) -> Result<u64, ApiError>`，注册为 admin 定时任务 `chat_stream_sweep`（每 60 秒，M4-9 分布式锁）：`UPDATE chat_message SET status='error', updated_at=NOW() WHERE status='streaming' AND updated_at < NOW() - INTERVAL 5 MINUTE`（保留已 checkpoint 的 partial，不计用量）；覆盖 server 进程崩溃 / 被 kill 时流未走终态的情况，占位行不会永久停在 `streaming`，且历史只取 `done` 不受影响。
  - **上下文总额守卫（第十一轮复核）**：组装消息后计算 `estimate(system + context + history + user)` + 每消息框架开销（≥4 token）+ `params.max_tokens` + 安全余量（≥15% 或 256 token）；超过 `model.context_length` 时先按相关性从低到高丢弃检索片段（同步裁剪 citations），再裁剪最早历史；仍超返回 400 `llm.context_too_long`；trace 返回各部分预算与丢弃数。

- [ ] **Step 1: 写失败的集成测试 `platform_chat_test.rs`（守卫：DSN + Redis + Qdrant；mock axum 提供 `/embeddings` 与 `/v1/chat/completions` SSE）**

断言：
1. **正常问答**：注册用户 → 建 KB/文档/分块并用 QdrantIndex upsert 点 → 建会话 → POST messages（带 `Accept: text/event-stream`）→ 响应 `content-type` 含 `text/event-stream`；按 `data: ` 解析事件：出现 `citation`（≥1 条，字段 `index/doc_id/doc_title/chunk_id/snippet/heading_path`）、多个 `delta`、`done`（含 `message_id` hashid 与 `usage`）；拼接 delta 等于 mock 返回文本；`chat_message` 两行（user/assistant），assistant 的 `citations` 非空、tokens 与 mock usage 一致；`usage_log` 1 行、`usage_daily` upsert 成功。
2. **无命中严格模式**：空 KB 提问 → 事件含 `delta` 文本「知识库中没有找到相关内容」与 `done`；mock chat 请求计数为 0；用量行数不增加。
3. **配额**：`UPDATE org SET monthly_token_quota=1` 且当日 `usage_daily` 已有 1 token → 再提问返回 HTTP 429 JSON `quota.exceeded`（不是 SSE）。
4. **跨用户**：B 访问 A 的会话 GET/DELETE/发消息 → 404。
5. **客户端断流**：用 `reqwest` 流式读响应，读到第一个 `delta` 后 drop → 轮询 DB 最多 3 秒，assistant 消息存在且 `status=stopped`，无 `done` 影响。
6. **上游提前结束**：mock 发一个 delta 后直接关流（无 `[DONE]`）→ 事件序列为 `citation`、`delta`、`error`；assistant 消息 `status=error`；`usage_log` 不增加。
7. **消息分页**：造 35 条消息 → `limit=30` 返回 30 条 + `next_cursor`；用 cursor 取到剩余 5 条。
8. **多轮上下文**：同一会话先问一次（mock 返回 "上一轮回答"），再追问 → mock chat 收到的请求 `messages` 中包含上一轮 assistant 文本与用户问题；开启 rewrite_enabled 时，改写请求的 user 内容包含上一轮问题（历史参与改写）。
9. **usage 缺失兜底**：mock 流只发 delta 不发 usage 块 → `usage_log` 仍有估算的 tokens（> 0）记录，`done` 事件的 usage 非零。
10. **rerank 用量**：为该用例把 org 默认配置设为 `rerank_enabled=true` 并插入启用的 rerank 模型（mock 增加 `/rerank` 路由）→ 提问后 `usage_log` 出现 `kind='rerank'` 行（`prompt_tokens > 0`）并计入 `usage_daily`；retrieve-test 调用不产生 rerank 用量行。
11. **会话并发（第十一轮复核）**：同一会话并发两次 POST messages → 一个 200 SSE、另一个 409 `chat.session_busy`；等待第一个完成后再次发送成功，且无重复用户消息、`seq` 递增有序。
12. **上下文总额守卫（第十一轮复核）**：mock 模型 `context_length=1024` 触发上下文 / 历史裁剪，发出的请求 token 估算不超过上限且 citations 同步裁剪；将 `context_length` 设得极小 → 400 `llm.context_too_long`。
13. **流式占位与硬中断收敛（第十四轮复核）**：mock 上游延迟输出 → 流开始后查 DB 存在 assistant 占位行 `status='streaming'`；读到部分 `delta` 后检查占位行 `content` 已按 checkpoint 更新；正常结束后占位行变 `done` 且 `usage_log` 同事务存在（模拟 `record_usage` 失败 → 消息也未置 `done`）。直接造一条 `status='streaming'` 且 `updated_at=NOW()-10 MINUTE` 的行 → 调收敛函数 → 变 `status='error'`、`content` 保留、`usage_log` 不新增、历史接口不返回该行。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN=… AK_TEST_REDIS_URL=… AK_TEST_QDRANT_URL=… cargo test -p bee_admin --test platform_chat_test`
Expected: FAIL。

- [ ] **Step 3: 实现表、`sse.rs`、`chat.rs` 与路由**

- 流式响应：`axum::response::Response` + `Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx).map(Ok::<_, std::convert::Infallible>))`；生产者用 `tokio::spawn`，持有 `state.clone()`、会话/消息 id、模型信息、累积缓冲；用 `tokio::select!` 在「上游下一块 `stream.next()`」与「心跳 interval 15s（发 `sse_ping()` + 续期 `chat:lock`）」之间循环；占位行在返回 SSE 前插入（`status='streaming'`），checkpoint 写回节流 2 秒，终态更新与 `record_usage` 放同一 DB 事务。
- 停止生成：客户端断开 → Receiver 被 drop → `tx.send().await` 返回 Err → 保存 `stopped` 并退出（不要再向上游发取消信号，drop stream 即可断开连接）。
- `citations` 入库为 JSON 数组（内部 id 存数字；出参转 hashid）。

- [ ] **Step 4: 跑测试确认通过**

Run: 同上
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_store admin/Cargo.toml admin/src admin/tests/platform_chat_test.rs
git commit -m "feat: add chat sessions and SSE streaming QA API"
```

---

### Task M3-8: 总结（同步 SSE / 异步 map-reduce / 总结记录）

**Files:**
- Create: `crates/ai_store/src/models/summary_task.rs`（表 `summary_task`：`id, org_id, user_id, mode: String(doc/topic), scope: String(JSON), status: i8(0 pending/1 running/2 done/3 failed), progress: i32, result_content: String(TEXT), citations: String(JSON), model_id: i64, error: String, created_at, updated_at`；DDL + `reset_db`）
- Create: `admin/src/api/v1/app/summaries.rs`
- Modify: `crates/ai_worker/src/pipeline.rs`（`WorkerCtx::from_conf(conf: &WorkerConf) -> Result<WorkerCtx, String>`；实现 `Summarize` 分支）、`crates/ai_worker/src/main.rs`（改用 `from_conf`）
- Modify: `admin/src/api/v1/app/mod.rs`、`admin/src/main.rs`
- Create: `admin/tests/platform_summary_test.rs`

**Interfaces:**
- Consumes: `retrieval::search`、`llm_gate::{load_chat_model, check_quota, record_usage}`、`ai_core::{prompt::{summary_map_prompt, summary_reduce_prompt}, chunk::estimate_tokens}`、`ai_llm::Gateway::chat_stream`、`job_queue::enqueue_job`。
- Produces:
  - `POST /api/v1/app/summaries {org_id, mode:"doc"|"topic", doc_ids?, kb_ids?, question?}`（`require_member`；`check_quota`）：
    - `mode=doc`：`doc_ids` 非空，文档必须属于 `org_id` 且 `status=3`（否则 404 `doc.not_found` / 400 `doc.not_ready`）。估算 token = 这些文档所有 `kb_chunk.token_count` 之和。`load_chat_model`；若 `model.context_length > 0 && estimated + 1000 <= context_length` → **同步**：立即以 SSE 流式返回总结（先发 `citation`（文档级引用：index、doc_id、doc_title、chunk_id=该文档首块 id、snippet=前 200 字、heading_path=""），再 `delta`，结束时写 `summary_task(status=2, progress=100, result_content, citations, model_id)` 并 `done`；失败发 `error`）；否则 → **异步**：插 `summary_task(status=0, mode=doc, scope={doc_ids})`，`enqueue_job(Summarize, org_id, task_id, payload={"task_id":task_id}, idempotency_key="summary:{task_id}")`，返回普通 JSON `{task_id, async:true}`。
    - `mode=topic`：需要 `question` 与 `kb_ids`；同步 SSE：调 `retrieval::search`（用 org 默认检索配置）→ 若有命中用 `build_user_prompt(context, "请总结：{question}")`，无命中则让模型按问题归纳（General 风格）→ 流式输出 + 引用 → 落 `summary_task(done)`。
  - `GET /api/v1/app/summaries?org_id=&page&size`（本人可见的总结记录，含 state/progress/摘要文本截断预览）；`GET /api/v1/app/summaries/{id}`（本人；完整 `result_content` + citations）；`DELETE`；`POST /{id}/retry`（仅 `status=3`：置 `status=0, progress=0, error=""` 并重新入队）。
  - worker `Summarize`（payload `task_id`）：更新 `status=1`；读取 `scope.doc_ids` 的 chunks 按文档顺序分组（每组估算 ≤ `min(3000, context/4)` token）；逐组调 chat 模型（map，非流式收集 `chat_stream` 全量文本；每次成功调用 `record_usage`；**租约心跳（第六轮复核）**：处理期间每 60s 续期 `lock:summary:{id}` 并 `UPDATE kb_job SET updated_at=NOW() WHERE id=? AND status=1`（复用 M2-9 / M2-12 心跳封装），完成 / 失败停止心跳，重复投递拿不到锁不 ACK；每组完成更新 `progress = 10 + 80 * done / total`）；汇总各组摘要做 reduce（若超过上下文预算则多轮 reduce）；最终生成总结 + 文档级 citations；写 `summary_task(status=2, progress=100, result_content, citations, model_id, error="")`。上游 / 瞬时错误 → 返回 `JobError::Retry`（保持 `status=1`，由队列重试/死信处理）；文档数据缺失等确定性错误 → `status=3, error=…` + `JobError::Fatal`。

- [ ] **Step 1: 写失败的集成测试 `platform_summary_test.rs`（守卫：DSN + Redis + Qdrant + mock chat SSE）**

断言：
1. **同步文档总结**：mock chat 模型 `context_length=8000`；小文档（2 块）→ `POST /summaries {mode:"doc"}` 返回 `text/event-stream`，事件含 `citation`、`delta`、`done`；`summary_task` 行 `status=2`、`result_content` 非空、`citations` 非空；`usage_log` 增加。
2. **异步总结**：把 chat 模型 `context_length` 改小（如 50）→ `POST` 返回 JSON `{task_id, async:true}`；`kb_job` 有 `summarize` queued 行；用测试进程构造 `WorkerCtx::from_conf(测试配置)` 并调 `ai_worker::pipeline::handle(&ctx, &job)`；随后 `GET /summaries/{task_id}` → `status=2`、`progress=100`、`result_content` 非空；`usage_log` 有多次调用记录。
3. **异步失败可重试**：mock 返回 500 → `handle` 返回 `Err(JobError::Retry)`；把 mock 恢复后再次 `handle` → 成功；`POST /summaries/{id}/retry` 对 done 任务返回 400。
4. **主题总结**：建带内容的 KB → `POST {mode:"topic", question:"总结要点", kb_ids:[…]}` → SSE 事件含 `citation`（检索命中）与 `done`；`summary_task.mode == "topic"`。
5. **跨用户**：B 访问/删除 A 的 `summary_task` → 404；B 传 A 的 `doc_ids` → 404。
6. 非 ready 文档（status=0）参与 `mode=doc` → 400 `doc.not_ready`。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN=… AK_TEST_REDIS_URL=… AK_TEST_QDRANT_URL=… cargo test -p bee_admin --test platform_summary_test`
Expected: FAIL。

- [ ] **Step 3: 实现 `summary_task` 表、`summaries.rs`、worker `Summarize` 分支与 `from_conf`**

- worker 里收集流式输出复用一个小 helper：`async fn collect_chat(gateway, provider, model, messages, max_tokens) -> Result<(String, Option<TokenUsage>), LlmError>`（放在 `ai_worker/src/pipeline.rs` 或 `ai_llm`）。
- `WorkerCtx::from_conf` 连接 MySQL（bee_orm Pool）、Redis（ConnectionManager）、Qdrant（`QdrantIndex::new`）、对象存储（local → `LocalStore::new(conf.storage_dir)`）、`Gateway::with_options` + `Limiter`（Redis）；`ai_store::snowflake::init(conf.snowflake_worker, conf.snowflake_dc)`。
- 文档级 citation 的 `chunk_id` 取该文档 `ordinal=0` 的块 id（没有块则 0）。

- [ ] **Step 4: 跑测试确认通过**

Run: 同上
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add crates/ai_store crates/ai_worker admin/src admin/tests/platform_summary_test.rs
git commit -m "feat: add summary sync streaming, async map-reduce worker and records"
```

---

### Task M3-9: 管理后台知识库 / 文档 / 任务 / 仪表盘 API

**Files:**
- Create: `admin/src/api/v1/kb_admin.rs`、`admin/src/api/v1/kb_job.rs`
- Modify: `admin/src/api/v1/mod.rs`、`admin/src/main.rs`（挂 `/api/v1/kbs`、`/api/v1/kb-documents`、`/api/v1/kb-jobs`、`/api/v1/dashboard/kb-stats`）
- Modify: `admin/src/seed/menus.rs`（知识库管理 `/kb/kb`：`kb:kb:list/edit/test`；任务队列 `/kb/job`：`kb:job:list/retry`；数组长度 +2）
- Modify: `admin/src/api/v1/app/{kbs.rs,documents.rs,chunks.rs}`（KB `status=0` 时对平台用户表现为不存在：详情/文档/分块/检索测试一律 404）
- Create: `admin/tests/api_platform_kb_test.rs`

**Interfaces:**
- Consumes: admin `Auth`/`require`/`PagingExt`/`hid`/审计；`retrieval::search`；`ai_store::models::{KnowledgeBase, KbDocument, KbChunk, KbJob, SummaryTask, UserAccount, Org}`。
- Produces: 路由按 [development-plan.md](development-plan.md) §3.2 的 `kbs` / `kb-documents` / `kb-jobs` / `dashboard/kb-stats` 段：
  - `GET /api/v1/kbs`：分页 + `org_id` / `keyword` 筛选；每项含租户名、文档数、状态、创建时间。
  - `GET /api/v1/kbs/{id}`：KB 详情（含 `chunk_config`、`embedding_model_id` 及模型名）。
  - `PUT /api/v1/kbs/{id}/status {status}`：启停（0/1）。
  - `GET /api/v1/kbs/{id}/documents?page&size&status`；`GET /api/v1/kb-documents/{id}/chunks?page&size`；`POST retry` / `POST reindex`（复用平台侧逻辑）。
  - `POST /api/v1/kbs/{id}/retrieve-test {query, top_k?}`：用该 KB 所属 org 的默认检索配置跑 `retrieval::search`（不要求 org 成员关系，走权限码 `kb:kb:test`）。
  - `GET /api/v1/kb-jobs?page&size&status&kind`：来自 `kb_job`，每项 `{id, kind, org_id, ref_id, status, attempts, error, created_at, updated_at}`；`POST /api/v1/kb-jobs/{id}/retry`：仅 `status=3`；按 kind 重置对象（`ingest`/`reindex` → 文档 `status=0, error=""`；`summarize` → `summary_task.status=0, progress=0, error=""`；`chunk_reembed` 无需重置）→ 重置该 job 行（`status=0, attempts=0, error=""`）并重新 `XADD` 同一 `Job`（`idempotency_key` 不变）。
  - `GET /api/v1/dashboard/kb-stats`：`{tenants, app_users, kbs, documents, today_questions, tokens_today}`（`chat_message` 中今日 `role=assistant AND status=done` 计数；`tokens_today` 取 `usage_daily` 今日汇总）。

- [ ] **Step 1: 写失败的集成测试 `api_platform_kb_test.rs`（守卫：DSN + Redis）**

断言：
1. 造数据（注册用户 + 建 KB + 文档）→ 超管 `GET /api/v1/kbs?keyword=…` 返回含租户名与文档数。
2. `PUT /api/v1/kbs/{id}/status {status:0}` → 平台用户 `GET /api/v1/app/kbs/{id}` 与 retrieve-test 返回 404；管理端可正常查看；恢复 status=1 后用户恢复可见。
3. `GET /api/v1/kb-jobs?status=0` 返回 queued 任务；用 sqlx 造一条 failed 的 ingest job + 文档 `status=4` → `POST /api/v1/kb-jobs/{id}/retry` → job `status=0, attempts=0`，文档 `status=0`，Redis stream 多一条消息。
4. `POST /api/v1/kb-jobs/{id}/retry` 对非 failed job → 400；非法 id → 400。
5. `GET /api/v1/dashboard/kb-stats` 各计数与 DB 一致（插入一条 assistant 消息与一条 usage_daily 后分别 +1）；未登录 → 401。
6. 无权限码的管理员访问 `/api/v1/kb-jobs` → 403（若现有测试架子没有现成低权账号，可仅依赖种子断言 + superadmin 200，按 admin 现有测试惯例实现）。

- [ ] **Step 2: 跑测试确认失败**

Run: `BEE_ADMIN_DB_DSN=… AK_TEST_REDIS_URL=… cargo test -p bee_admin --test api_platform_kb_test`
Expected: FAIL。

- [ ] **Step 3: 实现四个管理端模块与 KB 停用语义**

- 列表/分页/审计/数据权限沿用 admin 现有写法；所有 id 入出参 hashid。
- KB 停用语义改动后跑 `platform_kb_test` / `platform_retrieval_test` 回归（默认 status=1 不受影响）。

- [ ] **Step 4: 跑测试确认通过**

Run: 同上 + 相关 platform 测试
Expected: PASS。

- [ ] **Step 5: Commit**

```bash
git add admin/src admin/tests/api_platform_kb_test.rs
git commit -m "feat: add admin KB, document, job and dashboard APIs"
```

---

### Task M3-10: React 管理后台页面（租户 / 用户 / 知识库 / 模型 / 任务 / 用量 / 仪表盘）

**Files:**
- Create: `admin/web/src/api/kb.ts`
- Create: `admin/web/src/pages/kb/{tenant,user,knowledge,model,job,usage}/index.tsx`（知识库列表点进去的文档/分块/检索测试可放 `knowledge/detail.tsx` 或抽屉组件）
- Modify: `admin/web/src/router.tsx`（或 router 目录，按现有路由注册方式）、`admin/web/src/pages/dashboard/index.tsx`（扩展 kb 统计卡片）、`admin/web/src/i18n/*`（中英词条）
- Create/Modify: `admin/web/src/api/kb.test.ts`（或沿用现有 vitest 位置）——api 层单测

**Interfaces:**
- Consumes: [development-plan.md](development-plan.md) §3.2 的管理端接口；菜单组件路径与 `seed/menus.rs` 里写的 `kb/tenant/index`、`kb/user/index`、`kb/kb/index`、`kb/model/index`、`kb/job/index`、`kb/usage/index` 一致。
- Produces: 六个页面 + 知识库详情（文档/分块查看、重试/重建索引、检索测试对话框）；按钮显隐按权限码（复用现有权限 hook）；模型页 api_key 输入框只写不回显（编辑时占位「不修改则留空」）。

- [ ] **Step 1: 写 api 层单测**

`kb.test.ts`：mock fetch/axios 封装，验证 `listTenants` 把参数拼成 `?page&size&keyword`、`retryKbJob` 调用 `POST /api/v1/kb-jobs/{id}/retry`、id 原样透传 hashid 字符串。

- [ ] **Step 2: 实现 api 与页面并注册路由**

- 页面结构对齐现有 `admin/web/src/pages/system/*`：AntD Table + 筛选表单 + 分页 + 操作按钮 + `t()` 文案；`Model` 页用 Tabs 或两块卡片（供应商 / 模型）。
- 知识库详情的检索测试：输入 query + top_k，展示结果表格（分数、文档标题、片段、heading）与 timings。
- 管理后台防呆（第十五轮复核）：危险操作确认框显示目标名称 + hashid（不只显示短 id）；重置用户密码弹窗要求输入目标用户名、两次输入新密码并提示「该用户所有会话将失效」；租户配额输入带单位（tokens/月）与当前已用值，低于已用值时二次确认，负数前端拦截；模型停用 / 删除显示引用 KB / 组织数量；所有提交按钮请求中禁用；表单有未保存修改时路由离开弹确认；确认框默认焦点在「取消」、危险按钮红色；API key 等密钥输入只写不回显、默认掩码。

- [ ] **Step 3: 构建与测试**

Run: `cd admin/web && npm run build`（按仓库实际包管理器与 lockfile 执行：lockfile 是 pnpm-lock 则用 pnpm）
Expected: 构建成功（含 tsc 类型检查）；若存在 `npm test`/`vitest` 脚本一并运行通过。

- [ ] **Step 4: Commit**

```bash
git add admin/web
git commit -m "feat(admin-web): add KB management pages for tenants, models, jobs and usage"
```

---

### Task M3-11: Flutter 聊天、引用、总结、组织设置与用量

**Files:**
- Create: `app/lib/core/sse_client.dart`
- Create: `app/lib/features/chat/{chat_repository.dart,chat_page.dart,sessions_page.dart,citation_sheet.dart}`
- Create: `app/lib/features/summary/{summary_repository.dart,summary_page.dart,summary_detail_page.dart}`
- Create: `app/lib/features/me/{org_settings_page.dart,members_page.dart,usage_page.dart}`
- Modify: `app/lib/core/router.dart`、`app/lib/features/home/home_page.dart`
- Create: `app/test/sse_client_test.dart`、`app/test/chat_page_test.dart`、`app/test/summary_page_test.dart`

**Interfaces:**
- Consumes: `/api/v1/app/chat/*`、`/api/v1/app/summaries*`、`/api/v1/app/orgs/{id}/*`、`/api/v1/app/models`、`/api/v1/app/usage`（[development-plan.md](development-plan.md) §3.1）。
- Produces:
  - `SseClient`：基于 `dio` 的 `ResponseType.stream`，按行缓冲解析 `data: {json}`，产出密封类事件 `SseEvent.delta / citation / done / error`；**忽略以 `:` 开头的注释行（服务端 15s 心跳 `: ping`）与空行**；支持 `cancel()`（关闭订阅 + `CancelToken`）。
  - 聊天页：会话列表 + 新建会话（选知识库多选）；消息流式渲染（`flutter_markdown`，**禁用 HTML 渲染**；链接仅允许 `http/https` 且外部打开前弹出确认，拒绝 `javascript:` / `file:` 等协议）；引用卡片 `[n]` 点击打开 `citation_sheet` 显示片段原文与 heading；「停止」按钮调 `SseClient.cancel()`；历史消息分页加载（cursor）。
  - 总结页：选文档（或输入问题 + 选知识库做主题总结）；发起后按响应 `content-type` 区分——`text/event-stream` 走 `SseClient` 流式展示；JSON 拿 `task_id` 后轮询 `GET /summaries/{id}`（每 1.5 秒，终态停止）显示进度条；总结记录列表 + 详情 + 重试/删除。
  - 我的：组织设置（默认问答模型选择来自 `/api/v1/app/models`、检索参数编辑：top_k / rerank 开关 / 改写开关 / 无命中模式）、成员与邀请码管理（owner/admin 可操作）、用量页（本月 quota/used + 分模型明细）。
  - 客户端防呆（第十五轮复核）：流式回答中禁用发送按钮（需先点停止）；切换会话、切换组织或返回前若有流式生成 / 未保存设置弹确认；聊天输入按会话保留草稿并在返回时恢复；切换组织时清空路由栈、会话列表与本地缓存，避免在 A 组织页面误操作 B 组织资源；组织设置 / 提示词等表单脏检查，未保存离开确认、保存中禁用；删除会话 / 总结确认框显示标题；所有提交失败保留输入并显示错误；改密表单两次输入一致校验与 Caps Lock 提示。

- [ ] **Step 1: 写失败的单元测试**

- `sse_client_test.dart`：把 SSE 字节流按任意切分（跨 `data: ` 与 JSON 中间断行）喂入解析器 → 依次产出 delta/citation/done 事件，且 `\n\n` 分帧正确。
- `chat_page_test.dart`：fake repository 产出 delta→delta→citation→done → 页面显示拼接文本、引用 chip、输入框恢复可用；点停止调用 cancel；流式过程中发送按钮禁用；切换会话前有未发送草稿 / 生成中触发确认；保存设置未改动时按钮禁用。
- `summary_page_test.dart`：fake repository 先返回 `{task_id, async:true}` 再轮询两次 pending 后 done → 页面显示进度并最终展示结果。

- [ ] **Step 2: 运行确认失败**

Run: `cd app && flutter test test/sse_client_test.dart test/chat_page_test.dart test/summary_page_test.dart`
Expected: FAIL。

- [ ] **Step 3: 实现 SSE 客户端与页面**

- SSE 请求必须带 `Accept: text/event-stream`（后端缺该头返回 400）。
- 所有 id 参数用后端返回的 hashid 字符串原样传递。
- 组织设置保存用 `PUT /api/v1/app/orgs/{org_id}/settings`。

- [ ] **Step 4: 验证**

Run: `cd app && flutter analyze && flutter test`
Expected: 0 issues / All tests passed。

- [ ] **Step 5: Commit**

```bash
git add app
git commit -m "feat(app): add chat streaming, citations, summaries and org settings"
```

---

### Task M3-12: M3 回归——跨租户矩阵、配额、上游失败与取消

**Files:**
- Create: `admin/tests/platform_m3_regression_test.rs`
- Modify: 如有缺陷按测试暴露修复（不新增功能）

**Interfaces:**
- Consumes: M3 全部接口。
- Produces: M3 回归用例（Review Focus 1、4 收口）；无新生产代码（除非修复）。

- [ ] **Step 1: 写回归测试 `platform_m3_regression_test.rs`（守卫：DSN + Redis + Qdrant + mock provider）**

1. **跨租户矩阵**：用户 A（org1，拥有 KB/文档/会话/总结/用量）与用户 B（org2）——B 对 A 的 `kb_id / doc_id / chunk_id / session_id / summary_id` 分别调用详情 / 修改 / 删除 / 检索测试 / 发消息 / 获取总结 → 全部 404；非法 hashid → 400。
2. **上游超时**：mock chat 路由延迟 > Gateway 超时（测试配置 `[rag]` 不控制网关；在 mock 侧 sleep 并在测试里用短超时的 provider config？Gateway 超时默认 60s，测试无法等待——改为 mock 返回 504/连接重置，断言 `llm.upstream`/`llm.timeout` 映射与不计用量；真正超时逻辑由 M3-2 的单元测试覆盖）。
3. **配额超限**：设配额 1、插入用量 → 聊天/总结都被 429 `quota.exceeded` 拒绝，且 `chat_message`/`summary_task` 不新增。
4. **取消后重问**：断流保存 `stopped` 后再次提问同一会话 → 正常完成，历史消息顺序与数量正确。
5. **总结重试**：异步失败后 `POST /summaries/{id}/retry` → 重新入队且再次 `handle` 成功后 `status=2`。

- [ ] **Step 2: 运行全量验证**

```bash
export BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test'
export AK_TEST_REDIS_URL='redis://127.0.0.1:6379/15'
export AK_TEST_QDRANT_URL='http://127.0.0.1:6333'
cargo test --workspace
cargo test -p bee_admin            # 既有 admin 测试保持全绿
cd app && flutter analyze && flutter test
```

Expected: 全部 PASS。

- [ ] **Step 3: Commit**

```bash
git add admin/tests admin/src
git commit -m "test: add M3 cross-tenant, quota, upstream failure and cancel regressions"
```
