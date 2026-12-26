# ai-knowledge 开源 AI 知识库平台 · 设计文档

日期：2026-12-21
状态：待评审（builder check 后定稿）
配套：市场功能盘点与取舍见 `plan/feature-inventory.md`；开发规划与开发任务统一放 `plan/` 目录。

## 1. 要做什么、为什么

ai-knowledge 是一个开源的 AI 知识库平台：企业和个人把自己的知识（文档、网页、问答、笔记）提交进来，用 AI 对这些知识做查询问答和总结。

参考 Dify、FastGPT、RAGFlow 的功能与实现方式，取各自最值得学的地方，聚合成一条可靠的主链路，而不是把三家功能拼成一个巨大的并集。

第一版（v1）验收口径（用户原话）：**可 docker 部署、登录注册、提交知识、使用 AI 可得到知识**。

## 2. 从三家借什么、不借什么

| 来源 | 借 | 不借（v1 不借） |
|---|---|---|
| RAGFlow | 「解析 → 分块 → 混合检索 → 带引用问答」的完整链路；可检查的分块预览；回答必须落到源文档与片段（引用溯源）；表格/结构感知分块思路 | Python + deepdoc 全套 OCR/版面模型；Elasticsearch/Infinity 依赖；Agent |
| FastGPT | 知识库易用性：提交后立刻能「检索测试」看到命中片段；QA 对分块；知识库级检索参数 | MongoDB / Next.js 技术栈；工作流编排 |
| Dify | 模型供应商与模型分离的统一抽象（chat / embedding / rerank 配置化）；多租户工作空间模型；OpenAI 兼容的模型接入 | 应用搭建器、工作流、插件市场、Agent/MCP |

聚合原则：v1 只把「注册登录 → 组织/个人空间 → 提交知识 → 异步解析入索引 → 混合检索 → 带引用问答/总结」这一条主链路做扎实、可运维、可水平扩展。其余能力进路线图（§8）。

## 3. 用户与租户模型

两类身份彻底分离：

1. **平台管理员**：沿用 bee-rust-admin 的 `admin` 身份、角色/菜单/按钮权限、部门数据范围、审计日志；登录 React 管理后台（平台运营方使用）。
2. **平台用户**（企业和个人）：在 Flutter 客户端注册登录；数据落在新的 `erik_user_account` 表。用户不登录管理后台。

租户模型：

- `erik_org`：kind = `personal` | `enterprise`。用户注册即自动拥有一个个人组织；可再创建企业组织（成为 owner），或凭邀请码加入企业组织。
- `erik_org_member`：org_id + user_id + role（`owner` / `admin` / `member`）。`owner`/`admin` 可管理成员、邀请码、组织内知识库与默认模型。
- 知识库属于组织；同一组织成员按角色可见/可写；**个人之间、企业之间、个人与企业之间的知识严格隔离**。
- 所有知识相关的表都带 `org_id`，所有查询强制按 org 过滤；Qdrant 检索用 payload 的 `org_id`/`kb_id` 过滤；管理后台只能通过平台管理员 API 越权查看。
- 企业成员的进入方式（v1）：owner/admin 生成邀请码 → 成员在 Flutter 注册/登录后凭邀请码加入。邮件邀请、SSO 属路线图。

## 4. v1 功能范围

### 4.1 账号与会话（Flutter + 服务端）

- 注册：用户名（唯一）+ 密码 + 图形验证码（poster-rust，点击/旋转/滑块）；密码 argon2id；注册即建个人组织。
- 登录/登出：JWT（jwt-rust，沿用 admin 的 `token_version` 失效机制）；有效期 7 天（配置化），过期重新登录；令牌存 flutter_secure_storage。
- 个人中心：改密、昵称、组织列表与切换、我的用量。
- 企业组织：创建企业、生成/撤销邀请码、成员列表与角色调整、移除成员、组织知识库管理。
- 防护：注册/登录/验证码接口限流（security-rust Throttle，Redis 共享存储）；登录记录。

### 4.2 提交知识

知识库（KB）：组织内可建多个。KB 配置只有名称、描述、嵌入模型、分块配置；换嵌入模型或改分块配置都必须重建索引，界面必须提示。检索参数不放在 KB 上（见 §4.3），避免多个库联合查询时参数打架。

v1 四种提交方式：

1. **文件上传**：PDF、DOCX、XLSX、PPTX、Markdown、TXT、HTML、CSV。走 aetherupload-rust（分片追加、断线续传、MD5 秒传去重、MIME 魔数校验、大小/扩展名白名单）。Flutter 端按 2.0 协议实现 Dart 分片客户端。
2. **网页 URL**：服务端抓取（SSRF 防护：封私网/链路本地地址、DNS 解析后复查、不跟随重定向）→ 正文抽取 → 转 Markdown。
3. **问答对**：手工填问题 + 答案，直接成为一块。
4. **笔记**：Markdown/纯文本，按分块策略切块。

异步处理链路（worker）：

上传完成 / 提交 → 解析成规范化 Markdown/结构块 → 分块 → 嵌入（批量）→ 写 Qdrant（dense + sparse + payload）→ 文档状态 ready。

去重语义：同组织内按内容 MD5 缓存**解析产物**（`erik_parse_cache`，同内容只解析一次）；分块与向量不跨 KB 共享（各 KB 的嵌入模型/分块配置可能不同）。同一份文件上传到不同 KB，各自一条 `erik_kb_document`、各自切块向量化；同一 KB 内重复上传直接拒绝。删除文档时删它自己的分块与向量，解析产物与原件在没有其他文档引用时一并清理。

- 文档状态：pending → parsing → indexing → ready / failed（记录可读错误原因）；支持重试与重建索引。
- v1 解析用纯 Rust 解析器库；扫描件 PDF（无文本层）解析不到文本 → 明确失败原因「需要 OCR，v1 不支持」；OCR/复杂版面（RAGFlow deepdoc 级别）作为可选解析服务放路线图。
- 分块策略 v1：结构感知（按标题层级/段落，目标 token 数 + 重叠，最大/最小阈值）；QA 模式（一问一答一块）；表格整表保留（或按行带表头）。
- 分块以 MySQL 为真源（可预览、可启停、可编辑/新增/删除；文字改动后该块重嵌入）；Qdrant 存向量与过滤元数据；检索命中后按 chunk_id 批量回 MySQL 取正文。
- 管理入口：文档列表、状态、失败原因、分块列表预览、启停/编辑/新增/删除分块、重试/重建索引、**检索测试**（输入 query 看 top 片段与分数——借 FastGPT）。组织管理员在 Flutter 里操作（页面见 §4.6）；平台管理员在 React 管理后台里跨租户操作。

### 4.3 AI 查询与总结

**问答**：用户在 Flutter 选一个或多个知识库 → 提问 → 服务端混合检索 → 组装上下文 → 流式生成（SSE）→ 回答带 [1][2] 引用标记；引用列表含文档标题、片段原文、标题路径/页码。点击引用查看原文片段。

- 混合检索：dense 向量（embedding）+ sparse BM25（中文分词）→ RRF 融合 → 可选 rerank（rerank 模型）→ top-k + 上下文 token 预算裁剪。
- 多选知识库：选中的 KB 按嵌入模型分组，每个模型各算一次查询向量、检索自己的 collection，结果用 RRF 合并后统一 rerank。
- 检索参数归属：top-k、混合权重、rerank 开关、相似度阈值、查询改写开关、无命中兜底策略是**组织级默认**（`org.default_retrieval_config`）+ 单次请求可覆盖，不是 KB 级；多 KB 联合查询共用一套请求级参数。
- 查询处理：可选的查询改写/多查询（走 chat 模型，请求级开关）。
- 无命中兜底：默认明确回答「知识库中没有找到相关内容」；KB 配置可允许通用模型回答并标注「非知识库内容」。
- 总结：
  - **文档总结**：选一份或多份文档做总结；内容能放进上下文时与问答一样同步流式返回；大文档/多文档走 map-reduce（分块总结再汇总），进 worker 异步执行，进度与结果落 `summary_task` 表，Flutter 按任务 id 轮询（不需要跨实例推送，断线重新取即可），完成后在「总结记录」回看。
  - **主题总结**：针对一个问题跨知识库归纳（走检索 + 生成，引用照常）。
- 会话：会话列表、消息历史（按 snowflake id 游标分页）、重命名/删除、停止生成；赞/踩可选。
- 用量与配额：每次模型调用记录 org/user/model/用途/token 用量；组织月度 token 配额，超额拒绝并返回明确错误；管理后台可调配额、看用量趋势与明细。

### 4.4 模型接入（供应商网关）

- 管理后台维护：供应商（`erik_llm_provider`：OpenAI 兼容 base_url + api_key、Anthropic、Ollama；api_key 用 encryptable-rust 加密落库、接口只回掩码）与模型（`erik_llm_model`：模型名、用途 chat/embedding/rerank、维度、上下文长度、是否默认、启用）。
- 模型可用性 v1 只做平台级全局启用/停用（启用即所有组织可用），不做按组织白名单；组织管理员为本组织选默认问答模型（`org.default_chat_model_id`）。
- 网关能力：chat 流式（SSE 透传/转发）、embedding（批量）、rerank；超时、重试退避、按供应商并发上限与全局限流（多副本用 Redis 令牌桶协调）、取消。
- 协议：以 OpenAI 兼容为主（覆盖绝大多数国内模型与 Ollama），Anthropic 单独适配；LLM 调用集中在 `ai_llm` crate。

### 4.5 管理后台（bee-rust-admin 扩展）

沿用 bee-rust-admin 的后端（Rust + bee_rust）和 React 管理前端，新增菜单与权限码：

- 租户管理（组织列表、状态、配额、用量）
- 平台用户管理（查询、禁用）
- 知识库管理（跨租户查看、统计、禁用、文档/分块查看、重试/重建索引、检索测试）
- 模型供应商与模型管理（含连通性测试）
- 任务队列（解析/索引/总结任务状态、失败原因、重试）
- 用量统计（按租户/模型/时间的 token 用量与问答量）
- 仪表盘计数扩展（租户、用户、知识库、文档、今日问答、用量趋势）
- 复用现有：统一 `{code,msg,data}` 信封与错误码 `err`、`hid.rs` 的 hashids 短 ID、审计日志、系统配置、定时任务、附件中心、导出中心等

### 4.6 Flutter 客户端

- 平台：Flutter 3.x，Android/iOS 为主（代码保持 Web/Desktop 可编译，不投入适配）。
- 建议选型（实现时可微调）：Riverpod、go_router、dio、flutter_secure_storage、flutter_markdown、file_picker。
- v1 页面：启动/登录/注册（验证码）；首页（知识库、快捷提问、最近会话）；知识库创建/编辑（名称、描述、嵌入模型、分块策略）；知识库详情（文档列表与处理状态、提交知识：文件/URL/问答/笔记、上传进度与断线续传、**文档详情**：分块预览/启停/编辑增删分块/重试/重建索引）；**检索测试**；聊天页（SSE 流式、引用卡片与原文查看、停止生成、历史会话）；总结（选文档/知识库）与**总结记录**；我的（账号、组织切换、成员与邀请码管理、组织默认问答模型与检索参数、用量）。
- 不承担平台管理后台功能。

## 5. 架构与部署

### 5.1 技术栈（定稿）

- 服务端：Rust edition 2024；`bee_rust 1.6.2`（axum 0.8）+ `bee_orm`（MySQL 8.4）+ `bee_config`（INI）+ `bee_logs`（tracing）；沿用 bee-rust-admin 的工程约定与目录结构。
- 优先使用 erikwang2013 的 crate（crates.io 版本，不用 path 依赖）：
  - `bee_rust`、`bee_router`、`bee_orm`、`bee_config`、`bee_logs`、`bee_cache` / `bee_kv`（Redis 连接：缓存/队列/验证码/限流存储）
  - `snowflake-id-rust`：新表主键（i64 雪花，代码发号）
  - `hashids-rust`：对外短 ID，复用 `admin/src/hid.rs` 单连接方案（雪花 ID 全局唯一，不按实体拆分盐）
  - `aetherupload-rust`：文档分片上传（与 admin 头像上传用点对齐同一版本；本地/S3 驱动）
  - `poster-rust`：注册/登录图形验证码（多实例用 Redis 存储；单机用内存亦可）
  - `security-rust`：请求安全扫描（沿用 admin `security_scan.rs` 的「默认报告、高危拦截」策略）+ Throttle 限流（Redis 共享存储实现 ThrottleStore）+ SessionGuard
  - `jwt-rust`（用户 JWT）、`encryptable-rust` / `encryption-rust`（模型 api_key 等敏感列）、`apidoc-rust`（接口文档）
- 新增外部组件（docker 起）：
  - Redis 7：缓存、任务队列（Streams）、验证码/限流存储、限流令牌桶
  - Qdrant：每个嵌入模型一个 collection（向量维度随模型固定），dense + sparse 向量与过滤检索（payload 带 org_id/kb_id/doc_id/chunk_id/enabled）
  - 对象存储：单机 = 本地磁盘卷（默认）；分布式 = S3 兼容——使用自研 oss（<https://github.com/erikwang2013/oss>，Apache-2.0，替代 MinIO；部署时构建固定 tag 的镜像，`ai_index` 通过 S3 协议访问，不依赖其内部 crate），也可接云对象存储
  - MySQL 8.4（已有）
- 其他通用 crate（解析、分词、HTTP、SSE 等）由实现时选型：优先纯 Rust、无系统库依赖；一个能力只引一个直接依赖。
- 不引入 Python 运行时进主链路；不引微服务框架（e-cat 等未发 crates.io）；模块化单体 + worker 二进程。

### 5.2 仓库结构

- `admin/`：Rust 服务端，起点 = 复制 bee-rust-admin（包名保持 `bee_admin`，便于后续对齐上游），新增知识库/租户/模型 API 与模型。
- `admin/web/`：React 19 + Ant Design 6 管理前端，新增页面。
- `crates/ai_core`：解析器、分块、检索融合（RRF）、上下文组装、提示词、引用类型（纯库，可测）。
- `crates/ai_llm`：模型供应商网关（chat 流式、embedding、rerank、用量）。
- `crates/ai_index`：Qdrant 适配 + 对象存储适配。
- `crates/ai_worker`：worker 二进制（解析 → 分块 → 嵌入 → 索引；文档总结任务）。
- `app/`：Flutter 客户端。
- `deploy/`：Dockerfile（产出 server/worker 两个二进制 + admin web 静态）、docker-compose.yml（单机）、docker-compose.distributed.yml、k8s manifests（路线图）。
- `docs/`：本设计、部署、API 文档。

服务端 = `admin` 二进制（多副本无状态）；worker = `ai_worker` 二进制（多副本）。两者共用 MySQL/Redis/Qdrant 与 `ai_*` 库 crate。同一 Docker 镜像两个入口。

### 5.3 数据模型（新增表，主键 i64 雪花）

- `erik_user_account`：用户名（唯一）、密码哈希、昵称、状态、最近登录等
- `erik_org`：kind（personal/enterprise）、名称、owner_user_id、状态、月度 token 配额、default_chat_model_id、default_retrieval_config(JSON)
- `erik_org_member`：org_id + user_id + role，唯一键 (org_id, user_id)
- `erik_org_invite`：org_id、邀请码、角色、过期时间、使用记录
- `erik_knowledge_base`：org_id、名称、描述、embedding_model_id、chunk_config(JSON)、状态
- `erik_kb_document`：org_id、kb_id、标题、来源类型（file/url/qa/note）、对象存储 key/url、content_md5、mime、大小、状态、错误原因、chunk_count、token_count、创建人
- `erik_kb_chunk`：org_id、kb_id、doc_id、ordinal、content、token_count、heading_path、enabled、content_hash
- `erik_parse_cache`：org_id、content_md5、parsed_object_key、状态、解析器版本，唯一键 (org_id, content_md5)——同组织同内容只解析一次
- `chat_session`：org_id、user_id、标题、kb_ids(JSON)、时间
- `chat_message`：session_id、role、content、citations(JSON)、model_id、prompt_tokens、completion_tokens、status、时间
- `summary_task`：org_id、user_id、范围（doc_ids/kb_ids JSON）、模式、状态、进度、result_content、citations(JSON)、model_id、错误、时间
- `erik_llm_provider`：名称、类型（openai_compatible/anthropic/ollama）、base_url、api_key（加密）、启用、配置(JSON)
- `erik_llm_model`：provider_id、模型名、用途（chat/embedding/rerank）、维度、上下文长度、最大输出、启用、默认标记
- `erik_usage_daily`：org_id、日期、model_id、用途、请求数、prompt_tokens、completion_tokens（配额与趋势读取）
- `erik_usage_log`：逐次调用明细（可采样/滚动保留）
- 管理端继续用现有表（全部统一 `erik_` 前缀：`erik_admin` / `erik_role` / `erik_menu` / `erik_dept` / `erik_job` / `erik_notice` / `erik_attachment` 等；旧库启动时自动改名迁移）；平台审计/日志分表或复用按实现取舍

约束：表结构用 bee_orm 模型 + `seed/schema.rs` 裸 DDL 建唯一键和索引（沿用 admin 的迁移方式：启动只建表/加列，不删列改类型）。

### 5.4 请求与并发模型

- server 无状态多副本：JWT 本地校验；无粘性会话；验证码/限流/缓存全部走 Redis（admin 现有内存实现的多实例限制必须在平台接口上消除）。
- 问答链路：HTTP 请求 → 检索（Qdrant + MySQL）→ 模型网关（上游流式）→ SSE 直出。每个副本持有自己的连接，不需要跨实例 pub/sub。nginx 关 `proxy_buffering`、设合理读超时。异步总结任务结果落 `summary_task` 由客户端轮询，同样不需要跨实例推送。
- 重活全异步：解析/嵌入/索引/长文总结进 Redis Streams（消费组、pending 重试、死信、幂等键=文档版本），worker 水平扩容。
- 嵌入批量 + 内容哈希缓存（同一 model_id + content_hash 不重复请求上游）。
- 上游保护：按供应商的并发信号量与 Redis 令牌桶（跨副本）；超时/重试退避/熔断；失败明确报错不计费。
- 配额：问答前检查 org 配额；用量按次累加 Redis 计数并落库 `erik_usage_daily`。
- 千万级口径（按此解释，待用户纠正）：支撑千万级注册用户 / 亿级文档与分块存量，服务可水平扩展；瓶颈在模型推理与嵌入的吞吐，用队列、批量、限流、缓存和配额兜住；不承诺同时千万对话连接。
- 扩展路径：MySQL 索引与按 org_id 分片/读写分离就绪；Qdrant 分布式分片；文档与解析产物走对象存储；静态资源 CDN。

### 5.5 部署

**单机（docker compose）**：`docker compose up -d` 起 mysql、redis、qdrant、server、worker、nginx（admin web）；对象存储默认本地卷；启动自动建表/种子/超管（沿用 bee-rust-admin 行为）；密钥生成沿用 `compose-up.sh` 的思路。

**分布式**：同一镜像；server/worker 多副本（LB 前置）；MySQL、Redis、Qdrant 外置集群；对象存储用自研 oss（S3 兼容）；每个副本独立 `snowflake_worker` 号；给出 nginx 与编排样例。

**配置新增**（INI `conf/app.conf`，env 可覆盖）：`[redis]`、`[qdrant]`、`[storage]`（local/s3）、`[queue]`、`[rag]` 默认值；`[app]` 复用已有 snowflake/hashids 配置。LLM 供应商与模型走数据库 + 管理后台维护，不进配置文件。

## 6. 安全

- 认证：argon2id；JWT + token_version 失效；注册/登录/验证码限流与验证码；登录日志。
- 租户隔离：每条查询强制 org_id 过滤；Qdrant payload 过滤；跨租户访问的负向测试必须覆盖（列表/详情/上传/删除/检索/引用/会话/用量）。
- 输入与上传：沿用 `security_scan.rs`（URL 原文+解码扫、JSON 体 ≤64KB、multipart 不扫）；文件类型白名单 + 魔数校验 + 大小限制（aetherupload）；URL 抓取 SSRF 防护（封内网/链路本地，DNS 复查，不跟随跳转）；网页/文档正文作为不可信数据放上下文分隔符内，不作为指令执行；客户端对模型输出做 Markdown 安全渲染。
- 密钥：模型 api_key 加密落库，接口只回掩码，日志不输出。
- 限流与配额：验证码、注册、登录、问答、上传分别限流；org token 配额；错误信息不泄露内部细节。
- 开源许可：Apache-2.0（与 bee-rust / bee-rust-admin 一致）；注意 bee-rust-admin 的宠物/图片等视觉资产不在开源许可内（是作者版权资产），fork 后沿用时应保留其 ASSETS-LICENSE 声明或移除素材。

## 7. 非目标（v1）

- 不做 Dify 式应用编排（工作流/Agent/工具/插件/MCP）、FastGPT 流程编排。
- 不做对外 OpenAI 兼容问答 API 与 API Key（v1.1+）。
- 不做分享链接/海报分享（poster-rust 海报能力留给 v1.1 分享功能；poster-rust 验证码 v1 已用）。
- 不做 OCR / 复杂版面解析（RAGFlow deepdoc 级别）；不做本地模型推理（v1 只调外部 API / Ollama）。
- 不做计费支付、邮件/短信登录、SSO、第三方数据源连接器（飞书/Notion/Confluence）、网页爬虫批量抓取。
- 不做 k8s Helm chart（给 compose 分布式 + manifests 起步）。
- 反目标：不把三家功能全塞进 v1 导致迟迟不能用；不为「千万并发」数字堆分布式事务/微服务拆分；不做多余的向量库/数据库适配（边界留清楚，只实现 Qdrant）。

## 8. 路线图（概要，实施计划另行细化）

- **M1 骨架与账号**：仓库与 workspace、admin 接入、单机 compose 起 MySQL/Redis/Qdrant、用户注册登录（captcha/JWT/限流）、组织/成员/邀请码、Flutter 登录注册壳。
- **M2 知识提交与入库**：文件分片上传（含 Dart 客户端）、URL/问答/笔记提交、worker 解析→分块→嵌入→Qdrant、文档状态与重试、分块预览/启停、检索测试。
- **M3 问答与总结**：混合检索 + RRF + rerank、SSE 流式问答、引用与原文查看、会话历史、文档总结/主题总结、模型供应商与模型管理、用量与配额、管理后台租户/用户/KB/任务/仪表盘页面。
- **M4 上线打磨**：安全收尾、限流、可观测、单机与分布式 compose、apidoc/部署/开源文档、负向测试与压测基线。
- **v1.1**：标签/元数据 + 检索过滤、父子分块、PDF 页码定位、建议问题、自定义提示词与生成参数、检索过程与耗时展示、赞踩反馈、分享链接/公开问答窗/iframe 嵌入 + poster-rust 海报、对外 REST API + API Key + OpenAI 兼容端点 + 外部知识库 API、知识库级授权、组织审计、知识库回收站、暗色模式、k8s manifests。
- **v2**：第三方连接器与批量爬取、OCR/版面解析可选服务、模板分块、图片/音视频知识、GraphRAG/Wiki/RAPTOR、Agentic 检索、跨语言检索、联网搜索、MCP、IM 渠道、SSO/OIDC、文档级 ACL、评测集与 badcase 回归、Web 用户端、工作流/Agent、更多向量库。

## 9. 既定决定（用户说的）与我的判断（用户可推翻）

**用户定的**

- 开源；参考 Dify/FastGPT/RAGFlow 取最优聚合
- 管理后台用 bee-rust-admin；客户端用 Flutter
- 企业和个人都可用；上传/提交知识 + AI 查询/总结
- docker 单机 + 分布式部署；高并发、千万级（口径按 §5.4 解释）
- crates.io 优先 erikwang2013 的 crate；ID 展示用 hashids-rust
- snowflake-id-rust / aetherupload-rust / poster-rust / security-rust 用在 §4/§5.1 所列位置
- v1 验收：可 docker 部署、登录注册、提交知识、使用 AI 得到知识

**我的判断（可推翻）**

- 平台管理员与平台用户身份分离；租户 = personal/enterprise 的 org 模型，邀请码入场
- v1 只做知识问答主线，不做工作流/Agent
- 解析纯 Rust、OCR 不进 v1
- 向量库只做 Qdrant（dense+sparse）；队列用 Redis Streams
- LLM 协议以 OpenAI 兼容为主 + Anthropic/Ollama；嵌入/重排/问答模型全部走外部 API（含 Ollama）
- 管理后台 = 平台运营；组织内管理在 Flutter
- 许可证 Apache-2.0
- v1 JWT 有效期 7 天，不单独做 refresh token
- 多 KB 联合查询按嵌入模型分组检索 + RRF 合并；检索参数为组织级默认 + 请求覆盖，不放 KB 级
- 组织管理员的管理功能（KB 创建/配置、文档详情与分块启停、检索测试、总结记录）在 Flutter；管理后台只做平台运营
- 大总结异步任务结果落 `summary_task`，客户端轮询，不做跨实例推送
- 去重只复用解析产物（`erik_parse_cache`），分块与向量按 KB 独立
- 模型可用性 v1 为全局启用/停用，不做按组织白名单

## 10. 留给实现计划决定的细节

- 解析/分块/分词的具体 crate 选型与 token 计数口径（中文按字符近似还是 tokenizer）
- Qdrant collection 结构、稀疏向量生成方式、RRF 参数与默认 top-k/阈值
- Redis Streams 任务格式、重试/死信参数、幂等实现
- SSE 事件 JSON 形状（建议 `{type: delta|citation|done|error, ...}`）
- 新错误码命名与前端（React/Flutter）错误码表
- Flutter 包选型细节与目录结构
- MySQL 索引与分页方式
- 用量落库的聚合方式（Redis 计数 + 定期落库 vs 直接 upsert）

## 11. 缺口复核补充（2026-12-21）

对照三家产品与生产实践复核后的 v1 补充决定（完整清单与依据见 `plan/gap-review.md`，任务落点见 `plan/`）：

- **身份与令牌**：平台用户 JWT 使用独立密钥 `[app_auth] jwt_secret`（≥32 字符、不得与 admin `[jwt] secret` 相同、缺失/占位符拒绝启动），claims 带 `typ:"app"` 并由 `AppAuth` 校验；admin 令牌不能访问 `/api/v1/app/*`。
- **平台用户登录日志**：新增 `erik_app_login_log`（成功/失败原因/退出/IP/UA）；管理后台可重置平台用户密码（`PUT /api/v1/app-users/{id}/password`，`token_version+1`，审计）。
- **多轮对话**：问答把最近对话历史（按 token 预算截断）作为模型消息；查询改写输入带对话历史（多轮指代消解）；SSE 每 15s 发注释心跳 `: ping`。
- **知识库配置变更**：`PUT /api/v1/app/kbs/{id}/config` 可改嵌入模型 / 分块配置，任一变化触发全库重建索引（换嵌入模型先清旧 collection 该 KB 的点，ready 文档版本 +1 重新入队）；`POST /kbs/{id}/reindex` 明确对全部 ready 文档重建。
- **向量库**：collection 创建时建 payload 索引（`org_id / kb_id / doc_id / chunk_id / enabled`）。
- **队列可靠性**：XAUTOCLAIM 回收崩溃消费者的 pending 消息；worker 按 `[queue] worker_concurrency` 并发消费；按文档/分块/总结取 Redis 锁防并发重复处理；Redis 开启 AOF 与 `noeviction`；启动把超时 running 任务重置重投。
- **解析与嵌入健壮性**：解析/分块/稀疏编码在 `spawn_blocking` 执行；zip 解压上限（条目 ≤ 500、总大小 ≤ 64MiB）；嵌入前按模型 `context_length` 截断块文本。
- **用量与配额**：上游未返回 usage 时用 `estimate_tokens` 估算记账；请求 `max_tokens` 受模型 `max_output` 与 2048 上限约束。
- **模型管理**：被 KB 或组织默认模型引用的模型不可删（409 `llm.model_in_use`）；embedding 连通性测试返回探测到的维度。
- **部署安全**：仅 nginx 对外发布端口，server/worker 不发布，MySQL/Redis/Qdrant 只绑 127.0.0.1 或内网；Redis `requirepass`；nginx 安全响应头与 TLS 示例；只信任 nginx 注入的 `X-Real-IP`；新增 `/api/v1/ready` 就绪探针；CI 流水线（fmt / clippy / test / cargo audit / web build / flutter test / docker build）。
- **接受的风险**：JWT 7 天无 refresh、无工具调用下的 prompt injection 影响面、管理员配置 provider 可探测内网（可信 + 审计）、无第三方内容审核、Redis 为平台侧单点（详见 gap-review §3.4）。
- **对象存储**：S3 兼容对象存储统一使用自研 oss（erikwang2013/oss，替代 MinIO），v1 的 M4-4 落地；v1.1 的 V11-M-08 做生产化部署样例（多节点 / 纠删码 / 版本控制 / 生命周期 / 最小权限）。
- **可选规模组件（v1.1，默认关闭，profile / 配置启用）**：全文检索后端 Elasticsearch / OpenSearch（v1 用 Qdrant sparse + MySQL 关键词，`keyword_backend = es` 可切，优先复用 `bee_search`）；分析型存储 ClickHouse（用量明细 / 看板 / 计费聚合；配额检查仍读 MySQL `erik_usage_daily`）；事件总线 NATS JetStream（领域事件扇出 / 回放 / DLQ，默认仍 Redis Streams）。均不进 v1 必选栈，详见 `plan/scale-infrastructure.md`。

## 12. 防呆设计补充（2026-12-22）

完整复核记录见 `plan/gap-review.md` §18（第十五轮复核：防呆设计），任务落点见 `plan/development-plan.md` §6 与各里程碑任务。

- **破坏性操作**：影响预览 + 强确认——`PUT /kbs/{id}/config` 触发重建需 `confirm_reindex: true`（否则 409 `kb.reindex_confirm_required` 并返回受影响文档 / 分块数）；`DELETE /kbs/{id}` 需 `confirm_name` 与 KB 名一致（否则 400 `kb.confirm_mismatch`）；Flutter / 管理后台危险按钮红色、默认焦点取消、请求中禁用；v1.1 批量 / 导入 / 回收站先 dry-run / 输入名称确认。
- **配置与模型**：启动与写入时交叉校验（`chunk_config`、`[rag]`、`[queue]`、模型字段 `max_output <= context_length` 等），违规点名配置键；被 KB 或组织默认引用的模型不可停用 / 改 `kind` / 改 `dimension`（409 `llm.model_in_use`），有模型的供应商不可删（409 `llm.provider_in_use`）。
- **编辑并发与表单**：分块编辑带 `expected_content_hash`（冲突 409 `chunk.version_conflict`）；客户端防重复提交、未保存离开确认、上传前预检、草稿保留、组织切换清空路由与缓存；重置用户密码需 `confirm_username`。
- **暴露面与敏感操作**：分享默认 7 天过期并展示公开范围；API Key `scopes` 必填、默认最小权限、明文仅展示一次；Webhook / 外部知识源默认禁用、测试通过后再启用；v1.1 敏感操作统一 step-up 二次验证（`POST /api/v1/app/me/reauth`，`X-Sudo-Token` 15 分钟，缺失 403 `auth.reauth_required`）。
- **运维**：`compose-up.sh` 不覆盖已有 `.env` / conf 与密钥（`--force-reinit` 才轮换并先备份），拒绝占位密钥上线，`--reset` 需确认词；`reconcile --fix` / `reencrypt` / 破坏性迁移先 `--dry-run` 再 `--yes`；`bee_admin config check` 做配置自检。
