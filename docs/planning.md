# ai-knowledge 项目规划

> 日期：2026-12-21 · 更新：2026-12-26 · 状态：M1（骨架与账号）、M2（知识提交与入库）已完成；当前版本 v1.2.0
> 版本约定：发布标签按里程碑递增（v1.1.0 = M1、v1.2.0 = M2，后续 M3 / M4 依次为 v1.3.0 / v1.4.0）；下文「v1.1 第一批迭代」是规划范围代号，不是版本号
> 设计文档：[superpowers/specs/2026-12-21-ai-knowledge-platform-design.md](superpowers/specs/2026-12-21-ai-knowledge-platform-design.md)
> 市场功能盘点等内部规划资料保存在开发分支 `dev` 的 `plan/` 目录

![项目规划路线图](diagrams/planning.svg)

## 1. 定位与目标

ai-knowledge 是一个开源的 AI 知识库平台：**企业和个人**都可以把自己的知识（文档、网页、问答、笔记）提交进来，用 AI 对知识做**查询问答**与**总结**。

- 参考 Dify、FastGPT、RAGFlow 的功能与实现方式，取各自最值得学的地方，聚合成一条可靠的主链路，而不是把三家功能拼成一个巨大的并集。
- 管理后台基于 [bee-rust-admin](https://github.com/erikwang2013/bee-rust-admin) 扩展；最终用户客户端使用 Flutter。
- 服务端用 Rust（bee-rust 框架）写就，crates.io 上优先复用 erikwang2013 的 crate。
- 支持 Docker 单机一键部署与分布式多副本部署；架构按「千万级用户 / 亿级文档存量可水平扩展」设计（问答瓶颈在模型推理，用队列、限流、缓存、配额兜住）。

## 2. 从三家借什么、不借什么

| 来源 | 借 | v1 不借 |
|---|---|---|
| RAGFlow | 「解析 → 分块 → 混合检索 → 带引用问答」完整链路；分块预览；引用溯源；表格/结构感知分块思路 | Python + deepdoc 全套 OCR/版面模型；Elasticsearch/Infinity 依赖；Agent |
| FastGPT | 知识库易用性：检索测试（命中测试）；QA 对分块；分块编辑；知识库管理体验 | MongoDB / Next.js 技术栈；工作流编排 |
| Dify | 模型供应商与模型分离的统一抽象（chat / embedding / rerank）；多租户工作空间模型；OpenAI 兼容模型接入 | 应用搭建器、工作流、插件市场、Agent/MCP |

聚合原则：v1 只把「注册登录 → 组织/个人空间 → 提交知识 → 异步解析入索引 → 混合检索 → 带引用问答/总结」这条主链路做扎实、可运维、可水平扩展。

## 3. v1 范围与验收口径

**验收口径（用户定的）**：可 docker 部署、登录注册、提交知识、使用 AI 得到知识。

**v1 在范围内**：

- 账号：用户名 + 密码 + 图形验证码注册登录；JWT（token_version 失效）；个人组织自动创建；企业组织创建与邀请码加入；角色 owner / admin / member。
- 知识：文件分片上传（秒传、续传、魔数校验）、网页 URL、问答对、笔记；解析 → 分块 → 嵌入 → Qdrant 异步入库；文档状态与重试；分块预览/启停/编辑增删；解析产物去重（`parse_cache`）。
- 检索与问答：dense + BM25 sparse 混合检索 + RRF + rerank；多 KB 联合检索（按嵌入模型分组）；检索测试；查询改写开关；SSE 流式问答；引用与原文查看；会话历史；文档总结 / 主题总结。
- 模型与运营：供应商 / 模型管理（OpenAI 兼容、Anthropic、Ollama）；用量与组织月度 token 配额；管理后台（租户、用户、知识库、任务队列、用量、仪表盘）；Flutter 客户端。
- 部署：docker compose 单机（MySQL / Redis / Qdrant / server / worker / nginx）；分布式多副本同一镜像。

**v1 不做**：工作流 / Agent / 插件 / MCP；OCR 与 deepdoc 级版面解析；对外 API 与 API Key；分享链接与海报；SSO、文档级 ACL、第三方连接器；计费支付；Web 用户端；k8s Helm chart。

## 4. 阶段规划

| 里程碑 | 目标 | 主要交付 | 完成标准（可演示） |
|---|---|---|---|
| **M1 骨架与账号** | 平台能跑起来、能登录 | 仓库与 Cargo workspace；接入 bee-rust-admin（Rust 服务端 + React 前端）；单机 compose 起 MySQL / Redis / Qdrant；注册登录（poster-rust 验证码、argon2id、jwt-rust、security-rust 限流）；组织 / 成员 / 邀请码；Flutter 登录注册壳 | `docker compose up -d` 起全套；Flutter 注册登录、建企业、邀请码加入、切换组织 |
| **M2 知识提交与入库** | 知识能从入口流到可检索 | 文件分片上传（aetherupload-rust + Dart 分片客户端）；URL / 问答对 / 笔记提交；`ai_worker` 解析 → 分块 → 嵌入 → Qdrant；文档状态、失败原因、重试、重建索引；分块预览 / 启停 / 编辑增删；检索测试 | 上传一份 PDF 后文档状态变为 ready；在检索测试里能看到命中片段与分数 |
| **M3 问答与总结** | AI 能基于知识回答与总结 | 混合检索 + RRF + rerank；SSE 流式问答；引用卡片与原文查看；会话历史；文档总结（同步 / 异步 map-reduce）；主题总结；模型供应商与模型管理；用量与配额；管理后台租户 / 用户 / KB / 任务 / 仪表盘页面 | Flutter 选库提问，流式返回带引用回答；总结落「总结记录」；超额请求被拒绝 |
| **M4 上线打磨** | 可发布 v1.0 | 全接口限流与安全收尾（SSRF、扫描、密钥）；可观测（日志 / 关键指标）；单机 + 分布式 compose；apidoc 接口文档、部署文档、开源 README；跨租户负向测试；压测基线 | 四项验收全部通过；在单机 compose 与分布式拓扑各跑通一遍；发布正式版本标签 |

当前进度（2026-12-26）：M1（v1.1.0）与 M2（v1.2.0）已完成并发布；M3、M4 待开发。

每个里程碑结束都应处于「可运行、可演示」状态，不做大爆炸式合入。

## 5. 路线图

**第一批迭代（规划代号 v1.1）**：邮件通知体系（邮箱验证 / 找回密码 / 新设备提醒 / 邮件邀请 / 解析失败与总结完成与配额预警邮件 / 通知偏好）、标签/元数据 + 检索过滤、父子分块、PDF 页码定位、建议问题、自定义提示词与生成参数、检索过程与耗时展示、赞踩反馈、分享链接 / 公开问答窗 / iframe 嵌入 + poster-rust 海报、对外 REST API + API Key + OpenAI 兼容端点 + 外部知识库 API、知识库级授权、组织审计、知识库回收站、可选规模组件（ES/OpenSearch 全文检索、ClickHouse 用量分析、NATS 事件总线）、暗色模式、k8s manifests。

**v2 路线图**：第三方连接器与批量爬取、OCR / 版面解析可选服务、模板分块、图片 / 音视频知识、GraphRAG / Wiki / RAPTOR、Agentic 检索、跨语言检索、联网搜索、MCP、IM 渠道、SSO / OIDC、文档级 ACL、评测集与 badcase 回归、Web 用户端、工作流 / Agent、更多向量库。

## 6. 关键风险与对策

| 风险 | 影响 | 对策 |
|---|---|---|
| 纯 Rust 解析复杂 PDF / 扫描件质量有限 | 复杂资料入库后检索效果差 | v1 明确提示「需要 OCR」；v2 以可选解析服务引入 OCR / 版面解析；检索测试帮助及早发现 |
| 上游模型限流 / 不稳定 | 问答失败或变慢 | `ai_llm` 网关重试退避、超时、并发信号量 + Redis 令牌桶、按供应商配置；失败明确报错不计费 |
| 范围膨胀（三家功能全塞） | v1 迟迟不能上线 | 严格守住 §3 的 v1 边界；其余功能全部进 v1.1 / v2 清单 |
| Flutter 分片上传协议需自实现 | M2 工期不确定 | 协议 2.0 固定、先做最小客户端并写协议级测试；必要时先用 URL / 问答对 / 笔记路径验收 |
| 多实例状态共享 | 验证码 / 限流 / 队列在多副本下失效 | 平台接口一律走 Redis（验证码存储、ThrottleStore、Streams 队列、令牌桶）；单机与分布式同一条路径 |
| 大文档异步总结结果回传 | 跨实例推送复杂度 | 结果落 `summary_task`，客户端轮询，不做跨实例 pub/sub |
| 依赖 crate 版本错位 | 编译或行为不一致 | 统一对一个版本（如 security-rust 与 bee_router 对齐 4.x），升级时一并验证既有登录与上传用点 |
| 许可证与素材 | 开源发布合规 | 代码 Apache-2.0；bee-rust-admin 的宠物/图片等视觉资产不在开源许可内，沿用需保留声明或移除 |

## 7. 文档与任务位置

- 设计文档：`docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md`
- 市场功能盘点、开发规划与开发任务：保存在开发分支 `dev` 的 `plan/` 目录（主分支不包含开发任务与开发规划）
- 项目文档：`docs/README.md` 为索引
