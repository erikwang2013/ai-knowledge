# ai-knowledge 文档索引

> 开源 AI 知识库平台 · 文档索引（2026-12-21）
> 根目录介绍见 [../README.md](../README.md)

## 项目文档

| 文档 | 内容 | 图 |
|---|---|---|
| [项目规划](planning.md) | 定位与目标、三家参考取舍、v1 范围与验收口径、M1–M4 阶段规划、v1.1 / v2 路线图、风险与对策 | [diagrams/planning.svg](diagrams/planning.svg) |
| [项目架构](architecture.md) | 分层架构、身份与租户模型、仓库与模块结构、单机与分布式部署、安全架构、关键取舍 | [diagrams/architecture.svg](diagrams/architecture.svg) |
| [功能说明](features.md) | 账号组织、知识提交、解析分块、检索、问答与总结、模型接入、用量配额、管理后台、Flutter 客户端、后续规划 | [diagrams/features.svg](diagrams/features.svg) |
| [技术架构](technical-architecture.md) | 进程与部署单元、crate 划分、数据层设计（MySQL / Qdrant / Redis / 对象存储）、异步队列、RAG 内核、模型网关、并发与安全实现 | [diagrams/technical-architecture.svg](diagrams/technical-architecture.svg) |
| [业务请求周期](request-flows.md) | 注册登录鉴权、组织与邀请码、知识提交入库、检索测试、问答 SSE、总结（同步 / 异步）、管理后台请求、错误码约定 | [request-auth.svg](diagrams/request-auth.svg) · [request-ingest.svg](diagrams/request-ingest.svg) · [request-retrieval-test.svg](diagrams/request-retrieval-test.svg) · [request-chat.svg](diagrams/request-chat.svg) · [request-summary.svg](diagrams/request-summary.svg) · [request-admin.svg](diagrams/request-admin.svg) |
| [使用的技术](technology.md) | 选型原则、后端框架、数据与检索、AI 网关、复用的 erikwang2013 crates、客户端、部署工程、不选清单 | [diagrams/technology.svg](diagrams/technology.svg) |
| [项目宠物 · 明眸](pet.md) | 项目宠物明眸的形象设定、五种状态、十二种表情、中英文图集资产与替换约定 | [pet/mingmou-onduty.svg](../site/assets/img/zh/pet/mingmou-onduty.svg) |

## 规划与设计输入

- 开发规划与开发任务（`plan/` 目录）：
  - [开发规划总纲](../plan/development-plan.md)
  - [开发任务总清单](../plan/tasks.md)
  - 里程碑详细计划：[M1 骨架与账号](../plan/tasks-m1-foundation.md) · [M2 知识提交与入库](../plan/tasks-m2-ingest.md) · [M3 问答与总结](../plan/tasks-m3-qa-summary.md) · [M4 上线打磨](../plan/tasks-m4-release.md)
  - [模块功能深拆与开发任务（v1 映射 · v1.1 130 项 · v2 67 项）](../plan/modules.md)
  - [可选规模组件评估（Elasticsearch/OpenSearch · ClickHouse · NATS JetStream）](../plan/scale-infrastructure.md)
  - [复核建议 → 具体功能任务对照总表（Traceability）](../plan/traceability.md)
  - [三家最优功能与实现方式聚合](../plan/feature-aggregation.md)（Dify / FastGPT / RAGFlow）
  - [市场功能盘点与取舍](../plan/feature-inventory.md)
  - [缺口复核：功能 / 技术 / 安全](../plan/gap-review.md)
- [平台设计文档](superpowers/specs/2026-12-21-ai-knowledge-platform-design.md)

## 图目录（`docs/diagrams/`）

| 文件 | 图 |
|---|---|
| `planning.svg` | 项目规划路线图（里程碑 → v1.1 → v2 + 验收口径） |
| `architecture.svg` | 项目架构（客户端 → 接入 → server / worker → 数据 → 外部模型） |
| `features.svg` | 功能地图（六大功能域） |
| `technical-architecture.svg` | 技术架构（分层 + crates + 数据层） |
| `technology.svg` | 技术栈总览（六类技术） |
| `request-auth.svg` | 请求周期：注册 / 登录 / 鉴权 |
| `request-ingest.svg` | 请求周期：知识提交与入库（异步） |
| `request-retrieval-test.svg` | 请求周期：检索测试 |
| `request-chat.svg` | 请求周期：问答（SSE 流式） |
| `request-summary.svg` | 请求周期：总结（同步与异步） |
| `request-admin.svg` | 请求周期：管理后台请求（RBAC） |
