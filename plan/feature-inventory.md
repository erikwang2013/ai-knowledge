# ai-knowledge 市场功能盘点与取舍

日期：2026-12-21
用途：开发规划与开发任务的功能输入；设计文档见 `docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md`。

## 1. 对标产品定位（2026 年末）

| 产品 | 一句话定位 | 强项 |
|---|---|---|
| Dify | LLM 应用开发平台（知识库是子系统） | 模型供应商抽象、父子分块、元数据过滤、外部知识库 API、工作流/插件生态 |
| FastGPT | 知识库问答 + 可视化 Flow | 分块管理（编辑/QA 拆分）、混合检索+重排、检索测试、标签/元数据、文件级 ACL、分享窗口/iframe、MCP |
| RAGFlow | 深度文档理解的 RAG 引擎 | DeepDoc（OCR/版面/表格识别）、模板分块、分块可视化、GraphRAG/Wiki/RAPTOR、混合检索+重排+引用溯源、Agentic 检索 |
| MaxKB | 开箱即用的企业知识库问答 | 中文体验、网页抓取、命中测试、工作流、MCP、一键嵌入；GPL-3.0 |
| AnythingLLM | 本地优先 all-in-one | 单容器、工作区隔离、引用溯源、嵌入挂件；仅向量检索 |
| Onyx（原 Danswer） | 企业 AI 搜索与上下文层 | 50+ 连接器、文档级 ACL + 权限感知检索、SSO/SCIM、Vespa 混合索引 |
| WeKnora | 腾讯开源的企业知识管理框架 | 多租户 + 四级 RBAC、RAG/Agent/Wiki 一体、混合检索+引用、OIDC、MCP、同步源（飞书/Confluence/GitLab/Notion/RSS） |
| NotebookLM | 消费级源约束研究助手 | 严格 grounding + 行内引用、音频概览、思维导图、报告/闪卡/测验 |

## 2. 功能盘点（按落点）

落点口径：
- **v1 已有**：设计文档已纳入 v1
- **v1 补齐**：本次调研后新加进 v1
- **v1.1**：第一批迭代
- **v2**：路线图
- **不做**：明确不做

### A. 知识接入

| 能力 | 市面代表 | 落点 |
|---|---|---|
| 文件上传（PDF/Office/MD/TXT/HTML/CSV） | 全部 | v1 已有（aetherupload 分片/秒传/续传） |
| 网页单页 URL 抓取 | Dify/FastGPT/RAGFlow/MaxKB | v1 已有（SSRF 防护） |
| 手工录入：QA 对 / 笔记 / 粘贴文本 | FastGPT/Dify/MaxKB | v1 已有 |
| 批量网页爬取（站点/sitemap） | RAGFlow/MaxKB/Dify | v2 |
| 第三方连接器（飞书/钉钉/企微/Confluence/Notion/GitLab/网盘/Slack/Drive） | Onyx/WeKnora/RAGFlow/Dify | v2 |
| 外部知识库 / API 知识库 | Dify/FastGPT | v1.1 |
| 增量同步 / 文档版本 | Onyx/WeKnora | v2 |
| 图片知识库（VLM 描述 + 图片向量） | FastGPT | v2 |
| 音视频文件转写入库 | NotebookLM/RAGFlow | v2 |

### B. 解析与分块

| 能力 | 市面代表 | 落点 |
|---|---|---|
| 基础解析（文本 PDF/Office/HTML/MD/CSV） | 全部 | v1 已有（纯 Rust） |
| OCR / 版面分析 / 表格识别（扫描件、复杂 PDF） | RAGFlow DeepDoc（Dify 靠插件） | v2（可选解析服务） |
| 通用结构感知分块 / QA 分块 / 表格整表 | 全部 | v1 已有 |
| 模板分块（论文/书/法律/手册/简历/邮件） | RAGFlow | v2 |
| 父子分块（小块检索、大块上下文） | Dify | v1.1 |
| 分块预览 / 启停 / 重试 / 重建索引 | 全部 | v1 已有 |
| 分块编辑 / 新增 / 删除（单块重嵌入） | FastGPT/RAGFlow/Dify | **v1 补齐** |
| 标签/元数据 + 检索过滤 | Dify/FastGPT/RAGFlow/Onyx | v1.1 |
| 多模态解析 / 图片说明 | RAGFlow/FastGPT | v2 |
| GraphRAG / Wiki / RAPTOR 分层摘要 | RAGFlow/WeKnora | v2 |

### C. 检索

| 能力 | 市面代表 | 落点 |
|---|---|---|
| 向量 + BM25 混合检索 + RRF | RAGFlow/FastGPT/Dify | v1 已有 |
| Rerank 模型 | FastGPT/RAGFlow/MaxKB | v1 已有 |
| 多知识库联合检索 | 全部 | v1 已有（按嵌入模型分组 + RRF） |
| 检索测试 / 命中测试 | FastGPT/MaxKB/Dify/RAGFlow | v1 已有 |
| 检索参数（top-k/阈值/权重/改写） | 全部 | v1 已有（组织默认 + 请求覆盖） |
| 查询改写 / 多查询 | Dify/RAGFlow | v1 已有（可选开关） |
| 元数据过滤 | Dify/RAGFlow/Onyx | v1.1 |
| Agentic 检索 / 多步推理 | RAGFlow/NotebookLM | v2 |
| 跨语言检索 | RAGFlow | v2 |
| 引用溯源（片段级，可看原文） | 全部 | v1 已有 |
| PDF 页码定位 / 原文高亮 | RAGFlow | v1.1 |

### D. 问答与生成

| 能力 | 市面代表 | 落点 |
|---|---|---|
| 多轮对话 / 流式 / 停止 / 历史 | 全部 | v1 已有 |
| 文档总结 / 多文档总结 / 主题总结 | NotebookLM/RAGFlow | v1 已有 |
| 无命中明确说「找不到」 | NotebookLM/RAGFlow | v1 已有 |
| 建议问题 / 追问推荐 | NotebookLM/Dify | v1.1 |
| 自定义系统提示词 / 生成参数 | Dify/FastGPT | v1.1 |
| 检索过程与耗时展示 | FastGPT | v1.1 |
| 赞踩反馈 | FastGPT/Dify | v1.1 |
| 音频概览 / 思维导图 / 闪卡 / 报告模板 | NotebookLM | v2 |
| 联网搜索增强 | Dify/Onyx/Open WebUI | v2 |
| 对话分享 / 公开问答窗 / iframe 嵌入 | FastGPT/AnythingLLM/MaxKB | v1.1 |
| 分享海报（poster-rust） | — | v1.1 |
| badcase 回流评测集 | FastGPT/Dify | v2 |

### E. 模型

| 能力 | 市面代表 | 落点 |
|---|---|---|
| 供应商/模型分离、用途分类（chat/embedding/rerank）、连通测试、默认模型 | 全部 | v1 已有 |
| Ollama / 本地模型接入 | 全部 | v1 已有 |
| 视觉 / OCR 模型接入 | RAGFlow/Dify | v2 |
| 模型路由 / 兜底 / 成本策略 | Dify | v2 |

### F. 权限与治理

| 能力 | 市面代表 | 落点 |
|---|---|---|
| 多租户 / 组织隔离 / 成员角色 / 邀请码 | WeKnora/Onyx | v1 已有 |
| 平台管理后台（RBAC/菜单权限/审计/定时任务） | — | v1 已有（bee-rust-admin） |
| 知识库级授权（只读/可写成员） | WeKnora/Onyx | v1.1 |
| 文档级 ACL、权限继承、权限感知检索 | Onyx/FastGPT(file ACL) | v2 |
| SSO / OIDC / SAML / SCIM | Onyx/WeKnora | v2 |
| 组织级审计日志 | WeKnora | v1.1 |
| API Key（按范围授权） | Dify/FastGPT/RAGFlow/WeKnora | v1.1 |
| 配额 / 用量 / token 统计 | Dify/FastGPT | v1 已有 |
| 备份 / 保留策略（admin 已有） | — | v1 已有 |
| 知识库回收站 / 删除恢复 | — | v1.1 |
| 评测集 / 回归测试 | FastGPT/Dify | v2 |

### G. 集成与开放

| 能力 | 市面代表 | 落点 |
|---|---|---|
| REST API | 全部 | v1.1 |
| OpenAI 兼容 API / SDK | Dify/RAGFlow/WeKnora | v1.1 |
| 外部知识库 API（被 Dify 等调用） | Dify/FastGPT | v1.1 |
| MCP server / client | Dify/FastGPT/RAGFlow/MaxKB/WeKnora | v2 |
| Webhook / IM 渠道（企微/飞书/钉钉/Slack/Telegram） | WeKnora/MaxKB/FastGPT | v2 |
| 嵌入 widget / 浏览器扩展 | AnythingLLM/Onyx | v2 |

### H. 客户端与体验

| 能力 | 市面代表 | 落点 |
|---|---|---|
| Flutter 移动端（Android/iOS） | 主流开源产品基本只有 Web —— 我们的差异点 | v1 已有 |
| 管理后台 React（bee-rust-admin） | — | v1 已有 |
| Web 用户端 | 全部 | v2 |
| 多语言界面 | Dify/FastGPT | v1 中文（i18n 预留，英文后补） |
| 暗色模式 | — | v1.1 |
| 工作流 / Agent 编排 | Dify/FastGPT/RAGFlow/MaxKB | v2（v1 明确不做） |

### 明确不做（v1 及可见路线内）

- 自研基座模型 / 微调训练
- 自研向量数据库 / 检索引擎（用 Qdrant）
- SaaS 计费支付系统
- 多端之外的原生桌面客户端（Flutter 代码可编译即可）

## 3. 本次调研带来的设计改动

1. **v1 补齐一项**：分块编辑 / 新增 / 删除（文字改动后单块重嵌入）。三家参考产品都有，且分块以 MySQL 为真源，成本低、对知识质量影响大。
2. **v1.1 扩展**：标签/元数据 + 检索过滤、父子分块、PDF 页码定位、建议问题、自定义提示词与生成参数、检索过程与耗时展示、赞踩反馈、分享链接/公开问答窗/iframe 嵌入 + poster-rust 海报、对外 REST API + API Key + OpenAI 兼容端点 + 外部知识库 API、知识库级授权、组织审计、知识库回收站、暗色模式、k8s manifests。
3. **v2 清单**：第三方连接器、批量爬取、OCR/版面解析可选服务、模板分块、图片/音视频知识、GraphRAG/Wiki/RAPTOR、Agentic 检索、跨语言检索、联网搜索、MCP、IM 渠道、SSO/OIDC、文档级 ACL、评测集与 badcase 回归、Web 用户端、工作流/Agent、更多向量库。
4. **维持的判断**：v1 不做工作流/Agent 编排；解析保持纯 Rust 基础能力，OCR/DeepDoc 级解析放 v2 可选解析服务。

## 4. 主要来源（2026-12 检索）

- 开源 RAG 平台横评与选型：<https://worktile.com/solution-1/archives/251420>、<https://sumshare.cn/blog/2026/09/19/sme-rag-platforms/>、<https://aicoding.juejin.cn/post/7688611918492270634>
- RAGFlow 发布说明与 0.21 引入管道：<https://ragflow.io/docs/release_notes>、<https://ragflow.com.cn/blog/ragflow-0.21.0-ingestion-pipeline-long-context-rag-and-admin-cli>、<https://raw.githubusercontent.com/chappyasel/meta-kb/refs/heads/main/raw/deep/repos/infiniflow-ragflow.md>
- FastGPT / Dify 对比与实测：<https://fastgpt.io/compare/dify-vs-fastgpt>、<https://raw.githubusercontent.com/mindcarver/91ai/refs/heads/main/docs/evaluation/kb-rag-platform-benchmark.md>
- WeKnora / Onyx 对比：<https://selfhostmap.com/alternatives/weknora/>、<https://selfhostmap.com/alternatives/onyx/>
- NotebookLM（Gemini Notebook）功能：<https://www.digitalocean.com/resources/articles/what-is-notebooklm>、<https://realpython.com/ref/ai-coding-tools/notebooklm/>
- 对标调研清单（2026-10）：<https://raw.gitcode.com/suijiong/knowledge-forge-py/raw/0d6a0ce3bbd798750aaf615cb03110760e97b747/docs/%e8%bf%ad%e4%bb%a3%e8%ae%be%e8%ae%a1-%e5%bc%80%e6%ba%90%e8%b0%83%e7%a0%94%e4%b8%8e%e6%bc%94%e8%bf%9b%e8%a7%84%e5%88%92.md>
