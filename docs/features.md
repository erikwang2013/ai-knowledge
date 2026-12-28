# ai-knowledge 功能说明

> 日期：2026-12-21 · 更新：2026-12-28 · 状态：M1、M2 与模型管理已实现；v1.3.3 增加一键安装脚本；v1.3.4 修复安全/交互问题并补齐测试；v1.3.5 补齐客户端验证码交互、API 接口域名运行时配置、Webhook IP 钉定、分布式任务锁、异步存储与内容长度上限；v1.3.6 完成安全与运维加固、队列可靠性修复以及 Flutter / 管理后台 / 站点交互完善（当前版本 v1.3.6）；M3 剩余（问答与总结）、M4 为规划（本文档描述 v1 功能范围与后续规划）
> 配套：[项目规划](planning.md) · [项目架构](architecture.md)

![功能地图](diagrams/features.svg)

## 1. 账号与组织（M1 已实现）

| 功能 | 说明 |
|---|---|
| 注册 | 用户名（唯一）+ 密码 + 图形验证码（poster-rust：点击 / 旋转 / 滑块随机切，Flutter 客户端为交互式验证码）；密码 argon2id；注册即自动创建个人组织 |
| 登录 / 登出 | JWT（jwt-rust，含 uid + `token_version`，有效期 7 天可配置）；令牌存 flutter_secure_storage；过期重新登录 |
| 会话失效 | 改密 / 禁用 / 登出 → `token_version + 1`，旧令牌立即失效 |
| 个人组织 | 每个用户注册即有，自己独占 |
| 企业组织 | 用户可创建企业组织成为 owner；owner / admin 生成与撤销邀请码，成员凭邀请码加入；角色 `owner / admin / member` |
| 组织管理 | 成员列表、角色调整、移除成员、修改昵称与密码、组织切换（我的用量随 M3） |
| 防护 | 验证码 / 注册 / 登录接口限流（security-rust Throttle，Redis 共享存储）；登录记录；密码错误锁定策略 |

## 2. 知识库与知识提交（M2 已实现）

**知识库（KB）**：组织内可建多个（M2 已实现）。KB 配置只有：名称、描述、嵌入模型、分块配置。换嵌入模型或改分块配置必须重建索引（界面提示；API 需带 `confirm_reindex`）。检索参数不放在 KB 上，统一为组织级默认 + 单次请求覆盖。

**四种提交方式**：

| 方式 | 说明 |
|---|---|
| 文件上传 | 支持 PDF、DOCX、XLSX、PPTX、Markdown、TXT、HTML、CSV；走 aetherupload-rust：分片追加、断线续传、MD5 秒传、MIME 魔数校验、大小 / 扩展名白名单；Flutter 端实现 2.0 协议 Dart 分片客户端 |
| 网页 URL | 服务端抓取（SSRF 防护：默认仅允许公网地址，测试可配 `[rag] allow_loopback_fetch` 放行回环；封私网 / 链路本地地址、DNS 解析后复查并把连接固定到已校验 IP，防 DNS 重绑定；不跟随重定向；上限 2 MB / 10 s）→ 正文抽取 → 转 Markdown |
| 问答对 | 手工填问题（≤ 2000 字符）+ 答案（≤ 20000 字符），直接成为一块（QA 模式）；超限返回 400 |
| 笔记 | Markdown / 纯文本（≤ 100000 字符），按分块策略切块；超限返回 400 |

**去重语义**：

- 同组织内按内容 MD5 缓存**解析产物**（`erik_parse_cache`，同内容只解析一次）。
- 分块与向量不跨 KB 共享（各 KB 嵌入模型 / 分块配置可能不同）：同一份文件上传到不同 KB，各自一条 `erik_kb_document`、各自切块向量化。
- 同一 KB 内重复上传直接拒绝。
- 删除文档时删除它的分块与向量；解析产物与原件在没有其他文档引用时一并清理。

## 3. 解析与分块（M2 已实现）

**文档处理状态机**：`pending`（已提交）→ `parsing`（解析 / 去重 / 分块）→ `indexing`（嵌入 + 写 Qdrant）→ `ready` / `failed`（记录可读错误原因，可重试）。

- **解析**：v1 用纯 Rust 解析器（M2 已实现），解析为规范化 Markdown / 结构块（保留标题路径、表格）。格式：PDF（文本层，`pdf-extract`，默认上限 2000 页可配 `[rag] pdf_max_pages`）、DOCX / PPTX（`zip` + `quick-xml`）、XLSX（`calamine`）、HTML（`scraper` + `html2text`）、Markdown / TXT / CSV。扫描件 PDF（无文本层）解析不到文本 → 明确失败原因「需要 OCR，v1 不支持」。OCR / 复杂版面（RAGFlow deepdoc 级别）作为 v2 可选解析服务。
- **分块策略 v1**：
  - 结构感知：按标题层级 / 段落切分，目标 token 数 + 重叠，最大 / 最小阈值；token 估算口径为中文（CJK）按 1 字符 = 1 token、其余按 4 字符 ≈ 1 token；
  - QA 模式：一问一答一块；
  - 表格整表保留，超长表格按行切分并在每片重复表头。
- **文档上限**：单文档分块数 ≤ `[rag] max_chunks_per_doc`（默认 2000）、估算 token 总数 ≤ `[rag] max_doc_tokens`（默认 2,000,000）；解析超时 `[rag] parse_timeout_secs`（默认 120s）。
- **分块管理**：以 MySQL `erik_kb_chunk` 为真源；可预览、启停、**编辑 / 新增 / 删除**（文字改动后该块重嵌入，重嵌入前重读分块并校验 `content_hash`，内容已变则跳过陈旧任务；编辑带 `expected_content_hash` 并发保护）；启停分块时若 Qdrant collection 尚不存在按成功处理；可对文档重试或重建索引（复用 `erik_parse_cache` 重切块 + 重嵌入）；提供**检索测试**（输入 query 看 top 片段与分数）。
- **管理入口**：组织成员在 Flutter 操作（知识库页 → 文档详情；写操作要求 owner / admin）；平台管理后台的跨租户知识库页面随 M3 剩余部分提供。

## 4. 检索（检索测试 M2 已实现；rerank / 查询改写 / 多 KB 联合检索随 M3）

- **混合检索**：dense 向量（embedding）+ sparse BM25（中文分词）→ RRF 融合 → 可选 rerank（rerank 模型，网关已支持 OpenAI 兼容 `/rerank` 与连通性测试）→ top-k + 上下文 token 预算裁剪。
- **多知识库联合查询**：选中的 KB 按嵌入模型分组，每个模型各算一次查询向量、检索自己的 collection，结果用 RRF 合并后统一 rerank。
- **检索参数归属**：top-k、混合权重、rerank 开关、相似度阈值、查询改写开关、无命中兜底策略是**组织级默认**（`org.default_retrieval_config`）+ 单次请求可覆盖，不是 KB 级。
- **查询处理**：可选的查询改写 / 多查询（走 chat 模型，请求级开关；随 M3）。
- **引用溯源**：检索命中的 chunk 以 MySQL 正文为准；回答带 [1][2] 引用标记，引用列表含文档标题、片段原文、标题路径 / 页码，点击可看原文片段。
- **检索测试**：与正式问答共用同一检索内核；只读、不调用 chat 模型、不计 token 配额；返回片段、分数与各阶段耗时，用来调参和排查「为什么没答出来」。M2 已实现 `POST /api/v1/app/kbs/{kb_id}/retrieve-test`：embedding → dense + sparse 召回 → RRF → MySQL 回表，支持 `top_k`（≤100）与 `config_override`；问答链路中的 rerank 与查询改写随 M3 剩余部分接入（`ai_llm` 的 rerank 调用与连通性测试已在 v1.3.0 就绪）。

## 5. 问答与总结（M3 规划）

### 5.1 问答

- 用户在 Flutter 选择一个或多个知识库 → 提问 → 服务端混合检索 → 组装上下文 → 流式生成（SSE）→ 回答带引用标记。
- **无命中兜底**：默认明确回答「知识库中没有找到相关内容」；知识库允许时用通用模型回答并标注「非知识库内容」。
- **会话**：会话列表、消息历史（按 snowflake id 游标分页）、重命名 / 删除、停止生成。
- **流式协议**：SSE 事件建议 `{type: delta | citation | done | error}`；上游失败或用户取消 → `error`，不记用量。

### 5.2 总结

- **文档总结**：选一份或多份文档做总结。能放进上下文预算时与问答一样同步 SSE 流式返回；大文档 / 多文档走 map-reduce（分块总结再汇总），进 worker 异步执行。
- **异步总结**：写 `summary_task`（状态、进度、结果、引用），进度与结果落库，Flutter 按任务 id 轮询（不需要跨实例推送，断线重新取即可），完成后在「总结记录」回看。
- **主题总结**：针对一个问题跨知识库归纳（走检索 + 生成，引用照常）。

## 6. 模型接入（供应商网关）

- **管理后台维护**（v1.3.0 已实现）：**供应商**（`erik_llm_provider`：OpenAI 兼容 base_url + api_key、Anthropic、Ollama；api_key 用 AES-256-GCM 加密落库、接口只回末四位掩码，预留 `rate_limit_rps` / `max_concurrency` 配置）与**模型**（`erik_llm_model`：模型名、用途 chat / embedding / rerank、维度、上下文长度、最大输出、是否默认、启用）。管理后台 `/kb/model` 与 `/api/v1/llm-providers`、`/api/v1/llm-models` 提供 CRUD、国内外主流供应商预设（OpenAI、Anthropic、Gemini、OpenRouter、Groq、Mistral、xAI、DeepSeek、通义千问、智谱 GLM、Kimi、豆包、MiniMax、百度千帆、腾讯混元、硅基流动、百川、零一万物、Ollama、vLLM）与连通性测试；被知识库 / 组织引用的模型不可停用、删除或修改关键字段（改维度前检查旧向量集合点数）；`GET /api/v1/app/models` 返回已启用模型。
- **可用性**：v1 只做平台级全局启用 / 停用（启用即所有组织可用），不做按组织白名单；组织管理员设置本组织默认问答模型（`org.default_chat_model_id`）与默认检索参数当前仅提供组织 API（Flutter / 管理后台界面尚未提供）。
- **网关能力**（v1.3.0 已实现）：chat 流式（SSE 事件解析：OpenAI 兼容 delta / usage、Anthropic Messages 事件流）、embedding（批量 32 条，内容哈希缓存 TTL 7 天 ±10% 抖动 + 单飞锁，缓存键与单飞锁包含 `context_length`，记录 `erik_usage_daily` / `erik_usage_log`，用量仅在成功提交后记账）、rerank（OpenAI 兼容 `/rerank` 按索引对齐分数）；超时 60s、瞬时错误重试退避（默认 2 次）、按供应商进程内并发信号量与 Redis RPS 限流（chat 流持有并发许可直到流结束）、连通性测试（chat 取首个流事件 / embedding 探针 / rerank 探针）；v1.3.6 起供应商 `base_url` 校验拒绝链路本地 / 云元数据 / 未指定 / 组播目标（回环与私网地址保留用于 Ollama / 自建模型），HTTP 客户端禁用重定向，错误信息不包含上游响应正文摘要。管理后台配置即时生效。
- **协议**：以 OpenAI 兼容为主（覆盖国内外主流模型与 Ollama），Anthropic Messages 单独适配（`x-api-key` + `anthropic-version: 2023-06-01`）；流式 SSE 采用字节缓冲解析（跨 chunk 的 UTF-8 安全），LLM 调用集中在 `ai_llm` crate。

## 7. 用量与配额（M3 规划）

- 每次模型调用记录 org / user / model / 用途 / prompt_tokens / completion_tokens。
- 组织有月度 token 配额；问答前检查配额，超额拒绝并返回明确错误。
- 用量按次累加 Redis 计数并落库 `erik_usage_daily`；管理后台可调配额、看用量趋势与明细。

## 8. 管理后台（bee-rust-admin 扩展）

沿用 bee-rust-admin 的 Rust 服务端与 React 管理前端。当前管理后台已有系统管理页面（仪表盘、管理员、角色、菜单、部门、登录日志、审计日志、字典、任务、公告、配置、导出、通知、附件等）、个人中心与模型管理页面 `/kb/model`（供应商预设、地址 / 密钥配置、模型 CRUD、连通性测试、引用保护，权限码 `kb:model:list/add/edit/remove/test`）；v1.3.6 起下载错误会给出明确提示（附件下载校验 JSON 错误信封）、网络 / 超时错误本地化、窄屏自适应侧边栏与登录页、验证码支持键盘与语义无障碍、401 跳转登录后保留原目标页、弹窗防重复提交、通知铃铛无障碍，并修复组织切换角色文案、`/profile` 面包屑与导出轮询竞态。租户 / 平台用户目前仅有管理 API、没有前端页面，平台知识库 / 文档 / 分块 / 检索测试 API 已就绪，`kb_requeue_stuck` 补偿入队内置任务已提供；知识库 / 任务队列 / 用量运营页面尚未提供，随后续里程碑补齐：

- 租户管理（组织列表、状态、配额、用量）
- 平台用户管理（查询、禁用）
- 知识库管理（跨租户查看、统计、禁用、文档 / 分块查看、重试 / 重建索引、检索测试）
- ~~模型供应商与模型管理（含连通性测试）~~（v1.3.0 已交付）
- 任务队列（解析 / 索引 / 总结任务状态、失败原因、重试）
- 用量统计（按租户 / 模型 / 时间的 token 用量与问答量）
- 仪表盘计数扩展（租户、用户、知识库、文档、今日问答、用量趋势）
- 复用现有：统一 `{code, msg, data}` 信封与错误码 `err`、`hid.rs` 的 hashids 短 ID、RBAC 菜单 + 按钮权限、部门数据权限、审计日志、系统配置、定时任务、附件中心、导出中心

### 8.1 运维与数据治理（v1.3.1 / v1.3.2 / v1.3.6 加固）

| 能力 | 说明 |
|---|---|
| 一键安装 | `scripts/install.sh`：支持仓库内执行与 `curl -fsSL .../scripts/install.sh \| bash`；Linux 下自动安装缺失依赖（基础包 + Docker 官方脚本），远程模式默认克隆 `v1.3.6` 标签、调用 `deploy/compose-up.sh` 并轮询 `/api/v1/health`；支持 `--dir` / `--branch` / `--no-deps`；v1.3.6 起固定默认 Docker 安装脚本 SHA-256（校验失败中止；自定义 URL 必须显式提供 `AIK_DOCKER_INSTALL_SHA256`），并由精确标签推导 `APP_VERSION` |
| 部署配置与升级 | `compose-up.sh` 按数据逐行解析 `deploy/.env`（不执行文件内容），对 MySQL 密码做 DSN 百分号编码，Redis 密码写入只读挂载的 `deploy/conf/redis.conf`（目录 0700，不出现在命令行 / 环境变量 / 健康检查参数中），生成随机 `METRICS_TOKEN` 注入 server，`APP_VERSION` 未设置时由精确 git 标签推导；升级前备份与回滚步骤见 `deploy/README.md` |
| 构建可复现 | `Cargo.lock` 与 `app/pubspec.lock` 已提交跟踪，Docker 构建与 CI 使用 `--locked`；CI 的 docker job 构建 `admin/web` 镜像并校验 compose 配置；`scripts/check-site.sh` 在 `site/` 缺失时失败（`AK_ALLOW_NO_SITE=1` 可跳过）并校验除 404 外全部页面已被 sitemap 与搜索索引覆盖 |
| 数据备份 | `db_backup`（`mysqldump --single-transaction` → `.sql` + `.sha256`，0600）、`uploads_backup`（`tar.gz` 打包上传目录，排除 `backups/`、`exports/`、`*.part` → `.tar.gz` + `.sha256`）；均按 `[backup] keep` 清理旧份 |
| 备份校验与镜像 | `backup_verify` 校验最新备份存在、非空、sha256 一致、年龄未超过 `[backup] verify_max_age_hours`（默认 30）及镜像副本一致；失败写 `job_log` 并触发 Webhook `backup.failed`；Webhook 出站有意允许回环 / 私网目标（自托管 / 内网接收方），仅拦截链路本地 / 未指定地址，任一解析结果命中即拒绝；连接固定到已校验 IP、禁用重定向与环境变量代理，防 DNS 重绑定；`[backup] mirror_dir` 复制独立第二份（默认 compose 拆分 `backups-data` / `backups-mirror-data` 卷） |
| 定时任务并发 | server 内置调度与手动触发使用 Redis 分布式互斥锁按任务 code 跨实例互斥（多 server 部署不重复执行；Redis 不可用时退回进程内互斥） |
| 本地对象存储 | `[storage] driver=local` 的读写与列目录使用异步非阻塞文件 I/O，不阻塞异步运行时 |
| 部署配置权限 | `deploy/compose-up.sh` 将 `deploy/conf` 目录设为 0700（`app.conf` 与 `redis.conf` 为 0644 供容器读取），其他宿主机用户无法进入目录读取密钥 |
| PITR | compose 的 MySQL 开启 ROW binlog（保留 7 天），配合全量 dump 可做时间点恢复；`.env` / `app.conf`（含 `ENCRYPT_KEY`）单独加密备份 |
| 表增长治理 | `log_retention`（90 天）、`usage_log_clean`（`[usage] retain_days` 默认 180 天，`erik_usage_daily` 长期汇总）、`kb_job_clean`（`[queue] job_retain_days` 默认 30 天，仅清终态）、`export_clean`、附件/头像孤儿清理；`parse_cache` / 对象孤儿由删除补偿与 worker 清扫兜底 |
| 监控 | `/metrics` 除 HTTP 指标外输出 `db_table_size_bytes` / `db_table_rows_est`（Prometheus，60s 缓存）；v1.3.6 起支持可选 Bearer 令牌 `[metrics] token` / `BEE_ADMIN_METRICS_TOKEN`（环境变量优先，空值保持旧的不鉴权行为；compose 生成 `METRICS_TOKEN` 注入）；运维文档见 [operations.md](operations.md) |
| 表前缀 | 全部数据库表统一 `erik_` 前缀；启动迁移自动把旧无前缀表 RENAME 为 `erik_*` 并保留数据 |
| 业务关停开关 | `[features]`：平台 API 总开关 + 管理后台登录 / 非超管关停 / 平台用户关停 / 平台登录 / 平台注册 + 组织创建/加入/管理、KB 写、文档提交、文件上传、URL 提交、QA/笔记提交、检索测试、模型管理、模型连通性测试子开关；关停返回 503 `feature.disabled`（读接口保留；单账号禁用在管理员 / 平台用户状态接口）。`[app_auth] registration_mode` 控制注册（open / invite_only / closed）；`[queue] worker_enabled` 控制 worker 消费；详见 [operations.md](operations.md) |
| 队列与进程可靠性（v1.3.6） | worker 启动校验心跳配置（`heartbeat_secs > 0`、心跳毫秒数 < 600s 锁 TTL、`reclaim_idle_ms > heartbeat*1000`，非法拒绝启动）；解析超时并发由进程级信号量限制；用量仅在提交成功后记账；回收不阻塞主循环并跳过新近 / 延迟中的 running 任务；到期任务入队使用原子条件认领并逐行处理错误；server 与 worker 处理 SIGTERM 优雅退出；分块启停遇到不存在的 Qdrant collection 视为成功 |
| 静态站点（v1.3.6） | 搜索请求失败显示错误与重试而非「无匹配」；页脚语言链接跟随当前页面；英文页灯箱补齐 aria 标签；搜索高亮安全转义 |

## 9. Flutter 客户端

- 平台：Flutter 3.x，Android / iOS 为主（代码保持 Web / Desktop 可编译，不投入适配）。
- **已实现（v1.2.0 / v1.3.0 兼容）**：
  - 启动 / 登录 / 注册（交互式图形验证码：滑块 / 旋转 / 点击，支持键盘与语义无障碍）；组织切换
  - 运行时配置 API 接口域名（服务器地址）并持久化；Android 发布构建要求 HTTPS（`http://` 会明确提示仅支持 HTTPS；仅 debug / profile 清单允许本地 HTTP 明文）；iOS 通过 ATS `NSAllowsLocalNetworking` 仅放行本地网络、不开启 `NSAllowsArbitraryLoads`；生产 / 发布部署应使用 HTTPS
  - 知识库列表 / 创建 / 详情（名称、描述、嵌入模型、分块配置；v1.3.6 支持加载更多分页）；文档列表与处理状态
  - 提交知识：文件分片上传（aetherupload 2.0 Dart 客户端）、网页 URL、问答对（问题 ≤ 2000 / 答案 ≤ 20000 字符）、笔记（≤ 100000 字符）
  - 文档详情：分块预览 / 启停 / 编辑增删（单块重嵌入，保存期间分块弹层不可关闭）、重试 / 重建索引；处理中约每 3 秒自动轮询并支持下拉刷新（v1.3.6）
  - 检索测试：输入 query 查看命中片段、分数与耗时
- **构建与签名**：Android 发布签名通过不提交仓库的 `key.properties` 或环境变量配置，不使用 debug 密钥；Android 发布构建要求 HTTPS（`http://` 会明确提示仅支持 HTTPS；仅 debug / profile 清单允许本地 HTTP 明文），iOS 通过 ATS `NSAllowsLocalNetworking` 仅放行本地网络、不开启 `NSAllowsArbitraryLoads`；生产 / 发布部署应使用 HTTPS。
- **规划（M3 及后续）**：
  - 聊天页：SSE 流式、引用卡片与原文查看、停止生成、历史会话
  - 总结：选文档 / 知识库；总结记录
  - 我的：账号、成员与邀请码管理、组织默认问答模型与检索参数（当前仅 API，界面随后提供）、用量
- 不承担平台管理后台功能。

## 10. 后续规划

**第一批迭代（规划代号 v1.1）**：邮件通知体系（邮箱绑定验证、找回密码、新设备登录提醒、邮件邀请成员、解析失败 / 总结完成 / 配额预警事件邮件、通知偏好）、标签 / 元数据 + 检索过滤、父子分块、PDF 页码定位、建议问题、自定义提示词与生成参数、检索过程与耗时展示、赞踩反馈、分享链接 / 公开问答窗 / iframe 嵌入 + poster-rust 海报、对外 REST API + API Key + OpenAI 兼容端点 + 外部知识库 API、知识库级授权、组织审计、知识库回收站、可选规模组件（ES/OpenSearch 全文检索、ClickHouse 用量分析、NATS 事件总线）、暗色模式、k8s manifests。

**v2**：第三方连接器与批量爬取、邮箱入库（IMAP / 转发地址）、定期邮件摘要、OCR / 版面解析可选服务、模板分块、图片 / 音视频知识、GraphRAG / Wiki / RAPTOR、Agentic 检索、跨语言检索、联网搜索、MCP、IM 渠道、SSO / OIDC、文档级 ACL、评测集与 badcase 回归、Web 用户端、工作流 / Agent、更多向量库。

## 11. 非目标（v1 明确不做）

工作流 / Agent / 插件 / MCP 编排；OCR 与复杂版面解析；对外 OpenAI 兼容问答 API 与 API Key；分享链接与海报；计费支付；邮件 / 短信登录、SSO；第三方数据源连接器；k8s Helm chart。
