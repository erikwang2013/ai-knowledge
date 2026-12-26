**简体中文** | [English](README.en.md)

# ai-knowledge

**开源 AI 知识库平台** —— 企业和个人都能用的知识库：上传 / 提交知识，用 AI 查询与总结。

Rust（bee-rust 框架）· Flutter 客户端 · React 管理后台（基于 [bee-rust-admin](https://github.com/erikwang2013/bee-rust-admin)）· 参考 Dify / FastGPT / RAGFlow 取长补短 · Docker 单机与分布式部署。

> 当前状态：v1.2.0 —— M1（骨架与账号）与 M2（知识提交与入库）已完成：账号/组织/邀请码、知识库与文档 API、四种知识提交、纯 Rust 解析分块、`ai_worker` 入库流水线（Redis Streams 队列 → 嵌入 → Qdrant）、分块管理与检索测试、Flutter 知识库页面、Docker 单机部署；M3–M4（问答与总结、上线打磨）按规划推进，详见下方[文档](#文档)。

## 这是什么

ai-knowledge 把散落的资料变成可以对话的知识：

把文档（PDF、Word、Excel、PPT、Markdown、TXT、HTML、CSV）、网页、问答对或笔记提交进自己的知识库，平台在后台完成解析、切块、向量化；提问时用「向量 + 全文」混合检索找出最相关的片段，让 AI 带着**引用来源**回答，也能对文档或知识做**总结**。

- **个人**：注册即拥有个人组织与知识库，在 Flutter 客户端随手传、随手问。
- **企业**：创建企业组织，用邀请码把成员拉进来，按角色管理；平台运营方通过管理后台管理租户、模型、配额与用量。
- **开源自部署**：进入 `deploy/` 执行 `./compose-up.sh` 一条命令起单机全套（含自动生成密钥与配置）；同一套镜像可拆成分布式多副本。

## 核心能力（v1）

- **账号与组织**：用户名 + 密码 + 图形验证码注册登录；个人组织自动创建；企业组织、邀请码、角色（owner / admin / member）；JWT 失效可控。
- **提交知识**：文件分片上传（断线续传、MD5 秒传、魔数校验）、网页 URL、问答对、笔记；同组织解析产物去重。
- **解析与分块**：纯 Rust 解析器；结构感知 / QA / 表格分块；分块预览、启停、编辑增删（单块重嵌入）；失败重试与重建索引；**检索测试**。
- **检索**：dense 向量 + BM25 sparse 混合检索 → RRF → 可选 rerank；多知识库联合查询（按嵌入模型分组）；查询改写开关。
- **问答与总结**：SSE 流式回答、引用溯源与原文查看、会话历史；文档总结（大文档 map-reduce 异步任务）与主题总结；无命中明确说「未找到」。
- **模型接入**：供应商 / 模型分离（chat / embedding / rerank）；OpenAI 兼容、Anthropic、Ollama；密钥加密存储；组织默认模型。
- **运营与配额**：逐次 token 用量、组织月度配额、管理后台（租户、用户、知识库、任务队列、用量、仪表盘）。
- **客户端**：Flutter（Android / iOS）面向最终用户；React 管理后台面向平台运营。

## 架构概览

![项目架构](docs/diagrams/architecture.svg)

一句话版本：**Flutter / React → nginx → Rust 服务（server + worker 两个二进制）→ MySQL / Redis / Qdrant / 对象存储 → 外部模型服务**。

- `server`（`bee_admin`，无状态多副本）：账号组织、知识库 / 文档 API、问答 SSE、总结 / 检索测试、用量配额与管理后台 API。
- `ai_worker`（多副本）：消费 Redis Streams，做文档解析、分块、嵌入与索引写入，以及长文总结。
- 三个纯 Rust 领域库：`ai_core`（解析 / 分块 / RRF / 提示词 / 引用）、`ai_llm`（模型网关）、`ai_index`（Qdrant + 对象存储适配）。
- MySQL 是业务与分块真源；Redis 做缓存、队列、验证码与限流；Qdrant 存 dense + sparse 向量；对象存储存原件与解析产物（单机本地卷，分布式用自研 [oss](https://github.com/erikwang2013/oss)（S3 兼容））。

更多见 [项目架构文档](docs/architecture.md) 与 [技术架构文档](docs/technical-architecture.md)。

## 支持方向

| 方向 | 说明 |
|---|---|
| 个人知识库 | 注册即用；手机上上传资料、提问、总结，支持个人组织与企业组织切换 |
| 企业知识库 | 多租户、成员与邀请码、角色权限、组织级默认模型与检索参数、月度 token 配额 |
| 私有化部署 | 单机 docker compose 一键起 MySQL / Redis / Qdrant / server / web（nginx），`ai_worker` 随镜像交付（当前需手动启动）；同一镜像可水平扩展为分布式多副本（M4） |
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

前置条件：Linux / macOS，已安装 Docker 24+ 与 Docker Compose v2，以及 `openssl`、`envsubst`（Debian/Ubuntu：`apt-get install -y gettext-base`）。

```bash
git clone https://github.com/erikwang2013/ai-knowledge.git
cd ai-knowledge/deploy
./compose-up.sh
```

`compose-up.sh` 会生成 `deploy/.env`（随机密钥）、按 `deploy/app.conf.template` 渲染 `deploy/conf/app.conf`、校验密钥后执行 `docker compose up -d --build`，启动 MySQL / Redis / Qdrant / server / web（nginx）。默认仅监听 `http://127.0.0.1:8081`。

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
> docker compose run --rm --entrypoint /app/ai_worker server   # 读取同一份 conf/app.conf 与 uploads 卷
> ```
>
> 未运行 worker 时，提交的文档会停留在 `pending` 状态，不会变为 `ready`。

服务端口、环境变量、升级 / 备份 / 重置、worker 与故障排查见 [deploy/README.md](deploy/README.md)；完整配置项说明见 [admin/conf/app.conf.example](admin/conf/app.conf.example)。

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
# Android 模拟器访问宿主机请改用 http://10.0.2.2:8080
```

测试与检查：

```bash
cargo test -p bee_admin      # 需要 BEE_ADMIN_DB_DSN 指向 *_test 库；未设置时数据库测试自动跳过
cargo test -p ai_core -p ai_llm   # 纯 Rust 领域库与模型网关测试
cargo test -p ai_index -p ai_worker  # 需要 Qdrant / MySQL / Redis 测试环境（AK_TEST_* / BEE_ADMIN_DB_DSN）
cargo check --workspace
cd app && flutter analyze && flutter test
```

### 首次使用与接口冒烟

1. **管理后台**：浏览器打开 `http://127.0.0.1:8081`（Docker 部署）或 `http://127.0.0.1:8080`（本地运行），管理员账号 `admin`，初始密码为部署生成的 `INITIAL_ADMIN_PASSWORD` 或配置中的 `[seed] initial_admin_password`；登录后请立即修改密码。管理后台可管理管理员、角色、菜单、租户与平台用户 API 等。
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
3. **知识库与知识提交（M2）**：需要先在 `llm_provider` / `llm_model` 表准备已启用的 embedding 模型（模型管理 API 与后台页面随 M3 提供；`GET /api/v1/app/models?org_id=...` 可查询可用模型）。`POST /api/v1/app/kbs` 创建知识库；文件走 `/api/v1/app/kb-upload/preprocess` → `/api/v1/app/kb-upload/chunk` 上传后，调用 `POST /api/v1/app/kbs/{kb_id}/documents`（`source_type=file`）登记，URL / 问答对 / 笔记也通过该接口提交；`POST /api/v1/app/kbs/{kb_id}/retrieve-test` 做检索测试。同时需要 `ai_worker` 在线消费队列。
4. **Flutter 客户端**：使用注册账号登录，首页展示个人/企业组织并可切换；已提供知识库列表 / 创建 / 详情、文档提交（文件 / URL / 问答对 / 笔记）、文档详情（分块管理）与检索测试；聊天、总结与用量随 M3 开放。

当前版本（v1.2.0，对应里程碑 M2）提供账号、组织、成员、邀请码与管理后台租户/平台用户 API，以及知识库、文档提交（文件分片 / URL / 问答对 / 笔记）、纯 Rust 解析分块、`ai_worker` 入库流水线、分块管理与检索测试 API 与 Flutter 页面；问答、总结与模型管理后台页面在 M3 提供。

## 文档

| 文档 | 内容 |
|---|---|
| [docs/planning.md](docs/planning.md) | 项目规划：定位、三家参考取舍、v1 验收、M1–M4 里程碑、v1.1 / v2 路线、风险 |
| [docs/architecture.md](docs/architecture.md) | 项目架构：分层、租户模型、仓库结构、单机与分布式部署、安全 |
| [docs/features.md](docs/features.md) | 功能说明：各模块做什么、边界在哪 |
| [docs/technical-architecture.md](docs/technical-architecture.md) | 技术架构：crate 划分、数据模型、异步队列、RAG 内核、模型网关、并发与安全实现 |
| [docs/request-flows.md](docs/request-flows.md) | 业务请求周期：登录鉴权、知识入库、检索测试、问答 SSE、总结、管理后台请求 |
| [docs/technology.md](docs/technology.md) | 使用的技术说明：每项技术用在哪、为什么选它、复用了哪些 crate |
| [docs/README.md](docs/README.md) | 文档索引与 SVG 图目录 |
| [docs/pet.md](docs/pet.md) | 项目宠物明眸：形象设定、五种状态、十二种表情、资产清单与替换约定 |
| [设计文档](docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md) | 平台完整设计（数据模型、接口边界、既定决定） |

## 项目结构

```
ai-knowledge/
├── admin/                 # Rust 服务端（bee_admin，基于 bee-rust-admin 扩展）+ web/ 管理前端
├── crates/
│   ├── ai_core/           # 解析器（PDF / DOCX / XLSX / PPTX / MD / TXT / HTML / CSV）、分块、稀疏编码与 RRF、检索配置
│   ├── ai_llm/            # 模型供应商网关（OpenAI 兼容 embedding 批量；chat 流式 / rerank 随 M3）
│   ├── ai_index/          # Qdrant 适配 + 对象存储适配（本地卷；S3 随 M4）
│   └── ai_worker/         # worker 二进制：Redis Streams 队列 + 解析 → 分块 → 嵌入 → 索引（总结 map-reduce 随 M3）
├── app/                   # Flutter 客户端（Android / iOS）
├── deploy/                # 单机 compose、配置模板与一键启动脚本（服务端 Dockerfile 位于根目录）
├── docs/                  # 项目文档与 docs/diagrams/*.svg
├── site/                  # 项目静态站点（中英双语，可直接用 nginx 托管）
└── README.md              # 中文说明（英文版：README.en.md）
```

## 路线图

- **v1**（进行中，M1、M2 已完成）：docker 部署、登录注册、提交知识、使用 AI 得到知识（带引用问答 + 总结）——四个里程碑 M1–M4，详见 [docs/planning.md](docs/planning.md)。
- **v1.1**：标签 / 元数据过滤、父子分块、PDF 页码定位、分享链接 / 嵌入 / 海报、对外 API + API Key + OpenAI 兼容端点、知识库级授权、组织审计、回收站、暗色模式、k8s manifests。
- **v2**：第三方连接器与批量爬取、OCR / 版面解析可选服务、模板分块、图片 / 音视频、GraphRAG / Wiki / RAPTOR、Agentic 检索、联网搜索、MCP、IM 渠道、SSO / OIDC、文档级 ACL、评测集、Web 用户端、工作流 / Agent。

## 开源许可

- 项目代码以 [Apache-2.0](LICENSE) 许可开源，版权声明与第三方组件许可见 [NOTICE](NOTICE)。
- 管理后台（`admin/`）基于 [bee-rust-admin](https://github.com/erikwang2013/bee-rust-admin)（Apache-2.0）扩展。
- 项目原创宠物「明眸（Mingmou）」及其图集（`assets/pet/`、`site/assets/img/{zh,en}/pet/`、`site/assets/img/{zh,en}/og.*`、`assets/favicon.svg`）为原创作品，随项目以 Apache-2.0 许可分发（见 [docs/pet.md](docs/pet.md) §5）。
- 从 bee-rust-admin 沿用的视觉资产（如 `admin/web/public/keeper*.svg` 等）**不在开源许可范围内**，商业使用需取得授权，详见 [ASSETS-LICENSE.md](ASSETS-LICENSE.md)。
- Flutter 客户端（`app/`）内附有同一份许可证副本 `app/LICENSE`。
