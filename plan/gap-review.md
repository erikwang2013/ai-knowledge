# 缺口复核：功能 / 技术 / 安全（2026-12-21）

> 范围：对照 [设计文档](../docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md)、[功能说明](../docs/features.md)、[开发规划总纲](development-plan.md) 与四个里程碑计划，以及 Dify / FastGPT / RAGFlow / MaxKB / AnythingLLM / Onyx / WeKnora 的常见能力。
> 结论：**有缺口**。共 29 项 v1 必须补上的遗漏/缺陷（有部分重叠，如压缩炸弹同时记在技术与安全；均已直接改入计划），其余进 v1.1 / v2 扩展；文末列出明确接受的风险。

## 0. 摘要

| 维度 | v1 必补 | v1.1 扩展 | v2 扩展 |
|---|---|---|---|
| 功能 | 5 项 | 10 组 | 8 组 |
| 技术 | 11 项 | 8 组 | 6 组 |
| 安全 | 13 项 | 9 组 | 7 组 |

最关键的 5 个漏项（v1 必补）：

1. **多轮对话上下文没进模型**：计划里的问答只把「检索片段 + 当前问题」给模型，追问（"那价格呢？"）无法基于上一轮；查询改写也没带对话历史。
2. **app JWT 与 admin JWT 可能共用同一密钥**：两套身份若用同一 `[jwt] secret` 且不校验令牌类型，存在跨身份令牌混淆风险。必须独立密钥 + 类型声明。
3. **知识库改配置 / 换嵌入模型没有接口**：设计写了「换嵌入模型或改分块配置必须重建索引」，但接口只有改名改描述，也没有全库重建索引的明确实现。
4. **Qdrant payload 没建索引**：按 `org_id / kb_id / doc_id / enabled` 过滤在数据量大时会全扫 payload；collections 创建时必须建 payload index。
5. **队列与 worker 的崩溃恢复缺失**：消费者崩溃后 pending 消息没有回收（XAUTOCLAIM）；worker 串行消费；同一文档并发重复处理没有锁；zip 炸弹与 CPU 密集解析会拖垮 worker。

---

## 1. 功能：缺口与扩展

### 1.1 v1 必补（已改入计划）

| # | 问题 | 现状 | 处理 | 任务 |
|---|---|---|---|---|
| F1 | 多轮对话丢失上下文 | 会话存在，但 M3-7 只把当前问题 + 检索片段发给模型；M3-5 改写只用当前问题 | 取最近 6 条消息（按 token 预算截断）作为模型历史消息；改写输入带对话历史（`build_rewrite_input`） | M3-4 / M3-5 / M3-7 |
| F2 | 知识库改配置 / 换嵌入模型无接口 | 设计要求「换嵌入模型或改分块配置必须重建索引」，计划只允许改名称/描述 | 新增 `PUT /api/v1/app/kbs/{id}/config`（embedding_model_id / chunk_config）与明确的 `POST /kbs/{id}/reindex`；换模型时清旧 collection 该 KB 的点，所有 ready 文档版本 +1 重新入队 | M2-10 / M2-13 |
| F3 | 忘记密码无任何找回途径 | 只有改密（知道旧密码） | v1：管理后台「重置平台用户密码」（`PUT /api/v1/app-users/{id}/password`，token_version +1，审计）；v1.1：邮件自助找回 | M1-6（v1）；v1.1 |
| F4 | 平台用户登录记录缺失 | 设计 §4.1 写了「登录记录」，计划只有限流与管理员登录日志 | 新增 `app_login_log` 表：登录成功 / 失败原因 / 退出 / IP / UA，M1-4 写入；v1.1 做管理端查询页 | M1-3 / M1-4 |
| F5 | 模型删除无引用保护、嵌入维度靠手填 | 删模型/供应商可能让已绑定 KB/默认模型悬空；维度填错要到写入 Qdrant 才报错 | 被 KB `embedding_model_id` 或 `org.default_chat_model_id` 引用的模型不可删（409 `llm.model_in_use`）；连通性测试对 embedding 返回探测到的 dimension | M3-1 / M3-3 |
| F6 | 文档/任务进度与「失败重试」之外的运维细节 | 无任务进度百分比、无取消入库、文档不能改名 | 取消/进度放 v1.1；v1 已在文档状态机 + 任务表 + 重试/重建索引覆盖（接受） | — |

### 1.2 v1.1 扩展（补进功能盘点）

- **邮件通知体系**：统一邮件通道（复用管理后台既有 SMTP 配置 + 投递账本 / 失败重试 + zh/en 模板）、事件邮件（邮箱验证、找回密码、新设备登录、邮件邀请成员、解析失败通知上传者、总结完成通知发起人、配额预警通知 owner/admin）、通知偏好设置（email / in_app 分类开关）；v2 的邮箱入库（IMAP / 转发地址）与定期邮件摘要。→ V11-J-08/09/10、V11-B-03、V11-A-01/02/05、V11-I-03（v2：V2-C-05、V2-J-06）
- **批量导入 / 导出**：CSV / XLSX / JSONL 批量导入 QA 对与笔记（FastGPT QA 拆分导入、MaxKB 批量导入）；知识库导出（JSONL / Markdown + 附件清单）便于迁移备份。
- **批量操作**：批量删除、批量重建索引、跨 KB 移动文档。
- **文档管理**：重命名、失败任务取消、解析/索引进度百分比、原文下载（`Content-Disposition: attachment` + `nosniff`）。
- **问答体验**：自动生成会话标题、重新生成回答、编辑后重发、复制回答、回答内引用 hover 预览、追问推荐（已有建议问题）。
- **模型管理**：从 OpenAI 兼容 `/v1/models` 自动拉取模型列表；embedding 维度自动填；按组织模型白名单；每模型单价配置 + 用量费用估算展示；主模型失败时降级到备用模型。
- **检索**：关键词 / 语义 / 混合模式切换；命中片段高亮；检索缓存（相同 query 短期缓存）。
- **通知**：站内通知中心（解析失败、总结完成）；Webhook 事件回调（`ingest.failed` / `summary.done`）。
- **账号**：邮件验证（注册 / 找回密码，复用 bee-rust-admin 的 SMTP 配置）；登录设备与会话管理（列表 + 踢出）；账号注销与个人数据导出。
- **合规与数据**：知识库回收站（已有计划）、PII 脱敏入库选项（手机号 / 身份证等正则脱敏后再切块）。
- **客户端**：Flutter 英文 i18n、暗色模式（已有计划）、流式回答断线提示与一键重试。

### 1.3 v2 扩展

- 多模态问答（图片/图表理解、VLM 描述入库）、音视频转写。
- 计费与套餐（按 token / 存储 / 席位的配额与账单）。
- 知识图谱、RAPTOR、Agentic 检索（已有计划）之上的**多步推理回答过程展示**。
- 文档对比问答（两份合同/文档差异）、会话内多文档交叉摘要报告模板。
- 移动端推送通知（FCM / APNs）。
- 浏览器扩展、Web 用户端、工作流 / Agent、MCP（已有计划）。
- 模型评测平台（评测集、A/B、回归）。
- 语义缓存（高频问题的回答 / 检索结果复用，按模型 + 知识库版本失效）。

---

## 2. 技术：缺口与扩展

### 2.1 v1 必补（已改入计划）

| # | 问题 | 影响 | 处理 | 任务 |
|---|---|---|---|---|
| T1 | Qdrant 未建 payload 索引 | `org_id / kb_id / doc_id / enabled` 过滤随点数退化为扫描，违背水平扩展目标 | `ensure_collection` 同时为 `org_id / kb_id / doc_id / chunk_id`（integer）与 `enabled`（bool）建 payload index；测试校验 collection 的 payload_schema | M2-6 |
| T2 | 队列崩溃恢复缺失 | worker 崩溃/重启时 pending 消息永远留在 PEL；任务卡住 | `QueueConsumer::reclaim_stale`（XAUTOCLAIM / XCLAIM，idle > 5 分钟）在空闲循环周期性回收；`kb_job` 启动扫描把「running 且超时」重置为 queued 再入队 | M2-9 / M2-12 |
| T3 | worker 串行消费 + 无并发锁 | 吞吐低；重复投递 / 重试导致同一文档被两个任务同时改写（重复 chunk、重复向量） | `[queue] worker_concurrency = 2` 信号量并发；处理前获取 Redis 锁 `lock:doc:{id}` / `lock:chunk:{id}`（SET NX EX 600），拿不到锁跳过重投；测试并发 handle 同一文档不重复 | M2-9 / M2-12 |
| T4 | CPU 密集解析阻塞 tokio 线程 | 大 PDF / Office 解析卡住 worker 其它任务 | 解析 / 分块 / 稀疏编码放进 `tokio::task::spawn_blocking` | M2-12 |
| T5 | 压缩炸弹与内存失控 | 恶意 docx/pptx/xlsx 可 OOM worker | `ai_core::parse::office` 限制解压总大小 ≤ 64MB、条目数 ≤ 500，超限 → `ParseError::Corrupt` | M2-3 |
| T6 | 嵌入输入超过模型上限 | 块文本超模型上下文导致上游 400 或隐式截断 | 嵌入前按 `llm_model.context_length`（>0 时按 `estimate_tokens` 截断）截断块文本并记 warn | M2-12 |
| T7 | SSE 长时间无字节被代理/客户端断开 | 模型首 token 慢或长思考时 nginx / 移动网络断连 | 生产者任务每 15s 发 SSE 注释心跳 `: ping\n\n`（`tokio::select!` + interval）；客户端解析忽略 `:` 注释行 | M3-7 / M3-11 |
| T8 | 上游不返回 usage 时配额失效 | 部分供应商流式不报 usage → 全记 0，配额形同虚设 | 流正常结束但无 usage 时用 `estimate_tokens` 估算 prompt / completion 并记账；请求 `max_tokens` 上限 = `min(model.max_output, 2048)`，缺省 1024 | M3-7 |
| T9 | 缺就绪探针与依赖检查 | LB / compose 只能看 `/health` 进程存活，Redis/Qdrant 挂了仍接流量 | 新增 `GET /api/v1/ready`：MySQL `SELECT 1`、Redis `PING`、Qdrant `GET /collections`（各 1s 超时），200 或 503 返回各依赖状态（不含密钥） | M4-2 |
| T10 | 无 CI 门禁 | 回归只在本地靠人跑 | 新增 M4-8：GitHub Actions（rust fmt/clippy/test/cargo audit + mysql/redis/qdrant 服务；web build；flutter analyze/test；docker build），复制 `rustfmt.toml` | M4-8 |
| T11 | 备份 / 恢复 / 迁移策略不完整 | 只备份 MySQL 不够；Qdrant 向量、上传文件、队列、encrypt_key 的恢复与轮换没写 | 在 `docs/deploy.md` 明确：MySQL（现有 db_backup）+ uploads 卷备份；Qdrant 向量可由 MySQL `kb_chunk` 全量重建（提供重建指引）；Redis 为易失层（AOF 开启）；`encrypt_key` 丢失/更换需重录 api_key；启动迁移只建表/加列，破坏性变更需停服备份 + 手工 SQL | M4-5 |

### 2.2 v1.1 扩展

- OpenTelemetry tracing / 日志聚合 / Prometheus 抓取与 Grafana 面板；worker 指标（队列深度、任务耗时、死信数）。
- SSE 断线续传（`Last-Event-ID`）与回答续写。
- 检索 / 回答语义缓存（带版本失效）。
- 模型路由与失败降级（主备模型）、上游熔断器。
- 自动从 provider 拉取模型列表；prompt 模板版本化管理。
- 细粒度限流：按组织 / 按模型 / 按日。
- MySQL 读写分离配置样例、Qdrant 量化 / 分层存储参数、备份自动化脚本、k8s manifests。
- 压测扩展：长稳测试、故障注入（Redis/Qdrant 断开）。

### 2.3 v2 扩展

- 多区域 / 多活部署、跨区域检索复制。
- 向量库多后端适配（pgvector / Milvus / ES，仅当有真实需求）。
- 混合检索进阶：SPLADE / 学习型稀疏、colbert / late interaction。
- 流式 RAG、Agentic 多步检索（RAGFlow 四档思考深度）、跨语言检索（已有计划）。
- 大规模离线索引（独立索引服务 / 批处理）、冷热数据分层。
- 插件化解析 / 分块器（用户自定义 parser/chunker 注册）。

---

## 3. 安全：缺口与扩展

### 3.1 v1 必补（已改入计划）

| # | 问题 | 影响 | 处理 | 任务 |
|---|---|---|---|---|
| S1 | **app 与 admin JWT 可能同密钥、无类型隔离** | 管理员令牌若 claim 形状可被 AppAuth 接受，存在跨身份冒用；反之亦然 | `[app_auth] jwt_secret` 独立必填（≥32 字符、非占位符，缺失或占位符拒绝启动）；app JWT claims 增加 `typ:"app"` 且 AppAuth 校验；测试：拿 admin 令牌访问 `/api/v1/app/me` 必须 401 | M1-2 / M1-4 |
| S2 | 平台用户登录无审计记录 | 被撞库 / 盗号无法追溯 | `app_login_log`（成功 / 失败原因 / 退出 / IP / UA），与管理员 login_log 同口径 | M1-3 / M1-4 |
| S3 | 无管理员重置平台用户密码能力 | 商用/测试环境用户忘密即锁死 | `PUT /api/v1/app-users/{id}/password`：argon2 重哈希、`token_version+1`、写审计、不返回明文 | M1-6 |
| S4 | 审计可能落明文密钥 | M4-1 已规划审计体脱敏（api_key / password 等替换 `"***"`），保留为必测项 | 见 M4-1 测试 | M4-1 |
| S5 | Redis 无密码、端口与组件暴露面 | 单机 compose 默认把 3306/6379/6333 暴露到宿主机，内网可直连改数据 | 生产 compose：Redis `--requirepass`（app.conf 带密码的 URL）+ `--appendonly yes --maxmemory-policy noeviction`；server / worker 不 publish 端口，仅 nginx 暴露；MySQL/Redis/Qdrant 只在 compose 内网（开发配置另设 profile 才暴露端口）；分布式文档说明 Qdrant API Key / 内网隔离 | M4-3 / M4-4 |
| S6 | nginx 无安全响应头 / TLS | 后台可被 iframe 点击劫持；MIME 嗅探；无 HTTPS 指引 | nginx 加 `X-Content-Type-Options nosniff`、`X-Frame-Options DENY`、`Referrer-Policy`、基础 CSP；附 TLS 配置示例（沿用 bee-rust-admin 的 TLS 做法，HSTS） | M4-3 / M4-5 |
| S7 | 信任 X-Real-IP 的前提 | server 若直接暴露，客户端可伪造 IP 绕过按 IP 限流 / 污染登录日志 | 明确：server 只监听内部网络 / 不 publish；限流与日志只信任 nginx 覆盖写入的 `X-Real-IP`；文档写明 | M4-1 / M4-3 |
| S8 | 压缩炸弹 / 解析资源耗尽 | 见 T5 / T4：恶意文件拖垮 worker | zip 解压上限 + spawn_blocking | M2-3 / M2-12 |
| S9 | Markdown 渲染面 | 回答中的 HTML / 恶意链接协议（javascript: / file:） | Flutter 侧禁用 HTML 渲染，链接仅允许 http/https 且外部打开前确认；管理员端依赖 React 转义 | M3-11 |
| S10 | 模型 / 供应商删除破坏引用一致性 | 悬空引用导致检索报错或绕过启用校验 | `llm.model_in_use` 409（见 F5） | M3-3 |
| S11 | 依赖漏洞无自动检查 | 供应链风险 | CI 中 `cargo audit`（M4-8）；发布检查人工复核 | M4-8 / M4-7 |
| S12 | 对象存储原件暴露面 | 原件可能经静态服务器被未授权下载 | 上传目录 / oss 桶不公网暴露、不经 nginx 静态暴露（oss 端口不对外发布、AK 限单桶最小权限）；如需下载走鉴权接口（v1.1 如加，必须 `Content-Disposition: attachment` + `nosniff` + 归属校验） | M4-3 / 文档 |
| S13 | encrypt_key 丢失 / 轮换风险 | bee-rust-admin 既有约束：换加密密钥后旧密文不可解（此处是模型 api_key） | deploy 文档写明：encrypt_key 必须与备份一起安全保管；更换 = 重新录入各供应商 api_key；v1.1 做重加密工具 | M4-5 |

### 3.2 v1.1 安全扩展

- 邮件验证与密码找回：一次性 token 只存哈希、短有效期、限次、错误统一文案。
- 邮件安全：邀请 / 验证 / 找回 token 一律只存哈希、限次、过期；subject 清洗 CRLF 防头注入；日志与投递记录不落正文与 token；业务邮件只发给相关组织的已验证邮箱，内容不含其他租户信息；未验证邮箱不发业务邮件。
- 设备与会话管理（列表 + 踢出）；新设备登录邮件提醒。
- 对外 API Key：按范围（只读 / 检索 / 问答 / 管理）、存储只存哈希、前缀展示、可撤销、过期。
- 分享链接 / 公开问答窗：令牌过期、可选访问密码、访问限流、可撤销。
- 组织级审计日志与导出；管理员跨租户读取敏感内容的读审计（可选）。
- PII 脱敏入库选项（手机号、身份证、银行卡等模式）；脱敏后的内容才进向量库。
- 审计 / 聊天日志的保留策略与自动清理（接 admin 既有 retention 机制）。
- 备份加密；密钥轮换工具（encrypt_key 重加密）。
- CSP 细化（nonce / 严格 script-src，待前端构建调整）。

### 3.3 v2 安全扩展

- SSO / OIDC / SAML / SCIM、MFA（用户侧 TOTP）。
- 文档级 ACL、权限继承、权限感知检索（Onyx 级别）。
- 字段级加密、KMS / Vault 托管密钥、数据驻留与多区域合规。
- 边缘 WAF / DDoS 防护、SAST / DAST / 依赖扫描、第三方渗透测试。
- 合规工具化：SOC2 / 等保 / GDPR / PIPL 所需的数据导出、删除、审计证据包。
- 模型输出内容安全审核（可选接入审核服务）。

### 3.4 明确接受的风险（v1）

| 风险 | 为什么接受 | 缓解 |
|---|---|---|
| JWT 7 天有效期、无 refresh token | 有 `token_version` 即时吊销；移动端 7 天重新登录可接受 | v1.1 做 refresh / 设备管理 |
| Prompt injection（间接注入） | v1 无工具调用、无外部副作用，注入最多影响回答文本 | 检索内容分隔与指令隔离；答案带引用供核对；v1.1 增强 |
| 管理员可配置任意 provider base_url（可探测内网） | 平台管理员是可信角色且有审计 | 权限码 `kb:model:add/edit` 只给超管；操作进审计 |
| 无第三方内容审核 | 平台不对外公开内容（v1 无公开分享） | v1.1 公开分享时补审核 / 举报 |
| Redis 为平台侧单点 | 平台 API 依赖 Redis（验证码 / 限流 / 队列）；admin 管理后台仅依赖 MySQL 的接口仍可用 | compose 带重启策略与 AOF；文档写明恢复步骤 |
| 无多租户计费 | 开源自部署优先 | v2 计费 |

---

## 4. 已同步的文档与计划改动

- [development-plan.md](development-plan.md)：配置段（`[app_auth] jwt_secret`、`[queue] worker_concurrency`、`[redis]` 密码 URL 说明）；契约新增 `PUT /api/v1/app/kbs/{id}/config`、`PUT /api/v1/app-users/{id}/password`、`GET /api/v1/ready`；错误码新增 `llm.model_in_use`；新增 `app_login_log` 表；Qdrant payload index；队列 XAUTOCLAIM / 并发 / 锁约定；§6 缺口复核补充。
- [tasks-m1-foundation.md](tasks-m1-foundation.md)：M1-2（jwt_secret / worker_concurrency 配置）、M1-3（app_login_log）、M1-4（app JWT 独立密钥 + typ + 登录日志 + 跨令牌测试）、M1-6（管理员重置密码）。
- [tasks-m2-ingest.md](tasks-m2-ingest.md)：M2-3（zip 炸弹上限）、M2-6（payload index）、M2-9（XAUTOCLAIM）、M2-10（KB config 变更 + 全库重建索引）、M2-12（spawn_blocking、嵌入截断、并发与文档锁、worker_concurrency）。
- [tasks-m3-qa-summary.md](tasks-m3-qa-summary.md)：M3-1（embedding_probe）、M3-3（维度返回 + model_in_use）、M3-4（build_rewrite_input）、M3-5（历史参与改写）、M3-7（多轮历史、SSE 心跳、usage 估算兜底、max_tokens 上限）、M3-11（SSE 注释行 + 链接协议限制）。
- [tasks-m4-release.md](tasks-m4-release.md)：M4-2（/ready）、M4-3（Redis 认证 / 不发端口 / 安全头 / TLS 示例）、M4-5（备份恢复与迁移说明）、新增 M4-8（CI 流水线）。
- [tasks.md](tasks.md)：同步新增 M4-8 与依赖。
- 邮件通知（后续补充）：[modules.md](modules.md) 新增 / 更新 V11-J-08 统一邮件通道与模板、V11-J-09 业务邮件通知事件、V11-J-10 通知偏好设置、V11-B-03 邮件邀请成员、V11-A-01/05 与 V11-I-03 的邮件依赖（v2 新增 V2-C-05 邮箱入库、V2-J-06 定期邮件摘要）；[tasks.md](tasks.md) 清单已重生成。
- [设计文档](../docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md)：末尾新增「§11 缺口复核补充」，列出 v1 范围内的补充决定。

---

## 5. 第二轮复核（2026-12-21 追加）

第一轮修复、邮件通知、oss 对象存储落地后再次全量复核：新发现 **1 个 v1 缺陷（必须修）**、**3 项 v1 安全补强**、**13 个 v1.1 扩展/补强**、**5 个 v2 扩展**，已全部改入计划。

| # | 发现 | 类型 | 落点 |
|---|---|---|---|
| 1 | **多副本下定时任务会重复执行**（admin 既有 `log_retention` / `db_backup` / `notify_retry` 等按进程调度，分布式多副本每个副本都会跑：重复备份、重复清理、重复投递） | 技术（v1 缺陷） | 新增 **M4-9**（Redis 互斥锁，每个 job code 同一时刻单副本执行；无 Redis 时降级本地并告警） |
| 2 | URL 抓取存在 DNS 重绑定窗口（校验解析结果后 reqwest 建立连接时会再次解析） | 安全（v1 补强） | **M4-1**：把校验通过的 IP 固定用于连接（`ClientBuilder::resolve` / 直连 IP + Host 头），补单测 |
| 3 | 聊天消息 / 检索测试 query / 总结 question 没有长度上限（可被超长输入放大 prompt 成本与解析开销） | 安全（v1 补强） | **M4-1**：聊天 ≤ 8000 字符、检索测试 / 总结问题 ≤ 2000 字符，超限 400 `common.too_long` |
| 4 | 企业组织所有权无法转让（owner 注销 / 离职时无路可走，V11-A-04 只写了「需先移交」但没有移交任务） | 功能 | V11-B-04 组织所有权转让（受邀确认式） |
| 5 | 企业组织无法解散 / 删除 | 功能 | V11-B-05 组织解散 + 异步清理（KB / 向量 / 对象 / 会话） |
| 6 | 历史会话无法搜索、无法导出 Markdown | 功能 | V11-F-12 会话搜索与会话导出 |
| 7 | 长对话超预算时直接丢弃更早历史，早期话题信息丢失 | 功能 / 技术 | V11-F-13 长对话上下文增量摘要压缩 |
| 8 | 跨知识库的全局文档 / 片段关键词搜索缺失 | 功能 | V11-C-07 全局文档搜索（权限过滤） |
| 9 | 模型没有定时健康检查与状态展示 | 功能 / 技术 | V11-H-06 模型健康检查（定时探活 / 近期错误率 + 状态灯） |
| 10 | Provider 只支持 Bearer + base_url：Azure OpenAI（api-version + api-key 头）、自定义 headers（如 OpenRouter）不兼容 | 技术 | V11-H-07 自定义请求头 / api_version / auth_style |
| 11 | 新增供应商配置门槛高（base_url / 模型名 / 维度都要手填） | 功能 | V11-H-08 常见供应商预设模板（OpenAI / DeepSeek / 通义 / 智谱 / Kimi / Anthropic / Ollama） |
| 12 | 密码策略只有长度 ≥ 8，无弱密码表校验 | 安全 | V11-A-06 密码策略强化（弱密码表 / 等于用户名拒绝） |
| 13 | 平台运营无法向平台用户发布系统公告 / 维护通知 | 功能 | V11-K-06 平台公告（后台发布 + Flutter 横幅 / 通知中心） |
| 14 | 邀请 / 分享链接在 App 内无法直接唤起（缺 App Links / Universal Links） | 功能 | V11-L-08 深链与链接唤起 |
| 15 | 客户端无障碍（语义标签 / 字体缩放 / 对比度 / 朗读）未列入 | 功能 | V11-L-09 无障碍基础 |
| 16 | 多副本滚动更新无优雅停机（SSE 流与在途任务被强杀） | 技术 | V11-M-10 优雅停机（SIGTERM 等在途请求 / 任务，compose / k8s grace period） |
| 17 | 没有真实模型 key 时无法开箱演示、冒烟、压测 | 技术 | V11-M-11 本地演示 Mock 模型 Provider（compose profile `mock-llm`，OpenAI 兼容假模型） |
| 18 | 公开分享问答缺少人机验证与独立限流上限 | 安全 | V11-F-08 补强（IP + token 限流、可选 poster-rust 验证码、分享独立日限额、计 org 配额） |
| 19 | nginx 全局 `X-Frame-Options DENY` 会拦截 iframe 分享页 | 安全 | V11-F-09 补强（`/share/` 单独 `frame-ancestors` 配置，其他路径保持 DENY） |
| 20 | 外部知识源（对内）缺 SSRF 防护与不可信内容隔离说明 | 安全 | V11-J-05 补强（同 URL 抓取 SSRF 防护 + 固定解析 IP + 外部内容按不可信资料隔离） |
| 21 | 分布式下 Redis 哨兵 / 集群连接样例缺失（只写了 MySQL 读写分离与 Qdrant 调优） | 技术 | V11-M-04 补强（补充 Redis 哨兵 / 集群配置样例与文档） |
| 22 | 部署文档缺 NTP 时钟同步（雪花 ID 依赖时钟）与组件间 TLS 说明 | 技术 | M4-5 文档补强 |
| 23 | 知识库克隆 / 模板（按配置或连同文档快速建库） | 功能（v2） | V2-C-06 |
| 24 | 多模型对比回答（同一问题并行 2–3 个模型并排展示） | 功能（v2） | V2-F-03 |
| 25 | 供应商 prompt caching / batch API 降本未列入 | 技术（v2） | V2-H-03 |
| 26 | IP 访问控制（管理后台 IP 允许列表、API Key IP 白名单） | 安全（v2） | V2-N-08 |
| 27 | 上传文件病毒扫描（ClamAV / 外部扫描服务） | 安全（v2） | V2-N-09 |

**不追加（保持非目标）**：短信通知 / 语音电话告警、原生桌面客户端、多币种发票税务（随 V2-I-01 计费再细化）、视频会议式协作。

**同步位置**：[modules.md](modules.md)（A/B/C/F/H/J/K/L/M/N 模块新增或补强共 18 个任务；v1.1 78 → 92，v2 48 → 53）、[tasks-m4-release.md](tasks-m4-release.md)（新增 M4-9 与 M4-1 / M4-5 补强）、[development-plan.md](development-plan.md)（M4-1…M4-9 与计数）、[tasks.md](tasks.md)（清单重生成）。

---

## 6. 第三轮复核（2026-12-21 追加）

在第二轮 + ES/ClickHouse/NATS 规模组件落位后再查一轮：**v1 已无必须新增的缺陷或功能缺口**（核心范围可以冻结）；剩余是 5 个 v1.1 打磨任务、6 个 v2 扩展，以及 11 处对已有任务的补强。均已写入计划。

| # | 发现 | 类型 | 落点 |
|---|---|---|---|
| 1 | 企业成员只能逐个用邀请码加入，无批量导入 | 功能（v1.1） | **V11-B-06** 成员批量导入（CSV，逐行报告，≤1000 行） |
| 2 | 检索结果没有同文档占比限制 / 相似块去重 / 多样性重排，一个文档多块会挤占上下文 | 功能（v1.1） | **V11-E-06** 检索去重与多样性（`per_doc_limit` / 相似去重 / 可选 MMR） |
| 3 | 问答只能按知识库范围提问，不能「只问这一篇文档」 | 功能（v1.1） | **V11-F-14** 文档范围问答（chat 可带 `doc_ids`，文档详情页「问这篇文档」） |
| 4 | 回答里的 `[n]` 引用没有校验是否真的对应检索片段，也没有「回答是否被资料支持」的提示 | 功能 / 质量（v1.1） | **V11-F-15** 引用校验与无依据提示（越界引用清洗 + 可选忠实度检查） |
| 5 | Flutter 只有 analyze/test，没有构建、签名与版本号发布流水线 | 技术（v1.1） | **V11-L-10** 客户端构建与发布流水线（CI 产出 APK artifact，签名 secrets 不落库） |
| 6 | 对外 API 只有读与问答，集成方不能通过 API 推送 / 删除文档 | 功能（补强） | V11-J-01 / V11-J-02 增加 `write` scope 与文档提交 / 删除 / 重建索引端点 |
| 7 | 邮箱验证 / 找回 / 邀请邮件没有发送频率限制（可被邮件轰炸 / 枚举） | 安全（补强） | V11-A-01 / V11-A-02：同邮箱 60s 冷却 + 每日上限 + IP 限流（超频 429） |
| 8 | 邮件送达率与反垃圾配置没写进文档 | 技术（补强） | V11-J-08：部署文档写明 SPF / DKIM / DMARC 配置建议 |
| 9 | ES 后端没有明确跨租户过滤验收 | 安全（补强） | V11-E-05 验收加「跨租户过滤生效（org_id 条件必带）」 |
| 10 | 问答渲染缺少公式与代码高亮（知识库常见论文 / 代码内容） | 功能（补强） | V11-L-03：LaTeX 公式与代码块高亮渲染（仍禁用 HTML） |
| 11 | 可观测只有指标与面板，没有告警规则 | 技术（补强） | V11-M-01：Prometheus / Grafana 告警规则（5xx、LLM 失败率、队列积压 / 死信、磁盘、证书） |
| 12 | 大表（chat_message / usage_log / 登录与审计日志）没有分区策略 | 技术（补强） | V11-M-04：按月分区 DDL 样例与文档 |
| 13 | 孤儿对象 / 过期导出产物没有定期清理任务 | 技术（补强） | V11-M-05：附带孤儿对象与过期导出产物清理任务 |
| 14 | ES/CH/NATS 可选组件没强调 NATS 鉴权 | 安全（补强） | V11-M-13：NATS token / 用户密码鉴权 |
| 15 | 容器镜像没有漏洞扫描 | 安全（补强） | V11-N-05：镜像扫描（Trivy / Docker Scout） |
| 16 | 组织内没有部门 / 用户组与按组授权（企业常见诉求） | 功能（v2） | **V2-B-03** 组织部门 / 用户组与按组授权 |
| 17 | 缺少从 Dify / FastGPT / RAGFlow 迁移知识库的入口 | 功能（v2） | **V2-C-07** 第三方知识库迁移导入 |
| 18 | 无文档在线预览（只有下载） | 功能（v2） | **V2-C-08** 文档在线预览（PDF / Office 转 HTML / Markdown） |
| 19 | 不选知识库时无法自动判断该查哪个 KB | 功能（v2） | **V2-E-05** 知识库自动路由 |
| 20 | 没有「一次会话内临时传文件问答」（NotebookLM 式） | 功能（v2） | **V2-F-04** 会话级临时文件问答（不建索引，TTL 24h） |
| 21 | 检索上下文发给外部模型前没有 PII 脱敏选项（只有入库脱敏） | 安全（v2） | **V2-N-10** 调用外部模型前 PII 脱敏（与 V11-D-05 共用规则集） |

**结论**：v1 范围冻结，不再新增 v1 任务；v1.1 96 → **101** 项、v2 53 → **59** 项。剩余可选方向（无明确业务触发前不立项）：移动端桌面小组件、Web 端完整用户门户、视频教程 / 帮助中心内容运营、模型微调。

**同步位置**：[modules.md](modules.md)（B 6 / E 6 / F 15 / L 10；v2 B 3 / C 8 / E 5 / F 4 / N 10）、[tasks.md](tasks.md)（重生成 101 / 59）、[development-plan.md](development-plan.md)、[README.md](../README.md)、[docs/README.md](../docs/README.md) 计数同步。

---

## 7. 第四轮复核（2026-12-21 追加）

前三轮与各专项已经收敛。本轮换角度复查（OWASP LLM Top 10、计费口径、导出安全、双语体验、开源治理）：**v1 核心范围不变，但发现 2 处用量计量遗漏**，另新增 1 个 v1.1 任务、1 个 v2 任务与 5 处补强。

| # | 发现 | 类型 | 落点 |
|---|---|---|---|
| 1 | **嵌入调用（入库 / 重建 / 单块重嵌入）没有记用量**：配额与费用只统计 chat / 总结，大量入库可绕开配额且成本不可见 | 技术 / 功能（v1 补强） | **M2-12** 新增步骤 8：按 `estimate_tokens` 记 `usage_log(kind='embedding')` + upsert `usage_daily`；`ChunkReembed` 同样记账；测试新增断言；**M3-7 / M2-12 验收** |
| 2 | **rerank 调用没有记用量** | 技术（v1 补强） | **M3-5** `search(..., charge_usage)`：聊天路径记 `kind='rerank'` 用量（估算输入 tokens），检索测试传 `false` 不记；**M3-7** 测试新增断言 |
| 3 | 每请求直写 MySQL `usage_daily` 在千万级并发下会成为行热点 | 技术（v1.1） | **V11-I-05** 高并发用量计数（Redis `HINCRBY` 聚合 + 定时批量落库 + `check_quota` 读 Redis 累计，默认 db 模式保留） |
| 4 | 新增 CSV 导出（组织审计 / 批量导入错误报告 / 用量导出）未强调公式注入转义 | 安全（v1.1 补强） | V11-B-02 / V11-C-01 / V11-I-02：复用 admin CSV 规则（UTF-8 BOM + `= + - @` 前缀前置 `'`）并写进验收 |
| 5 | 「检索测试不计配额」与启用 rerank 的冲突 | 技术（v1 补强） | V11-E-05 / M3-5：`charge_usage=false`（检索测试）/ `true`（聊天） |
| 6 | Webhook 签名缺时间戳，无法防重放 | 安全（v1.1 补强） | V11-J-06 增加时间戳头防重放 |
| 7 | 开源项目治理文件缺失（SECURITY.md / CONTRIBUTING / issue 与 PR 模板） | 技术（v1 补强） | **M4-5** Files / Produces / Step 2 补上 |
| 8 | 双语用户提问时回答语言未约束 | 功能（v1 补强） | **M3-4** `qa_system_prompt` 增加「用与用户问题相同的语言回答」 |
| 9 | 入库 embedding 与 rerank 可绕开配额预算 | 安全（v1.1 补强） | V11-I-01 增加按用途（embedding / rerank）token 预算 |
| 10 | 相似文档重复入库无检测 | 功能（v2） | **V2-C-09** 文档相似 / 重复检测（SimHash / 分块 embedding 相似度） |

**已核对但本轮不新增**：OWASP LLM Top 10 其余条目已覆盖（Prompt Injection 隔离 + F-15 引用校验；敏感信息泄露 → D-05 / N-10 / 密钥掩码；供应链 → N-05 + M4-8；输出处理 → M3-11 / F-15；过量消耗 → 限流 / 配额 / max_tokens / 输入长度）；文档删除后历史消息保留旧引用片段属预期行为；注册重名提示为通行做法；内容审核在 V2-N-05。

**同步位置**：[modules.md](modules.md)（新增 V11-I-05、V2-C-09 与补强；v1.1 101 → **102**，v2 59 → **60**）、[tasks-m2-ingest.md](tasks-m2-ingest.md)（M2-12 用量记账）、[tasks-m3-qa-summary.md](tasks-m3-qa-summary.md)（M3-4 / M3-5 / M3-7）、[tasks-m4-release.md](tasks-m4-release.md)（M4-5 开源治理文件）、[traceability.md](traceability.md) 与 [tasks.md](tasks.md) 重新生成。

---

## 8. 第五轮复核（2026-12-21 追加，已拆分）

换四个角度复查：**并发一致性、多租户资源上限、外发链接与日志泄露、检索质量与运营闭环**。本轮发现 1 项 v1 必补缺陷、9 项 v1.1 新增任务、7 处 v1.1 补强、2 项 v2 扩展；**已全部拆分进任务清单**：v1.1 102 → **111**、v2 60 → **62**（与第六轮合并后 v1.1 115、v2 65，合计 225）。

| # | 发现 | 类型 | 落地任务 |
|---|---|---|---|
| 1 | **在途 worker 与删除 / 重建索引 / 换配置竞态，且终态回写无版本守卫**：`M2-10` 删除文档 / KB 不校验版本、也不拿文档锁；`M2-12` 步骤 5 无条件删旧块换新块，步骤 10 `UPDATE kb_document … WHERE id=?` 不带 `version`。删除后在途 worker 继续写入 → `kb_chunk` 与 Qdrant 留下已删文档的孤儿数据（彻底删除不完整；现有检索因取 `kb_document.title` 时跳过缺失文档而未直接命中，但删不干净）；配置变更 / 重建索引后旧版本任务晚完成 → 覆盖新版本分块、把点写回旧 collection、MySQL 真源与 Qdrant 向量错位（检索空结果 / 引用错乱）。`ChunkReembed` 同样缺少存在性守卫 | 技术 + 安全（v1 必补） | **M2-12**：`handle` 读 payload `version`，阶段 1 / 5 / 9 / 10 前校验文档存在且 `version` 未变、`status IN (1,2)`，否则直接丢弃；步骤 10 改 `UPDATE kb_document SET … WHERE id=? AND version=? AND status IN (1,2)`；影响 0 行或校验失败 → 只按**本次插入的 chunk_id** 清理 MySQL 与 Qdrant 点（不按 `doc_id` 删，避免误删新版本）；`ChunkReembed` 嵌入后按 chunk 仍存在才 upsert。**M2-10**：删除文档 / KB 直接删行或 `version+1`（让在途任务守卫失败即可，不依赖抢锁）。**测试**：M2-12 加「删除中处理」「旧版本 reindex 晚到」「换配置期间旧任务」用例；M2-10 加删除后无孤儿块 / 点断言；M4-7 发布检查加并发删除回归 |
| 2 | 领域术语召回差：没有组织级自定义词典 / 同义词 / 停用词（产品名、缩写、内部术语被 jieba 切错，BM25 稀疏路召回低） | 功能（v1.1 新增） | **V11-D-06** 领域词典、同义词与停用词：组织级词典表（词条 / 同义词组 / 停用词），稀疏编码与查询扩展加载；词典变更后提示或触发该组织稀疏向量重建；管理后台 / Flutter 维护界面与批量导入 |
| 3 | 没有问答运营分析：答不上来的问题、知识缺口无从发现（`chat_message` 已存 `citations=[]`、feedback、tokens，但没有聚合与报表） | 功能（v1.1 新增） | **V11-F-16** 问答分析与知识缺口报表：按 KB 聚合高频问题、无命中 / 无引用 / 低赞 query、反馈统计、模型耗时；`chat_message` 增 `no_hit` / `citation_count` 便于统计；管理后台图表 + CSV 导出，Flutter 简版入口 |
| 4 | 反馈没有闭环：低赞 / 无命中只能看，专家修正后不能一键沉淀为知识 | 功能（v1.1 新增） | **V11-F-17** 反馈闭环：消息「转为 QA 草稿」→ 预填问题 + 编辑答案 → 提交为 QA 文档入库（选 KB / 标签），记录来源会话；管理后台反馈列表入口 |
| 5 | 入库后没有自动标签 / 文档摘要，标签只能手打，文档列表没有一句话简介 | 功能（v1.1 新增） | **V11-D-07** 入库自动标签与摘要（可选 LLM 步骤）：组织开关 `auto_tag_enabled`；解析完成后用 chat 模型生成 3–5 个标签与 ≤100 字摘要写入文档元数据（联动 V11-D-02 过滤），计入用量，失败不阻断入库 |
| 6 | 无法按调用方追查 API Key 滥用与用量：`api_key` 只有 `last_used_at`，没有每次调用记录与按 Key 统计 | 功能 + 安全（v1.1 新增） | **V11-J-11** API Key 调用日志与统计：`usage_log` 增可空 `api_key_id`；`/api/open` 请求记录 Key、路径、状态码、耗时（不落请求体）；管理后台开放平台页按 Key 展示调用量 / token / 错误率 / 最近调用，可导出 |
| 7 | 资源上限缺失：单文档没有分块数 / token 上限（50MB 纯文本可切出数万块 → 嵌入费用与 worker / Qdrant 压力）；组织没有存储配额（磁盘与向量可被单个账号写满；存储配额目前只出现在 v2 计费里） | 技术 + 安全（v1.1 新增） | **V11-I-06** 存储与文档上限：`[rag] max_chunks_per_doc` / `max_doc_tokens`（超限 `failed` + 可读错误，不进入嵌入）；组织配额扩展 `max_documents` / `max_storage_bytes` / `max_chunks`（提交 / 上传前检查，超限 403 `kb.quota_exceeded`，管理后台可配）；用量页展示占用 |
| 8 | 写接口没有 API 层幂等键：移动网络重试 `POST …/messages`、`/summaries`、文档提交（note / qa / url）会重复建消息、重复扣配额、重复建任务（现有幂等键只覆盖队列任务） | 技术（v1.1 新增） | **V11-M-14** 写接口幂等键：支持 `Idempotency-Key` 请求头（Redis `SET NX` 占位 24h，保存首次响应状态 / 摘要；重复键返回首次结果或 409 处理中），覆盖聊天消息、总结、文档提交、反馈、分享创建；Flutter 自动生成并在重试时复用 |
| 9 | 重建索引期间知识库不可用：`PUT /kbs/{id}/config` / `POST /reindex` 立即删旧点并逐个入队，重建完成前该 KB 检索命中缺失（换嵌入模型时旧 collection 该 KB 的点先被清空） | 技术（v1.1 新增） | **V11-M-15** 重建索引不停服：新块 / 新点先写 staging（payload `stage=1` 不参与检索），全部文档完成后原子切换（MySQL 激活新块 + Qdrant `set_payload` 启用，再清理旧点与旧块）；失败回滚删除 staging；换嵌入模型用「KB 新旧模型指针」在新模型重建完成后切换；检索只取 active 点 |
| 10 | **外发链接信任请求 Host 头**：验证 / 找回 / 邀请邮件、分享链接、海报二维码若由请求 `Host` / `X-Forwarded-Host` 拼接，伪造 Host 触发找回邮件可让受害者打开攻击者域名链接并泄露重置 token；同时缺统一对外基准地址配置 | 安全（v1.1 新增） | **V11-N-06** 外发链接基准地址与 Host 头防护：新增 `[app] public_base_url`（启动校验为绝对 URL），所有外发链接（V11-A-01 / V11-A-02 / V11-B-03 / V11-J-08 / V11-F-08 / V11-F-10 / V11-L-08）一律用它生成，忽略请求 Host / `X-Forwarded-Host`；测试伪造 Host 头后邮件与分享链接域名不变；`/share/` 与公开 API 默认不启用 CORS，需要浏览器直连时按组织配置允许来源 |
| 11 | 分享页缺内容控制与访问追溯：不能隐藏引用原文 / 禁用跳转，访问只有 `used_count` 没有独立日志，错误信息可能回显 KB 名 / 文档标题 | 安全（v1.1 补强） | V11-F-08 补强：分享配置 `show_citations` / `allow_links`；分享访问日志（`share_link_log`：时间、IP、UA、问题摘要、是否命中，保留 30 天、可导出）；撤销 / 过期 / 密码错统一错误且不回显 KB 名 |
| 12 | 访问日志与 tracing 会原样记录敏感串：分享 token 在 `/api/public/shares/{token}` 路径里，Authorization / API Key、重置 / 验证 / 邀请 token 在查询参数里都会落日志 | 安全（v1.1 补强） | V11-N-01 补强 + M4-3 nginx 日志格式：nginx `map` 把 `/api/public/shares/` 路径重写为 `/api/public/shares/***`，`log_format` 不记录 Authorization 与 query 中的 `token`；tracing 字段对 `authorization` / `api_key` / `token` 脱敏；测试查日志不含明文 token |
| 13 | 邮件模板变量未要求 HTML 转义：组织名、昵称、文档标题等变量拼进 HTML 邮件可注入标签 / 钓鱼链接 | 安全（v1.1 补强） | V11-J-08 补强：变量替换按 HTML 上下文转义（subject 的 CRLF 清洗已有；text 版本不转义），单测覆盖 `<a>` / `"` / `&` |
| 14 | 原文下载的 `Content-Disposition` 文件名来自用户可控标题（QA 标题即问题文本），未清洗 CR / LF / 引号有响应头注入风险 | 安全（v1.1 补强） | V11-C-04 补强：filename 用 RFC 5987 `filename*=UTF-8''…` 并清洗 CR / LF / 引号，验收加恶意标题用例 |
| 15 | 旧版 Office（.doc / .xls / .ppt）与加密 PDF 上传时只有泛化错误 | 功能（v1.1 补强） | V11-D-04 补强：错误码区分 `legacy_office`（提示另存为 .docx / .xlsx / .pptx 或 PDF）与 `encrypted_pdf`（提示去除密码后再传） |
| 16 | 对外 API 缺机器可读规范与示例包；Flutter 缺多文件并发上传 | 技术 / 功能（v1.1 补强） | V11-J-01 / V11-J-03 补强：导出 OpenAPI 3（`/api/open/openapi.json` 或由 apidoc 注释生成）+ curl / Python / JS 示例；V11-C-03 / V11-L-05 补强：Flutter 多选文件、并发上传队列与逐文件重试 |
| 17 | 用量月度边界口径未写：`usage_daily` 按 UTC 还是本地时区切月直接影响配额重置与账单 | 技术（v1.1 补强） | V11-I-02 补强：存储统一 UTC，月度查询按组织时区（默认 UTC+8）换算；文档写明口径并加跨月边界测试 |
| 18 | 公开分享只有问答窗与问答海报，没有「把知识库发布成可浏览的只读站点」 | 功能（v2 新增） | **V2-C-10** 公开知识库只读门户（目录 + 文档浏览 + 站内搜索 + SEO，可设访问密码与过期，独立路径 / 域名，与分享问答窗互补） |
| 19 | 多知识库时缺目录组织：KB 多了只能平铺列表 | 功能（v2 新增） | **V2-C-11** 知识库目录、收藏与置顶（文件夹 / 标签 / 个人收藏 / 最近访问） |

**本轮不立项（可选方向）**：语音提问 / TTS 朗读、更多界面语言（日 / 韩等）、文档评论与批注、知识库封面图与自定义品牌、移动端桌面小组件。

**拆分结果（已落地）**：v1 范围不变（45 项，缺陷在 M2-10 / M2-12 内补齐）；v1.1 新增 9 项（D +2、F +2、I +1、J +1、M +2、N +1）→ 102 → **111**；v2 新增 2 项（C）→ 60 → **62**；合计 218。与第六轮合并后：v1.1 **115**、v2 **65**、合计 **225**。同步落点：modules.md、tasks.md、development-plan.md、traceability.md、README / docs 计数。

---

## 9. 第六轮复核（2026-12-21 追加，已拆分）

换五个角度复查：**长任务与队列租约、多租户资源公平、解析输入面与手机端、模型能力演进（推理模型）、公开/开放接口的默认防护**。本轮新增 3 处 v1 补强（不新增 v1 任务、范围不变）、4 项 v1.1 新增任务、3 项 v2 新增任务、6 处已规划任务补强；**已全部拆分进任务清单**（与第五轮合并后 v1.1 102 → **115**、v2 60 → **65**、合计 225）。

| # | 发现 | 类型 | 落地任务 |
|---|---|---|---|
| 1 | **长任务没有租约续期，与队列 reclaim / 文档锁互相打架**：`M2-9` 回收 idle > 5 分钟的 pending 消息，`M2-12` 文档锁 `SET NX EX 600`（10 分钟）且处理期间不续期、不更新 `kb_job.updated_at`。大文档（50MB / 数千块）嵌入或长总结超过 5 分钟 → 消息被别的 worker 回收；回收者拿不到锁就返回 `Ok(())`，消息被 ACK（从 pending 消失，只能等进程重启时扫描 `running AND updated_at 超 10 分钟` 才回收，且启动扫描只在启动时跑一次）；超过 10 分钟锁过期 → 两个 worker 并发处理同一文档（重复写块 / 点，与第 8 节 #1 叠加）。`Summarize` 的 `lock:summary:{id}` 同理 | 技术（v1 补强） | **M2-9 / M2-12（+ M3-8）**：处理中每 60s 后台续期（Lua 校验 token 后 `PEXPIRE` 锁）+ `UPDATE kb_job SET updated_at=NOW() WHERE id=? AND status=1`；`reclaim_stale` 阈值（如 15 分钟）大于续期间隔，并只回收心跳过期的消息；拿不到锁的重复投递**不 ACK**（保留 pending，持锁者崩溃后可再次回收；仅在 `kb_job` 已 done 时 ACK）；把「`running` 超时重置」做成 worker 周期任务而不只在启动时扫描。测试：mock 慢嵌入超过 reclaim 阈值时锁被续期、无第二个写者；持锁者中止后消息能被重新回收 |
| 2 | **限流覆盖缺口与邀请码滥用面**：`M4-1` 的限流清单没有 `POST /api/v1/app/orgs/join`（邀请码猜测无 IP / 用户限速）、`POST /api/v1/app/orgs`（可无限建企业组织）、文档提交 / 删除 / 分块写、创建邀请码；`org_invite` 有 `used_count` / `max_uses` 但默认不限次，且未要求原子自增（并发可超用） | 安全（v1 补强） | **M4-1** 增加 `[app_auth] rate_join_per_min` / `rate_org_create_per_min` / `rate_write_per_min`（join 另按用户名 + IP 计失败次数，连续失败短时锁定）；**M1-5** 邀请码默认单次使用（`max_uses` 默认 1，邮箱邀请见 V11-B-03）、默认必带过期时间、`used_count` 用条件 `UPDATE … WHERE used_count < max_uses OR max_uses = 0` 原子自增，超用返回 `org.invite_invalid` |
| 3 | **解析资源边界不完整**：Office 有 zip 炸弹上限，但 PDF 没有页数上限、解析超时与内存边界（`pdf-extract` 处理异常或超大 PDF 可把 worker 卡住 / OOM）；compose 示例也没有给 server / worker 设内存与 CPU limit（OOM 会拖垮同机其它服务） | 技术 + 安全（v1 补强） | **M2-4**：PDF 页数上限（如 2000 页，超出 `ParseError::TooLarge` → 文档 `failed` + 可读原因），**M2-12**：整个解析步骤包一层超时（如 120s，可选 `[rag] parse_timeout_secs`），超时 `Fatal("解析超时")`；**M4-3 / M4-4** compose 示例为 server / worker / 中间件加 `deploy.resources.limits`（内存 / CPU）与 `restart: unless-stopped`，文档写明按机器规格调整 |
| 4 | **可解析格式仍偏窄**：仅 OOXML / PDF / MD / TXT / HTML / CSV；企业常见的 EPUB、RTF、ODT、邮件文件（.eml）无法入库（`V2-C-05` 邮箱入库最终也要用 EML 解析） | 功能（v1.1 新增） | **V11-D-08** 更多文档格式：EPUB（zip + XHTML）、RTF、ODT、EML（邮件头 + 正文 + 纯文本附件提取）；扩展名白名单与魔数同步；`.msg` 与 WPS 私有格式（.wps/.et/.dps）给可读提示（与 V11-D-04 联动）；测试加最小 fixtures |
| 5 | **推理模型（reasoning / thinking）未支持**：DeepSeek-R1 类 / o 系列的 `reasoning_content`（或 `reasoning`）增量会被网关丢弃，用户看不到思考过程，用量与展示口径也没定义；OpenAI 兼容端点同样不透传 | 功能 + 技术（v1.1 新增） | **V11-H-09** 推理模型支持：模型表增能力字段 `supports_reasoning`；`ai_llm` 流式解析并透传 `reasoning` 增量；聊天 SSE 增 `reasoning` 事件（`delta` 之前），`chat_message` 存 `reasoning_content`（可折叠展示，Flutter / 管理后台）；completion tokens 含推理 token（按上游 usage 记账）；OpenAI 兼容端点按 `reasoning_content` 原样透传；无能力模型行为不变 |
| 6 | **客户端版本检查与维护模式缺失**：App 发版后无法提示 / 强制升级，平台维护时没有统一开关（`V11-K-06` 只是公告横幅） | 功能（v1.1 新增） | **V11-L-11** 客户端版本检查与升级提示：免登录 `GET /api/v1/app/meta` 返回 `{latest_version, min_version, update_url, notes, maintenance:{enabled,message}}`；Flutter 启动与前台恢复时检查，低于 `min_version` 显示强制升级页（不可跳过），否则可选升级提示；V11-K-06 补「维护模式」开关（开启后 `/api/v1/app/*` 除 `/meta` 与管理员接口外返回 503 `app.maintenance`，Flutter 进维护页） |
| 7 | **多租户队列没有公平性**：FIFO 消费；单个组织一次批量导入 1 万行（V11-C-01）或批量重建索引会把几千个任务塞满队列，让其它组织的入库 / 总结长时间排队 | 技术（v1.1 新增） | **V11-M-16** 队列公平性与按组织并发上限：worker 按 org 轮转取任务（或每 org 正在处理任务数上限，默认 2，可配 `[queue] max_inflight_per_org`），`kb_job` 增按 org 的在途查询索引；V11-C-01 / V11-C-03 批量操作按批限速入队（如每批 50 条 + 间隔提示）；验收：两个组织同时导入，小组织任务不被大组织批量任务饿死 |
| 8 | 个人转企业时知识库无法带走：知识库只能在同一组织内移动文档（`V11-C-03`），没有跨组织迁移 / 转移 | 功能（v2 新增） | **V2-C-12** 知识库跨组织迁移：个人组织 ↔ 企业组织之间转移或复制（双方 owner / 目标管理员确认；转移保留文档与向量（payload 改 `org_id`）或走导出 + 导入重建；配额重新计入目标组织；写组织审计） |
| 9 | 移动端缺少企业常见安全能力：无应用锁（生物识别 / PIN）、无截屏 / 最近任务模糊选项、剪贴板敏感内容处理 | 安全（v2 新增） | **V2-L-04** 移动端安全加固：生物识别 / PIN 应用锁（可配超时自动锁定）、截屏保护开关（Android FLAG_SECURE / iOS 遮罩）、复制回答后剪贴板定时清理提示、设备绑定列表（复用 V11-A-03 会话） |
| 10 | 赞踩 / 引用点击反馈只用于统计，没有反哺检索排序 | 功能（v2 新增） | **V2-E-06** 反馈驱动重排（组织开关）：按 chunk 的赞 / 踩、引用点击与采纳统计计算质量分，在同分命中里做轻量加权（可关闭，可结合 V2-K-02 评测集验证只升不降） |
| 11 | 开放平台缺文件写入与嵌入端点，新公开接口的默认防护未写明 | 功能 + 安全（v1.1 补强） | V11-J-01 补：`write` scope 支持文件上传（multipart / 分片，大小与类型限制同 50MB / 白名单，走同一入库流水线）；V11-J-03 补 `/v1/embeddings`（按模型名调用，计入用量）；V11-J-01 / J-03 / F-08 / V11-J-05 验收统一加：继承 `security_scan`、按 API Key / IP 限流（V11-I-01 增加按 Key 限流）、审计脱敏 |
| 12 | 提示注入只有「分隔 + 引用校验」，没有可重复执行的对抗测试基线 | 安全（v1.1 / v2 补强） | V11-F-15 补：固定诱导用例集（检索文档 / 网页 / 外部源内嵌「忽略之前指令」、伪造引用、索要系统提示、跨 KB 提问），断言不改变系统行为、不泄露系统提示、引用只指向本次检索、无越权结果；进 CI 回归；V2-N-03 SAST / DAST / 渗透测试范围加 LLM 相关项 |
| 13 | 回答被 `max_tokens` 截断时客户端无感知 | 功能（v1.1 补强） | M3-7 补：上游 `finish_reason=length` 写进 `done` 事件（`finish_reason` 字段）并落库 message；V11-F-02 前端在截断时展示「回答已达长度上限」+「继续生成 / 调大 max_tokens」提示 |
| 14 | 网页抓取只处理静态 HTML，SPA / JS 渲染页面抓不到正文且无专门提示 | 功能（v1.1 补强 / v2 补强） | V11-D-04 补：正文提取过少且 HTML 含 JS 根节点特征时返回 `doc.needs_js_render` 提示（建议改用文件上传或笔记）；V2-C-02 补：批量爬取可选无头渲染（独立 headless 服务，可选开启、资源受限） |
| 15 | 邀请 / 验证 / 找回 token 的生成与使用策略未写明（熵、单次、原子消费） | 安全（v1.1 补强） | V11-B-03 / V11-A-01 / V11-A-02 补：token 使用 CSPRNG ≥ 128 bit、只存哈希、默认单次使用且原子置 `used_at`（条件 UPDATE），邮箱邀请默认 7 天过期、`max_uses=1` |
| 16 | IM 渠道只列了企业 IM，缺微信生态；不支持把聊天消息收藏进知识库 | 功能（v2 补强） | V2-J-03 补：微信公众号 / 小程序客服渠道（客服消息 + 网页授权）、IM 端「收藏消息到知识库」动作（经 `V11-J-01` write scope / 内部接口，按提交人权限与组织选择目标 KB） |

**本轮不立项（可选方向）**：实时语音问答（Realtime / WebRTC 语音）、组织自定义品牌（logo / 白底、分享页与海报自定义域名）、私有化离线许可证与激活码、多语言界面扩展（日 / 韩等）、知识库评论与批注。

**计数（已落地，§8 与本轮合并）**：v1 范围不变（45 项；本轮 3 处 v1 补强落在 M1-5 / M2-4 / M2-9 / M2-12 / M3-8 / M4-1 / M4-3 / M4-4）；v1.1 新增 4 项（D、H、L、M 各 +1）并与 §8 的 +9 合计 → 102 → **115**；v2 新增 3 项（C、E、L 各 +1）并与 §8 的 +2 合计 → 60 → **65**；合计 207 → **225**。本轮补强 6 处（V11-J-01/J-03/F-08/I-01、V11-F-15/V2-N-03、M3-7/V11-F-02、V11-D-04/V2-C-02、V11-B-03/V11-A-01/A-02、V2-J-03）。

---

## 10. 第七轮复核（2026-12-21 追加，已拆分）

换四个角度复查：**任务失败与依赖抖动的韧性、知识生命周期（删除 / 刷新）、移动端入口、供应链与审计外送**。本轮新增 1 处 v1 补强（不新增 v1 任务、范围不变）、4 项 v1.1 新增任务、0 项 v2 新增任务、8 处补强；**已全部拆分进任务清单**：v1.1 115 → **119**、v2 65 不变、合计 225 → **229**。

| # | 发现 | 类型 | 落地任务 |
|---|---|---|---|
| 1 | **队列重试没有退避**：`M2-9` 的 `retry_or_dead` 在 `attempts+1 <= max_retries` 时立即 `XADD` 回原 stream，worker 马上又取到同一任务；上游 429 / 5xx、Qdrant / MySQL 抖动时 3 次重试会在毫秒级打空直接进死信（`M3-2` 的退避只覆盖聊天网关调用，不覆盖入库 / 重建 / 总结 worker 的 `Retry`） | 技术（v1 补强） | **M2-9 / M2-12**：重试改为延迟重投——`kb_job` 增 `next_attempt_at`（或 Redis ZSET 延迟队列），按 `attempts` 指数退避（如 5s / 30s / 120s，可配 `[queue] retry_backoff_secs`）；worker 取任务时跳过未到期任务（`read_next` 循环 / 到期再 `XADD`），`reclaim_stale` 同样尊重 `next_attempt_at`；死信仅在所有延迟重试耗尽后写入；测试：失败任务在退避窗口内不被再次取出、到期后重投 |
| 2 | **平台无法关闭 / 收紧开放注册**：私域部署时任何人都能自助注册并创建个人组织（目前只有验证码、限流与管理员禁用，没有平台级注册开关或邮箱域限制） | 功能（v1.1 新增） | **V11-A-07** 注册控制：`[app_auth] registration_mode = open / invite_only / closed`（管理后台系统设置可改，存系统配置）；`invite_only` 仅允许携带有效邀请 / 邀请码的注册，`closed` 拒绝注册；可选 `email_domains_allow` / `email_domains_deny`（有邮箱时校验域名）；`GET /api/v1/app/meta` 增 `registration:{mode, domains_hint}`，Flutter 注册页按模式隐藏 / 提示邀请制；管理后台与审计；测试三种模式与域名名单 |
| 3 | **删除知识库是「一键即毁」**：`DELETE /api/v1/app/kbs/{kb_id}` 直接清理 KB、文档、分块与向量（`V11-C-06` 的回收站只保护文档，不保护知识库），误删无法恢复、删除前也看不到影响范围 | 功能（v1.1 新增） | **V11-C-08** 知识库删除保护与回收站：删除 KB 必须输入 KB 名称确认并先返回影响预览（文档数 / 分块数 / 占用字节）；`knowledge_base.deleted_at` 软删 30 天（列表 / 检索 / 提交均排除，`V11-C-06` 定时任务一并清理过期 KB 及其对象 / 向量）；`GET /api/v1/app/kbs/trash`、`POST /api/v1/app/kbs/{id}/restore`（重新入队重建索引）、`DELETE /api/v1/app/kbs/{id}/purge`；管理后台与 Flutter 入口 |
| 4 | **移动端没有系统分享入口**：手机上看到网页 / 文档 / 一段文字，只能打开 App 再手动提交；无法从浏览器、文件管理器或聊天 App「分享到 ai-knowledge」 | 功能（v1.1 新增） | **V11-L-12** 移动端系统分享接入：Android `ACTION_SEND`（text / url / file）与 iOS Share Extension（App Group 共享容器 / 深链传参）→ 打开 App「快速提交」面板（选择组织 / 知识库，文件走 aetherupload 分片，URL / 文本走现有提交链路）；提交前可编辑标题与标签；分享入口复用 `POST /api/v1/app/kbs/{kb_id}/documents` 与上传接口 |
| 5 | **检索强依赖 Qdrant，无降级**：Qdrant 故障或超时期间聊天、检索测试、总结全部失败（只读查询也连不上）；没有「回退到关键词检索并标注降级」的兜底 | 技术（v1.1 新增） | **V11-E-07** 检索降级与熔断：`QdrantIndex::search_*` 超时（1–2s）/ 连续失败 N 次触发熔断 30s；熔断或查询失败时聊天 / 检索测试回退到 MySQL 关键词检索（`kb_chunk` 的 jieba 关键词匹配 + 分块 `enabled` 过滤；启用 ES 时走 ES），响应 `degraded: true` 与 SSE `trace` 标注，UI 提示「已降级为关键词检索」；定时半开探测恢复；写路径不受影响；指标 `ak_retrieval_degraded_total`；测试：mock Qdrant 超时后检索仍有结果且标注降级，恢复后回到混合检索 |
| 6 | **URL 提交的文档不会更新**：网页内容改了，知识库仍是旧内容，只能删掉重交（`V2-C-03` 只覆盖重新上传，未覆盖 URL 自动刷新） | 功能（v2 补强） | V2-C-03 补：URL / 爬取来源文档可设刷新周期（`kb_document.refresh_interval`，最小 1 天）；定时任务重新抓取（复用 SSRF 防护链路），内容哈希变化 → 生成新版本并重建索引，失败按退避重试并通知上传者；支持批量暂停 / 立即刷新 |
| 7 | **新增的 zip 类格式缺解析安全边界**：`V11-D-08` 的 EPUB / ODT 也是 zip 容器，`RTF` 是控制字流式格式，未写明复用 Office 的 zip 炸弹上限、路径穿越与嵌入对象处理 | 安全（v1.1 补强） | V11-D-08 补：EPUB / ODT 复用 `ai_core::parse::office` 的 zip 解压上限（≤64MB / ≤500 条目）并拒绝含 `..` / 绝对路径的条目（只读内存、不落盘），不解析嵌入字体 / 脚本 / 对象；RTF 限制控制字嵌套深度（如 ≤ 64）且只提取正文；补异常 fixture（zip 炸弹、路径穿越、深层 RTF）测试 |
| 8 | **备份只落本机目录，无异地目标**：`V11-M-05` 的备份脚本产出在本机 / 挂载卷，整机故障时与数据库一起丢失；对象存储 / 异地桶未作为备份目标 | 技术（v1.1 补强） | V11-M-05 补：备份产物可选上传到 S3 兼容目标（oss 独立桶 / 云 S3，`rclone` / `aws s3 cp`，凭据走 env / `deploy/.env`，不落日志），与 V11-N-02 加密一致（先加密再上传）；保留策略按远端桶生命周期 / 轮换一致；恢复演练步骤支持从对象存储拉取最新备份 |
| 9 | **供应链只做扫描，没有 SBOM 与签名**：`V11-N-05` 有依赖 / 镜像扫描与许可清单，但镜像未签名、无 SBOM，发布产物无法校验来源与完整性 | 安全（v1.1 补强） | V11-N-05 补：CI 生成 SBOM（syft / CycloneDX，随 release 归档）；镜像 `cosign sign` 签名并发布校验和；发布检查 `cosign verify` 通过后才允许打 tag；文档写明验证命令 |
| 10 | **用量只有组织整体，没有成员维度**：`V11-I-02` 导出按日期 / 模型 / 用途，组织 owner 无法看「哪个成员用了多少」，成本分摊与异常个人用量排查困难 | 功能（v1.1 补强） | V11-I-02 补：`usage_log` 增/使用 `user_id` 聚合，`GET /api/v1/app/usage?group_by=user`（owner / admin）返回成员用量与费用排行，CSV 导出支持成员维度列；V11-I-05 的 Redis 聚合键同步加 user_id 维度或由 usage_log 离线汇总（二选一，文档写明精度差异） |
| 11 | **全局搜索缺筛选与高亮**：`V11-C-07` 只有 `q + 分页`，不能按知识库 / 类型 / 时间筛选，结果无命中片段高亮 | 功能（v1.1 补强） | V11-C-07 补：查询参数增 `kb_id` / `doc_type`（file / url / qa / note）/ `from` / `to`，返回命中片段与高亮区间（复用 V11-E-02 的高亮工具）；Flutter / 管理后台搜索页筛选条；权限仍按 org + KB 可见性过滤 |
| 12 | **审计日志只在本库，无法外送 SIEM** | 安全（v2 补强） | V2-N-04 补：审计 / 登录 / 管理操作日志支持 Syslog（TCP / TLS，RFC 5424）或通用 Webhook 外送到 SIEM（字段映射文档、本地缓冲 + 失败重试、脱敏规则沿用 V11-N-01）；配置开关与连通性测试 |
| 13 | **移动端安全加固缺基线清单** | 安全（v2 补强） | V2-L-04 补：对齐 OWASP MASVS 基线——本地存储加密清单（secure storage / 缓存目录不落明文）、日志与崩溃上报脱敏、Release 混淆 / 签名校验、可选越狱 / root 环境提示（不强制退出）；出检查清单 |

**本轮不立项（可选方向）**：用户头像上传与个人主页、知识库封面 / 图标、按邮箱域名自动加入组织（与 V2-A-01 SSO / SCIM 一并评估）、站内同事分享对话框、文档内容自动翻译。

**计数（已落地）**：v1 范围不变（45 项；1 处 v1 补强落在 M2-9 / M2-12）；v1.1 新增 4 项（A、C、E、L 各 +1）→ 115 → **119**；v2 新增 0 项 → 65；合计 225 → **229**。补强 8 处（V2-C-03、V11-D-08、V11-M-05、V11-N-05、V11-I-02、V11-C-07、V2-N-04、V2-L-04）。

---

## 11. 第八轮复核（2026-12-22 追加，已拆分）

换四个角度复查：**数据删除与缓存一致性、真源与索引的可运维性、上游可靠性（密钥 / 邮件）、弹性与移动端采集**。本轮新增 1 处 v1 补强（不新增 v1 任务、范围不变）、3 项 v1.1 新增任务、0 项 v2 新增任务、8 处补强；**已全部拆分进任务清单**：v1.1 119 → **122**、v2 65 不变、合计 229 → **232**。

| # | 发现 | 类型 | 落地任务 |
|---|---|---|---|
| 1 | **删除后缓存仍在**：`M2-12` 的 embedding 缓存（Redis `{prefix}emb:{model_id}:{content_hash}`，TTL 7 天）在删除文档时不清理；`V11-E-03` 检索缓存、`V11-E-04` 回答缓存、`V11-F-04` 建议问题缓存在文档删除 / 知识库删除 / 组织解散 / 账号注销时没有统一的清理动作，`V11-E-04` 仅写「KB 文档变更则失效」但删除是否 bump 版本未定义——可能出现已删除内容仍被缓存回放或 embedding 向量残留至 TTL 到期 | 安全 + 技术（v1 补强 + v1.1 新增） | **M2-10 / M2-12（v1 补强）**：删除文档 / KB 前按被删分块 `content_hash` 删除对应 `emb:{model_id}:{content_hash}` 缓存；**V11-M-17** 删除清理与缓存一致性：统一 `purge_caches(org / kb / docs)`（回答缓存、检索缓存、建议问题缓存、embedding 缓存按内容哈希或前缀；`V11-E-03 / E-04` 的缓存键包含 KB 文档版本且删除 / 回收站 / 恢复均 bump 版本），在删除文档 / KB / 组织解散 / 账号注销 / 回收站 purge 中调用；文档写明各缓存 TTL 与删除语义；测试：删除后同问不再命中回答 / 检索缓存，Redis 无对应 embedding 键 |
| 2 | **真源与向量库没有对账 / 修复工具**：MySQL `kb_chunk` 是分块真源、Qdrant 存派生向量，但没有任何机制核对两边是否一致（孤儿点、缺失点、payload 不一致只能靠人工发现）；ES 后端（`V11-E-05`）写了「对账」，Qdrant 主路径没有 | 技术（v1.1 新增） | **V11-M-18** 索引对账与修复工具：管理命令 / CLI `bee_admin reconcile [--org id] [--kb id] [--fix]`——按 KB 统计 active `kb_chunk` 数 vs Qdrant 点（payload `org_id / kb_id / enabled / active`）数，抽样校验 payload 与 `chunk_id` 对应，列出孤儿点（Qdrant 有、MySQL 无）与缺失点（MySQL 有、Qdrant 无）；`--fix`：删除孤儿点、为缺失块补建（按块 `content_hash` 取缓存或重嵌入后 upsert，必要时提示重建）；每周定时任务出报告（指标 `ak_index_drift_chunks`），管理后台 K-03 可手动触发；测试：人为删点 / 造孤儿点后 `--fix` 收敛一致 |
| 3 | **供应商只有一个 API Key，没有密钥池**：`V11-H-04` 有主备模型，但同一供应商多把 Key（轮换配额 / 隔离部门成本）无处配置；遇到 429 / Key 失效只能整条链路失败或切模型 | 功能 + 技术（v1.1 新增） | **V11-H-10** 供应商多密钥池与轮换：新表 `llm_provider_key`（id、provider_id、name、key_prefix、api_key_enc、enabled、last_used_at、cooldown_until）；同一供应商可配多把 Key（加密存储、列表只显前缀 / 掩码）；`ai_llm` 调用按轮询或最少使用选择 Key，遇 429 / 401 / 5xx 记冷却并切下一把（与 V11-H-04 降级、V11-H-06 健康检查联动）；管理后台供应商编辑页增删 / 启停 / 测试单个 Key；兼容旧单 Key 配置（自动迁移为默认 Key） |
| 4 | **邮件退信无人处理**：`V11-J-08` 只做发送重试；收件地址不存在 / 退信（SMTP 5xx 硬退信）后仍会继续给该地址发业务邮件，影响发信域信誉；没有抑制名单 | 技术 + 安全（v1.1 补强） | V11-J-08 补：投递结果按 SMTP 响应分类——4xx 走既有退避重试（1/5/15 分钟），5xx 硬退信不重试并记录 `last_error` 与退信类型；`user_account.email` / 投递记录标记 `email_suppressed`（连续硬退信或收到退信邮件后置位），A-01 / A-02 及业务邮件发送前检查抑制名单并跳过；管理后台邮件投递记录显示退信原因；文档写明退信处理与 SPF / DKIM / DMARC 一并排查 |
| 5 | **k8s 样例缺弹性与可用性细节**：`V11-M-07` 只写了 Deployment + 探针 + HPA 示例，没有按队列深度扩缩 worker、没有 PDB / 拓扑打散，滚动更新时可能全副本同时重启 | 技术（v1.1 补强） | V11-M-07 补：worker 用 KEDA `ScaledObject`（Redis Stream 长度 / pending 数，或 `kb_job` queued 数）扩缩，server 用 HPA（CPU / RPS）；PodDisruptionBudget（`minAvailable: 1`）、`topologySpreadConstraints` 跨节点打散；liveness 用 `/api/v1/health`、readiness 用 `/api/v1/ready` 区分；`kubectl apply --dry-run=client` 验收 |
| 6 | **许可证清单只提到依赖扫描，未明确三端覆盖** | 安全（v1.1 补强） | V11-N-05 补：SBOM / 许可证清单覆盖 Rust（cargo deny / cyclonedx）、admin web（npm，license-checker 或 cyclonedx-npm）、Flutter（pub，cyclonedx-dart 或等价）三端；CI 每周定时任务重扫；高风险许可证（AGPL / SSPL 等）人工复核清单写入 `THIRD_PARTY_LICENSES` |
| 7 | **批量导入只有 QA / 笔记表格，没有多文件 / ZIP 压缩包导入**：`V11-C-01` 仅 CSV / XLSX / JSONL（QA / 笔记），一批 PDF / Word 只能逐个上传；Flutter 端 `V11-L-05` 的多选上传也覆盖不了桌面端整理好的文件夹 | 功能（v1.1 补强） | V11-C-01 补：导入入口支持多文件与 ZIP 压缩包（流式解包，复用 Office zip 安全上限：≤64MB / ≤500 条目、拒绝 `..` 路径穿越）；逐文件创建 `kb_document(status=0)` 并入队 Ingest（限速入队复用 V11-M-16），返回进度与逐文件错误报告（CSV）；超限 / 损坏文件不影响其它文件 |
| 8 | **公开分享页的答案渲染安全未写进验收**：`V11-F-08 / F-09` 的公开问答窗输出模型回答与引用片段，验收只提问答链路与租户隔离，没有要求与 App 相同的 Markdown 清洗（禁 HTML、仅 http/https 链接、外链 `noopener`） | 安全（v1.1 补强） | V11-F-09 补：公开问答窗答案 / 引用 / 建议问题统一走服务端或前端同一 Markdown 清洗规则（禁 HTML、链接仅 http/https 且新窗口 `rel="noopener noreferrer"`、图片不渲染外链），K-06 / 分享错误文案不回显内部信息；验收加 XSS / `javascript:` 链接用例（与 V11-F-15 提示注入用例集一起跑） |
| 9 | **移动端不能拍照 / 相册多选入库**：`V2-D-03` 图片知识库只有后端概念，Flutter 端没有相机 / 相册入口 | 功能（v2 补强） | V2-D-03 补：Flutter 相机拍照与相册多选（`image_picker` / `wechat_assets_picker` 等价）→ 客户端压缩与 EXIF 方向纠正 → 上传为图片知识（走 VLM 描述 + 图片向量 / 可选 OCR）；限制单张大小与张数、连拍去重提示；文本型文档拍照引导使用「扫描件 → OCR」（V2-D-01） |
| 10 | **通知 / 告警没有 IM 群机器人渠道**：企业常用企微 / 钉钉 / 飞书群机器人收配额预警、解析失败汇总、周报，只能靠邮件或自建 Webhook | 功能（v2 补强） | V2-J-03 补：企业微信 / 钉钉 / 飞书群机器人 Webhook 作为通知渠道（支持加签密钥、@ 指定人、消息模板），事件来源复用 V11-J-06 事件与 V11-J-07 通知中心（配额预警、解析失败汇总、周报）；管理后台配置与测试发送 |
| 11 | **企业成员只能逐个邀请或批量 CSV，不能按邮箱域自动加入**：`V2-A-01` 有 SSO / SCIM，但未接 SSO 时同域名成员仍需手动邀请 | 功能（v2 补强） | V2-A-01 补：组织声明已验证邮箱域（`org.email_domains`，需验证域名归属或管理员确认），开启 `auto_join` 后该域已注册用户（邮箱已验证）登录时自动加入默认角色（可设默认角色与需审批开关）；行为写组织审计；与 SSO / SCIM 的优先关系写明 |

**本轮不立项（可选方向）**：文档评论与纠错审批流、对话导出 PDF、组织自定义登录页品牌、知识库订阅 RSS / Atom 输出、桌面小组件。

**计数（已落地）**：v1 范围不变（45 项；1 处 v1 补强落在 M2-10 / M2-12）；v1.1 新增 3 项（H +1、M +2）→ 119 → **122**；v2 新增 0 项 → 65；合计 229 → **232**。补强 8 处（V11-J-08、V11-M-07、V11-N-05、V11-C-01、V11-F-09、V2-D-03、V2-J-03、V2-A-01）。

---

## 12. 第九轮复核：能力需求核对（2026-12-22 追加，已拆分）

按「向量存储、语义检索、召回排序、主流文档解析」四项核心能力逐项核对现状并补齐缺口：新增 2 项 v1.1 任务、1 项 v2 任务、4 处补强（不新增 v1 任务）；**已全部拆分进任务清单**（拆分后 v1.1 122 → **124**，v2 65 → **66**，合计 232 → **235**）。

| 能力 | 现有覆盖 | 本轮发现的缺口与落地 |
|---|---|---|
| 向量存储 | Qdrant dense + sparse（每嵌入模型一个 collection、payload 索引 `org_id / kb_id / doc_id / chunk_id / enabled`）、`ai_index` 适配 + 对象存储（M2-6）；量化 / on_disk / HNSW 调优（V11-M-04）；重建不停服与 staging 切换（V11-M-15）；向量对账与修复（V11-M-18）；多后端 pgvector / Milvus / ES（V2-M-02）；ES / OpenSearch 全文（V11-E-05）；ColBERT late interaction（V2-E-04） | **V11-M-04 补强**：Qdrant 集群样例（`shards` / `replicas` / WAL / snapshot 备份恢复）、容量估算公式、按 collection / org 的点数与体积统计（复用 V11-M-18 报告）；**V2-E-04 补强**：named vectors 多向量（标题向量 + 内容向量） |
| 语义检索 | dense 语义向量 + BM25 sparse 混合、RRF、rerank（M2-5 / M2-13 / M3-5）；查询改写 / 多查询（≤4 条）；检索模式切换、高亮、检索 / 回答缓存、去重与多样性、检索降级熔断（V11-E-01…E-07）；跨语言、自动路由、Agentic、GraphRAG（v2） | 缺「假设答案嵌入」类扩展与 embedding / rerank 模型预设细节：**V11-E-08 新增**（`hyde_enabled` 可选：chat 生成 ≤200 字假设答案再 embedding 并入检索）；**V11-H-08 补强**：补充 bge-m3 / bge-reranker-v2 / text-embedding-3 / qwen3-embedding / jina-embeddings / Cohere Rerank 等预设（维度、上下文长度、kind 推断） |
| 召回排序 | 每路召回后 RRF 融合（`rrf_k` / `vector_weight` / `sparse_weight`）→ 可选 rerank；`score_threshold`、`top_k`、token 预算（`build_context`）；多样性 `per_doc_limit` / MMR（V11-E-06）；检索 trace 展示（V11-F-06）；反馈重排（V2-E-06）；评测中心（V2-K-02） | 候选池大小硬编码（每路 `max(top_k*4, 20)`、rerank 取前 20），无 rerank 分数阈值，rerank 失败 / 超时直接报错：**V11-E-08 新增**——`recall_k`（默认 50）、`rerank_top_n`（默认 20）、`rerank_score_threshold`、`multi_query_max`，rerank 失败 / 超时（`rerank_timeout_ms` 5s）回退 RRF 顺序并标 `degraded_reason="rerank_failed"`，trace 返回每路召回数 / rerank 前后分数 |
| 主流文档解析 | PDF（文本层 + NeedsOcr）、DOCX / PPTX / XLSX、Markdown / TXT / HTML / CSV（M2-1…M2-5，HTML 已去 nav / header / footer、优先 article / main）；EPUB / RTF / ODT / EML 与旧版 Office / 加密 PDF / SPA 可读提示（V11-D-04、V11-D-08）；分块与 PDF 页码（V11-D-01…D-03）；OCR / 版面解析、模板分块、图片 / 音视频、GraphRAG、插件化解析（v2） | 文本编码仅 UTF-8、CSV 未嗅探分隔符、XLSX 只按表输出一张图；旧版 Office / WPS 仅提示不能解析；OCR 版面缺公式 / 表格 / 标题规范：**V11-D-09 新增**（UTF-8 / UTF-16 / GB18030 自动探测、CSV 分隔符嗅探与首行表头、XLSX 多工作表按 sheet 输出、HTML 文本密度正文裁剪）；**V2-D-07 新增**（LibreOffice headless 可选转换服务：.doc / .xls / .ppt / .wps / .et / .dps / .odt / .rtf → PDF / DOCX 再入流水线，禁宏）；**V2-D-01 补强**（阅读顺序与标题层级映射 `heading_path`、表格结构化、公式转 LaTeX） |

**本轮不立项（可选方向）**：PDF 原始版面还原（保留字体 / 坐标）、docx 批注与修订记录抽取、PPT 动画 / 备注分离、在线协同编辑解析结果。

**计数（已落地）**：v1 范围不变（45 项）；v1.1 新增 2 项（V11-D-09、V11-E-08）→ 122 → **124**；v2 新增 1 项（V2-D-07）→ 65 → **66**；合计 232 → **235**。补强 4 处（V11-M-04、V11-H-08、V2-D-01、V2-E-04）。

---

## 13. 第十轮复核（2026-12-22 追加，已拆分）

换四个角度复查：**知识治理（投稿审批与批量标签）、最小权限开放接口与分享页隐私、容器运行时安全、密钥全量轮换与三端依赖漏洞扫描**。本轮新增 1 处 v1 补强、1 项 v1.1 新增任务、8 处 v1.1 补强、2 处 v2 补强（v2 不新增任务）；**已全部拆分进任务清单**：v1.1 124 → **125**、v2 66 不变、合计 235 → **236**。

| # | 发现 | 类型 | 落地任务 |
|---|---|---|---|
| 1 | **成员投稿无审核环节**：`V11-B-01` 给了 reader / writer 角色，writer 提交文档直接入队入库；企业场景常需「成员投稿 → 管理员审核 → 入库」；目前只有回收站可事后补救 | 功能（v1.1 新增） | **V11-C-09** 文档投稿审核队列：`knowledge_base` 增 `submit_requires_approval`（默认 0，admin 可开）；开启后 member / writer 提交的 file / url / qa / note 文档落 `status=pending_review` 且不入队 worker（`kb_document` 增 `review_status` / `review_note` / `reviewed_by`）；`GET /api/v1/app/kbs/{kb_id}/reviews`（admin）、`POST /api/v1/app/documents/{id}/approve`（→ `pending` + 入队 Ingest，此时才做同 KB 重复检查）/ `reject {reason}`（→ `rejected` + 通知投稿人 V11-J-07 / J-09）；Flutter 提交页提示「待审核」+ 审核列表页，管理后台可查看；写审计；非 admin 审核 403 |
| 2 | **API Key 只有功能 scope，不能按知识库限定**：`V11-J-02` 的 Key 是组织级（`retrieve / chat / summarize / read / write`），给某个项目 / 机器人的 Key 能访问组织全部知识库；`V11-J-03` 仅能从 Key 绑定「默认 KB」，没有白名单限制 | 安全 + 功能（v1.1 补强） | V11-J-02 / J-01 补：`api_key.kb_ids`（JSON 数组，空 = 全组织 KB）；创建 / 编辑时可选知识库白名单；`ApiKeyAuth` 注入允许的 KB 集，`/api/open/*`、`/v1/*`（OpenAI 兼容默认 KB 必须在白名单内，请求里的 `kb_ids` 越界）与写入 / 删除全部校验，越界 403 `open.kb_forbidden`（跨组织仍 404）；Key 列表展示绑定范围；测试越界 403 |
| 3 | **批量操作没有打标签 / 移除标签**：`V11-C-03` 只有 `delete / retry / reindex / move`；`V11-D-02` 只能逐文档编辑标签 | 功能（v1.1 补强） | V11-C-03 补：`action: tag / untag` + `tags` 参数，逐条更新 `kb_document.tags`（沿用 V11-D-02 同步 Qdrant payload / 触发重索引规则），返回每条结果；Flutter 批量选择后「加标签 / 去标签」入口 |
| 4 | **分享页缺欢迎语 / 建议问题，且未阻止搜索引擎收录**：`V11-F-09` 极简页没有欢迎语与建议问题；公开页无 `noindex` 与 Referrer 限制，内容可能被搜索引擎索引，或 token 经 Referer 外泄 | 功能 + 安全（v1.1 补强） | V11-F-09 补：分享配置增 `welcome_message`（≤200 字）与 `show_suggestions`（复用 V11-F-04 建议问题缓存，只读不写缓存或按分享缓存）；响应头 `X-Robots-Tag: noindex, nofollow`（组织显式开启收录才移除）与 `Referrer-Policy: no-referrer`；页脚展示「由 ai-knowledge 提供」 |
| 5 | **引用不能跳到在线预览的对应页 / 片段**：`V2-C-08` 文档在线预览与 `V11-D-03` PDF 页码、`V11-E-02` 高亮各自独立，没有串起来 | 功能（v2 补强） | V2-C-08 补：引用卡片「在文档中查看」→ 打开在线预览并定位到 `page_no` / `heading_path`，高亮命中片段；无预览权限（如 v1.1 无预览）回退引用弹层；PDF 查看器用 `#page=N` 或等价定位 |
| 6 | **账号注销的个人数据清理口径不完整**：`V11-A-04` 写了软删用户 + 撤销会话 + 个人组织数据进清理队列，但没有写个人会话 / 消息 / 总结 / 通知偏好 / usage_log / 登录日志如何处理 | 安全 + 合规（v1.1 补强） | V11-A-04 补：注销时删除 / 匿名化个人会话与消息、总结记录、通知与偏好、导出产物与待处理邀请；个人组织数据按清理队列彻底删除（含向量 / 对象）；`usage_log` 保留聚合统计但 `user_id` 置空或假名化；审计 / 登录日志按法定保留期保留且仅限合规查询；文档写明口径与不可恢复提示 |
| 7 | **Webhook 重试没有事件幂等 ID**：`V11-J-06` 有 HMAC 签名 + 时间戳防重放 + 重试，但接收端无法区分重试与两次真实事件（相同载荷可能是两次不同触发） | 技术（v1.1 补强） | V11-J-06 补：每个事件生成全局唯一 `event_id`，请求头带 `X-Event-Id` 与 `X-Event-Attempt`；重试复用同一 `event_id`；文档给出接收端按 `event_id` 幂等的建议；测试重试期间 `X-Event-Id` 不变、`X-Event-Attempt` 递增 |
| 8 | **容器以 root 运行、无运行时加固**：`M4-3` 的 Dockerfile runtime 用 debian:bookworm-slim 但未建非 root 用户；compose 没有 `read_only` / `cap_drop` / `no-new-privileges`；k8s manifests 未写 `securityContext` | 安全（v1 补强 + v1.1 补强） | **M4-3（v1 补强）**：Dockerfile runtime 创建 `app` 用户（uid 10001）并 `USER app`，`/app/uploads` 属主正确；compose 为 server / worker 加 `read_only: true` + tmpfs（`/tmp`）、`cap_drop: [ALL]`、`security_opt: [no-new-privileges:true]`；M4-5 文档写明；验收容器内 `id` 非 root、写根文件系统失败；**V11-M-07 补强**：k8s `securityContext`（`runAsNonRoot: true`、`allowPrivilegeEscalation: false`、`readOnlyRootFilesystem: true`、`capabilities.drop: [ALL]`） |
| 9 | **密钥轮换工具只点名了旧加密列；JWT 密钥轮换没有宽限窗口**：`V11-N-03` 只写 `llm_provider.api_key_enc`（及未来加密列）；而第八轮新增的 `llm_provider_key.api_key_enc` 以及 `external_kb.auth_token_enc`、`webhook.secret_enc` 等加密列未列举；`[app_auth] jwt_secret` / `[jwt] secret` 一换即全员会话失效 | 安全（v1.1 补强） | V11-N-03 补：`reencrypt --dry-run` 先列出所有加密 / 受保护列（`llm_provider.api_key_enc`、`llm_provider_key.api_key_enc`、`external_kb.auth_token_enc`、`webhook.secret_enc`、`user_account.email` 等按实际 schema 枚举）并逐一处理；支持 `jwt_secret_previous` / `secret_previous` 双密钥宽限（新签用新密钥，旧密钥在宽限期内仍验签，过期后 401）；测试旧 token 宽限期内可验、过期后 401 |
| 10 | **依赖扫描只覆盖 Rust / 镜像**：`V11-N-05` 三端许可证清单已补，但漏洞扫描只有 `cargo audit` 与镜像扫描；admin web（npm）与 Flutter（pub）的依赖漏洞没有进 CI | 安全（v1.1 补强） | V11-N-05 补：CI 增 `osv-scanner`（扫 Cargo.lock / package-lock.json / pubspec.lock 或 SBOM）或等价 `npm audit` + `flutter pub outdated` 解析，按 high / critical 阻断、其余告警；每周定时重扫并自动开 issue；与 SBOM / 许可证清单同一 job 产出 |
| 11 | **图片知识入库缺安全边界**：`V2-D-03` 允许上传图片，但没有格式白名单、像素上限（图片炸弹）、EXIF / GPS 剥离与不解析 SVG 的约定 | 安全（v2 补强） | V2-D-03 补：仅接受 JPEG / PNG / WebP；解码像素上限（如 ≤ 50MP）与文件大小限制；服务端重新编码并剥离 EXIF / GPS；不接收 / 不解析 SVG；原图不公网暴露，展示 / 下载鉴权并带 `X-Content-Type-Options: nosniff`；与 V2-N-09 病毒扫描联动 |

**本轮不立项（可选方向）**：站内同事分享对话、热门 / 趋势文档推荐、Helm chart、组织知识库合并、文档评论与审批合并为同一工作流。

**计数（已落地）**：v1 范围不变（45 项；1 处 v1 补强落在 M4-3）；v1.1 新增 1 项（V11-C-09，C +1）→ 124 → **125**；v2 新增 0 项 → 66；合计 235 → **236**。补强 10 处（V11-J-02 / J-01、V11-C-03、V11-F-09、V11-A-04、V11-J-06、V11-M-07、V11-N-03、V11-N-05、V2-C-08、V2-D-03）。

---

## 14. 第十一轮复核（2026-12-22 追加，已拆分）

换四个角度复查：**创建后的分享 / Webhook / 标签 / 提示词能否管理、会话与上下文的并发与预算边界、升级 / 备份可验证性、XML 解析与预览攻击面、边缘与审计加固**。本轮不新增任务，共 14 条补强建议（15 处落点）；**已全部拆分进任务清单**（计数不变：v1 45 / v1.1 125 / v2 66，合计 236）。

| # | 发现 | 类型 | 落地任务 |
|---|---|---|---|
| 1 | **分享链接创建后无法管理**：`V11-F-08` 只有创建 `POST /api/v1/app/shares`、按 id 撤销与公开接口，没有列表 / 编辑接口；token 只在创建时返回一次，关掉弹窗后既看不到用量 / 过期状态也无法改名或调整配额，无法审计谁建了哪些分享 | 功能（v1.1 补强） | V11-F-08 补：`share_link` 增 `token_enc`（`encrypt_key` 加密，仅创建人 / owner / admin 可读出复制）与 `note`；`GET /api/v1/app/shares?kb_id&status&page&size`（状态 active / expired / revoked、绑定 KB、used_count、daily_quota、expires_at、created_by、last_used_at，token 仅回显前缀）；`PATCH /api/v1/app/shares/{id}`（备注 / 过期时间 / 日限额 / 重置密码，重置后旧访问失效）；Flutter / 管理后台分享管理页；非创建人 member 403；测试列表、改期、撤销即时生效 |
| 2 | **Webhook 投递账本只写不查、失败不能重发**：`V11-J-06` 有投递账本与自动重试，但没有查询接口与手动重发入口；排障只能查库，接收端修复后也无法补发丢失事件 | 功能 + 运维（v1.1 补强） | V11-J-06 补：`GET /api/v1/app/webhooks/{id}/deliveries?status&page`（event_id、event、attempt、状态、response_code、duration_ms、error 摘要、时间；响应体截断 ≤1KB 且脱敏，账本保留 30 天并入 V11-N-01 清理）；`POST /api/v1/app/webhooks/{id}/deliveries/{delivery_id}/redeliver`（复用同一 `event_id`、`X-Event-Attempt +1`、写审计、不计入自动重试上限）；Webhook 列表显示最近投递状态；测试失败后重发成功且 `event_id` 不变 |
| 3 | **标签只能逐文档加 / 去，不能整理**：`V11-D-02` / `V11-C-03` 只能给文档加标签、批量 tag / untag；拼写变体、自动标签（V11-D-07）产生的近义标签无法重命名 / 合并 / 删除，也没有标签列表与联想，过滤条件随时间退化 | 功能（v1.1 补强） | V11-D-02 补：`GET /api/v1/app/kbs/{kb_id}/tags`（标签 + 文档数，供过滤与输入联想）；`POST /api/v1/app/kbs/{kb_id}/tags/rename {old,new}`、`/tags/merge {from[],to}`、`/tags/delete {tag}`：批量改写 `kb_document.tags` 并同步 Qdrant payload（原地更新，不触发重索引），目标已存在时按合并处理；写审计；Flutter 标签管理 + 编辑页联想；测试重命名 / 合并后按新标签过滤命中、旧标签 0 结果 |
| 4 | **提示词模板只有表结构，没有管理接口与入口**：`V11-F-05` 定义 `prompt_template` 版本表与 `is_default`，但没写创建 / 编辑 / 版本查看 / 恢复 / 删除 / 设为默认的接口和页面，用户实际无法管理模板 | 功能（v1.1 补强） | V11-F-05 补：`GET/POST /api/v1/app/orgs/{id}/prompts?kind=`、`PUT /api/v1/app/prompts/{id}`（保存即新增 version，旧版本只读）、`DELETE`（默认模板不可删）、`POST /api/v1/app/prompts/{id}/set-default`、`GET /api/v1/app/prompts/{id}/versions`、`POST /api/v1/app/prompts/{id}/versions/{v}/restore`（复制为最新版本）；同 org + kind 仅一个 default；Flutter 组织设置提示词页（编辑器 + 版本列表）；测试编辑产生新版本、设默认后聊天 / 总结 / 改写使用新模板、越权 403 |
| 5 | **同一会话并发提问没有互斥**：`M3-7` 先读最近 6 条已完成消息再插入用户消息、随后流式生成；同一会话两个并发 `POST …/messages` 会读到同一历史、双份回答交错落库、自动标题（V11-F-01）重复生成、配额双扣且消息顺序不确定 | 技术（v1 补强） | **M3-7（v1 补强）**：取会话级 Redis 锁 `{prefix}chat:lock:{session_id}`（`SET NX EX` = 流最长时长 + 余量，持有期间心跳续期；同 `Idempotency-Key` 先走 V11-M-14 重放再抢锁）；抢锁失败返回 409 `chat.session_busy` + `retry_after`；用 RAII guard 在流结束 / 错误 / 客户端断开时释放；`chat_message` 增 `seq`（锁内取 `session` 计数或 `MAX(seq)+1`）排序；历史只取 `status=done` 且 `seq <` 当前消息；标题生成只在首轮完成时触发一次；测试并发两次只一个 200 SSE、另一个 409，完成后再发成功且无重复用户消息 |
| 6 | **聊天上下文没有按模型 `context_length` 做总额守卫**：`M3-7` 只把历史限制在 `min(1500, max_context_tokens / 2)`、上下文受 `max_context_tokens` 约束，但 system 提示、消息框架开销与 `max_tokens`（默认 1024、最大 2048）未计入，`estimate_tokens`（CJK 1 字 / 其它 ceil(n/4)）也是近似值；小上下文模型或放大配置时直接把超长 prompt 发给上游拿 400（文档总结已做 `context_length` 检查，聊天没有） | 技术（v1 补强） | **M3-7（v1 补强）**：组装消息后计算总额 = `estimate(system + context + history + user)` + 每消息框架开销（≥4 token）+ `params.max_tokens` + 安全余量（≥15% 或 256 token）；超过 `model.context_length` 时先按相关性从低到高丢弃检索片段（同步裁剪 citations），再裁剪最早历史；仍超则返回 400 `llm.context_too_long`；`trace` 返回各部分预算与丢弃数；测试 mock `context_length=1024` 触发裁剪且请求 token 不超限、极小上限返回 400 |
| 7 | **数据库 schema 变更没有版本化迁移机制**：`M4-5` 约定「启动只建表 / 加列，破坏性变更手工 SQL」，但没有 `schema_migrations` 版本表、迁移文件编号与启动校验；无法判断库结构对应哪个版本，误跑旧代码或半途失败会把库留在不一致状态 | 技术（v1.1 补强） | V11-M-09 补：`schema_migrations`（version、name、checksum、applied_at）；`migrations/NNNN_*.sql` 编号有序、可重复执行（`IF NOT EXISTS` / 幂等，DDL 按 MySQL 8 原子 DDL 组织）；启动时校验库版本 ≤ 代码版本（库更新于代码则拒绝启动并提示）；`bee_admin migrate --status / --dry-run`；破坏性迁移单独编号并写明备份前置；CI 用 v1.0 备份库跑升级测试；测试重复执行无副作用、checksum 漂移告警、旧代码遇新库拒绝启动 |
| 8 | **备份没有统一 manifest 与跨存储一致性校验**：`V11-M-05` 分别导出 MySQL 与 uploads / oss，没有同一次备份的清单、时间点与校验和；恢复时可能拼上不同时间的库与文件（文档行指向缺失 / 旧版对象），也发现不了备份文件缺失或被改 | 技术（v1.1 补强） | V11-M-05 补：每次备份产出 `manifest.json`（run_id、UTC 起止时间、MySQL GTID / binlog 位点或一致性快照点、对象清单 / 数量 / 总字节 / 每文件 sha256、加密算法与 nonce、工具版本）并与数据一起加密；导出与文件快照按同一时间窗执行（短暂停写或只读锁 + InnoDB 一致性快照，写进文档）；恢复脚本先校验 manifest 文件齐全与 sha256 → 恢复 MySQL → 恢复对象 → 跑 `reconcile --fix`；测试删除 / 篡改任一副本 → 校验失败拒绝恢复；恢复演练步骤写入 `docs/deploy.md` |
| 9 | **SSE 长连接没有并发上限与最长生命周期**：`V11-I-01` 只按分钟次数限流，每条 SSE 占用 tokio 任务、上游流与 socket；单用户可同时开多条长流（每个连接持续生成 token）绕过请求次数限制，慢客户端长期占用连接，也没有活跃流指标 | 技术（v1.1 补强） | V11-I-01 补：并发流计数（Redis 计数器 / ZSET + 心跳 TTL，键含 user_id / org_id）；`[rag]` 增 `max_streams_per_user`（默认 3）、`max_streams_per_org`（默认 20）、`stream_max_duration_secs`（默认 300）；超限 429 `chat.stream_limit` + `retry_after`；到时长服务端发 `error`、保存 partial（`status=stopped`）并释放上游；有界 channel 背压 + 发送超时断开慢客户端；RAII guard 断流即释放额度；`/metrics` 暴露活跃流数；测试开满后第 N+1 条 429、断开后额度恢复、超时流终止且消息状态正确 |
| 10 | **供应商 `base_url` 与 discover / 连通性测试没有 SSRF 约束**：URL 抓取（M2-11）、外部知识源（V11-J-05）、Webhook（V11-J-06）都有 SSRF 防护，但管理后台填写的 `llm_provider.base_url` 没有——`discover`、`test`、聊天 / 嵌入调用都会让服务端请求任意地址，可打云元数据 `169.254.169.254` 或同机内部接口，重定向也会跟随 | 安全（v1.1 补强） | V11-H-01 / H-07 补：抽公共 `safe_http`（与 V11-J-05 共用）在保存 `base_url`、`discover`、连通性测试与每次请求前校验：仅 http / https，解析 IP 拒绝回环 / 私网 / 链路本地 / 组播 / 未指定地址；自建 Ollama / 内网网关需显式开启 `[llm] allow_private_endpoints = true`（文档写明风险）；禁止重定向或逐跳复验并固定解析 IP 防 DNS 重绑定；写审计；测试 `http://127.0.0.1:8080` / `http://169.254.169.254` 被拒、开启开关后放行、重定向到私网被拒、公网 mock 正常 |
| 11 | **XML 系文档解析未声明 XXE / 实体膨胀边界**：`M2-3` 用 `quick-xml` + `calamine` 解析 DOCX / PPTX / XLSX，`V11-D-08` 追加 ODT / EPUB（XHTML / XML）；压缩炸弹已有上限，但 XML 层的 DTD、外部实体、实体展开与嵌套深度没有约束，恶意文档可尝试读本地文件或撑爆内存 / CPU | 安全（v1 补强 + v1.1 补强） | **M2-3（v1 补强）**：解析器显式拒绝 / 剥离 `<!DOCTYPE` 与 `<!ENTITY`（不启用 DTD 与外部实体，禁止实体展开），限制 XML 嵌套深度与节点 / 属性总数；`calamine` 依赖的 XML 路径同样受控；恶意 fixture：`<!DOCTYPE foo [<!ENTITY xxe SYSTEM "file:///etc/passwd">]>` 不出现在输出且不读文件、billion laughs 快速失败且内存有界；**V11-D-08 补强**：ODT / EPUB / XHTML 复用同一安全解析器与单测；文档写明解析安全上限 |
| 12 | **文档在线预览存在存储型 XSS 面**：`V2-C-08` 把 Markdown / 文本直接渲染、Office 转 HTML 预览、PDF 内置查看，但没有写沙箱与响应头约束；用户可控 HTML / SVG（或 Office 转出的 HTML）若以同源页面渲染，可执行脚本、窃取会话或冒用接口 | 安全（v2 补强） | V2-C-08 补：预览统一放入 sandboxed iframe（不授予 `allow-scripts` / `allow-same-origin`，或独立预览源）并带 `Content-Security-Policy: sandbox; default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'` 与 `X-Content-Type-Options: nosniff`；仅 PDF / 图片允许 inline，原始 HTML / SVG / 含脚本文件一律强制下载；Office 转 HTML 剥离脚本 / 宏 / 事件属性，链接仅 http/https 且 `target=_blank rel="noopener noreferrer"`；仍走鉴权；测试 `<script>`、`<img onerror>`、`javascript:` 链接被中和 |
| 13 | **组织审计日志缺少防篡改能力**：`V11-B-02` 只建表写入与查询 / 导出，应用库账号可直接 UPDATE / DELETE，管理员或入侵者改完无迹可查；合规审计无法证明日志未被改 | 安全（v1.1 补强） | V11-B-02 补：`org_audit_log` 增 `prev_hash` / `row_hash`（对 `prev_hash` + 规范化字段 + 配置 pepper 做 SHA-256 哈希链，按 org 串链）；应用 DB 账号仅授予 INSERT / SELECT（清理任务用受限维护账号或归档后删除）；`bee_admin audit verify --org` 校验链路并定位首个断点；每日把最新 hash 与条数写入应用日志 / 可选 Webhook 锚定；测试改一行 / 删一行被 verify 检出、正常追加链路通过 |
| 14 | **nginx 边缘缺少慢速攻击与连接洪泛兜底**：应用层限流（M4-1 / V11-I-01）要等请求完整解析并进入 axum 才生效；`M4-3` 的 nginx 配置没有连接 / 请求速率限制、`client_header_timeout` / `client_body_timeout` / `send_timeout`、`server_tokens off` 与方法白名单，慢速头部 / 长连接可先耗尽 worker 连接 | 安全（v1 补强） | **M4-3（v1 补强）**：nginx 增 `server_tokens off`；`limit_req_zone` 对 `/api/v1/app/auth/`、`/api/public/shares/` 等做粗粒度限流（阈值宽于应用限流，`limit_req_status 429`）+ `limit_conn_zone $binary_remote_addr`（如 20，`limit_conn_status 429`）；`client_header_timeout 10s; client_body_timeout 30s; send_timeout 30s; keepalive_timeout 65s`；仅放行 GET / POST / PUT / PATCH / DELETE / OPTIONS、拒绝 TRACE；`proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for` 并在文档注明应用只信 nginx 注入头；验收：`TRACE /` 返回 405、慢头部连接被关闭、超阈值返回 429、SSE 长流不受 `proxy_read_timeout` 之外的新增限制影响 |

**本轮不立项（可选方向）**：分享自定义域名与品牌、组织级全量归档导出（全 KB + 成员 + 审计）、对话历史批量导入、站内代码块高亮。

**计数（已落地）**：本轮不新增任务——v1 范围不变（45 项）、v1.1 125 项、v2 66 项，合计 236；补强 15 处——v1 3 个任务 4 处（M3-7 2 处、M2-3、M4-3）、v1.1 10 处（V11-F-08、V11-J-06、V11-D-02、V11-F-05、V11-M-09、V11-M-05、V11-I-01、V11-H-01 / H-07、V11-D-08、V11-B-02）、v2 1 处（V2-C-08）。

---

## 15. 第十二轮复核（2026-12-22 追加，已拆分）

继续从五个角度复查：**会话追问与成员离职治理、并发与故障边界（Redis / 配额 / panic）、可观测与敏感信息边界（请求 ID / 日志 / 运维端点 / 匿名分享日志）、邮件 token 与 Webhook 密钥运维、rerank 与回答缓存正确性**。本轮不新增任务，共 14 条补强建议；**已全部拆分进任务清单**（计数不变：v1 45 / v1.1 125 / v2 66，合计 236）。

| # | 发现 | 类型 | 落地任务 |
|---|---|---|---|
| 1 | **只有初始建议问题，没有回答后的追问建议**：`V11-F-04` 只在知识库详情 / 新会话生成建议问题（feature-inventory 列为 v1.1「建议问题 / 追问推荐」）；每轮回答结束后没有 2–3 条可点击的追问，用户需要自己想下一问 | 功能（v1.1 补强） | V11-F-04 补：`POST /api/v1/app/chat/messages/{message_id}/followups`（基于问题 + 回答摘要 + 引用标题异步生成 2–3 条追问，结果按 message 缓存；不阻塞 `done`，失败静默降级为空）；`[rag] followup_enabled`（默认关）与组织设置；计入 chat 用量；Flutter 回答下方 chip，点击即作为下一问发送；测试缓存命中、关闭开关无调用、失败不影响问答 |
| 2 | **成员移除 / 账号注销后其创建的组织资产与凭证没有处置规则**：`V11-J-02` 的 `api_key` 与 `V11-J-06` 的 `webhook` 没有 `created_by`，`share_link` 有 `created_by` 但成员被移除 / 注销后仍有效；`V11-B-01` 移除成员只收回 KB 访问；长期留下属于离职人员的有效 API Key / Webhook / 分享链接，无法追责与清理 | 功能 + 安全（v1.1 补强） | V11-A-04 / V11-B-01 / V11-J-02 / V11-J-06 补：`api_key` / `webhook` 增 `created_by`；`DELETE /api/v1/app/orgs/{id}/members/{uid}` 前返回 `{api_keys, webhooks, shares}` 清单，owner 选择「转交组织（created_by 置为接收人）」或「吊销」；账号注销默认吊销本人创建的分享链接与 Webhook，API Key 提示转交或吊销；移除 / 注销后旧凭证立即 401 / 404；写审计；测试移除成员后其创建的 Key 按选择失效或归属新成员 |
| 3 | **批量操作同步执行，没有进度与取消**：`V11-C-03` 对任意长度的 `doc_ids` 逐条同步执行并返回每条结果；几千篇文档会让 HTTP 请求长时间占用连接 / 超时，Flutter 也只能等整批返回，无法看进度或中途停止 | 功能 + 技术（v1.1 补强） | V11-C-03 补：`doc_ids` 单次 ≤ 500；更大批量走异步 `batch_job` 表（batch_id、action、total、done、failed、status、created_by），返回 `{batch_id}`，`GET /api/v1/app/kbs/{kb_id}/batches/{id}` 查进度与逐条错误报告，`POST .../batches/{id}/cancel` 停止未处理条目（已处理不回滚）；Flutter 批量操作进度条 + 取消；测试 1001 个拒绝或转异步、进度递增、取消后剩余条目不再入队 |
| 4 | **Redis 故障时安全控制是 fail-open 还是 fail-closed 没有约定**：验证码、登录失败锁定、全局限流、分享日限额、API Key 限流、幂等键、SSE 并发计数、`check_quota` 缓存都依赖 Redis；`/ready` 只会把节点摘掉，但故障瞬间或缓存封装吞错时可能跳过限流 / 验证码 / 锁定（fail-open）或整站 500，未定义哪些必须 fail-closed | 安全 + 技术（v1.1 补强） | V11-M-04 补：写明并实现 Redis 故障降级矩阵——安全关键（登录 / 注册 / 找回 / 验证码 / 分享密码与限额 / API Key 鉴权限流 / 写接口幂等）fail-closed：Redis 不可用返回 503 `common.dependency_unavailable` + `Retry-After`，绝不跳过；只读缓存（检索 / 回答 / 建议 / embedding）fail-open 回源；会话撤销（V11-A-03）以 MySQL 为准可回退；故障注入测试（关 Redis）验证登录 / 分享 503 且普通缓存接口仍可用；文档写明恢复步骤与告警 |
| 5 | **没有全链路请求 ID，故障无法串联**：nginx access log、server tracing、worker 日志、SSE error 与上游 LLM 调用之间没有统一关联 ID；用户报「刚才一次回答失败」时只能按时间人肉对日志 | 技术（v1.1 补强） | V11-M-01（含 M4-2 补强）：`X-Request-Id` 中间件——接受客户端 / nginx 传入的合法值（`[A-Za-z0-9_-]{8,64}`，非法则重新生成，防日志注入），响应头回显，写入 tracing span 字段与 nginx `$request_id`；`kb_job` 入队时携带 `request_id`，worker 日志与 LLM 调用 span 继承；SSE `error` 事件与 JSON 错误信封附带 `request_id`；测试同一请求的 server 日志 / worker 日志 / 响应头一致、非法头被替换 |
| 6 | **panic 隔离与错误响应净化未约定**：axum handler panic 会中断连接且可能把 backtrace 泄露到日志 / 响应；worker 解析器在 `spawn_blocking` 内 panic 未按任务失败处理，可能导致任务悬挂或进程退出；上游 LLM 返回的错误体 / SQL 错误若直接进 `msg` 会泄露内部信息或密钥片段 | 技术（v1 补强） | **M4-2（v1 补强）**：全局 `CatchPanicLayer`（或等价）把 handler panic 转为 500 统一信封 `common.internal` + `request_id`，响应与日志均不含 backtrace / SQL / 上游原文；`llm_gate` 将上游错误归一化为稳定错误码（仅保留状态码与截断后的安全摘要）；**M2-12（v1 补强）**：worker 每个任务外层捕获 panic（`catch_unwind` 或 `JoinError` 判定）→ 按可重试失败记 `kb_job.last_error` 并重试 / 死信，worker 进程不退出；测试：故意 panic 的 mock 路径返回 500 信封且服务仍可用、解析 fixture 触发 panic 后任务变 retry 且 worker 继续消费下一任务 |
| 7 | **配额检查与记账不是原子的，并发会超额**：`M3-6` 的 `check_quota` 读当月 `SUM`、流结束后 `record_usage` 才累加；`V11-I-05` Redis 模式同样是先读后写；组织配额只剩一次问答额度时并发 N 个请求都能通过检查，实际消耗 N 倍 | 技术（v1.1 补强） | V11-I-05 补：引入「预占 + 结算」——请求开始按 `min(max_tokens, 模型上限)` 估算预占额度（Redis `HINCRBY` 原子增加并判断是否超限，超限立即 `HINCRBY` 回退并 429 `quota.exceeded`；DB 模式用事务行锁等价实现），流结束按实际 usage 结算并退回差额（失败 / 断流也退回未用部分或按估算记账）；`usage_daily` 仍按原逻辑汇总；测试配额仅够 1 次时并发 5 个问答只放行 1 个、其余 429，结束后预占归零、账实一致 |
| 8 | **rerank 没有按模型输入上限截断，也没有批量约束**：`M3-5` 把融合后前 20 个候选的整块正文直接送 `/rerank`，未参考 rerank 模型的 `context_length`（很多 rerank 模型仅 512 token）或单请求文档数上限；长块会让上游 400，触发 `V11-E-08` 的失败回退，rerank 实际长期失效且仍按长文本计用量 | 技术（v1.1 补强） | V11-E-08 补：调用 rerank 前把每个候选文本截断到 `min(model.context_length 或 [rag] rerank_max_doc_tokens 默认 512, 配置上限)` token（按 `estimate_tokens` 截断并保留开头），候选数按 `rerank_top_n` 且单批 ≤ `rerank_max_batch`（默认 20，超出分批）；query 同样截断；用量按实际送出的截断文本估算；测试 mock 对超过 512 token 的文档返回 400 → 截断后成功且顺序正确、超 20 个候选分批调用 |
| 9 | **回答缓存键缺少模型 / 提示词 / 模式维度**：`V11-E-04` 命中条件只有同 org / 同 KB 集合与版本 / 同检索配置 / 规范化问题；组织换默认模型、修改 `system_prompt`、更新默认提示词模板版本或切换问答模式后仍会回放旧答案，缓存与当前配置不一致 | 技术（v1.1 补强） | V11-E-04 补：缓存键加入 `model_id`、问答模式、生效的 `system_prompt` 与提示词模板版本（`prompt_version` / 内容 hash）、检索配置 hash、KB 集合（经 V11-B-01 权限校验后的 kb_ids 排序）+ 文档版本；组织设置 / 模板默认版本 / KB 配置变更 bump 版本自然失效；测试切换默认模型或改 system_prompt 后同问题重新调用 LLM（`cached=false`），配置不变第二次仍命中 |
| 10 | **`/metrics` 与 `/apidoc` 等运维端点没有访问控制约定**：`V11-M-01` 暴露 Prometheus `/metrics`，`M4-5` 要求所有接口进 `/apidoc`；两者会暴露内部指标名、租户统计口径与全部接口清单，未说明是否鉴权 / 仅内网 / 可由公网 nginx 到达 | 安全（v1.1 补强 + v1 补强） | V11-M-01 + M4-5 补：`/metrics` 只在独立内网端口或配置 `metrics_token`（`Authorization: Bearer`）时可读，nginx 不反代 `/metrics`；`/metrics` 不返回含 org / user 等高基数标签；`/apidoc` 仅管理员登录可访问或 `[app] apidoc_enabled=false` 时生产关闭；`/api/v1/ready` 只返回依赖通过 / 失败布尔值不含版本、连接串与内部错误；部署文档写明暴露面；测试未带 token 访问 `/metrics` 401、公网 nginx 路径 404、未登录 `/apidoc` 被拒 |
| 11 | **日志可能记录聊天 / 文档正文与 prompt 等敏感内容**：`V11-N-01` / `V11-M-01` 只要求脱敏 `authorization` / `api_key` / `token` / `password`；没有禁止记录用户问题、回答、检索片段、系统提示、上游请求体与响应体，排障时随手 `tracing::debug!` 或上游错误体就可能把租户内容和 PII 写进日志 | 安全（v1.1 补强） | V11-N-01 补：写明日志字段白名单与数据最小化——不记录消息正文 / 检索片段 / 完整 prompt / 向量 / 文件内容，只记录 id、长度、token 数、hash、错误码、request_id；LLM 上游错误体截断（如 ≤200 字符）并脱敏后再记录；敏感调试日志默认关闭并需显式配置（文档警示）；`tracing` 层加字段级脱敏兜底；测试用 canary 字符串走一轮问答 + 解析失败 + 上游 500，断言应用与 nginx 日志均不含 canary |
| 12 | **公开分享的匿名问题日志存了问题摘要，缺少隐私边界**：`V11-F-08` 的 `share_link_log` 记录「问题摘要」并保留 30 天；分享页面向匿名访客且未要求告知，问题可能含个人信息；创建者也无法关闭或控制记录粒度 | 安全 + 合规（v1.1 补强） | V11-F-08 补：分享配置增 `log_questions`（默认 `false`），关闭时只记时间 / IP 截断（或哈希）/ UA / 是否命中 / 限流计数，不存问题正文；开启时在公开页展示隐私提示（采集内容、用途、保留期）；问题摘要用服务端密钥哈希或截断 ≤50 字，仅 owner / admin 可查；日志导出同样脱敏；测试关闭时不落问题文本、开启时页面展示提示且导出脱敏；文档写入隐私说明（与 V11-N-01 / V2-N-04 联动） |
| 13 | **邮件验证 / 找回 / 邀请链接可能被安全扫描器预取消费**：`V11-A-01` / `V11-A-02` / `V11-B-03` 的 token 单次使用且原子置 `used_at`；若邮件里的链接是 GET 直接校验接口，企业邮件网关（Safe Links 等）自动预取即把 token 消费 / 触发验证，用户点开时已失效 | 安全 + 功能（v1.1 补强） | V11-A-01 / A-02 / B-03 补：邮件链接一律指向前端确认页（GET 只渲染页面不消费 token，页面带 `Referrer-Policy: no-referrer`），用户点击按钮后才由 POST（或 App 内确认）原子消费 token；验证码 / 找回 token 不随 GET 请求落 access log；重发 / 重新获取有冷却；若 token 已被消费给出明确提示与重新获取入口；测试连续 GET 两次 token 仍有效、POST 一次后失效 |
| 14 | **Webhook 签名密钥轮换没有双密钥宽限**：`V11-J-06` 的 `webhook.secret_enc` 单一密钥，更换 / 疑似泄露时只能立即替换，接收端在校验切换前全部验签失败；`V11-N-03` 的 `secret_previous` 只覆盖 admin 签名密钥，未覆盖 Webhook 分发 | 安全（v1.1 补强） | V11-J-06 补：`webhook` 增 `secret_enc_previous`（可空）；`POST /api/v1/app/webhooks/{id}/rotate-secret {grace_hours?}` 生成新密钥并把旧密钥移入 previous，宽限期内（默认 24h，上限 7 天）新签名头带 `X-Webhook-Key-Id`，接收端可同时验新旧密钥；宽限期满自动清空 previous 或投递头标注 `X-Webhook-Previous-Expired`；测试轮换后新旧密钥均可验签、过期后旧密钥被拒、旧密钥加密存储不落日志 |

**本轮不立项（可选方向）**：管理后台 MFA / SSO（归属 V2-A-02 与平台既有能力）、会话消息收藏 / 书签、知识库级自定义域名、成员个人使用看板。

**计数（已落地）**：本轮不新增任务——v1 45 / v1.1 125 / v2 66 均不变，合计 236；补强 14 条，落点：v1——M4-2（2 处，请求 ID / panic）、M2-12（panic 隔离）、M4-5（运维端点访问控制）；v1.1——V11-F-04、V11-A-04 / B-01 / J-02 / J-06、V11-C-03、V11-M-04、V11-M-01（请求 ID / 运维端点）、V11-I-05、V11-E-08、V11-E-04、V11-N-01、V11-F-08、V11-A-01 / A-02 / B-03、V11-J-06。

---

## 16. 第十三轮复核（2026-12-22 追加，已拆分）

继续从四个角度复查：**知识治理（文档复审 / 列表筛选）、公开分享的连续问答、队列与缓存规模边界、请求与响应安全边界（包体 / 缓存头 / 备份删除 / 管理读审计）、开放 API 契约治理**。本轮新增 1 项 v1.1 任务（**V11-C-10**）与 9 条补强建议；**已全部拆分进任务清单**：v1.1 125 → **126**、v2 66 不变、合计 236 → **237**。

| # | 发现 | 类型 | 落地任务 |
|---|---|---|---|
| 1 | **公开分享只支持单轮问答，追问无上下文**：`V11-F-08` / `V11-F-09` 的公开问答窗每次 `/ask` 都是独立问题，匿名访客不能像登录用户那样追问「它的价格呢」；每问都要重述背景，体验明显弱于分享链接的定位 | 功能（v1.1 补强） | V11-F-08 / F-09 补：`/ask` 接受客户端生成的 `anon_session_id`（或服务端首次返回），最近 6 条问答放 Redis `{prefix}share_ctx:{token_hash}:{anon_session_id}`（TTL 30 分钟，不落 MySQL 用户表与消息表）；追问时把历史作为 `history` 传入检索改写与 chat；仍按 IP + token 限流 / 日限额 / 验证码，`log_questions=false` 时上下文不写日志；Flutter 无关、公开页 JS 记住 session id；测试第二轮带上下文、30 分钟后或换 session 无上下文、超限仍 429 |
| 2 | **文档列表只有 status 过滤，缺关键词 / 标签 / 来源 / 时间筛选与排序**：`GET /api/v1/app/kbs/{kb_id}/documents?page&size&status` 从 v1 起没扩展；文档多起来后无法按标签（V11-D-02）、来源类型、更新时间找文档，也不能按标题 / 大小 / 时间排序，只能借助跨库全局搜索（V11-C-07） | 功能（v1.1 补强） | V11-C-04 补：列表接口增 `q`（标题关键词）、`source_type`（file/url/qa/note）、`tag`、`from` / `to`、`sort`（`created_at` / `updated_at` / `title` / `size`，白名单 + asc/desc，默认 `created_at desc`）；`size` 上限 100；`tags` 用 MySQL 8 多值索引或生成列 + 索引避免全表 JSON 扫描；Flutter 文档页筛选条 / 排序菜单 + 清空筛选；测试各条件组合与非法 sort 400 |
| 3 | **文档没有有效期与定期复审**：企业知识库里的制度 / 合同 / 手册会过期，目前只有 `status`（解析状态）与 URL 定时刷新（V2-C-03 仅更新内容）；没有「到期提醒」「标记过期」与检索侧提示，过期文档仍被当作有效依据引用 | 功能（v1.1 **新增**） | **V11-C-10 文档有效期与复审提醒（新增）**：`kb_document` 增 `expires_at`（可空）、`review_due_at`（可空）、`review_owner_id`（可空，默认上传者）；提交 / 编辑 / 导入可设；每日定时任务扫描 7 天内到期与已过期文档 → 经 V11-J-07 / J-09 通知 owner / admin（按文档 + 日期去重）；`POST /api/v1/app/documents/{id}/renew {expires_at?, review_due_at?}` 续期并写审计；文档列表 / 详情返回 `expiry_state`（normal / expiring / expired）与徽标；检索结果与引用标 `expired`（KB 或组织可设 `hide_expired_docs`，默认 false 仅标注）；Flutter 筛选过期文档 + 续期入口；测试到期通知一次、续期清除过期状态、`hide_expired_docs=true` 时检索不到过期文档 |
| 4 | **Redis Streams 已处理消息不裁剪、`kb_job` 旧记录不清理**：`M2-9` / worker 只用 `XACK` 确认，消息仍留在 stream 里（Redis Streams 不会因 ACK 自动删除）；`kb_job` 表持续增长；长期运行后 Redis 内存 / AOF / RDB 增大、备份变慢，`kb_job` 查询变慢，队列死信也没有保留期限 | 技术（v1 补强 + v1.1 补强） | **M2-9（v1 补强）**：定期安全裁剪——仅对「早于安全窗口（≥ `reclaim_idle_ms` + 最大重试退避 + 余量，默认 24h）且不在 PEL / 未被重试引用」的条目执行 `XTRIM {stream} MINID ~ <cutoff>`，并同样裁剪死信流；`XINFO STREAM` / `XLEN` 指标与长度告警；测试：ACK 后旧消息被裁剪、仍 pending / 待重试消息不被裁；**V11-N-01 补强**：`kb_job` 终态记录保留 90 天、死信 / 失败任务保留 180 天由每日清理任务按批删除，文档写明保留期 |
| 5 | **请求体与分页缺少统一上限**：`M4-3` 的 nginx `client_max_body_size 50m` 作用于整个服务，登录 / 聊天 / 管理 JSON 接口也能收 50MB 包体；axum 没有按路由的 `DefaultBodyLimit`；分页参数 `size` 没有统一上限，排序字段也未限制——可被用来放大内存 / 数据库开销 | 技术 + 安全（v1 补强） | **M4-3 + M4-1（v1 补强）**：nginx 按 location 分包体上限——`/api/v1/app/kb-upload/`、`/api/open/v1/` 文件上传 50m，其余 `/api/` 2m（超限 413 统一 JSON 错误）；axum 全局 `DefaultBodyLimit` 2MB、上传路由单独放宽；分页 `size` 统一上限 100（`page` 上限或改用 cursor 由各接口文档说明）；所有 `sort` / `order` 白名单校验；测试 3MB JSON 被 413、size=10000 被 400 或截断、非法 sort 400 |
| 6 | **开放 API 契约没有漂移检查与弃用策略**：`V11-J-01` 导出 `/api/open/openapi.json`，但没有 CI 断言路由 / 字段与 OpenAPI 一致，新增或改坏接口时 spec 会悄悄过期；`/api/open/v1` 与 `/v1` 也没有兼容 / 弃用约定（`Deprecation` / `Sunset` 头、破坏性变更如何升版） | 技术（v1.1 补强） | V11-J-01 补：CI 测试用路由表 / apidoc 生成结果与 `/api/open/openapi.json` 对比（路径 + method + 必填字段），未注解或缺字段即失败；`docs/openapi.json` 作为发布产物随版本归档；文档写明 v1 兼容策略（只增不改；字段弃用标 `deprecated` 并保留 ≥ 2 个 minor 版本；响应头 `Deprecation` / `Sunset`）；测试模拟删除字段导致契约测试失败 |
| 7 | **热门缓存过期时没有合并回源 / 防击穿**：`V11-E-03` 检索缓存 TTL 60s、`V11-E-04` 回答缓存、`V11-F-04` 建议问题缓存都在过期瞬间让并发请求一起回源 Qdrant / LLM；组织内多人同时问同一热点问题时重复检索、重复消耗模型调用，缓存反而放大了尖峰 | 技术（v1.1 补强） | V11-E-03 / E-04 补：进程内 singleflight（按缓存 key 合并并发回源，其余请求等待并复用结果；多副本可选用 Redis `SET NX` 短锁并设置等待上限）；回答 / 检索缓存支持 stale-while-revalidate（过期后短期 30–60s 先返回旧值并后台刷新，标 `stale: true`）；指标暴露 cache hit / miss / coalesced；测试 20 个并发同 query 只触发 1 次 Qdrant / 1 次 LLM，过期后后台刷新不阻塞请求 |
| 8 | **账号注销 / 组织删除的数据仍留在备份里，缺备份删除口径与恢复重放**：`V11-A-04` / `V11-B-05` 清理线上库、向量与对象，但每日备份仍保留被删用户 / 组织数据直到轮换；恢复旧备份会把已删数据一起恢复，与「注销 / 已删除」承诺冲突（PIPL / GDPR 删除权） | 安全 + 合规（v1.1 补强） | V11-A-04 / V11-B-05 / V11-M-05 / V11-N-01 补：新增只追加、独立存放的 `deletion_ledger`（org_id / user_id、类型、删除时间、范围 hash，不进主库备份且恢复时保留）；恢复流程在恢复 MySQL / 对象 / 向量后自动重放删除清单（删除 / 匿名化已删主体数据并重跑 `purge_caches` 与 `reconcile`）；文档写明备份保留上限（如日备 30 天、周备 90 天）及「备份中的数据随轮换最终清除」；测试：备份 → 删除组织 → 从旧备份恢复并重放 → 已删组织数据不可查、reconcile 无残留 |
| 9 | **敏感 API 响应没有统一 `Cache-Control: no-store`**：nginx `proxy_cache off` 只禁止 nginx 缓存；浏览器、公司代理或移动端网络缓存仍可能缓存带 JWT 的响应（登录 token、消息、文档内容、用量），共享设备上存在回看风险，且 plan 的响应头清单没有缓存策略 | 安全（v1 补强） | **M4-1（v1 补强）**：响应头中间件对 `/api/v1/app/*`、`/api/v1/*`、`/api/open/*`、`/api/public/shares/*` 以及带身份或 token 的响应统一加 `Cache-Control: no-store` 与 `Pragma: no-cache`（静态前端资源不受影响由 nginx 管）；SSE 响应保持 `no-cache` + `X-Accel-Buffering: no`；测试登录 / 消息 / 文档 / 分享元信息响应含 `no-store`，错误响应同样带 |
| 10 | **管理后台读审计只覆盖「看原文 / 分块 / 会话」，不覆盖导出与批量读取**：`V11-K-05` 的 `admin_read_log` 只盯敏感内容查看；平台管理员导出用量 / 审计 / 反馈 CSV、下载 KB 导出包、批量查询租户 / 用户列表等同样能带走大量租户数据，却没有记录，事后无法追责 | 安全（v1.1 补强） | V11-K-05 补：读审计扩展到管理后台导出接口（记录 action、导出类型、筛选条件摘要、行数 / 字节数、文件名，不记内容）与批量敏感列表查询（租户 / 用户 / 审计 / 反馈）；模型供应商密钥仍只 masking 不返回原文；`admin_read_log` 保留期与 V11-N-01 一致并可导出供合规审计；测试导出 CSV 后产生一条导出审计、普通分页列表不产生噪音、日志不含导出行内容 |

**本轮不立项（可选方向）**：会话 / 总结 PDF 排版导出、分享链接访问分析看板、组织级全量归档导出、知识库文档协作编辑。

**计数（已落地）**：v1 范围不变（45 项；3 处 v1 补强落在 M2-9、M4-3、M4-1）；v1.1 新增 1 项（**V11-C-10**，C 模块 9 → 10）→ 125 → **126**；v2 新增 0 项 → 66；合计 236 → **237**。补强 9 条：v1 补强 3 处（M2-9、M4-3、M4-1）、v1.1 补强 7 处（V11-F-08 / F-09、V11-C-04、V11-N-01、V11-J-01、V11-E-03 / E-04、V11-A-04 / B-05 / M-05 / N-01、V11-K-05）。

---

## 17. 第十四轮复核（2026-12-22 追加，已全部拆分）

继续从四个角度复查：**开放平台配置对象的完整管理面、配额与知识库级配置粒度、DB / 队列 / 事件一致性、日志与部署运行边界（token 日志 / 分享页 CSP / 组件鉴权 / 日志轮转 / MySQL 池 / Range）**。本轮不新增任务，共 10 条补强建议；**#4 已于 2026-12-23 拆分进任务清单；其余 9 条于 2026-12-26 全部分配至既有任务（#6 的剩余部分进入 M4-11）**，当时任务计数为 v1 45 / v1.1 130 / v2 67（合计 242，历史值）。

| # | 发现 | 类型 | 建议落点（已分配） |
|---|---|---|---|
| 1 | **开放平台配置对象没有完整管理接口**：`V11-J-02` 只写创建 / 列表 / 撤销（第十轮补了「创建 / 编辑时可设 kb_ids」却没有 `PATCH` 接口与密钥轮换）；`V11-J-06` 的 `webhook` 表只有事件与轮换接口、没有列表 / 创建 / 修改 / 删除与测试发送；`V11-J-05` 的 `external_kb` 也只有表结构没有管理接口与连通性测试——组织管理员实际上无法在 App / 后台完成配置 | 功能 + 安全（v1.1 补强） | V11-J-02 补：`PATCH /api/v1/app/orgs/{id}/api-keys/{id}`（name / scopes / kb_ids / 每分钟上限 / expires_at，scope 变更立即生效）；`POST /api/v1/app/orgs/{id}/api-keys/{id}/rotate` 生成新明文并返回一次，旧 `key_hash` 移入 `previous_key_hash` + `previous_expires_at`（默认 24h 宽限，上限 7 天），宽限期内新旧 Key 均可鉴权、到期旧 Key 401；**V11-J-06 补**：`GET/POST /api/v1/app/orgs/{id}/webhooks`、`PATCH /api/v1/app/webhooks/{id}`（url / events / enabled）、`DELETE`、`POST /api/v1/app/webhooks/{id}/test`（签名 ping 并记投递账本）；**V11-J-05 补**：`GET/POST /api/v1/app/orgs/{id}/external-kbs`、`PATCH/DELETE /api/v1/app/external-kbs/{id}`、`POST .../test`（受 SSRF 约束的检索请求）；Flutter / 管理后台入口；写审计；测试编辑 / 轮换 / 测试发送 / 越权访问 403 |
| 2 | **只有组织级配额，没有成员级配额 / 限额**：`V11-I-02` 只提供成员用量排行与导出，无法限制单个成员（如外部协作成员、试用成员）每月 token 或每日问答量；组织配额被少数成员耗尽时只能事后发现，不能事前约束 | 功能（v1.1 补强） | V11-I-02 / V11-I-01 补：`org_member` 增 `monthly_token_quota`（0 = 跟随组织）、`daily_chat_limit`（0 = 不限）；`GET/PUT /api/v1/app/orgs/{id}/members/{uid}/quota`（owner / admin，写审计）；`check_quota` 同时校验组织与成员额度（预占 / 结算沿用 V11-I-05），超限 429 `quota.member_exceeded`；用量接口返回成员额度 / 已用；Flutter 成员管理页与用量页显示并可编辑（admin）；测试成员额度为 1 时该成员 429、其他成员不受影响、改动即时生效 |
| 3 | **检索参数与提示词只有组织级，不能按知识库定制**：`V11-F-05` 的 `system_prompt` / `prompt_template` 与 `default_retrieval_config` 都在组织级；同组织多个知识库（如「客服 FAQ」需要低温度 / 严格无命中，「研发文档」需要更高 top_k / 改写 / HyDE）只能每次靠客户端 `config_override` 覆盖，Flutter 普通用户没有入口 | 功能（v1.1 补强） | V11-F-05 / V11-E-08 / V11-C-04 补：`knowledge_base` 增 `retrieval_config`（JSON overlay，可空）与 `system_prompt`（≤2000 字，可空）；合并顺序：系统默认 → 组织 `default_retrieval_config` → KB `retrieval_config` → 会话 / 请求 `config_override`；提示词拼接：内置规则 → 组织 `system_prompt` → KB `system_prompt` → 资料 → 问题；KB 设置页（Flutter 与后台）可编辑并校验范围；测试 KB overlay 生效、会话 override 优先级更高、非法配置 400；检索测试默认使用 KB 配置 |
| 4 | **DB 写入与队列 / 事件分发之间没有补偿，存在丢任务 / 漏发事件窗口**：`development-plan` §3.8 先插 `kb_job(status=0 queued)` 再 `XADD`，进程在两步之间崩溃时该任务永久停在 `queued`（启动恢复只重置 `running`）；Webhook / 邮件 / 站内通知事件由业务代码处理完后直接发送，没有事务 outbox——事务回滚可能误发、提交后崩溃会漏发，用户收到「已入库」但发不出通知 / Webhook | 技术（v1 补强 + v1.1 补强） | **已拆分（2026-12-23）**：**M2-9 / M2-10 / M2-11 / M2-12（v1 补强）**：`kb_job` 增 `stream_entry_id`（XADD 成功后回写）；`kb_requeue_stuck` 定时任务（每 60s + 启动时）扫描 `status=0 AND stream_entry_id IS NULL AND next_attempt_at IS NULL AND updated_at < NOW()-120s` 的 `kb_job`，重新 `XADD` 并回写 `stream_entry_id`（只扫未入过队的行，不误扫排队中 / 延迟重试）；`XADD` 失败由调用方把业务对象置 failed 并返回 500；`enqueue_due_delayed` 在 XADD 成功后再重置 `next_attempt_at` / 更新 `stream_entry_id`。**V11-M-12 / V11-J-06 / J-07 / J-08 补强**：新增 `event_outbox`（id、event_id、org_id、kind、payload(JSON)、status、attempts、next_attempt_at、created_at），业务事务内与业务行同事务写入；relay（定时 / 事件总线消费）按 `event_id` 至少一次投递到 Webhook / 邮件 / 通知，消费者幂等；测试：事务回滚不产生事件、提交后 relay 前 kill 重启仍投递一次、重复投递按 `event_id` 去重 |
| 5 | **容器日志没有轮转与大小上限**：`M4-3` 的 compose 没有为 `server` / `worker` / `nginx` / `mysql` / `redis` / `qdrant` 配置 `logging` 选项，docker json-file 日志无限增长；nginx access / error log 写容器内或挂载卷，长期运行或公网扫量会把磁盘写满，连带 MySQL / 上传目录不可写 | 技术（v1 补强） | **M4-3（v1 补强）**：compose 为所有服务配置 `logging: { driver: json-file, options: { max-size: "100m", max-file: "5" } }`（基础设施按需调整），nginx 日志挂载卷并配置 logrotate（或直接沿用容器日志轮转）；文档写明总日志上限估算与清理命令；健康告警沿用磁盘水位；验收 `docker compose config` 中每个服务都有 logging 上限、`/var/lib/docker/containers` 不再无限增长（模拟写入超限自动轮转） |
| 6 | **数据库连接池 / 死锁 / 语句超时策略未约定**：`[db]` 只有 DSN 与只读 DSN，没有连接池上限、获取超时、单语句超时；并发场景（删除文档 vs 重建、配额预占、usage flush）可能触发 MySQL 1213 死锁 / 1205 锁等待超时直接 500，连接池耗尽时请求无限等待 | 技术（v1 补强 + v1.1 补强） | **M1-1 / M2-12（v1 补强）**：`[db]` 增 `max_connections`、`min_connections`、`acquire_timeout_ms`、`query_timeout_ms`（默认值写入示例配置）；统一封装 `with_deadlock_retry`（仅对 MySQL 1213 / 1205 做 ≤2 次带抖动的重试，事务必须可重入）；慢查询阈值与文档；**V11-I-05 补强**：usage flush / 配额预占使用有限重试，池耗尽返回 503 `common.dependency_unavailable` 而非挂起；测试模拟死锁第二次成功、池耗尽 503、连接归还无泄漏 |
| 7 | **原文件下载 / 在线预览不支持 Range 请求**：`V11-C-04` 的 `GET /documents/{id}/original` 与 `V2-C-08` 在线预览都是整文件流式返回；大 PDF（数百 MB）在移动端浏览器预览 / 断点续传下载会失败或耗时极长，PDF 查看器的 `#page=N` 定位也可能因无法按需读取而失效 | 技术（v1.1 补强） | V11-C-04 / V2-C-08 补：下载与预览响应支持 HTTP `Range: bytes=a-b`（单区间即可）→ `206 Partial Content` + `Content-Range` + `Accept-Ranges: bytes`，非法 / 越界返回 `416`；对象存储驱动暴露 `read_range(range)`（local 用 seek / read，S3 / oss 用 `GetObject` range），鉴权 / 归属校验在读取前完成；`HEAD` 返回 `Content-Length` / `Accept-Ranges`；测试 206 片段拼接与整文件一致、越界 416、无 Range 行为不变 |
| 8 | **URL 路径中的外发 token 仍会进 nginx 访问日志**：`V11-N-01` 的 `map` 只重写 `/api/public/shares/<token>`，但公开分享页路由 `/share/{token}`（`V11-F-09`）以及邮件确认页 `/verify`、`/reset`、`/join` 等带 token 的路径 / 查询没有脱敏；nginx 访问日志落盘或进日志系统后，拿到日志即可冒用有效分享 / 重置链接 | 安全（v1.1 补强） | V11-N-01 / M4-3 补：`map` 同时覆盖 `^/share/[^/?]+` → `/share/***`、`^/(verify|reset|join)(/|\?|$)` → `/$1/***`；`log_format` 统一不记录 query string 中的 `token` / `api_key` / `code` / `invite`（或整段 query 走白名单）；确认页优先用 URL fragment（`#token=…`，不发送到服务端）或 POST 提交，服务端不把 token 写日志 / 指标标签；测试请求 `/share/<token>`、`/verify?token=…` 后访问日志不含明文 token |
| 9 | **公开分享页只有 `frame-ancestors`，没有完整 CSP**：`V11-F-09` 为 `/share/` 只设置了 `Content-Security-Policy: frame-ancestors <允许域名>`，未限制 `script-src` / `connect-src` / `base-uri` / `form-action`；公开页承载匿名用户输入与模型输出渲染，一旦出现 XSS 或第三方脚本注入，token 与对话内容可被外发 | 安全（v1.1 补强） | V11-F-09 / V11-N-04 补：`/share/` 响应完整 CSP：`default-src 'self'; script-src 'self' 'nonce-<随机>'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors <允许域名>`（内联脚本改 nonce 或外置并加 SRI）；公开页 JS 不读取 URL query 中的敏感参数之外的内容；测试响应头含完整 CSP、页面无内联脚本违规；与 V11-F-08 / F-09 的 Markdown 清洗用例一起跑 |
| 10 | **Qdrant 在分布式 / k8s 下默认无鉴权**：单机 compose 把 Qdrant 端口绑 `127.0.0.1` 可接受，但 `M4-4` 分布式样例与 `V11-M-07` k8s 清单把 Qdrant 暴露给跨主机网络时没有启用 API Key / TLS；任何能访问 `6333` 的节点都可读删全部租户向量，文档只写了组件间 TLS 原则未给出 Qdrant 配置项 | 安全（v1 补强 + v1.1 补强） | **M4-4（v1 补强）**：分布式 compose 的 `qdrant` 启用 `QDRANT__SERVICE__API_KEY=${QDRANT_API_KEY}`（compose-up 生成随机值并写入渲染后的 `app.conf` `[qdrant] api_key`），`ai_index::QdrantIndex` 请求带 `api-key` 头；**V11-M-07 / V11-M-04 补强**：k8s Secret 注入同一 key、Service 仅集群内可达、TLS / Ingress 隔离说明；测试：未带 key 访问 Qdrant 401 / 带 key 检索正常；文档写明单机与分布式差异 |

**2026-12-26 拆分结果**：#1 → `V11-J-02` / `V11-J-05` / `V11-J-06`（完整管理面补强）；#2 → `V11-I-01` / `V11-I-02`（成员级配额与限额）；#3 → `V11-F-05` / `V11-E-08` / `V11-C-04`（KB 级检索配置与提示词）；#4 → `M2-9` / `M2-10` / `M2-11` / `M2-12` / `V11-M-12` / `V11-J-06` / `V11-J-07` / `V11-J-08`；#5 → `M4-3`（compose 日志上限已在 v1.3.2 先行落地，全栈部署补 nginx 日志轮转）；#6 → `M4-11`（`[db] max_connections` 已先行落地，连接获取/语句超时与死锁重试进入 M4-11）；#7 → `V11-C-04` / `V2-C-08`（Range 请求）；#8 → `M4-3` / `V11-N-01`（nginx 访问日志脱敏已在 v1.3.2 先行修复，覆盖 share / verify / reset / join 与 query）；#9 → `V11-F-09` / `V11-N-04`（公开页完整 CSP）；#10 → `M4-4` / `V11-M-07` / `V11-M-04`（Qdrant API Key 与 TLS）。

**本轮不立项（可选方向）**：成员个人看板、知识库封面 / 图标、Webhook 更多事件类型、对话导出 PDF（前轮已列）、组织级 E2E 浏览器测试平台。

**计数（若全部拆分）**：本轮不新增任务——v1 45 / v1.1 126 / v2 66 均不变，合计 **237**；补强 10 条，落点：v1——M2-9、M4-3（2 处：日志轮转 / token 日志脱敏）、M1-1、M2-12、M4-4（+1 处）；v1.1——V11-J-02 / J-05 / J-06、V11-I-01 / I-02、V11-F-05 / E-08 / C-04、V11-M-12 / J-06 / J-07 / J-08、V11-N-01、V11-F-09 / N-04、V11-M-07 / M-04。

---

## 18. 第十五轮复核：防呆设计（2026-12-22 追加，已拆分）

换四个角度复查：**破坏性动作防误（影响预览 / 强确认 / 撤销）、配置与表单防错（交叉校验 / 重复提交 / 未保存保护 / 并发覆盖）、模型与暴露面防误（引用保护 / 安全默认值 / 一次性密钥 / 二次验证）、运维防呆（危险命令 dry-run / 部署覆盖保护 / 占位密钥拦截）**。本轮新增 4 项 v1.1 任务（**V11-K-07 / V11-L-13 / V11-M-19 / V11-N-07**）与 1 项 v2 任务（**V2-B-04**），其余为对既有 v1 / v1.1 任务的补强；**已全部拆分进任务清单**：v1.1 126 → **130**、v2 66 → **67**、合计 237 → **242**。

| # | 发现 | 类型 | 落地任务 |
|---|---|---|---|
| 1 | **破坏性操作缺统一「影响预览 + 强确认」**：`PUT /kbs/{id}/config` 改嵌入模型 / 分块配置会直接清旧向量并全库重建，`DELETE /kbs/{id}` 与文档 / 分块删除也无接口级确认；客户端只靠通用「确定吗」弹窗，误触成本高（重建消耗嵌入费用与时间，删库不可恢复） | 功能 + 技术（v1 补强；v1.1 补强） | **M2-10（v1 补强）**：`PUT /api/v1/app/kbs/{kb_id}/config` 若触发重建且请求未带 `confirm_reindex: true` → 409 `kb.reindex_confirm_required` + `data:{ready_docs,total_chunks,embedding_model_changed,chunk_config_changed}`（不修改 KB / 向量 / 文档 / 队列）；带 `confirm_reindex: true` 才执行；`DELETE /api/v1/app/kbs/{kb_id}` 请求体必须带 `confirm_name` 等于 KB 名称（否则 400 `kb.confirm_mismatch` 且不删除）；**M2-14 / M2-15 / M3-10 / M3-11（v1 补强）**：删除 KB / 文档 / 分块 / 会话 / 总结与重建索引弹确认框——显示目标名称与影响数量（文档 / 分块数）、危险按钮红色且默认焦点在取消、请求中禁用按钮；分块删除展示片段预览；**V11-C-03 / C-06 / C-08（v1.1 补强）**：批量删除展示数量与目标 KB、超过 10 条或全选需输入 KB 名确认；单文档 purge 输入标题确认，清空回收站 / KB purge 需输入 KB 名并提示不可恢复；恢复时同名冲突返回 409 并允许传新 `title` |
| 2 | **配置项缺少交叉校验与启动自检**：`chunk_config`（overlap 大于 target、min/max 颠倒）、`[rag]` / `[queue]` 参数（`reclaim_idle_ms` 小于心跳、权重全 0、`retry_backoff_secs` 格式错）与模型字段（`max_output > context_length`、embedding 无 dimension）都可写入或到运行期才出错；配置写错时启动报错含糊，运维排查成本高 | 技术（v1 补强 + v1.1 新增） | **M1-2（v1 补强）**：启动校验 `[queue] reclaim_idle_ms > heartbeat_secs*1000`、`retry_backoff_secs` 每项可解析且非负、`worker_concurrency ≥ 1`、`stream_trim_secs > 0`；`[rag] chunk_min_tokens ≤ chunk_target_tokens ≤ chunk_max_tokens`、`chunk_overlap_tokens < chunk_target_tokens`、`top_k ≥ 1`、`rrf_k > 0`、`vector_weight / sparse_weight ≥ 0` 且不同时为 0、`max_context_tokens / max_chunks_per_doc / max_doc_tokens / qdrant_timeout_ms / parse_timeout_secs > 0`；违规拒绝启动并在错误信息点名配置键；**M2-10（v1 补强）**：`chunk_config` 服务端校验（同规则 + `strategy` 枚举），非法 400 `kb.invalid_chunk_config` 且不落库；**M3-3（v1 补强）**：`model_name` trim 非空、embedding `dimension > 0`、`context_length > 0`（若填）、`max_output > 0` 且 ≤ `context_length`、`is_default=1` 必须 `enabled=1`；**V11-M-19（新增）**：`bee_admin config check [--check-deps]` 复用校验器输出脱敏配置与问题清单，`--check-deps` 检查 MySQL / Redis / Qdrant / 存储连通并检测高危开发开关；**V11-F-05 / E-08（v1.1 补强）**：提示词长度 / `temperature` / `max_tokens` / 检索参数范围在服务端与客户端校验 |
| 3 | **模型 / 供应商启停与维度变更缺引用保护**：目前只拦「删除被引用模型」；把被 KB 引用的 embedding 模型停用、把组织默认 chat 模型停用、删仍有模型的供应商、或直接改已建库模型的 `dimension`，都会让检索 / 问答运行期失败或与 Qdrant 向量错位 | 功能 + 技术（v1 补强） | **M3-3（v1 补强）**：`PUT /llm-models/{id}` 在 `enabled=0`、改 `kind` 或改 `dimension` 且被 `knowledge_base.embedding_model_id` / `org.default_chat_model_id` 引用时返回 409 `llm.model_in_use`（`data:{kb_count,org_count}`）；`dimension` 变更仅在无引用且旧 collection 无点时允许，否则提示新建模型；`DELETE /llm-providers/{id}` 其下仍有模型时返回 409 `llm.provider_in_use`（`data:{model_count}`）；**M3-10（v1 补强）**：模型列表展示引用数，停用 / 删除前列出受影响 KB / 组织并确认；**V11-H-05 / H-08 / K-04（v1.1 补强）**：维度回填前提示引用与重建影响、预设只预填不自动保存 / 启用 |
| 4 | **管理后台与组织高危操作缺少目标核对**：重置用户密码、禁用租户 / 用户、调配额、提升成员为 admin / owner 等按 id 直接执行；列表行点错时无目标名称二次确认，配额负数 / 非法状态无校验，密码重置没有要求确认目标用户名 | 功能 + 安全（v1 补强） | **M1-6（v1 补强）**：`PUT /api/v1/app-users/{id}/password` 必填 `confirm_username` 且等于目标用户名（否则 400，不重置）；密码走统一策略校验（8–1024）；`PUT /tenants/{id}/quota` 拒绝负数（`0` = 不限，文档写明）与超上限值；`status` 仅 0/1；**M1-5（v1 补强）**：创建邀请码 `role` 不允许 `owner`（400，仅 `admin` / `member`），角色授予以 owner 为限并写审计；**M1-7 / M3-10 / M3-11（v1 补强）**：管理后台与 Flutter 确认框显示目标名称 + id，重置密码需输入用户名并两次输入新密码、提示旧会话失效；配额输入带单位与当前已用值，低于已用时二次确认；默认焦点在取消、请求中禁用提交；**V11-K-07（新增）**：管理后台统一防呆组件与测试 |
| 5 | **分块编辑 / 删除缺并发覆盖保护与内容校验**：两个管理员同时编辑同一分块时后保存者静默覆盖前者；空内容 / 纯空白内容也能保存并触发重嵌入；内容未变也重新入队；删除最后一块或整篇文档没有提示 | 技术（v1 补强） | **M2-13（v1 补强）**：`GET .../chunks` 返回每块 `content_hash`；`PUT /api/v1/app/chunks/{chunk_id}` 请求体增 `expected_content_hash`，与当前不一致 → 409 `chunk.version_conflict`（不写库、不入队）；内容 trim 后为空或超长 → 400；内容未变 → 200 no-op 不重新入队；**M2-15（v1 补强）**：编辑弹层携带 `expected_content_hash`，冲突提示「已被他人修改」并重载；保存按钮在未改动 / 空内容时禁用；删除分块确认展示片段摘要，删最后一块额外提示「该文档将不再可被检索」；**M2-14（v1 补强）**：删除文档确认展示标题与分块数，重试仅对 failed 显示，重建索引入口展示影响文档数 |
| 6 | **客户端缺防重复提交、未保存保护与上传预检**：提交按钮连点会重复创建文档 / 消息（v1 尚无幂等键）；有未保存内容时切换组织 / 返回会直接丢失；选择不支持的类型或超大文件时先完整上传再被服务端拒绝；流式回答中可再次发送消息、切换会话或误触返回 | 功能 + 技术（v1 补强 + v1.1 新增） | **M1-7（v1 补强）**：注册两次密码输入 + 一致性校验、用户名去空白、密码显隐与 Caps Lock 提示、请求中禁用按钮、字段级错误；**M2-14（v1 补强）**：上传前客户端预检扩展名白名单 / 文件大小上限 / 空文件并就地提示（服务端仍为权威）；上传 / 提交中禁用重复提交；离开上传或未保存表单需确认，取消保留断点续传状态；**M3-11（v1 补强）**：流式回答中禁用发送（需先停止）、切换会话 / 组织 / 返回前确认、按会话保留输入草稿、组织切换清空路由栈与缓存状态、设置表单脏检查与保存中禁用；**M3-10（v1 补强）**：管理后台表单未保存离开提示与提交中禁用；**V11-L-13（新增）**：Flutter 统一防呆交互与草稿保护组件（危险确认、防重复提交、未保存守卫、草稿持久化、字段错误定位、403 二次验证弹窗、组织切换重置）与 widget 测试；**V11-K-07（新增）**：管理后台同类组件与测试 |
| 7 | **批量 / 导入 / 回收站操作缺 dry-run 与二次确认**：批量导入直接写入、批量删除 / 移动一次作用于数百文档、清空回收站 / 彻底删除不可撤销；操作前看不到将影响多少行 / 文档，失败后才看报告 | 功能（v1.1 补强） | **V11-C-01（v1.1 补强）**：导入支持 `dry_run=true` 预检（返回总数 / 合法 / 非法 / 重复 + 样例错误，不落库），客户端先预览再确认提交；重复处理策略显式选择（跳过 / 报错）；**V11-C-03（v1.1 补强）**：批量删除 / 移动前展示动作 + 数量 + 目标 KB，删除 > 10 条或全选需输入 KB 名称确认；**V11-C-06 / C-08（v1.1 补强）**：单文档 purge 输入标题确认，清空回收站 / KB purge 输入 KB 名并提示不可恢复；恢复同名冲突返回 409 可传新 `title` |
| 8 | **公开分享、API Key、Webhook、外部知识源创建缺安全默认值与一次性密钥保护**：分享默认永不过期且创建时不展示暴露范围；API Key 省略 scope 易给全量权限、明文只弹一次却无「已保存」防误关；Webhook / 外部源创建即启用，未验证连通性就接流量；密钥在列表 / 表单可能长期可见 | 安全 + 功能（v1.1 补强） | **V11-F-08（v1.1 补强）**：`expires_in_hours` 缺省 168（7 天），永久分享需显式 `never_expires=true` 并确认；创建弹窗列出将公开的 KB 名称与「任何拿到链接的人可访问」提示；撤销确认；**V11-J-02（v1.1 补强）**：`scopes` 必填非空（无隐式全量），默认建议最小 `read`；申请 `write` 需二次确认；明文仅创建时展示一次，弹窗勾选「已保存」才可关闭；撤销确认；**V11-J-06（v1.1 补强）**：新建 webhook 默认 `enabled=0`，须 `/test` 成功后才能启用；密钥仅创建 / 轮换时展示一次；**V11-J-05（v1.1 补强）**：外部知识源默认禁用，`/test` 成功后才能启用，`auth_token` 只写不回显；**V11-L-04 / L-06 / K-02（v1.1 补强）**：一次性密钥弹窗、掩码展示、撤销 / 轮换确认；**V11-N-07（新增）**：上述敏感操作统一要求 step-up 二次验证 |
| 9 | **敏感操作缺服务端二次验证（step-up / sudo mode）**：仅靠客户端弹窗与当前 JWT，设备被借用或 token 泄露时仍可直接解散组织、删除账号、创建 / 撤销 API Key、轮换 Webhook 密钥、管理后台重置密码或删除模型；密码只用于登录，没有「最近已重新认证」概念 | 安全（v1.1 新增） | **V11-N-07（新增）**：`POST /api/v1/app/me/reauth {password}` 与 `POST /api/v1/auth/reauth {password}` 校验密码（复用登录限流 / 锁定）后签发短期 `sudo_token`（Redis `{prefix}sudo:{scope}:{user_id}` 存哈希，TTL 15 分钟）；受保护操作带 `X-Sudo-Token`：组织解散 / 转让、账号注销、API Key 创建（含 write）/ 撤销、永久分享创建 / 撤销、Webhook 密钥轮换、KB 改嵌入模型 / 删除 / 批量删除 / purge、管理后台重置用户密码 / 禁用租户 / 删除或停用被引用模型；缺失 / 过期返回 403 `auth.reauth_required`；Flutter / 管理后台遇到 403 弹密码框重试一次；**V11-A-04 / B-04 / B-05 / C-03 / C-08 / F-08 / J-02 / J-06、M1-6 联动** |
| 10 | **部署与运维危险命令缺防误护栏**：`compose-up.sh` 重跑会重新生成 `.env` / 渲染 conf（可能覆盖已有密钥并导致数据不可解密）；`reconcile --fix`、`reencrypt`、破坏性迁移等命令可无提示直接写入；升级前忘记备份；占位 / 测试密钥配置可被直接带上线 | 技术 + 安全（v1 补强 + v1.1 补强） | **M4-3 / M4-4（v1 补强）**：`compose-up.sh` 发现已有 `.env` / 渲染 conf 时复用并提示，不重新生成；仅显式 `--force-reinit` 才轮换密钥（先备份旧文件）；启动前校验渲染配置不含 `change-me` / `test-` 等占位密钥；初始管理员密码写入 0600 文件并只打印一次；`--reset` 类清数据操作需输入确认词；**M4-5（v1 补强）**：`docs/deploy.md` 增加「防误操作清单」；**M4-7（v1 补强）**：发布清单增加占位密钥扫描与防呆回归；**V11-M-19（新增）**：配置自检命令与高危开关启动告警；**V11-M-09 / M-18 / N-03（v1.1 补强）**：破坏性迁移需预检备份清单并显式 `--allow-destructive`；`reconcile` 默认只读报告、`--fix` 需 `--yes`；`reencrypt` 先 `--dry-run` 再 `--yes`；定时任务默认只出报告不自动修复 |

**本轮不立项（可选方向）**：全站操作撤销 / 时间旅行（操作历史回放）、云端表单草稿同步、按角色自定义确认规则、防呆埋点分析平台。

---

## 19. 一致性缺口修复（2026-12-23）

针对「服务 / 接口中断回滚与数据一致性」复查后补齐 v1 缺口（不新增任务、不改计数）：

| # | 缺口 | 落地 |
|---|---|---|
| 1 | 上传 / 提交中断留下孤儿对象（QA / 笔记 raw、URL parsed、文件上传完成未登记、对象已写但 DB 失败） | M2-6 / M4-4 `ObjectStore::list_prefix`（LocalStore 遍历 / S3 ListObjectsV2）；M2-10 / M2-11 请求内失败补偿（无引用才删）；M2-12 worker 每小时 `sweep_orphans`（`raw/`、`parsed/`、`kb/` 超 24h 且无引用，每轮 ≤200） |
| 2 | 用量记账 `usage_log` + `usage_daily` 非原子，可能少计 / 半写 | M2-8 建表并定义 `ai_store::usage::record_usage` 单事务；M3-6 admin 与 M2-12 worker 嵌入记账复用；M3-7 消息终态与 `record_usage` 同事务 |
| 3 | 服务进程硬杀导致 SSE assistant 消息不落库、会话锁等待 | M3-7 流开始即插 `status='streaming'` 占位行 + 2s checkpoint；`chat:lock` 改 60s TTL + 15s 心跳；admin 定时任务每 60s 把超 5 分钟的 `streaming` 行收敛为 `error`（保留 partial、不计用量） |
| 4 | 写接口重试重复（Idempotency-Key） | 维持 v1.1 V11-M-14（v1 由文档内容 MD5 去重、会话锁、客户端防重复提交覆盖；记录为 v1 已知限制） |
| 5 | 跨存储（MySQL / Qdrant / 对象存储）非原子 | 维持 v1 最终一致 + 补偿清理；Qdrant 为派生数据，v1 由 M4-5 全量重建流程恢复；完整对账工具维持 v1.1 V11-M-18 |

**计数（已落地）**：v1 范围不变（45 项；补强落在 M1-2 / M1-5 / M1-6 / M1-7 / M2-10 / M2-13 / M2-14 / M2-15 / M3-3 / M3-10 / M3-11 / M4-3 / M4-4 / M4-5 / M4-7 共 15 处）；v1.1 新增 4 项（V11-K-07 / L-13 / M-19 / N-07）→ 126 → **130**，补强 22 处（V11-A-04 / B-04 / B-05 / C-01 / C-03 / C-06 / C-08 / E-08 / F-05 / F-08 / H-05 / H-08 / J-02 / J-05 / J-06 / K-02 / K-04 / L-04 / L-06 / M-09 / M-18 / N-03）；v2 新增 1 项（V2-B-04）→ 66 → **67**；合计 237 → **242**。

---

## 20. 2026-12-26/27 复盘补充（v1.3.2 交付后，五批共 19 项）

按架构 / 技术总监 / 项目经理 / 运营四个视角复盘当前 v1.3.2 交付状态。计划状态漂移与版本口径问题已直接修复（M1 / M2 / M3-1～M3-3 勾选完成；M4-7 发布版本统一为 v1.4.0；M4-8 前端命令统一 pnpm；M4 已提前交付部分写入基线说明）；同时 §17 遗留 9 条已全部分配到既有任务（见 §17 拆分结果）。以下五批共 19 条新增任务已全部拆分；同期已修复工程基线（rustfmt / clippy 全绿）并先行创建 `.github/workflows/ci.yml`，定量阈值写入 M4-6 / M4-10 / M4-11 / V11-M-21：

| # | 发现 | 类型 | 落地任务 |
|---|---|---|---|
| 1 | **RAG 质量没有可重复评测基线**：检索召回、引用准确率、拒答率、延迟与单次成本无法回归，升级模型 / 调参后只能靠人工抽查；v1 验收「使用 AI 得到知识」缺少可量化门槛 | 功能 + 技术（v1 补强） | **M4-10** RAG 质量评测与回归基线：评测集 JSONL、Recall@k / MRR / 引用命中率 / 引用准确率 / 拒答率 / 延迟 / token 成本报告、阈值失败非零退出、mock 模式进 CI、`docs/rag-eval.md` |
| 2 | **依赖锁文件不入库带来可复现构建与供应链风险**：v1.1.1 选择不跟踪 `Cargo.lock` / `app/pubspec.lock`，同一 commit 不同时间构建可能解析到不同依赖版本，漏洞扫描与 SBOM 也难稳定复现 | 技术（v1.1 新增） | **V11-M-20** 可复现构建与依赖锁文件治理：重新评估并二选一（入库锁文件 / CI 生成并归档锁文件）、固定工具链、`cargo build --locked` 与 `pnpm install --frozen-lockfile`、SBOM 与两次构建对比校验 |
| 3 | **备份有任务与校验，但缺自动化恢复演练与 SLO / RTO / RPO 手册**：备份是否真能恢复、恢复需要多久没有固定验证，故障时缺少分级、告警阈值与操作步骤 | 技术（v1.1 新增） | **V11-M-21** 备份恢复演练自动化与 SLO/RTO/RPO 运行手册：隔离环境恢复 dump + binlog + uploads + Qdrant 重建 + 冒烟脚本、演练报告与非零退出、季度演练、告警联动、SLO / RTO / RPO 文档 |
| 4 | **缺少开箱演示数据与新手引导**：新用户 / 交付演示需要手工配模型、建库、造文档；无真实模型 key 时虽有 Mock Provider 任务（V11-M-11）但缺一键演示内容与引导 | 功能（v1.1 新增） | **V11-M-22** 示例知识库与新手引导演示数据：幂等 seed 演示账号 / 组织 / KB / 示例文档、`--reset` 确认、与 Mock Provider 联动完成入库 → 检索 → 问答 → 总结、首次使用引导与快速开始文档 |
| 5 | **关停开关只有配置文件入口，运营缺少状态视图与审计**：`[features]` 生效值、配置来源、`registration_mode`、`worker_enabled`、依赖健康、备份校验结果分散在配置 / 日志 / `/ready` / `/metrics`，值班排障需逐处确认 | 功能 + 技术（v1.1 新增） | **V11-K-08** 关停开关与运维状态运营页：只读 `GET /api/v1/ops/status` + 后台页面，展示开关生效值 / 来源 / 依赖健康 / 备份校验 / 队列摘要 / 重启提示，敏感值掩码、读取审计、权限码与菜单 |
| 6 | **缺少 LLM 成本、延迟与错误率运营看板**：`usage_daily` 与基础指标已有但没汇成运营视图，无法按组织 / 模型发现费用异常、慢请求或上游错误率升高 | 功能（v1.1 新增，V2-K-01 先行子集） | **V11-I-07** LLM 成本、延迟与错误率看板：按 org / model / kind 聚合 token、费用估算、p50/p95 延迟、上游错误率、配额使用；管理后台可视化与 CSV 导出，仅聚合数据、不含正文与密钥 |
| 7 | **隐私政策、服务条款与数据处理清单未纳入交付物**：项目已有邮箱 / 聊天 / 文档 / 日志 / 备份 / 第三方模型上游处理等数据流，但对外发布前缺少隐私说明、数据保留 / 删除 / 导出口径与合规检查清单 | 合规（v1.1 新增） | **V11-N-08** 隐私政策、服务条款与数据处理清单：`PRIVACY.md` / `TERMS.md` / `docs/data-processing.md`，覆盖数据类别、用途、保留期与现有清理任务映射、导出删除、第三方处理、公开分享提示、自托管 / 云服务模板与上线检查清单 |
| 8 | **数据库连接池 / 获取超时 / 语句超时 / 死锁重试未成体系**：`Pool::connect` 仅能设池上限，获取连接超时硬编码 30s，缺少语句超时、死锁（1213/1205）重试与池耗尽统一 503 错误映射，并发删除 / 重建 / 配额预占可能直接 500 或长时间等待 | 技术（v1 补强） | **M4-11** 数据库连接池、查询超时与死锁重试：`[db] max_connections`（已先行落地）/ `acquire_timeout_ms` / `query_timeout_ms` / `deadlock_retry`；`with_deadlock_retry` 仅对幂等事务最多 2 次退避重试；池耗尽 / 超时返回 503 `common.dependency_unavailable` 且不泄露连接信息；连接池可观测与并发回归 |
| 9 | **产品事件埋点与激活漏斗缺失**：只有 LLM 用量记录，没有注册 → 建库 → 首次入库 → 检索测试 → 问答 → 反馈的产品行为漏斗；无法衡量激活、留存与功能优先级 | 功能（v1.1 新增） | **V11-K-09** 产品事件埋点与激活漏斗：服务端写入关键事件与日聚合（只记 ID / 枚举 / 计数，不记正文与密钥）、`GET /api/v1/analytics/funnel`、管理后台产品分析页与 CSV 导出、保留清理、组织可关闭采集 |
| 10 | **公开分享 / 对外 API 缺内容安全与滥用处置基础闭环**：限流与验证码之外缺少举报、封禁、审核 hook 与公开页隐私提示 / 举报入口，公开分享和 Open API 上线后难以止损 | 功能 + 安全（v1.1 新增） | **V11-N-09** 公开分享与对外 API 内容安全 / 滥用处置（基础版）：匿名举报、分享 / IP / API Key 封禁与解封、管理后台滥用处置列表与审计、可选审核 hook、公开输出清洗、分享页隐私提示与举报入口，衔接 V2-N-05 |
| 11 | **缺少端到端 E2E 回归**：只有单测与接口集成测试，管理后台页面与 Flutter 主链（注册 → 建库 → 入库 → 检索 → 问答）没有真实页面回归，无法在发布前发现前端 / 路由 / 集成问题 | 技术（v1 补强） | **M4-12** 端到端（E2E）关键路径回归：管理后台 Playwright 主链 + Flutter integration_test 主链、mock provider、不访问外网、失败截图 / trace、接入 CI 与发布门禁 |
| 12 | **发布流程手工**：版本号、CHANGELOG、tag、镜像校验和与 GitHub Release 依赖人工操作，容易漏步骤或权限配置过宽 | 技术（v1 补强） | **M4-13** 发布自动化流水线：`scripts/release.sh` 干跑 / 校验 / CHANGELOG / tag / 校验和 / GitHub Release、`release.yml` 最小权限与固定 action、发布文档与回滚提示 |
| 13 | **对外 API 缺 SDK、示例与契约回归**：OpenAPI 文档存在但集成方缺少 SDK / 示例，路由变更与规格漂移也没有自动检测 | 功能（v1.1 新增） | **V11-J-12** OpenAPI SDK、示例代码与契约回归：导出 OpenAPI、TS/JS 最小 SDK、curl/Postman 示例、CI 契约比对与弃用标记、文档站接入示例 |
| 14 | **缺公开状态页、事故响应与支持入口**：事故 / 维护只能靠内部 runbook，用户无状态页与支持入口 | 功能 + 运营（v1.1 新增） | **V11-M-23** 公开状态页、事故响应与支持入口：公开 `/status`、脱敏依赖健康、维护 / 事故记录、后台公告与审计、支持入口配置、事故 runbook 与通告模板 |
| 15 | **功能开关只能改配置重启**：紧急止血需改文件并重启 server，V11-K-08 只读页不能满足运行时止损 | 功能 + 技术（v1.1 新增） | **V11-K-10** 运行时功能开关动态覆盖（审计 + 过期）：白名单开关、`feature_override` 表、≤5s 多副本生效、TTL ≤7 天、sudo + 审计、Redis / DB 异常安全回退配置值 |
| 16 | **企业安全需求需提前评估**：SSO / MFA / 审计外送都在 v2，企业采购可能卡安全问卷 | 功能 + 安全（v1.1 新增，按客户触发） | **V11-A-08** 最小企业安全包：企业组织 OIDC SSO（PKCE / JWKS / claim 映射）、强制成员 TOTP MFA、审计 Syslog TLS / Webhook SIEM 外送；未触发时保留 v2 完整路线 |
| 17 | **v1.4.0 GA 前缺 Beta 试点与反馈闭环**：没有真实设计伙伴使用与分级反馈，无法验证可用性、留存和成本假设 | 运营 + 项目（v1 补强） | **M4-14** 小范围 Beta 试点与反馈闭环：5～10 个设计伙伴 onboarding、反馈分级与每周 triage、P0 24h 响应、指标/报告与 GA 建议、隐私与退出清理 |
| 18 | **文档/站点一致性靠人工同步**：任务计数、版本、search-index 与站点页面多次出现漂移；站点发布缺少自动化、校验与回滚 | 技术 + 运营（v1.1 新增） | **V11-M-24** 文档/站点一致性校验与站点发布流水线：校验脚本接入 CI（任务 ID / 计数 / JSON / 链接 / 版本）、从 dev `site/` 发布、dry-run、权限最小化、缓存刷新与回滚 |
| 19 | **缺公开支持渠道、帮助中心与 SLA 表单化**：用户没有统一排障 / FAQ / 支持入口，支持请求与 SLA 无法追踪 | 运营（v1.1 新增） | **V11-M-25** 公开支持渠道、帮助中心与 SLA 表单化：帮助中心（快速开始 / FAQ / 排障 / API 入口）、issue / 邮箱 / 反馈表单、工单状态与 SLA 分级、脱敏导出、状态页联动 |

**计数（已落地）**：第一批 v1 新增 1 项（M4-10）、v1.1 新增 6 项（V11-I-07 / K-08 / M-20 / M-21 / M-22 / N-08）；第二批 v1 新增 1 项（M4-11）、v1.1 新增 2 项（V11-K-09 / N-09）；第三批 v1 新增 2 项（M4-12 / M4-13）、v1.1 新增 4 项（V11-A-08 / J-12 / K-10 / M-23）；第四批 v1 新增 1 项（M4-14）；第五批 v1.1 新增 2 项（V11-M-24 / M-25）。最终 v1 45 → **50**、v1.1 130 → **144**、v2 67 不变；合计 242 → **261**。计划状态修复与 §17 既有任务补强不涉及新增任务计数（§17 #6 的 M4-11 已在第二批计数中）。
