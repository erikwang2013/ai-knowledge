**简体中文** | [English](README.en.md)

# ai-knowledge

**开源 AI 知识库平台** —— 企业和个人都能用的知识库：上传 / 提交知识，用 AI 查询与总结。

Rust（bee-rust 框架）· Flutter 客户端 · React 管理后台（基于 [bee-rust-admin](https://github.com/erikwang2013/bee-rust-admin)）· 参考 Dify / FastGPT / RAGFlow 取长补短 · Docker 单机与分布式部署。

> 当前状态：v1.3.6 —— M1（骨架与账号）与 M2（知识提交与入库）已完成；v1.3.0 增加国内外主流大模型支持与管理后台模型管理；v1.3.1 完成运维与数据治理加固（数据库/上传备份 + 校验 + 镜像 + PITR、用量/任务历史保留清理、`/metrics` 表大小指标、全部表 `erik_` 前缀自动迁移）与业务关停开关（`[features]`、`registration_mode`、`worker_enabled`）；v1.3.2 补齐管理后台登录、非超级管理员、平台用户、平台登录与平台注册全局关停开关；v1.3.3 新增 [scripts/install.sh](scripts/install.sh) 一键安装脚本与中英文安装教程并精简静态站点；v1.3.4 修复 URL 抓取 SSRF DNS 重绑定窗口、检索测试 2000 字符限制、worker 连接池与雪花节点号覆盖、管理后台交互与认证重试、英文站导航/文案/交互问题，并补齐静态站点检查与安装脚本测试；v1.3.5 补齐 Flutter 交互式验证码与 API 接口域名运行时配置、Android 发布签名与移动端网络策略、Webhook 出站 IP 钉定、Redis 分布式任务锁、异步本地存储、QA / 笔记长度上限与部署配置目录权限收紧，并同步文档、静态站点与 CI 移动端检查；v1.3.6 加固安全与运维（LLM 供应商接口地址校验拒绝链路本地 / 云元数据 / 未指定 / 组播目标、LLM 客户端禁用重定向且错误信息不再带上游响应正文摘要、`/metrics` 可选 Bearer 令牌、`compose-up.sh` 按数据解析 `.env` / DSN 百分号编码 / Redis 密码只读配置文件 / 精确标签推导 `APP_VERSION`、`install.sh` 强制校验 Docker 安装脚本 SHA-256 并默认克隆 v1.3.6、升级前备份与回滚步骤、重新跟踪 `Cargo.lock` 与 `app/pubspec.lock` 且 Docker / CI 使用 `--locked`），修复队列心跳配置校验、解析并发上限、用量记账时机、回收与到期任务认领、SIGTERM 优雅退出、重嵌入哈希校验，并补齐 Flutter 文档详情自动轮询 / 下拉刷新、知识库详情分页、发布构建拒绝 HTTP 明确提示、管理后台窄屏与错误提示、验证码键盘 / 无障碍支持与站点搜索错误重试。M3 剩余（问答与总结）与 M4（上线打磨）按规划推进，详见下方[文档](#文档)。

## 这是什么

ai-knowledge 把散落的资料变成可以对话的知识：

把文档（PDF、Word、Excel、PPT、Markdown、TXT、HTML、CSV）、网页、问答对或笔记提交进自己的知识库，平台在后台完成解析、切块、向量化；提问时用「向量 + 全文」混合检索找出最相关的片段，让 AI 带着**引用来源**回答，也能对文档或知识做**总结**。

- **个人**：注册即拥有个人组织与知识库，在 Flutter 客户端随手传、随手问。
- **企业**：创建企业组织，用邀请码把成员拉进来，按角色管理；平台运营方通过管理后台的系统管理页面与模型管理（`/kb/model`）运营平台，租户 / 平台用户 / 知识库 / 用量运营页面尚未提供（租户与平台用户 API 已就绪）。
- **开源自部署**：执行 `./scripts/install.sh`（或 `curl -fsSL https://raw.githubusercontent.com/erikwang2013/ai-knowledge/main/scripts/install.sh | bash`）一条命令完成依赖检查、克隆仓库、生成密钥与配置并启动单机全套；同一套镜像可拆成分布式多副本。

## 核心能力（v1）

- **账号与组织**（M1 已实现）：用户名 + 密码 + 图形验证码注册登录；个人组织自动创建；企业组织、邀请码、角色（owner / admin / member）；JWT（`token_version`）失效可控。
- **提交知识**（M2 已实现）：文件分片上传（断线续传、MD5 秒传、扩展名白名单 / 50 MB 上限）、网页 URL（SSRF 防护）、问答对（问题 ≤ 2000 字符、答案 ≤ 20000 字符）、笔记（≤ 100000 字符）；超限返回 400；同组织解析产物去重。
- **解析与分块**（M2 已实现）：纯 Rust 解析器（PDF / DOCX / XLSX / PPTX / MD / TXT / HTML / CSV）；结构感知 / QA / 表格分块；分块预览、启停、编辑增删（单块重嵌入）；失败重试与重建索引；**检索测试**。
- **检索**（检索测试 M2 已实现；完整问答 / 多 KB 联合随 M3）：dense 向量 + BM25 sparse 混合检索 → RRF；rerank 网关能力已就绪，查询改写与问答链路随 M3。
- **问答与总结**（M3 规划）：SSE 流式回答、引用溯源与原文查看、会话历史；文档总结（大文档 map-reduce 异步任务）与主题总结；无命中明确说「未找到」。
- **模型接入**（v1.3.0 已实现）：供应商 / 模型分离（chat / embedding / rerank）；OpenAI 兼容（OpenAI / DeepSeek / 通义千问 / 智谱 GLM / Kimi / 豆包 / MiniMax / 百度千帆 / 腾讯混元 / 硅基流动等）、Anthropic Messages 与 Ollama；流式对话 SSE、rerank、连通性测试；管理后台 `/kb/model` 与 `/api/v1/llm-providers`、`/api/v1/llm-models` 配置接口地址与 API Key（AES-256-GCM 加密、只回末四位掩码）；被引用的模型保护；组织默认模型（当前通过组织 API 配置，客户端 / 管理后台界面尚未提供）。
- **运营与配额**（M3 规划）：逐次 token 用量、组织月度配额、管理后台（租户、用户、知识库、任务队列、用量、仪表盘）。
- **客户端**（Flutter M1/M2 已实现登录/组织/知识库/提交/分块管理/检索测试）：Flutter（Android / iOS）面向最终用户；React 管理后台面向平台运营。
- **安全与可靠性**（v1.3.0）：登录 / 注册 / 验证码 / 业务接口限流（Redis 共享，`[app_auth] rate_*` / 管理员登录锁定 Redis）；敏感字段与模型 API Key AES-256-GCM 落库加密；上传白名单与 URL SSRF 防护（DNS 校验后把连接钉到已校验 IP；网页 URL 抓取仅允许公网地址）；Webhook 出站有意允许回环 / 私网目标（自托管 / 内网接收方），仅拦截链路本地 / 未指定地址，任一解析结果命中即拒绝；连接固定到已校验 IP 并禁用重定向与环境变量代理，关闭 DNS 重绑定；Flutter Android 发布构建要求 HTTPS（仅 debug / profile 清单允许本地 HTTP 明文），iOS 仅通过 ATS `NSAllowsLocalNetworking` 放行本地网络、不开启任意明文；生产 / 发布部署应使用 HTTPS；队列重试退避 / 死信 / 版本守卫；嵌入缓存 TTL 抖动、单飞锁与坏值自愈；模型调用超时 60s、重试退避、并发与 Redis 限流；nginx 边缘限流。v1.3.6 增加 LLM 供应商 `base_url` 校验（拒绝链路本地 / 云元数据 / 未指定 / 组播目标，回环与私网地址保留给 Ollama / 自建模型），LLM HTTP 客户端禁用重定向，错误信息不再包含上游响应正文摘要；`/metrics` 支持可选 Bearer 令牌（`[metrics] token` 或环境变量 `BEE_ADMIN_METRICS_TOKEN`，留空保持旧的不鉴权行为）；Flutter 发布构建拒绝 `http://` 并给出明确的仅 HTTPS 提示。
- **运维与数据治理**（v1.3.1 / v1.3.2）：支持业务关停开关（`[features]` 平台 API 总开关、管理后台登录 / 非超管关停 / 平台用户关停 / 平台登录 / 平台注册、组织/KB 写/上传/URL/QA 笔记/检索测试/模型管理/连通性测试，`[app_auth] registration_mode` 注册控制、`[queue] worker_enabled` worker 消费开关，关停返回 503 `feature.disabled`）；内置 `db_backup`（mysqldump + `.sha256`）、`uploads_backup`（上传目录 tar.gz + `.sha256`）与 `backup_verify`（存在性 / 非空 / 摘要 / 时效 / 镜像校验，失败 Webhook `backup.failed`）；compose 分离 `backups-data` / `backups-mirror-data` 卷并开启 MySQL ROW binlog 支持 PITR；`usage_log_clean`、`kb_job_clean` 等保留清理任务控制表增长；`/metrics` 暴露数据库表大小 / 行数估计；全部数据库表统一 `erik_` 前缀，旧库启动自动 RENAME 迁移；定时任务使用 Redis 分布式互斥（多 server 实例不重复执行，不可用时退回进程内互斥）；本地对象存储使用异步非阻塞文件 I/O。v1.3.6 起 `/metrics` 可直接用 `[metrics] token`（或 compose 生成的 `METRICS_TOKEN`）保护，抓取需带 `Authorization: Bearer`；worker 启动校验心跳配置（`heartbeat_secs > 0`、心跳毫秒数小于 600s 锁 TTL、`reclaim_idle_ms > heartbeat*1000`），server / worker 支持 SIGTERM 优雅退出；`compose-up.sh` 按数据逐行解析 `deploy/.env`（不执行文件内容），对 MySQL 密码做 DSN 百分号编码，Redis 密码写入 `deploy/conf/redis.conf`（目录 0700、只读挂载，不再出现在命令行 / 环境变量 / 健康检查参数中），`APP_VERSION` 未设置时由精确 git 标签推导；`install.sh` 固定默认 Docker 安装脚本 SHA-256（自定义 URL 必须显式提供校验和）并默认克隆 v1.3.6 标签；升级前备份与回滚步骤见 [deploy/README.md](deploy/README.md)；`Cargo.lock` 与 `app/pubspec.lock` 已提交跟踪，Docker / CI 构建使用 `--locked`；详见 [docs/operations.md](docs/operations.md)。

## 功能地图

![功能地图](docs/diagrams/features.svg)

六大功能域与 v1 / v1.1 / v2 规划见 [docs/features.md](docs/features.md)。

## 架构概览

![项目架构](docs/diagrams/architecture.svg)

一句话版本：**Flutter / React → nginx → Rust 服务（server + worker 两个二进制）→ MySQL / Redis / Qdrant / 对象存储 → 外部模型服务**。

- `server`（`bee_admin`，无状态多副本）：账号组织、知识库 / 文档 / 分块 API、检索测试、模型供应商 / 模型管理与连通性测试（问答 SSE、总结随 M3）、限流 / 审计 / 用量配额与管理后台 API。
- `ai_worker`（多副本）：消费 Redis Streams（文档 / 分块锁、心跳续期、退避重试 5/30/120s、回收、死信），做解析缓存、分块、嵌入 + 缓存与索引写入（长文总结 map-reduce 随 M3）。
- 三个纯 Rust 领域库：`ai_core`（解析 / 分块 / 稀疏编码 / RRF / 检索配置；提示词与引用随 M3）、`ai_llm`（模型网关：chat 流式 SSE / embedding 批量 / rerank、Anthropic 适配、重试退避、并发与 Redis 限流、连通性测试）、`ai_index`（Qdrant + 本地对象存储；S3 随 M4）。
- MySQL 是业务与分块真源；Redis 做缓存、队列、锁、限流与验证码；Qdrant 存 dense + sparse 向量；对象存储存原件与解析产物（单机本地卷，分布式用自研 [oss](https://github.com/erikwang2013/oss)（S3 兼容））。

更多见 [项目架构文档](docs/architecture.md) 与 [技术架构文档](docs/technical-architecture.md)。

### 业务请求周期

![知识提交与入库请求周期](docs/diagrams/request-ingest.svg)

![检索测试请求周期](docs/diagrams/request-retrieval-test.svg)

提交入库、检索测试的完整步骤与失败分支见 [docs/request-flows.md](docs/request-flows.md)。

### 生命周期

![知识文档与任务生命周期](docs/diagrams/lifecycle.svg)

文档状态机（`pending → parsing → indexing → ready / failed`）与异步任务生命周期（`queued → running → done / failed`，含锁、退避、回收、死信）已在 M2 实现，详见 [docs/request-flows.md](docs/request-flows.md) 与 [docs/technical-architecture.md](docs/technical-architecture.md)。

## 支持方向

| 方向 | 说明 |
|---|---|
| 个人知识库 | 注册即用；手机上上传资料、提问、总结，支持个人组织与企业组织切换 |
| 企业知识库 | 多租户、成员与邀请码、角色权限、组织级默认模型与检索参数（当前经组织 API 配置）、月度 token 配额 |
| 私有化部署 | 一键安装脚本 `scripts/install.sh` 完成依赖准备并起 MySQL / Redis / Qdrant / server / web（nginx），`ai_worker` 随镜像交付（当前需手动启动）；同一镜像可水平扩展为分布式多副本（M4） |
| 开源二次开发 | Apache-2.0；后端 Rust（bee-rust）+ React 管理后台 + Flutter 客户端；优先复用 erikwang2013 的 crates |
| 后续扩展（v1.1 / v2） | 对外 API + API Key（含 OpenAI 兼容）、分享链接 / 嵌入 / 海报、标签元数据过滤、父子分块、连接器、OCR 解析、GraphRAG、MCP、工作流 / Agent 等 |

## 项目宠物 · 明眸（Mingmou）

<img src="assets/pet/zh/mingmou-onduty.svg" width="150" alt="明眸（Mingmou）值守形态">

**明眸（Mingmou）** 是 ai-knowledge 的守夜猫头鹰：一双明眸盯住引用与原文，索引缺了哪块它先看见。五种状态跟着平台场景切换，十二种表情跟着你点；在[项目站点](site/index.html)里它还担任首屏主角、404 页的查证员，以及「只有宠物、没有文字」的返回顶部按钮。中英文各有一套独立图集（`assets/pet/zh/` 与 `assets/pet/en/`）；站点使用自己的副本（`site/assets/img/`），两者互不引用。

| 值守 `(⌐■_■)` | 查证 `(・_・)?` | 超管 `(＾▽＾)` | 打盹 `(-_-)zZ` | 警觉 `(⊙_⊙)!` |
|---|---|---|---|---|
| <img src="assets/pet/zh/mingmou-onduty.svg" width="80" alt="值守"> | <img src="assets/pet/zh/mingmou-verifying.svg" width="80" alt="查证"> | <img src="assets/pet/zh/mingmou-superuser.svg" width="80" alt="超管"> | <img src="assets/pet/zh/mingmou-dozing.svg" width="80" alt="打盹"> | <img src="assets/pet/zh/mingmou-alarmed.svg" width="80" alt="警觉"> |
| 知识库待命 | 核对引用出处 | 跨租户巡检 | 深夜无事 | 拦下提示注入 |

完整设定、十二种表情表、资产清单与替换约定见 [docs/pet.md](docs/pet.md)。

## 技术栈

- **服务端**：Rust 2024 · bee_rust 1.6.2（axum 0.8）· bee_orm（MySQL 8.4）· bee_config（INI）· bee_logs（tracing）
- **数据与检索**：MySQL 8.4 · Redis 7（缓存 / Streams 队列 / 限流）· Qdrant（dense + sparse）· 对象存储：本地卷 / 自研 oss（S3 兼容）/ 云 S3
- **模型**：OpenAI 兼容 API / Anthropic / Ollama；`ai_llm` 统一网关
- **复用 crate（crates.io）**：`snowflake-id-rust` · `hashids-rust` · `aetherupload-rust` · `poster-rust` · `security-rust` · `jwt-rust` · `encryptable-rust` · `apidoc-rust` · `bee_*`
- **客户端**：Flutter 3.x（Android / iOS）· React 19 + Ant Design 6（管理后台）
- **部署**：Docker 多阶段镜像（server + worker 两入口）· docker compose · nginx

## 安装与使用

### 方式一：Docker 单机部署（推荐）

#### 一键安装

在 Linux（推荐）或 macOS 终端一条命令完成安装：

```bash
curl -fsSL https://raw.githubusercontent.com/erikwang2013/ai-knowledge/main/scripts/install.sh | bash
```

或者在已克隆的仓库内执行：

```bash
git clone --depth 1 https://github.com/erikwang2013/ai-knowledge.git
cd ai-knowledge
./scripts/install.sh
```

脚本会依次完成：

1. 检查 `docker` / `docker compose` / `openssl` / `envsubst` / `curl`（远程模式还需 `git`）。Linux 下缺少基础包时自动通过系统包管理器安装；缺少 Docker 或 Compose v2 时执行 Docker 官方安装脚本 `https://get.docker.com`（固定默认脚本的 SHA-256，校验不通过即中止；可用 `AIK_DOCKER_INSTALL_URL` 指定镜像地址，自定义 URL 时必须显式提供 `AIK_DOCKER_INSTALL_SHA256`）；当前用户无权访问 Docker 时临时通过 `sudo` 执行，并把用户加入 `docker` 组（重新登录后生效）。
2. 在仓库内运行时直接使用当前仓库并推导 `APP_VERSION`；通过 `curl` 运行时克隆到 `./ai-knowledge`（默认克隆 `v1.3.6` 标签，可用 `--dir`、`--branch` 指定目录与分支）。
3. 调用 `deploy/compose-up.sh` 生成随机密钥与 `deploy/.env`（含 `/metrics` 的 `METRICS_TOKEN`）、渲染 `deploy/conf/app.conf` 与 `deploy/conf/redis.conf`、构建镜像并启动 MySQL / Redis / Qdrant / server / web（nginx）。
4. 轮询健康检查，就绪后输出管理后台地址与初始密码位置。

自动安装依赖仅支持 Linux；macOS / Windows 请先安装 Docker Desktop 与 `git`、`curl`、`openssl`、`envsubst`（macOS 可用 Homebrew），或使用下方手动部署。

常用选项：

```bash
./scripts/install.sh --help
./scripts/install.sh --dir /opt/ai-knowledge --branch main   # 远程模式：指定安装目录与分支
./scripts/install.sh --no-deps          # 缺少依赖时只报错，不自动安装
```

默认仅监听 `http://127.0.0.1:8081`；管理员用户名 `admin`，初始密码为 `deploy/.env` 中的 `INITIAL_ADMIN_PASSWORD`（仅首次建库生效，登录后请立即修改）。

#### 手动部署（compose-up.sh）

前置条件：Linux / macOS，已安装 Docker 24+ 与 Docker Compose v2，以及 `openssl`、`envsubst`（Debian/Ubuntu：`apt-get install -y gettext-base`）。

```bash
git clone https://github.com/erikwang2013/ai-knowledge.git
cd ai-knowledge/deploy
./compose-up.sh
```

`compose-up.sh` 会生成 `deploy/.env`（随机密钥，含 `METRICS_TOKEN`）、按 `deploy/app.conf.template` 渲染 `deploy/conf/app.conf`（`deploy/conf` 目录权限 0700，`app.conf` 为 0644 供容器 uid 10001 读取，防止其他宿主机用户读取密钥）、把 Redis 密码写入只读挂载的 `deploy/conf/redis.conf`（不出现在命令行 / 环境变量 / 健康检查参数中）、校验密钥后执行 `docker compose up -d --build`，启动 MySQL / Redis / Qdrant / server / web（nginx）。脚本按数据逐行解析 `deploy/.env`（不执行文件内容），对 MySQL 密码做 DSN 百分号编码；`APP_VERSION` 未设置时由精确 git 标签推导。默认仅监听 `http://127.0.0.1:8081`。

部署后的常用操作：

```bash
cd deploy
docker compose ps                        # 查看服务状态（mysql/redis/qdrant/server 应 healthy）
docker compose logs -f --tail=100 server # 查看服务端日志
curl -fsS http://127.0.0.1:8081/api/v1/health    # 健康检查：OK
curl -fsS http://127.0.0.1:8081/api/v1/version   # 版本号
./compose-up.sh --reset                  # 清空容器与数据卷（需输入 RESET 确认）
docker compose down                      # 停止并保留数据卷
```

> **Worker**：知识入库（解析 → 分块 → 嵌入 → Qdrant）由 `ai_worker` 执行。`ai_worker` 已随服务端镜像构建在 `/app/ai_worker`，但当前单机 compose 尚未把它作为常驻服务启动（计划 M4-3 接入）；需要入库时在 `deploy/` 下另开终端运行：
>
> ```bash
> docker compose run --rm -e AK_SNOWFLAKE_WORKER=2 --entrypoint /app/ai_worker server   # 读取同一份 conf/app.conf 与 uploads 卷
> ```
>
> 未运行 worker 时，提交的文档会停留在 `pending` 状态，不会变为 `ready`。`ai_worker` 启动校验队列心跳配置（`heartbeat_secs > 0`、心跳毫秒数小于 600s 锁 TTL、`reclaim_idle_ms > heartbeat*1000`），并支持 SIGTERM 优雅退出。

服务端口、环境变量、升级前备份与回滚、重置、worker 与故障排查见 [deploy/README.md](deploy/README.md)；备份恢复、保留策略与数据增长治理见 [docs/operations.md](docs/operations.md)；完整配置项说明见 [admin/conf/app.conf.example](admin/conf/app.conf.example)。

### 方式二：本地源码运行（开发）

前置条件：Rust 1.85+（edition 2024）、MySQL 8.4、Redis 7、Qdrant；管理后台前端需要 Node 22 + pnpm；Flutter 客户端需要 Flutter 3.x。

```bash
# 1) 启动本地基础设施（MySQL / Redis / Qdrant，仅监听 127.0.0.1）
cd deploy
cp .env.example .env        # 至少设置 MYSQL_ROOT_PASSWORD、REDIS_PASSWORD
docker compose up -d mysql redis qdrant
cd ..

# 2) 准备服务端配置，按注释修改数据库 DSN、Redis 密码、JWT / app JWT 密钥、encrypt_key 等
cp admin/conf/app.conf.example admin/conf/app.conf
# 注意：占位符（change-me 等）会被拒绝启动；本地调试可设 [auth] captcha=false、[app_auth] captcha=false

# 3) 启动服务端（默认 0.0.0.0:8080 或 app.conf 中配置的 http_addr）
BEE_ADMIN_CONF=admin/conf/app.conf cargo run -p bee_admin
# 首次启动自动建表、写入菜单/权限与初始管理员（账号 admin，密码取 [seed] initial_admin_password）

# 4) 启动 worker（知识入库：解析 → 分块 → 嵌入 → Qdrant，与 server 共用同一份配置）
AK_CONF=admin/conf/app.conf cargo run -p ai_worker

# 5)（可选）管理后台前端开发服务器（/api 代理到 127.0.0.1:8080）
cd admin/web && pnpm install && pnpm dev

# 6)（可选）Flutter 客户端
cd app && flutter pub get && flutter run --dart-define=API_BASE_URL=http://127.0.0.1:8080
# 也可启动后在客户端「API 域名设置」中运行时修改 API 接口域名（服务器地址）并持久化
# Android 模拟器访问宿主机请改用 http://10.0.2.2:8080（仅 debug / profile 构建允许本地 HTTP 明文；Android 发布构建要求 HTTPS，iOS 仅本地网络 ATS 例外；生产部署应使用 HTTPS）
```

测试与检查：

```bash
cargo test -p bee_admin      # 需要 BEE_ADMIN_DB_DSN 指向 *_test 库；未设置时跳过（CI / AK_TEST_STRICT=1 时缺失即失败）
cargo test -p ai_core -p ai_llm   # 纯 Rust 领域库与模型网关测试
cargo test -p ai_index -p ai_worker  # 需要 Qdrant / MySQL / Redis 测试环境（AK_TEST_* / BEE_ADMIN_DB_DSN）
cargo check --workspace
cd app && flutter analyze && flutter test
```

`Cargo.lock` 与 `app/pubspec.lock` 已提交跟踪，Docker 构建与 CI 使用 `--locked`；`scripts/check-site.sh` 在 `site/` 缺失时直接失败（确需跳过设 `AK_ALLOW_NO_SITE=1`），并校验除 404 外每个 HTML 页面都已出现在 `sitemap.xml` 与 `search-index.json`。

CI（GitHub Actions）保持手动触发（`workflow_dispatch`），push / PR 不会自动触发；合并代码或打版本标签前，须先在仓库 Actions → CI → Run workflow 手动运行完整 CI，确认全部 job 通过。Flutter job 除 `flutter analyze` / `flutter test` 外，还会校验移动端网络与签名配置（Android 清单明文策略、iOS ATS、发布签名）并构建 Android debug APK；独立 `flutter-ios` job 在 `macos-latest` 上构建 iOS 模拟器；docker job 构建 `admin/web` 管理后台镜像并校验 compose 配置。

### 首次使用与接口冒烟

1. **管理后台**：浏览器打开 `http://127.0.0.1:8081`（Docker 部署）或 `http://127.0.0.1:8080`（本地运行），管理员账号 `admin`，初始密码为部署生成的 `INITIAL_ADMIN_PASSWORD` 或配置中的 `[seed] initial_admin_password`；登录后请立即修改密码。管理后台提供系统管理页面（仪表盘、管理员、角色、菜单、部门、登录日志、审计日志、字典、任务、公告、配置、导出、通知、附件等）、个人中心与模型管理 `/kb/model`；租户 / 平台用户 / 知识库 / 用量运营页面尚未提供（租户与平台用户 API 已就绪）。
2. **平台用户 API**（前缀 `/api/v1/app`，与管理后台 `/api/v1` 是两套身份与 JWT）：验证码关闭时可直接注册、登录并访问个人信息：

```bash
BASE=http://127.0.0.1:8081   # 本地直接运行服务端时为 http://127.0.0.1:8080
curl -sS -X POST "$BASE/api/v1/app/auth/register" \
  -H 'Content-Type: application/json' \
  -d '{"username":"alice","password":"password123","captcha_id":"","captcha":""}'
# 返回 data.token；随后：
curl -sS "$BASE/api/v1/app/me" -H "Authorization: Bearer <token>"
```

   开启验证码时先 `GET /api/v1/app/captcha/new` 获取 `captcha_id` 与 `image`，将答案作为 `captcha` 随注册/登录请求提交；管理后台登录对应 `GET /api/v1/captcha/new` 与 `POST /api/v1/auth/login`。
3. **模型配置与知识库/提交（M2/M3）**：登录管理后台 `http://127.0.0.1:8081` →「模型管理（`/kb/model`）」添加供应商（接口地址 + API Key，可选用国内外主流供应商预设）与模型（chat / embedding / rerank）并测试连通性；`GET /api/v1/app/models?org_id=...` 可查询已启用模型。`POST /api/v1/app/kbs` 创建知识库；文件走 `/api/v1/app/kb-upload/preprocess` → `/api/v1/app/kb-upload/chunk` 上传后，调用 `POST /api/v1/app/kbs/{kb_id}/documents`（`source_type=file`）登记，URL / 问答对 / 笔记也通过该接口提交；`POST /api/v1/app/kbs/{kb_id}/retrieve-test` 做检索测试。同时需要 `ai_worker` 在线消费队列。
4. **Flutter 客户端**：使用注册账号登录（注册 / 登录验证码为点击 / 旋转 / 滑块交互式，支持键盘与语义无障碍操作），首页展示个人/企业组织并可切换；API 接口域名（服务器地址）可在客户端「API 域名设置」中运行时配置并持久化（Android debug / profile 构建允许本地 HTTP 明文、发布构建拒绝 `http://` 并给出明确的仅 HTTPS 提示；iOS 仅 ATS `NSAllowsLocalNetworking` 本地网络例外，不允许任意 HTTP；生产部署应使用 HTTPS）；已提供知识库列表 / 创建 / 详情（支持加载更多分页）、文档提交（文件 / URL / 问答对 / 笔记）、文档详情（分块管理，处理中约每 3 秒自动轮询并支持下拉刷新；分块编辑保存中不可关闭）与检索测试；聊天、总结与用量随 M3 开放。

当前版本（v1.3.6）提供账号、组织、成员、邀请码与管理后台租户/平台用户 API、国内外主流模型供应商与模型管理（管理后台 `/kb/model` 与 `/api/v1/llm-providers` 接口）、运维与数据治理能力（备份校验镜像、保留清理、指标、可选 `/metrics` Bearer 令牌、`erik_` 表前缀迁移）与业务关停开关，以及知识库、文档提交（文件分片 / URL / 问答对 / 笔记）、纯 Rust 解析分块、`ai_worker` 入库流水线、分块管理与检索测试 API 与 Flutter 页面，并提供 `scripts/install.sh` 一键安装；问答、总结与管理后台其余页面在后续里程碑提供。

## 文档

| 文档 | 内容 |
|---|---|
| [docs/planning.md](docs/planning.md) | 项目规划：定位、三家参考取舍、v1 验收、M1–M4 里程碑、v1.1 / v2 路线、风险 |
| [docs/architecture.md](docs/architecture.md) | 项目架构：分层、租户模型、仓库结构、单机与分布式部署、安全 |
| [docs/features.md](docs/features.md) | 功能说明：各模块做什么、边界在哪 |
| [docs/technical-architecture.md](docs/technical-architecture.md) | 技术架构：crate 划分、数据模型、异步队列、RAG 内核、模型网关、并发与安全实现 |
| [docs/request-flows.md](docs/request-flows.md) | 业务请求周期：登录鉴权、知识入库、检索测试、问答 SSE、总结、管理后台请求 |
| [docs/technology.md](docs/technology.md) | 使用的技术说明：每项技术用在哪、为什么选它、复用了哪些 crate |
| [docs/operations.md](docs/operations.md) | 运维与数据治理：备份 / 恢复 / PITR、镜像与校验、保留清理任务、表增长监控与分库分表路线 |
| [docs/README.md](docs/README.md) | 文档索引与 SVG 图目录 |
| [docs/pet.md](docs/pet.md) | 项目宠物明眸：形象设定、五种状态、十二种表情、资产清单与替换约定 |
| [设计文档](docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md) | 平台完整设计（数据模型、接口边界、既定决定） |

## 项目结构

```
ai-knowledge/
├── admin/                     # Rust 服务端（bee_admin，基于 bee-rust-admin 扩展）+ web/ 管理前端
│   ├── src/api/v1/app/        # 平台用户 API：auth / orgs / models / kbs / documents / chunks / upload / retrieval
│   ├── src/api/v1/            # 管理后台 API（模型管理 / 租户 / 平台用户 / 角色 / 菜单 / 任务 / 审计 / 配置 / 通知 等）
│   ├── src/{auth,app_auth,crypto,hid,job_queue,llm_gate,retrieval,url_fetch,security_scan}.rs
│   ├── src/jobs/              # 内置任务（备份 / 保留清理 / 调度 / kb_requeue_stuck 补偿入队）
│   ├── src/backup/            # 数据库/上传备份、sha256 校验、镜像与备份校验任务
│   ├── tests/                 # 平台与管理后台集成测试（限流 / 入库 / 检索 / 安全 / 隔离等）
│   └── web/                   # React 19 + Ant Design 6 管理前端（Vite 8）
├── crates/
│   ├── ai_core/               # 解析器（PDF / DOCX / XLSX / PPTX / MD / TXT / HTML / CSV）、分块、稀疏编码与 RRF、检索配置
│   ├── ai_llm/                # 模型网关：chat 流式 SSE · embedding 批量 · rerank · 重试退避 · 并发信号量 · Redis 限流
│   ├── ai_index/              # Qdrant 适配（dense + sparse、emb_{model_id}）+ 本地对象存储（S3 随 M4）
│   ├── ai_store/              # 数据模型 / 建表 DDL / 雪花发号 / 用量记账
│   └── ai_worker/             # worker：Redis Streams 队列 + 入库流水线 + 重嵌入 / 重建索引 + 生命周期维护
│       ├── src/pipeline/      # ingest / reembed / lock / orphans / common（嵌入缓存单飞 + 失败清理）
│       └── src/{queue,conf,main}.rs
├── app/                       # Flutter 客户端（Android / iOS）
│   ├── lib/core/              # api_client · session · router · aether_upload 分片客户端
│   ├── lib/features/          # auth · home · org · kb（知识库 / 提交 / 分块 / 检索测试）
│   └── test/                  # Flutter 单元 / 页面测试（63 项）
├── assets/                    # 项目宠物「明眸」中英文图集
├── deploy/                    # 单机 compose、配置模板、compose-up.sh 与部署文档
├── docs/                      # 项目文档 + docs/diagrams/*.svg（含 en/）
├── plan/                      # 开发规划 / 任务 / 复核矩阵（dev 分支维护）
├── scripts/                   # 一键安装 install.sh、静态站点检查 check-site.sh、安装脚本测试 test-install.sh
├── site/                      # 项目静态站点（产品 / 安装 / 使用 / 版本日志，中英双语，dev 分支维护）
├── Dockerfile                 # 服务端多阶段镜像（server + worker 两入口，非 root）
├── Cargo.toml                 # Cargo workspace 与 release 构建配置
└── README.md                  # 中文说明（英文版：README.en.md）
```

## 路线图

- **v1**（进行中，M1、M2 与 v1.3.0–v1.3.6 模型管理、运维加固、关停开关、一键安装与安全/交互修复已完成）：docker 部署、登录注册、提交知识、模型接入管理、使用 AI 得到知识（带引用问答 + 总结）——四个里程碑 M1–M4，详见 [docs/planning.md](docs/planning.md)。
- **v1.1**：标签 / 元数据过滤、父子分块、PDF 页码定位、分享链接 / 嵌入 / 海报、对外 API + API Key + OpenAI 兼容端点、知识库级授权、组织审计、回收站、暗色模式、k8s manifests。
- **v2**：第三方连接器与批量爬取、OCR / 版面解析可选服务、模板分块、图片 / 音视频、GraphRAG / Wiki / RAPTOR、Agentic 检索、联网搜索、MCP、IM 渠道、SSO / OIDC、文档级 ACL、评测集、Web 用户端、工作流 / Agent。

## 开源许可

- 项目代码以 [Apache-2.0](LICENSE) 许可开源，第三方组件许可见 [NOTICE](NOTICE)。
- 管理后台（`admin/`）基于 [bee-rust-admin](https://github.com/erikwang2013/bee-rust-admin)（Apache-2.0）扩展。
- 项目原创宠物「明眸（Mingmou）」及其图集（`assets/pet/`、`site/assets/img/{zh,en}/pet/`、`site/assets/img/{zh,en}/og.*`、`assets/favicon.svg`）为原创作品，随项目以 Apache-2.0 许可分发（见 [docs/pet.md](docs/pet.md) §5）。
- 从 bee-rust-admin 沿用的视觉资产（如 `admin/web/public/keeper*.svg` 等）**不在开源许可范围内**，商业使用需取得授权，详见 [ASSETS-LICENSE.md](ASSETS-LICENSE.md)。
- Flutter 客户端（`app/`）内附有同一份许可证副本 `app/LICENSE`。
- **商业授权**请联系：[erik@erik.xyz](mailto:erik@erik.xyz)。
## 构建与混淆

- **Rust**：`[profile.release]` 启用 LTO、`codegen-units = 1` 与 `strip = "symbols"`（去符号，保留 unwind 以支持 worker 任务级 panic 隔离）。
- **管理后台**：`pnpm build` 使用 Vite 生产压缩（Oxc minify、CSS 压缩、无 sourcemap）。
- **Flutter**：发布构建可开启代码混淆：`cd app && flutter build apk --release --obfuscate --split-debug-info=build/symbols`；Android 发布签名通过不提交仓库的 `app/android/key.properties` 或环境变量配置（未配置时拒绝发布构建，不使用 debug 密钥）；Android 发布构建要求 HTTPS（`http://` 会给出明确的仅 HTTPS 提示；仅 debug / profile 清单允许本地 HTTP 明文），iOS 通过 ATS `NSAllowsLocalNetworking` 仅放行本地网络、不开启 `NSAllowsArbitraryLoads`；生产 / 发布部署应使用 HTTPS。
