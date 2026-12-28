# ai-knowledge 项目架构

> 日期：2026-12-21 · 更新：2026-12-28 · 状态：M1、M2 与模型管理已实现；v1.3.3 增加一键安装脚本与精简静态站点；v1.3.4 修复 SSRF DNS 重绑定、检索长度、worker 配置与管理后台/站点交互问题；v1.3.5 补齐 Flutter 交互式验证码与 API 接口域名运行时配置、Webhook IP 钉定、Redis 分布式任务锁、异步本地存储与内容长度上限；v1.3.6 加固安全与运维（LLM 供应商接口地址校验与禁用重定向、`/metrics` 可选 Bearer 令牌、部署脚本按数据解析 `.env` / Redis 只读配置 / Docker 安装脚本哈希校验、锁文件跟踪与 `--locked` 构建），并修复队列心跳校验、解析并发上限、SIGTERM 优雅退出等可靠性问题（当前版本 v1.3.6）；M3 剩余、M4 为规划
> 配套：[项目规划](planning.md) · [功能说明](features.md) · [技术架构](technical-architecture.md) · [业务请求周期](request-flows.md)

![项目架构图](diagrams/architecture.svg)

## 1. 架构总览

平台采用「**客户端 → 接入层 → 应用服务 → 数据与检索 → 外部模型服务**」的分层架构，服务端是 Rust 模块化单体，拆成 `server`（`bee_admin`）与 `worker`（`ai_worker`）两个二进制，同一镜像两个入口，均可水平扩副本。

| 层 | 组成 | 职责 |
|---|---|---|
| 客户端层 | Flutter 客户端（Android / iOS）；React 管理后台（bee-rust-admin 前端） | 个人与企业用户使用知识库、问答、总结；平台运营方通过管理后台系统管理页面与模型管理（`/kb/model`）运营平台（租户 / 平台用户 API 已就绪，知识库 / 用量运营页面随后续里程碑提供；开放 API 为 v1.1 规划） |
| 接入层 | nginx / 负载均衡 | 管理后台静态站点、`/api` 反向代理、SSE 流式透传（关闭缓冲）、TLS；多副本无粘性会话 |
| 应用服务层 | `server`（bee_admin 二进制，多副本无状态）；`ai_worker`（worker 二进制，多副本） | server 承担账号组织、知识库/文档/分块 API、检索测试、问答 SSE 网关、总结、用量配额审计、平台管理 API；worker 承担解析、分块、嵌入、索引写入与长文总结（解析/分块/嵌入/索引 M2 已实现，问答 SSE/总结随 M3） |
| 领域能力层 | `ai_core`、`ai_llm`、`ai_index`（纯 Rust 库） | 解析器/分块/检索融合/提示词/引用；模型供应商网关（embedding 批量、chat 流式、rerank 与连通性测试已实现）；Qdrant 与对象存储适配（本地卷已实现，异步非阻塞文件 I/O；S3 随 M4）。server 与 worker 共用 |
| 数据层 | MySQL 8.4、Redis 7、Qdrant、对象存储 | MySQL 为业务与分块真源；Redis 做缓存、Streams 队列、验证码、限流与配额计数；Qdrant 存 dense + sparse 向量；对象存储存原件与解析产物 |
| 外部依赖 | 模型服务（OpenAI 兼容 API / Anthropic / Ollama） | 经 `ai_llm` 统一网关调用：chat 流式、embedding、rerank |

## 2. 身份与租户模型

平台有两类彻底分离的身份：

1. **平台管理员**：沿用 bee-rust-admin 的 `admin` 身份、菜单 + 按钮级权限码、部门数据权限、审计日志；登录 React 管理后台。
2. **平台用户**（企业和个人）：在 Flutter 客户端注册登录；数据在 `erik_user_account` 表；不登录管理后台。

租户模型：

- `erik_org`：`kind = personal | enterprise`。注册即自动拥有一个个人组织；可创建企业组织（成为 owner），或凭邀请码加入企业组织。
- `erik_org_member`：org_id + user_id + role（`owner` / `admin` / `member`）。
- 数据库表统一使用 `erik_` 前缀（管理后台表 `erik_admin` / `erik_role` / `erik_menu` / `erik_dept` 等，平台表 `erik_user_account` / `erik_knowledge_base` / `erik_kb_chunk` 等）；旧库启动时自动改名迁移。
- 知识库属于组织；所有知识相关表带 `org_id`，所有查询强制按 org 过滤；Qdrant 检索在 payload 上用 `org_id` / `kb_id` / `enabled` 过滤。
- 个人、企业之间严格隔离；平台管理员通过管理后台 API 跨租户查看（当前管理后台 Web 提供系统管理页面与模型管理 `/kb/model`，租户 / 平台用户 / 知识库 / 用量运营页面尚未提供，其中租户与平台用户 API 已就绪）。

```
平台管理员 ──► React 管理后台 ──► 平台管理 API（跨租户、审计）
平台用户   ──► Flutter 客户端 ──► 用户 API（org_id 隔离）
                                      │
                         org(personal | enterprise)
                          ├── erik_org_member (owner / admin / member)
                          ├── erik_org_invite（邀请码）
                          └── erik_knowledge_base ──► erik_kb_document ──► erik_kb_chunk
```

## 3. 仓库与模块结构

```
ai-knowledge/
├── admin/                 # Rust 服务端（起点 = 复制 bee-rust-admin，包名 bee_admin）
│   ├── src/               #   RBAC 管理后台（含模型管理 API api/v1/llm-*）+ 平台用户 API（api/v1/app：账号/组织/知识库/文档/分块/检索测试）
│   └── web/               #   React 19 + Ant Design 6 管理前端（已含 /kb/model 模型管理；租户/知识库/任务/用量页面随后续里程碑）
├── crates/
│   ├── ai_store/          # 平台数据模型（admin 与 worker 共用）、新表 DDL、雪花发号
│   ├── ai_core/           # 解析器（PDF/DOCX/XLSX/PPTX/MD/TXT/HTML/CSV）、分块、稀疏编码、RRF、检索配置
│   ├── ai_llm/            # 模型供应商网关：chat 流式 / embedding 批量 / rerank / 重试退避 / 并发与 Redis 限流 / 连通性测试
│   ├── ai_index/          # Qdrant 适配（dense + sparse）、对象存储适配（本地卷；S3 随 M4）
│   └── ai_worker/         # worker 二进制：Redis Streams 消费、解析 → 分块 → 嵌入 → 索引（M2）；总结 map-reduce 随 M3
├── app/                   # Flutter 客户端（Android / iOS）
├── deploy/                # 单机 compose、配置模板与一键启动脚本（服务端 Dockerfile 位于仓库根目录）
├── scripts/               # 一键安装脚本 install.sh（依赖检查 / 克隆仓库 / 调用 deploy/compose-up.sh）
├── docs/                  # 项目文档与 SVG 图
└── Cargo.toml             # workspace
```

服务端 = `admin` 二进制（多副本无状态）；worker = `ai_worker` 二进制（多副本）。两者共用 MySQL / Redis / Qdrant 与 `ai_*` 库 crate。

## 4. 部署架构

### 4.1 单机（docker compose）

`docker compose up -d` 拉起：`mysql`、`redis`、`qdrant`、`server`、`web`（nginx + admin web 静态站点）。对象存储默认本地磁盘卷；首次启动自动建表、写种子与超管（沿用 bee-rust-admin 行为）；`scripts/install.sh` 负责依赖准备与一键安装（v1.3.6 起强制校验 Docker 安装脚本 SHA-256、默认克隆 v1.3.6 标签并推导 `APP_VERSION`），`compose-up.sh` 负责生成密钥、渲染配置并校验（`deploy/conf` 目录权限 0700，`app.conf` 为 0644 供容器 uid 10001 读取；按数据解析 `.env`、对 MySQL 密码做 DSN 百分号编码、Redis 密码写入只读挂载的 `conf/redis.conf`、生成 `METRICS_TOKEN`、`APP_VERSION` 未设置时由精确 git 标签推导）。升级前备份与回滚步骤见 `deploy/README.md`。`ai_worker` 随服务端镜像构建在 `/app/ai_worker`，当前单机 compose 尚未接入常驻 worker 服务（计划 M4-3），需要入库时手动启动（见 `deploy/README.md`）；未运行 worker 时文档停留在 `pending`。

```
Flutter App ─┐
             ├─► nginx :80/:443 ─► server :8080 ─┬─► MySQL
React Admin ─┘                └─► ai_worker ────┼─► Redis 7
                                                 ├─► Qdrant
                                                 └─► 本地卷 / 对象存储
```

### 4.2 分布式

同一镜像多副本：

- `server` 多副本置于 LB 之后（无状态、无粘性会话；验证码、限流、缓存全部在 Redis）。
- `worker` 多副本同消费组消费 Redis Streams，水平扩容解析与嵌入吞吐。
- MySQL（主从/读写分离）、Redis（哨兵/集群）、Qdrant（分片/副本）外置；对象存储使用自研 [oss](https://github.com/erikwang2013/oss)（S3 兼容，替代 MinIO；也可接云 S3）。
- 每个 `server` / `worker` 副本配置独立的 `snowflake_worker` 号，避免重复 ID；worker 可用 `AK_SNOWFLAKE_WORKER` / `AK_SNOWFLAKE_DC` 环境变量覆盖配置（默认单机 worker 命令使用 `AK_SNOWFLAKE_WORKER=2`）。
- SSE 直连：每个 server 副本持有自己的上游连接，不需要跨实例 pub/sub；异步总结结果落库由客户端轮询。

### 4.3 扩展路径

- **API 层**：无状态水平扩展；按 org_id 建索引，MySQL 具备按 org 分片 / 读写分离的演进路径。
- **重活异步**：解析、嵌入、索引、长文总结全部进队列，不占用 HTTP 请求线程（M2 已实现解析 / 分块 / 嵌入 / 索引队列；长文总结随 M3）。
- **上游保护**：嵌入批量 + 内容哈希缓存；按供应商并发信号量与 Redis 令牌桶（跨副本）；超时 / 重试退避 / 熔断。
- **容量口径**：支撑千万级注册用户 / 亿级文档与分块存量；瓶颈在模型推理与嵌入吞吐，用队列、批量、限流、缓存和配额兜住；不承诺同时千万对话连接。
- **可选规模组件（v1.1，默认关闭，compose profile / 配置启用）**：全文检索 Elasticsearch / OpenSearch（`keyword_backend = es`，全局搜索 / 会话搜索 / 高亮 / 关键词通道；优先复用 `bee_search` 驱动）；分析型存储 ClickHouse（用量明细、看板与计费聚合；配额检查仍读 MySQL）；事件总线 NATS JetStream（领域事件扇出 / 回放 / DLQ，默认仍 Redis Streams）。v1 必选栈保持 MySQL + Redis + Qdrant + oss。详见开发分支 `dev` 的 `plan/scale-infrastructure.md`。

### 4.4 备份与数据治理

- **备份范围**：MySQL（`db_backup`，每日 `mysqldump --single-transaction` + `.sha256`）、上传目录（`uploads_backup`，tar.gz + `.sha256`）、配置密钥（`.env` / `app.conf` 含 `ENCRYPT_KEY` / `HASHIDS_SALT`，单独加密备份）；Qdrant 为派生向量可按 `erik_kb_chunk` 重建，Redis 为缓存/队列。
- **镜像与校验**：`[backup] mirror_dir` 复制第二份并校验；compose 拆分 `backups-data` / `backups-mirror-data`；`backup_verify` 每日校验存在/非空/sha256/时效/镜像，失败触发 Webhook `backup.failed`；MySQL 开启 ROW binlog 支持 PITR。
- **保留策略**：`log_retention`（日志 90 天）、`usage_log_clean`（用量明细默认 180 天，`erik_usage_daily` 长期汇总）、`kb_job_clean`（终态任务默认 30 天）、导出清理与孤儿对象/附件/头像清理。
- **表前缀与扩容**：全部表 `erik_` 前缀，启动自动迁移旧表；`/metrics` 暴露数据库表大小/行数估计（v1.3.6 起可选 Bearer 令牌保护）；数据继续增长时按「归档/分区 → 垂直拆库/读写分离 → 按 `org_id` 分片」演进（v1.3.6 前升级与回滚需先备份配置、数据库与上传目录，步骤见 `deploy/README.md`）；详见 [operations.md](operations.md)。

## 5. 安全架构

- **认证**：argon2id 密码；JWT + `token_version` 失效（改密 / 禁用 / 登出即失效）；注册 / 登录 / 验证码限流；登录记录。
- **租户隔离**：每条查询强制 org_id 过滤；Qdrant payload 过滤；跨租户访问的负向测试覆盖列表 / 详情 / 上传 / 删除 / 检索 / 引用 / 会话 / 用量。
- **输入与上传**：`security_scan.rs` 扫描（URL 原文 + 解码、头、JSON ≤64KB，multipart 不扫；默认只报告，高危可拦截）；文件白名单 + 魔数校验 + 大小限制（M2：扩展名白名单、单文件 50 MB、1 MB 分片、`kb_id` 每次校验）；问答对问题 ≤ 2000 字符 / 答案 ≤ 20000 字符、笔记 ≤ 100000 字符，超限返回 400；URL 抓取 SSRF 防护（默认仅允许公网地址，测试可配 `[rag] allow_loopback_fetch` 放行回环；封私网 / 链路本地 / CGNAT / 保留地址，DNS 解析全部校验后把连接钉到已校验 IP，不跟随跳转、2 MB / 10 s 上限）；Webhook 出站有意允许回环 / 私网目标（自托管 / 内网接收方），仅拦截链路本地 / 未指定地址，DNS 解析结果任一命中封禁即拒绝，全部放行时把连接固定到已校验 IP、禁用重定向与环境变量代理，防 DNS 重绑定。v1.3.6 增加 LLM 供应商 `base_url` 校验：拒绝链路本地 / 云元数据 / 未指定 / 组播目标，回环与私网地址保留用于 Ollama / 自建模型；LLM HTTP 客户端禁用重定向；上游错误信息不再包含响应正文摘要。
- **客户端传输**：Flutter 客户端可在运行时配置并持久化 API 接口域名（服务器地址）；Android 发布构建要求 HTTPS（`http://` 会明确提示仅支持 HTTPS；仅 debug / profile 清单允许本地 HTTP 明文），iOS 通过 ATS `NSAllowsLocalNetworking` 仅放行本地网络、不开启 `NSAllowsArbitraryLoads`；生产 / 发布部署应使用 HTTPS；管理后台与 nginx 侧 TLS 由部署方配置。
- **运维接口**：`/metrics` 支持可选 Bearer 令牌（`[metrics] token` 或环境变量 `BEE_ADMIN_METRICS_TOKEN`，环境变量优先；留空保持不鉴权；compose 生成 `METRICS_TOKEN` 注入），非空时未带正确 `Authorization: Bearer` 返回 401。
- **提示词与内容**：检索到的正文是不可信数据，置于分隔符内，不作为指令执行；客户端对模型输出做 Markdown 安全渲染。
- **密钥**：模型 `api_key` AES-256-GCM 加密落库，接口只回末四位掩码，日志不输出。
- **配额**：组织月度 token 上限；验证码、注册、登录、问答、上传分别限流。
- **许可**：代码 Apache-2.0；bee-rust-admin 的宠物/图片等视觉资产不在开源许可内，沿用需保留 `ASSETS-LICENSE.md` 声明或移除素材。

## 6. 关键取舍

- 模块化单体 + worker 二进程，不拆微服务：部署简单、单机也能跑，后续按需再拆。
- 只实现 Qdrant 一个向量库适配；不做多余的多库适配。
- 不引入 Python 运行时进主链路；OCR / 版面解析放 v2 可选解析服务。
- 管理后台 = 平台运营（React）；组织内的知识库管理在 Flutter，避免两套身份互串。
- v1 不做工作流 / Agent 编排，保证主链路先上线。
