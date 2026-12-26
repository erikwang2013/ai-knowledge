# ai-knowledge v1 开发规划（Implementation Plan · 总纲）

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 交付一个可 docker 部署的开源 AI 知识库平台 v1——登录注册、上传/提交知识、AI 带引用问答与总结——面向个人与企业组织，基于 bee-rust-admin 扩展管理后台、Flutter 客户端，并聚合 Dify / FastGPT / RAGFlow 最优功能与实现方式。

**Architecture:** Rust 模块化单体：`admin`（`bee_admin` 二进制，多副本无状态）承担管理后台 API 与平台用户 API（前缀 `/api/v1/app/`）；`ai_worker` 二进制（多副本）消费 Redis Streams 做解析 → 分块 → 嵌入 → Qdrant 索引与长文总结；`ai_core`（解析/分块/稀疏/RRF/上下文）、`ai_llm`（模型网关）、`ai_index`（Qdrant + 对象存储）、`ai_store`（平台数据模型与建表 DDL，admin 与 worker 共用）为共享库；数据层 MySQL 8.4（真源）+ Redis 7（队列/缓存/验证码/限流/计数）+ Qdrant（dense+sparse）+ 对象存储（本地卷 / S3）；React 管理后台与 Flutter 客户端。

**Tech Stack:** Rust 2024 · bee_rust 1.6.2（axum 0.8）· bee_orm（MySQL）· bee_config（INI）· bee_logs（tracing）· Redis 7（`redis` crate + Streams）· Qdrant REST · snowflake-id-rust · hashids-rust · aetherupload-rust · poster-rust · security-rust 4.x · jwt-rust · encryptable-rust · apidoc-rust · reqwest（rustls）· jieba-rs · pdf-extract · calamine · zip + quick-xml · scraper + html2text · Flutter 3.x（Riverpod / go_router / dio / flutter_secure_storage / flutter_markdown / file_picker / crypto）· React 19 + Ant Design 6（bee-rust-admin 前端）· Docker / docker compose / nginx。

**Spec:** `docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md`

**聚合依据：** `plan/feature-aggregation.md`（三家最优功能与实现方式聚合）· `plan/feature-inventory.md`（市场功能盘点）

## Global Constraints

- 服务端 Rust edition 2024；Web 层用 `bee_rust 1.6.2`（axum 0.8）；ORM 用 `bee_orm`；MySQL 8.4。
- 依赖写 **crates.io 版本**，不写 `path = "../..."` 指向外部仓库；仅 workspace 内部 crate（`ai_core` / `ai_llm` / `ai_index` / `ai_store` / `ai_worker`）用 path。
- 优先使用 erikwang2013 的 crate：`bee_rust`、`bee_router`、`bee_orm`、`bee_config`、`bee_logs`、`bee_cache`、`bee_kv`、`snowflake-id-rust`、`hashids-rust`、`aetherupload-rust`、`poster-rust`、`security-rust`（4.x，与 bee_router 对齐）、`jwt-rust`、`encryptable-rust`、`encryption-rust`、`apidoc-rust`。
- 库内主键一律 i64 雪花（`state.next_id()` / `snowflake::Shared`）；**出入 JSON 的 id 一律 hashids 短串**（复用 `admin/src/hid.rs` 的 `enc/dec/ser_id/de_id`）；非法短串 → 400。
- 响应统一 `{code, msg, data}` 信封；错误带稳定业务错误码 `err`（+ 参数 `args`）；新错误码用 `domain.snake_case`（见 §4）。
- 平台用户与管理后台管理员是**两套身份、两套 JWT**，互不通用；平台用户 API 前缀 `/api/v1/app/`，管理后台 API 前缀 `/api/v1/`。
- 所有知识相关表带 `org_id`，所有查询强制按 org 过滤；Qdrant 检索带 `org_id / kb_id / enabled` payload 过滤；跨租户访问必须拒绝（404/403）。
- 不改动 bee-rust-admin 既有行为契约（登录、权限码、数据权限、审计、附件、导出、任务等既有测试保持全绿）。
- 新表用 bee_orm 模型 + `seed/schema.rs` 裸 DDL 建唯一键与索引；启动只建表 / 加列，不删列改类型。
- 新菜单与按钮权限码经 `seed/menus.rs` 幂等补齐（按权限码查缺补漏）。
- Redis 是多副本共享状态的唯一载体：任务队列（Streams）、验证码存储、Throttle 限流存储、供应商令牌桶、嵌入缓存、配额计数。
- 解析与分块用纯 Rust；v1 不引入 Python 运行时、不做 OCR。
- Flutter 3.x，Android / iOS 为主；令牌存 flutter_secure_storage；Markdown 回答安全渲染。
- 开源许可 Apache-2.0；沿用 bee-rust-admin 的视觉资产时保留 `ASSETS-LICENSE.md` 声明。
- 项目宠物「明眸」图集以 `assets/pet/`（zh / en，含 `assets/favicon.svg`）为项目自用副本；静态站点 `site/assets/img/` 另存一套自用副本，两者互不引用。管理后台与 Flutter 需要宠物素材时从 `assets/pet/` 取用或复制到各自资源目录，不引用 `site/` 路径。
- 集成测试沿用 admin 的 `tests/common` 模式（起真实进程 + 真库，`BEE_ADMIN_DB_DSN` 不指向 `*_test` 库直接拒绝，未设置则跳过）；平台测试新增 `AK_TEST_REDIS_URL` / `AK_TEST_QDRANT_URL` 守卫，未设置则跳过。
- 每个任务结束提交一次 commit（`feat:` / `fix:` / `test:` / `chore:` 前缀）。

## Review Focus

以下 5 类输入/失败模式在 spec 中隐含但没有单独测试章节，最可能咬到真实用户；每条都要在下列对应任务的测试里钉住：

1. **跨租户越权**：请求里出现其他组织的 `org_id / kb_id / doc_id / chunk_id / session_id / summary_id / model_id` 时必须 404/403 且不泄露存在性（M1-9、M2-10、M2-13、M3-6、M3-7、M3-8、M3-12）。
2. **验证码 / 限流跨进程失效**：验证码必须一次性、存 Redis（重启/多实例仍有效），限流存储走 Redis；失败请求不计入验证码错误计数；未登录请求也受限流与安全扫描（M1-4、M4-1）。
3. **不可解析 / 不可信输入**：扫描件 PDF、损坏 zip/xlsx/pdf、空文档、超大文件、恶意 URL（私网 / 重定向 / DNS 复查）、非 UTF-8 乱码文本；必须失败为 `failed` + 可读原因，不产生半截分块 / 重复任务（M2-2/3/4、M2-11、M2-12）。
4. **上游模型与 SSE 断流**：上游超时 / 限流 / 断流、客户端中途断开 / 停止生成；必须释放并发许可、落库消息状态、按实际用量记账（失败不计），worker 不被单个坏任务卡死（M3-1、M3-2、M3-7、M3-8）。
5. **幂等与重试**：同一文档重复入队、任务重试、分块编辑后重嵌入、重建索引、相同内容同 KB 重复上传 / 跨 KB 上传；不得产生重复 chunk / 向量，不得丢旧索引（M2-10、M2-12、M2-13）。
6. **防呆（误操作保护）**：破坏性操作先预览影响再确认、危险按钮默认取消（KB 改配置 / 重建索引需 `confirm_reindex`、删库需 `confirm_name`）；配置交叉校验（启动 / KB `chunk_config` / 模型字段）；被引用模型不可停用 / 改 kind / 改 dimension（`llm.model_in_use`），有模型的供应商不可删（`llm.provider_in_use`）；分块编辑带 `expected_content_hash` 防并发覆盖（`chunk.version_conflict`）；表单防重复提交、未保存保护、上传预检；批量 / 导入 / 回收站与运维危险命令的 dry-run / 二次确认；管理后台与 Flutter 确认框显示目标名称、危险操作默认焦点取消（M1-5、M1-6、M1-7、M2-10、M2-13、M2-14、M2-15、M3-3、M3-10、M3-11、M4-3、M4-4、M4-5、M4-7，v1.1 见 V11-K-07 / L-13 / M-19 / N-07）。

---

## 1. 里程碑与任务索引

> 功能按模块深拆（含 [gap-review.md](gap-review.md) 的全部建议与 v1.1 / v2 扩展）见 [modules.md](modules.md)；建议 → 任务映射见 [traceability.md](traceability.md)；可选规模组件（ES / ClickHouse / 消息中间件）评估见 [scale-infrastructure.md](scale-infrastructure.md)；v1.1 / v2 任务清单见 [tasks.md](tasks.md) 后半部分。

| 里程碑 | 计划文件 | 任务 | 完成标准 |
|---|---|---|---|
| M1 骨架与账号 | [tasks-m1-foundation.md](tasks-m1-foundation.md) | M1-1 … M1-9 | workspace 可编译；compose 起 MySQL/Redis/Qdrant；注册登录、组织/邀请码、管理后台租户/用户 API、Flutter 登录壳可演示 |
| M2 知识提交与入库 | [tasks-m2-ingest.md](tasks-m2-ingest.md) | M2-1 … M2-15 | 文件 / URL / QA / 笔记可提交；worker 异步入库到 Qdrant；分块管理与检索测试可用；Flutter 知识库页可用 |
| M3 问答与总结 | [tasks-m3-qa-summary.md](tasks-m3-qa-summary.md) | M3-1 … M3-12 | 混合检索 + rerank + SSE 带引用问答；同步/异步总结；模型管理、用量配额、管理后台页面、Flutter 聊天与总结 |
| M4 上线打磨 | [tasks-m4-release.md](tasks-m4-release.md) | M4-1 … M4-14 | 安全/限流收尾（含输入长度上限、DNS 重绑定防护）；就绪探针与指标；单机 + 分布式 compose；定时任务分布式互斥；apidoc/部署文档；压测基线；CI 流水线；RAG 质量评测基线；数据库连接池 / 超时 / 死锁重试；E2E 关键路径回归；发布自动化；Beta 试点与反馈闭环；v1.4.0（v1 GA）发布检查 |
| v1.1 第一批迭代 | [modules.md](modules.md)（A–N 各模块 v1.1 表） | V11-*（144 个，清单见 [tasks.md](tasks.md)） | 账号与组织增强（转让 / 解散 / 成员批量导入 / 设备 / 注销）、批量导入导出与回收站、父子分块 / 标签 / 页码、会话搜索与长对话压缩、文档范围问答与引用校验、检索去重与多样性、建议问题 / 提示词 / 反馈 / 分享海报、对外 API + API Key + OpenAI 兼容（含文档写入）、邮件通知体系、模型发现 / 健康检查 / 预设 / 兼容扩展、可选规模组件（ES/OpenSearch 全文检索、ClickHouse 分析、NATS 事件总线）、可观测 / 告警 / 备份 / k8s / 优雅停机 / Mock Provider、安全与合规、防呆交互 / 敏感操作二次验证 / 配置自检等 |
| v2 路线图 | [modules.md](modules.md)（A–N 各模块 v2 表） | V2-*（67 个，清单见 [tasks.md](tasks.md)） | 连接器与爬取、第三方知识库迁移、邮箱入库、文档在线预览、组织部门 / 用户组 / 高危操作审批流、OCR / 模板分块 / 图片音视频 / GraphRAG、Agentic 检索 / 自动路由、工作流 / Agent / 临时文件问答、多模型对比、MCP / IM 渠道、SSO / 文档 ACL / 评测、IP 访问控制 / 病毒扫描 / PII 脱敏、多区域 / 多向量库等 |

任务总清单（ID、依赖、验收）见 [tasks.md](tasks.md)。

## 2. 仓库与文件结构（实施落点）

```
ai-knowledge/
├── Cargo.toml                      # workspace: admin, crates/*
├── admin/                          # 复制自 bee-rust-admin（去 target/uploads），改 path 依赖为版本依赖
│   ├── Cargo.toml
│   ├── conf/app.conf.example       # 新增 [redis] [qdrant] [storage] [queue] [rag] [app_auth]
│   ├── conf/app.conf.test          # 测试配置（新增段落；[app_auth] captcha = false）
│   ├── src/
│   │   ├── main.rs                 # 挂 /api/v1/app ns、初始化 redis/storage/队列
│   │   ├── config.rs               # 新增配置段解析
│   │   ├── state.rs                # AppState 增加 redis（懒连接）/ storage / 队列
│   │   ├── app_auth.rs             # 平台用户 JWT 提取器 AppAuth（独立于 admin Auth）
│   │   ├── redis_ext.rs            # Redis ConnectionManager、RedisThrottleStore
│   │   ├── job_queue.rs            # kb_job 记录 + 入队（ai_worker::queue）
│   │   ├── llm_gate.rs             # provider/model 解析、api_key 解密、调用 ai_llm、用量记账、配额
│   │   ├── retrieval.rs            # 检索编排：多 KB 分组、混合检索、RRF、rerank、改写、上下文
│   │   ├── api/v1/app/                # 平台用户 API（auth / orgs / kbs / documents / upload / chunks / chat / summaries / usage）
│   │   ├── api/v1/                 # 新增管理后台模块（tenant / app_user / kb_admin / llm / kb_job / usage）
│   │   ├── seed/schema.rs          # 调用 ai_store::schema 的新表 DDL + 既有 DDL
│   │   └── seed/menus.rs           # 新菜单 + 权限码
│   ├── web/                        # React 管理后台（新增 pages/kb/* 与 api）
│   └── tests/                      # 新增 platform_*_test.rs；扩展 common/mod.rs（redis/qdrant helpers）
├── crates/
│   ├── ai_store/src/               # 平台数据模型（bee_orm Model）+ schema.rs（新表 DDL）+ snowflake 发号
│   ├── ai_core/src/                # lib.rs, parse/（text/html/office/pdf）, chunk.rs, sparse.rs, fusion.rs,
│   │                               #   retrieval.rs（RetrievalConfig）, context.rs, prompt.rs
│   ├── ai_llm/src/                 # lib.rs, types.rs, error.rs, openai.rs, anthropic.rs,
│   │                               #   gateway.rs, limiter.rs
│   ├── ai_index/src/               # lib.rs, storage.rs（local/s3 trait）, qdrant.rs（REST）
│   └── ai_worker/src/              # lib.rs, queue.rs, conf.rs, pipeline.rs, main.rs（消费循环）
├── app/                            # Flutter：lib/core、lib/features/{auth,org,kb,chat,summary,me}
├── deploy/                         # docker-compose.yml、docker-compose.distributed.yml、Dockerfile、nginx.conf、compose-up.sh
├── scripts/loadtest/               # 压测脚本（M4）
├── docs/ · plan/ · README.md · LICENSE · ASSETS-LICENSE.md
```

## 3. 跨任务契约（所有任务必须一致）

### 3.1 平台用户 API（前缀 `/api/v1/app`，`AppAuth` 提取器）

```
GET  /api/v1/app/captcha/new
POST /api/v1/app/auth/register        {username, password, captcha_id, captcha}
POST /api/v1/app/auth/login           {username, password, captcha_id, captcha}
POST /api/v1/app/auth/logout
GET  /api/v1/app/me                   → {user, orgs:[{id,name,kind,role}], default_org_id}
PUT  /api/v1/app/me                   {nickname}
PUT  /api/v1/app/me/password          {old_password, new_password}

GET  /api/v1/app/orgs
POST /api/v1/app/orgs                 {name}                       → 创建企业组织（kind=enterprise）
POST /api/v1/app/orgs/join            {code}
GET  /api/v1/app/orgs/{org_id}/invites
POST /api/v1/app/orgs/{org_id}/invites        {role, expires_in_hours?}
DELETE /api/v1/app/orgs/{org_id}/invites/{invite_id}
GET  /api/v1/app/orgs/{org_id}/members
PUT  /api/v1/app/orgs/{org_id}/members/{user_id}   {role}
DELETE /api/v1/app/orgs/{org_id}/members/{user_id}
GET  /api/v1/app/orgs/{org_id}/settings
PUT  /api/v1/app/orgs/{org_id}/settings     {default_chat_model_id?, default_retrieval_config?}

GET  /api/v1/app/models?org_id=             → 已启用的 chat / embedding / rerank 模型（供建库与设置）
GET  /api/v1/app/usage?org_id=&month=YYYY-MM

GET  /api/v1/app/kbs?org_id=
POST /api/v1/app/kbs                  {org_id, name, description?, embedding_model_id, chunk_config}
GET  /api/v1/app/kbs/{kb_id}
PUT  /api/v1/app/kbs/{kb_id}          {name?, description?}
PUT  /api/v1/app/kbs/{kb_id}/config   {embedding_model_id?, chunk_config?, confirm_reindex?}   （变更触发重建时需 confirm_reindex=true，否则 409 kb.reindex_confirm_required）
DELETE /api/v1/app/kbs/{kb_id}        （body 需 {confirm_name} 与 KB 名称一致）
POST /api/v1/app/kbs/{kb_id}/reindex
POST /api/v1/app/kbs/{kb_id}/retrieve-test   {query, top_k?, config_override?}

GET  /api/v1/app/kbs/{kb_id}/documents?page&size&status
POST /api/v1/app/kbs/{kb_id}/documents       {source_type:"qa", question, answer}
                                          | {source_type:"note", title?, content}
                                          | {source_type:"url", url}
                                          | {source_type:"file", upload:{resource_key, filename, mime, size}}
POST /api/v1/app/kb-upload/preprocess        （aetherupload；表单带 kb_id、filename、size）
POST /api/v1/app/kb-upload/chunk             （aetherupload）
GET  /api/v1/app/documents/{doc_id}
DELETE /api/v1/app/documents/{doc_id}
POST /api/v1/app/documents/{doc_id}/retry
POST /api/v1/app/documents/{doc_id}/reindex
GET  /api/v1/app/documents/{doc_id}/chunks?page&size
POST /api/v1/app/documents/{doc_id}/chunks   {content, heading_path?}
PUT  /api/v1/app/chunks/{chunk_id}           {content, expected_content_hash}
PUT  /api/v1/app/chunks/{chunk_id}/enabled   {enabled}
DELETE /api/v1/app/chunks/{chunk_id}

GET  /api/v1/app/chat/sessions?org_id=
POST /api/v1/app/chat/sessions        {org_id, kb_ids, title?}
GET  /api/v1/app/chat/sessions/{session_id}
PUT  /api/v1/app/chat/sessions/{session_id}   {title}
DELETE /api/v1/app/chat/sessions/{session_id}
GET  /api/v1/app/chat/sessions/{session_id}/messages?cursor=&limit=30
POST /api/v1/app/chat/sessions/{session_id}/messages   （SSE）{content, kb_ids?, config_override?}

POST /api/v1/app/summaries            {org_id, mode:"doc"|"topic", doc_ids?, kb_ids?, question?}
GET  /api/v1/app/summaries?org_id=&page&size
GET  /api/v1/app/summaries/{task_id}
POST /api/v1/app/summaries/{task_id}/retry
DELETE /api/v1/app/summaries/{task_id}
```

- `PUT /api/v1/app/kbs/{kb_id}/config`（owner/admin）：`embedding_model_id` 必须是启用的 embedding 模型；任一字段有变化 → 若换嵌入模型先按**旧模型 collection** 删除该 KB 的全部点，更新 KB 行，所有 `ready` 文档 `version+1, status=0` 并入队 `Reindex`（幂等键 `doc:{id}:v{version}`）。`POST /kbs/{kb_id}/reindex` 对全部 `ready` 文档做同样的版本 +1 与入队。**防呆**：触发重建时请求体需带 `confirm_reindex: true`，否则 409 `kb.reindex_confirm_required` 并返回影响预览 `data:{ready_docs,total_chunks,embedding_model_changed,chunk_config_changed}`；`chunk_config` 非法 → 400 `kb.invalid_chunk_config`；`DELETE /api/v1/app/kbs/{kb_id}` 需请求体 `{confirm_name}` 与 KB 名称一致（否则 400 `kb.confirm_mismatch`）；`GET /documents/{doc_id}/chunks` 返回 `content_hash`，`PUT /chunks/{chunk_id}` 需带 `expected_content_hash`（不一致 409 `chunk.version_conflict`），内容为空 400、内容未变 200 no-op。
- `GET /api/v1/app/captcha/new` → `{enabled:false}`（验证码关闭时）或 `{enabled:true, captcha_id, image}`（image 为 data URL，结构同 admin 现有 `/api/v1/captcha/new`）。
- 上传二段路由（aetherupload 内核）：`POST /api/v1/app/kb-upload/preprocess`（表单带 `kb_id`、`filename`、`size`）→ `POST /api/v1/app/kb-upload/chunk`；上传完成后调用 `POST /api/v1/app/kbs/{kb_id}/documents`（`source_type:"file"`）登记文档并入队。
- 同步总结（`mode=doc` 且能放进上下文，或 `mode=topic`）直接返回 `text/event-stream`（事件同上）；异步总结返回普通 JSON 信封 `{task_id, async:true}`，客户端据 `Content-Type` 与 `async` 区分。

### 3.2 管理后台新增 API（前缀 `/api/v1`，沿用 admin `Auth` + `require(权限码)`）

```
GET  /api/v1/tenants?page&size&keyword                  kb:tenant:list
GET  /api/v1/tenants/{id}                               kb:tenant:list
PUT  /api/v1/tenants/{id}/status      {status}          kb:tenant:edit
PUT  /api/v1/tenants/{id}/quota       {monthly_token_quota}  kb:tenant:edit
GET  /api/v1/app-users?page&size&keyword                kb:user:list
PUT  /api/v1/app-users/{id}/status    {status}          kb:user:edit
PUT  /api/v1/app-users/{id}/password  {new_password, confirm_username}    kb:user:edit   （管理员重置；须确认目标用户名，token_version+1，写审计）
GET  /api/v1/kbs?page&size&org_id&keyword               kb:kb:list
GET  /api/v1/kbs/{id}                                   kb:kb:list
PUT  /api/v1/kbs/{id}/status          {status}          kb:kb:edit
GET  /api/v1/kbs/{id}/documents?page&size&status        kb:kb:list
GET  /api/v1/kb-documents/{id}/chunks?page&size         kb:kb:list
POST /api/v1/kb-documents/{id}/retry                    kb:kb:edit
POST /api/v1/kb-documents/{id}/reindex                  kb:kb:edit
POST /api/v1/kbs/{id}/retrieve-test   {query, top_k?}   kb:kb:test
GET  /api/v1/llm-providers                              kb:model:list
POST /api/v1/llm-providers            {name, kind, base_url, api_key, enabled?}  kb:model:add
PUT  /api/v1/llm-providers/{id}       （api_key 省略=不改） kb:model:edit
DELETE /api/v1/llm-providers/{id}                       kb:model:remove
POST /api/v1/llm-providers/{id}/test  {model?}          kb:model:test
GET  /api/v1/llm-models                                  kb:model:list
POST /api/v1/llm-models               {provider_id, model_name, kind, dimension?, context_length?, max_output?, is_default?, enabled?}  kb:model:add
PUT  /api/v1/llm-models/{id}                            kb:model:edit
DELETE /api/v1/llm-models/{id}                          kb:model:remove
GET  /api/v1/kb-jobs?page&size&status&kind              kb:job:list
POST /api/v1/kb-jobs/{id}/retry                          kb:job:retry
GET  /api/v1/usage/stats?from&to&org_id&model_id        kb:usage:list
GET  /api/v1/dashboard/kb-stats                         登录即可（与 dashboard/stats 同口径）
```

所有新增管理接口返回统一信封、使用 admin 的权限码 / 审计 / 数据权限；入参出参 id 为 hashids 短串。高危操作防呆（第十五轮复核）：重置密码必须带与目标用户名一致的 `confirm_username`；`PUT /tenants/{id}/quota` 拒绝负数（`0` = 不限）；`status` 仅 0/1；被 KB 或组织默认模型引用的模型不可停用 / 改 `kind` / 改 `dimension`（409 `llm.model_in_use`）；有模型的供应商不可删（409 `llm.provider_in_use`）。

另加免登录就绪探针 `GET /api/v1/ready`（M4-2）：MySQL `SELECT 1`、Redis `PING`、Qdrant `GET /collections`（各 1s 超时）全部通过 200 `{ok:true, checks:{…}}`，否则 503 返回失败依赖名（不含密钥）。

### 3.3 配置新增段（`conf/app.conf.example` / `conf/app.conf.test`）

```ini
[redis]
url = redis://127.0.0.1:6379/0
key_prefix = ak:

[qdrant]
url = http://127.0.0.1:6333

[storage]
# local | s3
driver = local
dir = uploads/kb
# S3 驱动：对接自研 oss（S3 兼容，https://github.com/erikwang2013/oss）
# endpoint（如 http://oss:9000）/ bucket / access_key / secret_key / region

[queue]
stream = kb:jobs
group = kb-workers
max_retries = 3
# 每个 worker 进程并发处理的任务数
worker_concurrency = 2
# 长任务租约心跳间隔（秒）与 pending 回收阈值（毫秒，必须大于心跳间隔）
heartbeat_secs = 60
reclaim_idle_ms = 900000
# 每个组织同时在途（running）的任务上限，0 = 不限
max_inflight_per_org = 2
# 失败重试指数退避（秒，逗号分隔；第七轮复核）
retry_backoff_secs = 5,30,120
# 队列定期安全裁剪（第十三轮复核）：早于安全窗口（默认 24h）且非 pending 的消息才裁
stream_trim_secs = 86400

[rag]
# 新建组织的 default_retrieval_config 初始值
top_k = 6
score_threshold = 0.0
rrf_k = 60
vector_weight = 1.0
sparse_weight = 1.0
# 召回排序参数（第九轮复核，V11-E-08）
recall_k = 50
rerank_top_n = 20
rerank_score_threshold = 0.0
rerank_timeout_ms = 5000
# rerank 输入约束（第十二轮复核，V11-E-08）
rerank_max_doc_tokens = 512
rerank_max_batch = 20
hyde_enabled = false
multi_query_max = 3
# SSE 并发与生命周期上限（第十一轮复核，V11-I-01）
max_streams_per_user = 3
max_streams_per_org = 20
stream_max_duration_secs = 300
# 回答后追问建议（第十二轮复核，V11-F-04）
followup_enabled = false
rerank_enabled = false
rewrite_enabled = false
max_context_tokens = 6000
no_hit_mode = strict
# 新建知识库 chunk_config 初始值
chunk_target_tokens = 500
chunk_overlap_tokens = 50
chunk_min_tokens = 100
chunk_max_tokens = 1000
# 解析资源边界（第六轮复核）
parse_timeout_secs = 120
pdf_max_pages = 2000
# 单文档上限（第五轮复核）：分块数 / 估算 token 数
max_chunks_per_doc = 2000
max_doc_tokens = 2000000
# Qdrant 检索超时（毫秒，超时触发降级 / 熔断；第七轮复核）
qdrant_timeout_ms = 1500
# 仅测试用：允许抓取回环地址（SSRF 集成测试用，生产保持 false）
allow_loopback_fetch = false

[llm]
# 供应商 base_url SSRF 校验（第十一轮复核，V11-H-01）：默认拒绝回环 / 私网 / 链路本地；
# 自建 Ollama / 内网网关时显式开启
allow_private_endpoints = false

[app_auth]
captcha = true
max_fail = 5
lock_minutes = 10
jwt_expire_hours = 168
# 平台用户 JWT 独立密钥（≥32 字符，不能是占位符、不能与 [jwt] secret 相同；
# 缺失 / 占位符 / 过短 / 与 admin 相同 → 拒绝启动）
jwt_secret = change-me-to-another-random-string-of-32-chars
# 密钥轮换宽限期（第十轮复核，V11-N-03）：轮换期间旧密钥仍可验签，留空或过期后旧 token 401
# jwt_secret_previous =
# 新增限流（第六轮复核）
rate_join_per_min = 10
rate_org_create_per_min = 10
rate_write_per_min = 120
# 注册控制（第七轮复核，V11-A-07）：open / invite_only / closed
registration_mode = open
# email_domains_allow = example.com
# email_domains_deny =
```

- 新增 `[app]` 现有段的键（第五、六轮复核）：`public_base_url`（外发链接统一基准，忽略请求 Host 头，V11-N-06）、`client_latest_version` / `client_min_version`（客户端升级检查，V11-L-11）、`metrics_token`（`/metrics` Bearer 令牌，缺省只开内网端口，V11-M-01）、`apidoc_enabled`（生产关闭 `/apidoc`，M4-5）；组织配额列 `max_documents` / `max_storage_bytes` / `max_chunks`（V11-I-06）。启动时校验上述 `[queue]` / `[rag]` 交叉约束（第十五轮复核，见 M1-2），违规拒绝启动并在错误信息中点名配置键；`bee_admin config check`（V11-M-19）复用同一校验器。

测试配置 `conf/app.conf.test`：`[app_auth] captcha = false`、`[app_auth] jwt_secret = test-app-secret-0123456789abcdefghij`；`[redis] url = redis://127.0.0.1:6379/15`；`[qdrant] url = http://127.0.0.1:6333`。测试辅助函数 `redis_url()` / `qdrant_url()` 读取环境变量 `AK_TEST_REDIS_URL` / `AK_TEST_QDRANT_URL`，未设置则跳过。

### 3.4 共享 Rust 类型（跨 crate 命名一致）

- `ai_core::parse`：`SourceKind { Pdf, Docx, Xlsx, Pptx, Markdown, Text, Html, Csv }`；`ParsedDoc { markdown: String, title: Option<String>, warnings: Vec<String> }`；`ParseError { NeedsOcr, Unsupported(String), Corrupt(String) }`；`parse_bytes(kind, bytes) -> Result<ParsedDoc, ParseError>`；`kind_from_filename(name, mime) -> Option<SourceKind>`。
- `ai_core::chunk`：`ChunkStrategy { Structural, Qa }`；`ChunkConfig { target_tokens, overlap_tokens, min_tokens, max_tokens, strategy }`（serde，默认值来自 `[rag]`）；`Chunk { ordinal: usize, content: String, heading_path: String, token_count: usize }`；`estimate_tokens(&str) -> usize`；`chunk_document(&str, &ChunkConfig) -> Vec<Chunk>`；`ChunkConfig::validate(&self) -> Result<(), String>`（min ≥ 1、min ≤ target ≤ max、overlap < target，M1-2 / M2-10 复用）。
- `ai_core::sparse`：`SparseVector { indices: Vec<u32>, values: Vec<f32> }`；`sparse_encode(&str) -> SparseVector`。
- `ai_core::fusion`：`Scored { chunk_id: i64, score: f32 }`；`rrf_merge(lists: &[Vec<Scored>], k: f32, weights: &[f32]) -> Vec<Scored>`。
- `ai_core::retrieval`：`RetrievalConfig { top_k, score_threshold, rrf_k, vector_weight, sparse_weight, rerank_enabled, rewrite_enabled, max_context_tokens, no_hit_mode }`；`NoHitMode { Strict, General }`；`RetrievalConfig::validate(&self) -> Result<(), String>`（top_k ≥ 1、rrf_k > 0、权重非负且不同时为 0、max_context_tokens > 0，M1-2 / V11-E-08 复用）。
- `ai_core::context`：`RetrievedChunk { chunk_id, doc_id, doc_title, content, heading_path, score }`；`Citation { index, chunk_id, doc_id, doc_title, snippet, heading_path }`；`build_context(&[RetrievedChunk], max_tokens) -> (String, Vec<Citation>)`（`RetrievedChunk`/`Citation` 字段按此顺序，id 为 i64 内部值，API 出参转 hashids）。
- `ai_core::prompt::build_rewrite_input(history: &[(String, String)], question: &str) -> String`：把最近对话历史（`(role, content)`，由调用方截取最近 6 条）与当前问题拼成改写输入；M3-4 / M3-5 使用。
- `ai_llm`：`ProviderKind { OpenAiCompatible, Anthropic, Ollama }`；`ProviderConfig { id, kind, base_url, api_key, rate_limit_rps: u32, max_concurrency: u32 }`（后两项 M3-2 加入，0 = 默认）；`ChatMessage { role, content }`；`TokenUsage { prompt_tokens: u32, completion_tokens: u32 }`；`ChatDelta { delta: String, usage: Option<TokenUsage> }`；`LlmError { Upstream(String), Timeout, RateLimited, Config(String) }`；`Gateway::new(reqwest::Client)` 提供 `embed / rerank / chat_stream / test_connectivity / embedding_probe`（M3-1/M3-3：`embedding_probe(&self, provider, model) -> Result<usize, LlmError>` 返回探测到的向量维度）。
- SSE 保活：生产者任务每 15 秒发一行注释心跳 `: ping\n\n`（等待上游首 token 与流式期间都发），客户端解析忽略 `:` 开头行。
- `ai_index`：`ObjectStore` trait（`put(key, bytes) / get(key) -> bytes / delete(key) / list_prefix(prefix) -> Vec<ObjectMeta>`；`LocalStore` 与后续 `S3Store`）；`QdrantIndex::new(base_url)` 提供 `ensure_collection(model_id, dim) / upsert(model_id, points) / delete_by_filter(model_id, filter) / search_dense(model_id, vector, filter, limit) / search_sparse(model_id, vector, filter, limit)`。
- `ai_worker::queue`：`JobKind { Ingest, Reindex, ChunkReembed, Summarize }`；`Job { id: i64, org_id: i64, kind: JobKind, payload: serde_json::Value, idempotency_key: String, attempts: u32 }`；`enqueue(&redis, stream, job) -> Result<String, QueueError>`（返回 XADD entry id，供 `kb_job.stream_entry_id` 回写）；`consume_loop(...)`。
- SSE 事件（问答与同步总结共用）：`{"type":"delta","content":"..."}`、`{"type":"citation","citations":[CitationDto...]}`、`{"type":"done","message_id":"<hashid>","usage":{"prompt_tokens":N,"completion_tokens":N}}`、`{"type":"error","err":"llm.upstream","msg":"..."}`。

### 3.5 新错误码（`err`）

`auth.captcha_invalid` · `auth.locked` · `auth.invalid_credentials` · `auth.username_taken` · `auth.invalid_username` · `auth.invalid_password` · `auth.reauth_required` · `org.role_denied` · `org.invite_invalid` · `org.invite_expired` · `org.last_owner` · `org.invalid_name` · `tenant.invalid_status` · `tenant.invalid_quota` · `app_user.invalid_status` · `app_user.confirm_mismatch` · `kb.not_found` · `kb.embedding_model_invalid` · `kb.duplicate_document` · `kb.invalid_chunk_config` · `kb.confirm_mismatch` · `kb.reindex_confirm_required` · `doc.not_found` · `doc.not_ready` · `doc.unsupported_type` · `doc.needs_ocr` · `doc.url_blocked` · `doc.url_fetch_failed` · `chunk.not_found` · `chunk.version_conflict` · `llm.model_not_found` · `llm.model_in_use` · `llm.provider_in_use` · `llm.upstream` · `llm.timeout` · `llm.rate_limited` · `quota.exceeded` · `summary.not_found` · `summary.failed` · `chat.session_busy` · `chat.stream_limit` · `llm.context_too_long` · `open.kb_forbidden` · `common.internal` · `common.dependency_unavailable`。复用现有 `common.too_long`、`auth.forbidden`、`auth.throttled` 等。

### 3.6 数据库表（新表，i64 雪花主键）

按设计文档 §5.3：`user_account`、`org`、`org_member`（唯一 `(org_id, user_id)`）、`org_invite`（唯一 `code`）、`app_login_log`（平台用户登录日志：id、user_id、username、status(0 失败 / 1 成功)、reason、ip、user_agent、created_at）、`knowledge_base`、`kb_document`、`kb_chunk`、`parse_cache`（唯一 `(org_id, content_md5)`）、`chat_session`、`chat_message`、`summary_task`、`llm_provider`、`llm_model`、`usage_daily`、`usage_log`，以及任务可观测表 `kb_job`（id、org_id、kind、ref_id、status、attempts、error、payload(JSON)、stream_entry_id、时间；`kind` = ingest / reindex / chunk_reembed / summarize）。字段与设计文档一致；分块真源在 MySQL `kb_chunk`；模型全部放在 `crates/ai_store`（admin 与 worker 共用）。

### 3.8 任务队列与 `kb_job`

- Redis Stream：`kb:jobs`；消费组 `kb-workers`；消息体为 JSON `Job { id, org_id, kind, payload, idempotency_key, attempts }`，`id` = `kb_job.id`。
- 入队（admin）：先插入 `kb_job(status=0 queued)`，再 `XADD` 并回写 `kb_job.stream_entry_id`；worker 处理前更新 `status=1 running`，成功 `status=2 done`，失败 `status=3 failed` + `error` 文本。
- 入队补偿（第十四轮复核：覆盖「插 `kb_job(status=0)` 后、`XADD` 前进程崩溃」的窗口）：`kb_job` 增 `stream_entry_id`；admin 定时任务 `kb_requeue_stuck`（每 60 秒，启动时也执行一次）扫描 `status=0 AND stream_entry_id IS NULL AND next_attempt_at IS NULL AND updated_at < NOW() - INTERVAL 120 SECOND`（每批 100 条）→ 重新 `XADD` 同 Job 并回写 `stream_entry_id`；`XADD` 失败的入队由调用方将业务对象置 failed（文档 `status=4` / `summary_task` failed）并返回 500；`enqueue_due_delayed` 同样在 `XADD` 成功后再重置 `next_attempt_at` 并更新 `stream_entry_id`；重复投递由 worker 幂等处理。
- 失败重试：worker 返回 `Retry` 类错误时 `attempts+1`；未超过 `[queue] max_retries` 则重新 `XADD`（同 id），否则 `XADD` 到 `{stream}:dead` 并记 `kb_job.error`。确定性失败（如需要 OCR）返回 `Fatal`，直接 `failed` 不重试。
- 崩溃恢复：消费者空闲时周期性 `XAUTOCLAIM` 回收 idle > 5 分钟的 pending 消息（`QueueConsumer::reclaim_stale`）；worker 启动时把 `kb_job` 中 `status=1 running` 且 `updated_at` 超过 10 分钟的行重置为 `queued` 并重新 `XADD`。
- 并发与去重：worker 按 `[queue] worker_concurrency`（默认 2）并发处理任务；处理前获取 Redis 锁 `lock:doc:{doc_id}` / `lock:chunk:{chunk_id}` / `lock:summary:{id}`（`SET NX EX 600`），拿不到锁则跳过（消息确认，由持锁任务完成）。Redis 必须开启 AOF 且 `noeviction`。
- 后台重试接口 `/api/v1/kb-jobs/{id}/retry`：按 `kind` 重置对应业务对象（文档 pending / summary_task pending）并重新入队同一 job 行。

### 3.7 Qdrant 约定

- collection 名：`emb_{model_id}`（model_id 为 `llm_model.id`）。
- 创建 collection 时一并建 payload 索引：`org_id / kb_id / doc_id / chunk_id`（integer）与 `enabled`（bool），否则过滤检索会退化为扫描。
- point id：复用 `kb_chunk.id`（u64）；payload：`{org_id, kb_id, doc_id, chunk_id, enabled, content_hash}`。
- 向量：`dense`（维度 = 模型 dimension）、`sparse`（`ai_core::sparse::SparseVector`）。
- 检索只返回 `chunk_id` + 分数；正文一律回 MySQL 取并按 `enabled` 过滤。

## 4. 执行顺序

1. M1-1 → M1-2 → M1-3 脚手架顺序执行（有依赖）。
2. M1-4 → M1-5 → M1-6 → M1-7 → M1-8 → M1-9 可两两并行（Flutter 与 Rust 并行、compose 独立）。
3. M2 先做 `ai_core` 四个任务（M2-1…M2-5，可并行）与 `ai_llm` embedding（M2-7）、`ai_index`（M2-6）、模型表（M2-8）；再做 worker 队列（M2-9）、提交 API（M2-10/11）、流水线（M2-12）、分块与检索测试（M2-13）、Flutter（M2-14/15）。
4. M3 先 `ai_llm` 流式与限流（M3-1/2）→ 模型管理（M3-3）→ 上下文与检索扩展（M3-4/5）→ 用量配额（M3-6）→ 聊天（M3-7）→ 总结（M3-8）→ 管理后台 API 与页面（M3-9/10）、Flutter（M3-11）、回归（M3-12）。
5. M4 顺序执行 M4-1 → M4-14；M4-3/4/5/6/8/9 之间可并行，M4-10 依赖 M3-5/7/8 与 M4-3/M4-8，M4-11 依赖 M1-2/M4-2，M4-12 依赖 M3-10/11 与 M4-3/M4-8，M4-13 依赖 M4-7/M4-8，M4-14 依赖 M3-10/11、M4-3、M4-10、M4-12。

## 5. 自检（Spec 覆盖）

- 注册登录 / 验证码 / JWT / 组织 / 邀请码 / 角色 → M1-4、M1-5、M1-9。
- 管理后台租户/用户/知识库/模型/任务/用量/仪表盘 → M1-6（租户/用户 API）、M3-3（模型 API）、M3-6（用量 API）、M3-9（知识库/任务/仪表盘 API）、M3-10（React 页面）。
- 知识提交（文件/URL/QA/笔记）、解析分块、去重、状态机 → M2-1…M2-15。
- 混合检索 / 多 KB / 参数归属 / 改写 / rerank / 引用 / 检索测试 → M2-13、M3-4、M3-5、M3-7。
- RAG 质量评测与回归（召回 / 引用 / 拒答 / 延迟 / 成本）→ M4-10。
- 数据库连接池 / 查询超时 / 死锁重试 → M4-11。
- 端到端关键路径回归 → M4-12；发布自动化 → M4-13；Beta 试点与反馈闭环 → M4-14。
- 问答 SSE、会话、无命中兜底、总结（同步/异步/记录） → M3-7、M3-8、M3-11。
- 模型接入（provider/model、加密、连通测试、限流、用量配额） → M3-1、M3-2、M3-3、M3-6。
- 单机 + 分布式部署、compose、nginx、apidoc、压测、安全 → M1-8、M4-1…M4-7。
- 设计文档 §7 非目标（工作流/Agent/OCR/对外 API/分享/SSO/连接器）→ 未列入 v1 任务，均在 v1.1 / v2。

## 6. 缺口复核补充（2026-12-21）

完整复核见 [gap-review.md](gap-review.md)。以下 v1 范围内的补充已并入上面的契约与各里程碑任务：

- **功能**：多轮对话历史进入模型与查询改写（M3-4/5/7）；KB 配置变更 `PUT /kbs/{id}/config` 与全库重建索引（M2-10）；管理员重置平台用户密码（M1-6）；平台用户登录日志 `app_login_log`（M1-3/4）；模型引用保护 `llm.model_in_use` 与 embedding 维度探测（M3-1/3）。
- **技术**：Qdrant payload 索引（M2-6）；队列崩溃回收 XAUTOCLAIM、worker 并发与文档锁、Redis AOF/noeviction（M2-9/12、M4-3）；解析 `spawn_blocking`、zip 炸弹上限、嵌入输入按模型上限截断（M2-3/12）；SSE 15s 心跳（M3-7）；usage 缺失估算兜底与 `max_tokens` 上限（M3-7）；就绪探针 `/api/v1/ready`（M4-2）；CI 流水线（M4-8）；备份恢复 / 迁移 / encrypt_key 说明（M4-5）。
- **安全**：app JWT 独立密钥 `[app_auth] jwt_secret` + `typ:"app"` 校验（M1-2/4）；Redis `requirepass`、组件端口不对外、nginx 安全头与 TLS 示例（M4-3）；只信任 nginx 注入的 `X-Real-IP`（M4-1/3）；Flutter Markdown 禁 HTML 且链接仅 http/https（M3-11）；依赖审计 `cargo audit`（M4-8）；对象存储不公网暴露（M4-3 文档）。

第二轮复核（同见 [gap-review.md](gap-review.md) §5）新增 v1 修复与补强：**M4-9** 定时任务分布式互斥（Redis 锁，多副本不重复执行 log_retention / db_backup / notify_retry 等）；**M4-1** 输入长度上限（聊天 ≤ 8000 字符、检索测试 / 总结问题 ≤ 2000 字符）与 URL 抓取防 DNS 重绑定（固定校验通过的 IP 连接）；**M4-5** 部署文档补充 NTP 时钟同步与组件间 TLS。v1.1 扩至 92 项（新增组织所有权转让 / 解散、全局文档搜索、会话搜索与导出、长对话压缩、模型健康检查 / 自定义请求头 / 供应商预设、密码策略、平台公告、深链与无障碍、优雅停机、Mock 模型 Provider 等，并补强分享验证码 / iframe 头冲突 / 外部知识源 SSRF / Redis 哨兵样例）；v2 扩至 53 项（知识库克隆 / 模板、多模型对比、prompt caching / batch API、IP 访问控制、上传病毒扫描）。

第三轮复核（[gap-review.md](gap-review.md) §6）：**v1 范围冻结，无新增 v1 任务**；v1.1 96 → **101**（新增成员批量导入 V11-B-06、检索去重与多样性 V11-E-06、文档范围问答 V11-F-14、引用校验与无依据提示 V11-F-15、客户端构建与发布流水线 V11-L-10；补强 API 文档写入 scope、发信限流、ES 跨租户过滤、LaTeX/代码高亮、告警规则、大表分区、孤儿对象清理、NATS 鉴权、镜像扫描等）；v2 53 → **59**（组织部门 / 用户组、第三方知识库迁移导入、文档在线预览、知识库自动路由、会话级临时文件问答、调用外部模型前 PII 脱敏）。

第四轮复核（[gap-review.md](gap-review.md) §7）：v1 核心范围不变（45 个任务），但补上 2 处**用量计量遗漏**——M2-12 记录嵌入（ingestion / 重嵌入）用量、M3-5/M3-7 记录 rerank 用量（`charge_usage` 区分聊天与检索测试），另补 M3-4 回答语言跟随、M4-5 开源治理文件（SECURITY / CONTRIBUTING / issue 与 PR 模板）；v1.1 101 → **102**（新增 V11-I-05 高并发用量计数，Redis 聚合 + 批量落库；补强 CSV 公式转义、Webhook 时间戳防重放、按用途 token 预算）；v2 59 → **60**（新增 V2-C-09 文档相似 / 重复检测）。

第五轮复核（[gap-review.md](gap-review.md) §8）：新增 v1 并发一致性**缺陷修复**——M2-12 加入版本守卫（阶段 1 / 5 / 9 / 10 校验 `version` 未变、条件回写 `WHERE id=? AND version=?`、失败只清理本次插入的 chunk）、M2-10 删除文档 / KB 直接删行或 `version+1` 令在途任务守卫失败；v1.1 新增 9 项（V11-D-06 领域词典 / 同义词 / 停用词、V11-D-07 入库自动标签与摘要、V11-F-16 问答分析与知识缺口报表、V11-F-17 反馈闭环转 QA、V11-I-06 存储与文档上限、V11-J-11 API Key 调用日志与统计、V11-M-14 写接口幂等键、V11-M-15 重建索引不停服、V11-N-06 外发链接基准地址与 Host 头防护）；v2 新增 2 项（V2-C-10 公开知识库只读门户、V2-C-11 知识库目录 / 收藏 / 置顶）；另补强 V11-A-01/02、B-03、C-01/03/04、D-04、F-02/08/15、I-01/02、J-01/02/03/05/08、K-02/06、L-03/05/08、M-01、N-01 等。v1.1 102 → **111**、v2 60 → **62**。

第六轮复核（[gap-review.md](gap-review.md) §9）：v1 补强——M2-9 / M2-12 / M3-8 长任务租约心跳（60s 续锁 + 更新 `kb_job.updated_at`、reclaim 阈值 15 分钟、拿不到锁不 ACK）、M1-5 邀请码默认单次 / 过期必填 / 原子消费、M4-1 补 `/orgs/join` 等限流与加入失败锁定、M2-4 PDF 页数上限、M2-12 解析超时、M4-3 / M4-4 compose 资源 limits 与 restart 策略、M4-3 nginx 访问日志脱敏、M3-7 `finish_reason` 透传；v1.1 新增 4 项（V11-D-08 更多文档格式、V11-H-09 推理模型支持、V11-L-11 客户端版本检查与升级提示、V11-M-16 队列公平性与按组织并发上限）；v2 新增 3 项（V2-C-12 知识库跨组织迁移、V2-E-06 反馈驱动重排、V2-L-04 移动端安全加固）；另补强 V11-F-15（提示注入对抗用例集）、V11-J-01/03（文件上传、`/v1/embeddings`、安全继承）、V11-D-04（SPA 提示）、V2-C-02（无头渲染）、V2-N-03（LLM 测试项）、V2-J-03（微信生态 / 收藏入知识库）、V11-B-03/A-01/A-02（token 策略）。v1.1 111 → **115**、v2 62 → **65**；累计 v1 45 + v1.1 115 + v2 65 = **225**。

第七轮复核（[gap-review.md](gap-review.md) §10）：v1 补强——M2-9 / M2-12 队列重试退避（`kb_job.next_attempt_at` + `[queue] retry_backoff_secs` 指数退避 5s / 30s / 120s，`enqueue_due_delayed` 到期重投，reclaim 尊重退避窗口）；v1.1 新增 4 项（V11-A-07 注册控制、V11-C-08 知识库删除保护与回收站、V11-E-07 检索降级与熔断、V11-L-12 移动端系统分享接入）；另补强 V11-C-07（筛选与高亮）、V11-D-08（zip / RTF 解析安全边界）、V11-I-02（成员维度用量）、V11-M-05（异地备份目标）、V11-N-05（SBOM 与镜像签名）、V2-C-03（URL 文档定时刷新）、V2-N-04（审计日志外送 SIEM）、V2-L-04（MASVS 基线）。v1.1 115 → **119**、v2 65 不变；累计 v1 45 + v1.1 119 + v2 65 = **229**。

第八轮复核（[gap-review.md](gap-review.md) §11）：v1 补强——M2-10 / M2-12 删除文档 / KB 时按分块 `content_hash` 清理 Redis embedding 缓存；v1.1 新增 3 项（V11-H-10 供应商多密钥池与轮换、V11-M-17 删除清理与缓存一致性、V11-M-18 索引对账与修复工具）；另补强 V11-C-01（多文件 / ZIP 批量导入）、V11-F-09（分享页 Markdown 清洗验收）、V11-J-08（邮件退信处理与抑制名单）、V11-M-07（KEDA / HPA / PDB / 拓扑打散 / 探针分离）、V11-N-05（三端许可证清单与周扫）、V2-A-01（邮箱域自动加入）、V2-D-03（移动端拍照 / 相册多选）、V2-J-03（群机器人通知渠道）。v1.1 119 → **122**、v2 65 不变；累计 v1 45 + v1.1 122 + v2 65 = **232**。

第九轮复核 · 能力需求核对（[gap-review.md](gap-review.md) §12）：按向量存储 / 语义检索 / 召回排序 / 主流文档解析逐项补齐——v1.1 新增 V11-D-09（文本编码自动探测、CSV 分隔符嗅探、XLSX 多工作表）、V11-E-08（召回排序参数 `recall_k` / `rerank_top_n` / `rerank_score_threshold` / `multi_query_max` + HyDE + rerank 失败回退 RRF）；v2 新增 V2-D-07（LibreOffice headless 格式转换服务）；补强 V11-M-04（Qdrant 集群 / 容量 / snapshot）、V11-H-08（embedding / rerank 模型预设）、V2-D-01（公式 / 表格 / 标题规范化）、V2-E-04（named vectors 多向量）。v1.1 122 → **124**、v2 65 → **66**；累计 v1 45 + v1.1 124 + v2 66 = **235**。

第十轮复核（[gap-review.md](gap-review.md) §13）：v1 补强——M4-3 容器非 root（uid 10001）+ compose 只读 rootfs / `cap_drop: ALL` / `no-new-privileges`（M4-5 文档）；v1.1 新增 1 项（V11-C-09 文档投稿审核队列）；另补强 V11-J-02 / J-01（API Key 按 `kb_ids` 白名单）、V11-C-03（批量 tag / untag）、V11-F-09（欢迎语 / 建议问题 + `X-Robots-Tag: noindex` + `Referrer-Policy: no-referrer`）、V11-A-04（注销个人数据清理口径）、V11-J-06（`X-Event-Id` / `X-Event-Attempt`）、V11-M-07（k8s `securityContext`）、V11-N-03（`reencrypt --dry-run` 全加密列 + `jwt_secret_previous` 双密钥宽限）、V11-N-05（三端 `osv-scanner` 漏洞扫描）、V2-C-08（引用跳预览并高亮）、V2-D-03（图片入库安全边界）。v1.1 124 → **125**、v2 66 不变；累计 v1 45 + v1.1 125 + v2 66 = **236**。

第十一轮复核（[gap-review.md](gap-review.md) §14）：v1 补强——M3-7 会话并发锁 / `seq` 排序与上下文总额守卫（2 处）、M2-3 XML 安全解析（拒绝 DOCTYPE / 实体膨胀 / 嵌套限制）、M4-3 nginx 边缘加固（`server_tokens off`、`limit_req` / `limit_conn`、客户端超时、TRACE 405）；v1.1 补强 10 处：V11-F-08 分享管理列表（`token_enc` / `PATCH`）、V11-J-06 投递查询与重发、V11-D-02 标签重命名 / 合并 / 删除、V11-F-05 提示词模板 CRUD 与版本恢复、V11-M-09 `schema_migrations` 版本化迁移、V11-M-05 备份 manifest 与 sha256 校验、V11-I-01 SSE 并发与生命周期上限、V11-H-01 / H-07 供应商 `base_url` SSRF 与 `allow_private_endpoints`、V11-D-08 XML 安全解析、V11-B-02 审计哈希链与 verify；v2 补强 V2-C-08 预览沙箱 / CSP。计数不变（当时 v1.1 125 / v2 66 / 合计 236）。

第十二轮复核（[gap-review.md](gap-review.md) §15）：v1 补强——M4-2 `X-Request-Id` 全链路与全局 panic 隔离 / 错误净化、M2-12 worker 任务级 panic 捕获、M4-5 `/apidoc` 访问控制；v1.1 补强：V11-F-04 追问建议、V11-A-04 / B-01 / J-02 / J-06 成员移除 / 注销资产处置与 `created_by`、V11-C-03 异步批量任务与取消、V11-M-04 Redis 故障降级矩阵（fail-closed / fail-open）、V11-M-01 请求 ID / `/metrics` 访问控制、V11-I-05 配额预占与结算、V11-E-08 rerank 截断与分批、V11-E-04 回答缓存键补全（模型 / 提示词版本 / 模式）、V11-N-01 日志字段白名单与 `kb_job` 保留、V11-F-08 `log_questions` 隐私开关、V11-A-01 / A-02 / B-03 邮件链接防扫描器预取、V11-J-06 Webhook 密钥轮换宽限。计数不变（当时 v1.1 125 / v2 66 / 合计 236）。

第十三轮复核（[gap-review.md](gap-review.md) §16）：v1 补强——M2-9 队列定期安全裁剪（`XTRIM MINID ~` 非 pending 条目）、M4-3 按 location 包体限制（上传 50m / 其余 2m）、M4-1 `Cache-Control: no-store` 与 `DefaultBodyLimit` / 分页上限 / `sort` 白名单；v1.1 新增 1 项（V11-C-10 文档有效期与复审提醒）；另补强 V11-F-08 / F-09 公开分享多轮追问（`anon_session_id` 短期上下文）、V11-C-04 文档列表筛选与排序、V11-N-01 `kb_job` 终态 / 死信保留期、V11-J-01 OpenAPI 契约漂移检查与弃用策略、V11-E-03 / E-04 singleflight 与 stale-while-revalidate、V11-A-04 / B-05 / M-05 / N-01 `deletion_ledger` 与恢复重放、V11-K-05 导出与批量读取审计。v1.1 125 → **126**、v2 66 不变；累计 v1 45 + v1.1 126 + v2 66 = **237**。

第十四轮复核（[gap-review.md](gap-review.md) §17）：已拆分 #4（DB 写入与队列 / 事件分发补偿）——v1 补强 M2-9 / M2-10 / M2-11 / M2-12（`kb_job.stream_entry_id` + `kb_requeue_stuck` queued 补偿扫描、XADD 失败回滚业务对象、`enqueue_due_delayed` XADD 后更新顺序）、v1.1 补强 V11-M-12 / J-06 / J-07 / J-08（`event_outbox`：业务事务同写 + relay 至少一次投递 + 消费按 `event_id` 幂等）；另补 v1 一致性缺口（2026-12-23）：M2-6 / M4-4 `ObjectStore::list_prefix`、M2-10 / M2-11 提交失败对象补偿、M2-12 孤儿对象周期清扫、M2-8 / M3-6 / M3-7 / M2-12 用量记账同事务、M3-7 SSE `streaming` 占位 + 硬中断收敛（`chat.lock` 60s 心跳续期）。其余 9 条仍待拆分，计数不变（v1 45 / v1.1 130 / v2 67，合计 242）。

第十五轮复核 · 防呆设计（[gap-review.md](gap-review.md) §18）：v1 补强 15 处——M1-2 配置交叉校验、M1-5 邀请 / 角色防呆、M1-6 重置密码 `confirm_username` 与配额 / 状态校验、M1-7 表单防呆、M2-10 `confirm_reindex` / `confirm_name` 与 `chunk_config` 校验、M2-13 分块 `expected_content_hash` 并发保护、M2-14 / M2-15 上传预检 / 确认框 / 冲突处理、M3-3 模型停用 / 改维度引用保护与字段校验、M3-10 / M3-11 管理后台与 Flutter 交互防呆、M4-3 / M4-4 compose-up 覆盖保护与占位密钥拦截、M4-5 部署防误清单、M4-7 防呆回归；v1.1 新增 4 项（**V11-K-07** 管理后台防呆交互组件、**V11-L-13** Flutter 防呆交互与草稿保护、**V11-M-19** 配置自检与运维防呆护栏、**V11-N-07** 敏感操作二次验证 step-up），补强 22 处（批量导入 dry-run、批量 / 回收站二次确认、分享默认 7 天与暴露范围、API Key 最小权限与一次性展示、Webhook / 外部源默认禁用并先测连通、危险运维命令 dry-run + `--yes` 等）；v2 新增 1 项（**V2-B-04** 高危操作审批流 / 四眼原则）。v1.1 126 → **130**、v2 66 → **67**；累计 v1 45 + v1.1 130 + v2 67 = **242**。

2026-12-26 复盘补充（v1.3.2 交付后，三批）：按实际交付修正计划基线——M1、M2、M3-1～M3-3 已勾选完成，M4-7 发布版本统一为 v1.4.0（v1 GA），M4-8 前端命令统一为 pnpm，M4 已提前交付部分写入 M4 计划基线说明；§17 遗留 9 条全部分配到既有任务，并先修复 compose 日志上限、nginx 访问日志脱敏与 `[db] max_connections`。新增任务：第一批 M4-10（RAG 质量评测与回归基线）与 v1.1 6 项（V11-I-07、V11-K-08、V11-M-20、V11-M-21、V11-M-22、V11-N-08）；第二批 M4-11（数据库连接池 / 查询超时 / 死锁重试）、V11-K-09（产品事件埋点与激活漏斗）、V11-N-09（公开分享与对外 API 内容安全 / 滥用处置基础版）。当前计数：v1 50 + v1.1 144 + v2 67 = **261** 项（第三批新增 v1 M4-12 / M4-13 与 v1.1 V11-A-08 / J-12 / K-10 / M-23；第四批新增 M4-14 Beta 试点；第五批新增 V11-M-24 文档站点校验发布 / V11-M-25 帮助中心与支持渠道）。同时已完成工程基线清理（rustfmt / clippy 通过）、创建 `.github/workflows/ci.yml` 并修复首次远端运行发现的 Flutter 版本与 Clippy 新规则问题，RAG / 压测 / SLO 数值阈值写入任务。

## 7. 可选规模组件（v1.1，默认关闭）

业务上需要、但不进 v1 必选栈的三项组件，评估与实现要点见 [scale-infrastructure.md](scale-infrastructure.md)：

- **全文检索后端 Elasticsearch / OpenSearch**（V11-E-05、V11-M-13）：全局文档搜索、会话搜索、命中高亮与混合检索关键词通道的可选后端（`RetrievalConfig.keyword_backend = qdrant_sparse | es`，默认 Qdrant sparse + MySQL 回退）；优先复用 `bee_search` 的 `elasticsearch` / `opensearch` 驱动。
- **分析型存储 ClickHouse**（V11-I-04、V11-M-13）：`usage_events` / `qa_events` 明细与多维聚合（看板 / 计费 / 成本中心），`[analytics]` 启用，compose profile `analytics`；配额检查仍读 MySQL `usage_daily`。
- **事件总线 NATS JetStream**（V11-M-12、V11-M-13）：`crates/ai_bus` 的 `EventBus` 抽象，默认 `RedisStreamsBus`，规模 profile 用 `NatsBus`（扇出 / 回放 / DLQ）；消费者：search-sync、analytics-sink、notify、webhook、email。


## 8. 2026-12-26 范围冻结与 v1.1 分批

- **v1.4.0（v1 GA）范围冻结**：仅包含 M3-4～M3-12 与 M4-1～M4-14；不再向该版本插入新功能。发布门槛：四项验收通过、全量回归与 E2E 通过、CI 全绿、单机 compose 含常驻 worker、恢复演练、压测与 RAG 评测基线达标、Beta 试点报告与 GA 建议完成。
- **v1.1 分批推进（每批 15～25 项，避免 144 项同时开工）**：
  - **Train A · 信任与账号基础（v1.5.0）**：邮箱验证 / 找回密码 / 会话管理 / 邮件邀请 / 隐私合规 / 审计保留 / 恢复演练 / 可复现构建 / 运行时开关覆盖 / 最小企业安全包（按客户触发）。
  - **Train B · 知识质量与运营（v1.6.0）**：标签过滤、父子分块、页码、回收站、KB 级配置、批量导入导出、提示词与建议问题、反馈闭环、产品漏斗、成本看板、公开状态页。
  - **Train C · 开放平台与增长（v1.7.0）**：对外 REST API / API Key / OpenAI 兼容端点 / Webhook / SDK 与契约回归、公开分享与内容安全、管理后台运营页补齐。
- **规划纪律**：每个版本只承接一个 Train 的精选任务；新增建议先进入 `gap-review.md` 并更新 `tasks.md` / `modules.md` / `traceability.md`，不在当前版本中途插队。
