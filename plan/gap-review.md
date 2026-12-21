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
| F2 | 知识库改配置 / 换嵌入模型无接口 | 设计要求「换嵌入模型或改分块配置必须重建索引」，计划只允许改名称/描述 | 新增 `PUT /api/app/kbs/{id}/config`（embedding_model_id / chunk_config）与明确的 `POST /kbs/{id}/reindex`；换模型时清旧 collection 该 KB 的点，所有 ready 文档版本 +1 重新入队 | M2-10 / M2-13 |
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
| S1 | **app 与 admin JWT 可能同密钥、无类型隔离** | 管理员令牌若 claim 形状可被 AppAuth 接受，存在跨身份冒用；反之亦然 | `[app_auth] jwt_secret` 独立必填（≥32 字符、非占位符，缺失或占位符拒绝启动）；app JWT claims 增加 `typ:"app"` 且 AppAuth 校验；测试：拿 admin 令牌访问 `/api/app/me` 必须 401 | M1-2 / M1-4 |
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

- [development-plan.md](development-plan.md)：配置段（`[app_auth] jwt_secret`、`[queue] worker_concurrency`、`[redis]` 密码 URL 说明）；契约新增 `PUT /api/app/kbs/{id}/config`、`PUT /api/v1/app-users/{id}/password`、`GET /api/v1/ready`；错误码新增 `llm.model_in_use`；新增 `app_login_log` 表；Qdrant payload index；队列 XAUTOCLAIM / 并发 / 锁约定；§6 缺口复核补充。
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
| 2 | **限流覆盖缺口与邀请码滥用面**：`M4-1` 的限流清单没有 `POST /api/app/orgs/join`（邀请码猜测无 IP / 用户限速）、`POST /api/app/orgs`（可无限建企业组织）、文档提交 / 删除 / 分块写、创建邀请码；`org_invite` 有 `used_count` / `max_uses` 但默认不限次，且未要求原子自增（并发可超用） | 安全（v1 补强） | **M4-1** 增加 `[app_auth] rate_join_per_min` / `rate_org_create_per_min` / `rate_write_per_min`（join 另按用户名 + IP 计失败次数，连续失败短时锁定）；**M1-5** 邀请码默认单次使用（`max_uses` 默认 1，邮箱邀请见 V11-B-03）、默认必带过期时间、`used_count` 用条件 `UPDATE … WHERE used_count < max_uses OR max_uses = 0` 原子自增，超用返回 `org.invite_invalid` |
| 3 | **解析资源边界不完整**：Office 有 zip 炸弹上限，但 PDF 没有页数上限、解析超时与内存边界（`pdf-extract` 处理异常或超大 PDF 可把 worker 卡住 / OOM）；compose 示例也没有给 server / worker 设内存与 CPU limit（OOM 会拖垮同机其它服务） | 技术 + 安全（v1 补强） | **M2-4**：PDF 页数上限（如 2000 页，超出 `ParseError::TooLarge` → 文档 `failed` + 可读原因），**M2-12**：整个解析步骤包一层超时（如 120s，可选 `[rag] parse_timeout_secs`），超时 `Fatal("解析超时")`；**M4-3 / M4-4** compose 示例为 server / worker / 中间件加 `deploy.resources.limits`（内存 / CPU）与 `restart: unless-stopped`，文档写明按机器规格调整 |
| 4 | **可解析格式仍偏窄**：仅 OOXML / PDF / MD / TXT / HTML / CSV；企业常见的 EPUB、RTF、ODT、邮件文件（.eml）无法入库（`V2-C-05` 邮箱入库最终也要用 EML 解析） | 功能（v1.1 新增） | **V11-D-08** 更多文档格式：EPUB（zip + XHTML）、RTF、ODT、EML（邮件头 + 正文 + 纯文本附件提取）；扩展名白名单与魔数同步；`.msg` 与 WPS 私有格式（.wps/.et/.dps）给可读提示（与 V11-D-04 联动）；测试加最小 fixtures |
| 5 | **推理模型（reasoning / thinking）未支持**：DeepSeek-R1 类 / o 系列的 `reasoning_content`（或 `reasoning`）增量会被网关丢弃，用户看不到思考过程，用量与展示口径也没定义；OpenAI 兼容端点同样不透传 | 功能 + 技术（v1.1 新增） | **V11-H-09** 推理模型支持：模型表增能力字段 `supports_reasoning`；`ai_llm` 流式解析并透传 `reasoning` 增量；聊天 SSE 增 `reasoning` 事件（`delta` 之前），`chat_message` 存 `reasoning_content`（可折叠展示，Flutter / 管理后台）；completion tokens 含推理 token（按上游 usage 记账）；OpenAI 兼容端点按 `reasoning_content` 原样透传；无能力模型行为不变 |
| 6 | **客户端版本检查与维护模式缺失**：App 发版后无法提示 / 强制升级，平台维护时没有统一开关（`V11-K-06` 只是公告横幅） | 功能（v1.1 新增） | **V11-L-11** 客户端版本检查与升级提示：免登录 `GET /api/app/meta` 返回 `{latest_version, min_version, update_url, notes, maintenance:{enabled,message}}`；Flutter 启动与前台恢复时检查，低于 `min_version` 显示强制升级页（不可跳过），否则可选升级提示；V11-K-06 补「维护模式」开关（开启后 `/api/app/*` 除 `/meta` 与管理员接口外返回 503 `app.maintenance`，Flutter 进维护页） |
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
| 2 | **平台无法关闭 / 收紧开放注册**：私域部署时任何人都能自助注册并创建个人组织（目前只有验证码、限流与管理员禁用，没有平台级注册开关或邮箱域限制） | 功能（v1.1 新增） | **V11-A-07** 注册控制：`[app_auth] registration_mode = open / invite_only / closed`（管理后台系统设置可改，存系统配置）；`invite_only` 仅允许携带有效邀请 / 邀请码的注册，`closed` 拒绝注册；可选 `email_domains_allow` / `email_domains_deny`（有邮箱时校验域名）；`GET /api/app/meta` 增 `registration:{mode, domains_hint}`，Flutter 注册页按模式隐藏 / 提示邀请制；管理后台与审计；测试三种模式与域名名单 |
| 3 | **删除知识库是「一键即毁」**：`DELETE /api/app/kbs/{kb_id}` 直接清理 KB、文档、分块与向量（`V11-C-06` 的回收站只保护文档，不保护知识库），误删无法恢复、删除前也看不到影响范围 | 功能（v1.1 新增） | **V11-C-08** 知识库删除保护与回收站：删除 KB 必须输入 KB 名称确认并先返回影响预览（文档数 / 分块数 / 占用字节）；`knowledge_base.deleted_at` 软删 30 天（列表 / 检索 / 提交均排除，`V11-C-06` 定时任务一并清理过期 KB 及其对象 / 向量）；`GET /api/app/kbs/trash`、`POST /api/app/kbs/{id}/restore`（重新入队重建索引）、`DELETE /api/app/kbs/{id}/purge`；管理后台与 Flutter 入口 |
| 4 | **移动端没有系统分享入口**：手机上看到网页 / 文档 / 一段文字，只能打开 App 再手动提交；无法从浏览器、文件管理器或聊天 App「分享到 ai-knowledge」 | 功能（v1.1 新增） | **V11-L-12** 移动端系统分享接入：Android `ACTION_SEND`（text / url / file）与 iOS Share Extension（App Group 共享容器 / 深链传参）→ 打开 App「快速提交」面板（选择组织 / 知识库，文件走 aetherupload 分片，URL / 文本走现有提交链路）；提交前可编辑标题与标签；分享入口复用 `POST /api/app/kbs/{kb_id}/documents` 与上传接口 |
| 5 | **检索强依赖 Qdrant，无降级**：Qdrant 故障或超时期间聊天、检索测试、总结全部失败（只读查询也连不上）；没有「回退到关键词检索并标注降级」的兜底 | 技术（v1.1 新增） | **V11-E-07** 检索降级与熔断：`QdrantIndex::search_*` 超时（1–2s）/ 连续失败 N 次触发熔断 30s；熔断或查询失败时聊天 / 检索测试回退到 MySQL 关键词检索（`kb_chunk` 的 jieba 关键词匹配 + 分块 `enabled` 过滤；启用 ES 时走 ES），响应 `degraded: true` 与 SSE `trace` 标注，UI 提示「已降级为关键词检索」；定时半开探测恢复；写路径不受影响；指标 `ak_retrieval_degraded_total`；测试：mock Qdrant 超时后检索仍有结果且标注降级，恢复后回到混合检索 |
| 6 | **URL 提交的文档不会更新**：网页内容改了，知识库仍是旧内容，只能删掉重交（`V2-C-03` 只覆盖重新上传，未覆盖 URL 自动刷新） | 功能（v2 补强） | V2-C-03 补：URL / 爬取来源文档可设刷新周期（`kb_document.refresh_interval`，最小 1 天）；定时任务重新抓取（复用 SSRF 防护链路），内容哈希变化 → 生成新版本并重建索引，失败按退避重试并通知上传者；支持批量暂停 / 立即刷新 |
| 7 | **新增的 zip 类格式缺解析安全边界**：`V11-D-08` 的 EPUB / ODT 也是 zip 容器，`RTF` 是控制字流式格式，未写明复用 Office 的 zip 炸弹上限、路径穿越与嵌入对象处理 | 安全（v1.1 补强） | V11-D-08 补：EPUB / ODT 复用 `ai_core::parse::office` 的 zip 解压上限（≤64MB / ≤500 条目）并拒绝含 `..` / 绝对路径的条目（只读内存、不落盘），不解析嵌入字体 / 脚本 / 对象；RTF 限制控制字嵌套深度（如 ≤ 64）且只提取正文；补异常 fixture（zip 炸弹、路径穿越、深层 RTF）测试 |
| 8 | **备份只落本机目录，无异地目标**：`V11-M-05` 的备份脚本产出在本机 / 挂载卷，整机故障时与数据库一起丢失；对象存储 / 异地桶未作为备份目标 | 技术（v1.1 补强） | V11-M-05 补：备份产物可选上传到 S3 兼容目标（oss 独立桶 / 云 S3，`rclone` / `aws s3 cp`，凭据走 env / `deploy/.env`，不落日志），与 V11-N-02 加密一致（先加密再上传）；保留策略按远端桶生命周期 / 轮换一致；恢复演练步骤支持从对象存储拉取最新备份 |
| 9 | **供应链只做扫描，没有 SBOM 与签名**：`V11-N-05` 有依赖 / 镜像扫描与许可清单，但镜像未签名、无 SBOM，发布产物无法校验来源与完整性 | 安全（v1.1 补强） | V11-N-05 补：CI 生成 SBOM（syft / CycloneDX，随 release 归档）；镜像 `cosign sign` 签名并发布校验和；发布检查 `cosign verify` 通过后才允许打 tag；文档写明验证命令 |
| 10 | **用量只有组织整体，没有成员维度**：`V11-I-02` 导出按日期 / 模型 / 用途，组织 owner 无法看「哪个成员用了多少」，成本分摊与异常个人用量排查困难 | 功能（v1.1 补强） | V11-I-02 补：`usage_log` 增/使用 `user_id` 聚合，`GET /api/app/usage?group_by=user`（owner / admin）返回成员用量与费用排行，CSV 导出支持成员维度列；V11-I-05 的 Redis 聚合键同步加 user_id 维度或由 usage_log 离线汇总（二选一，文档写明精度差异） |
| 11 | **全局搜索缺筛选与高亮**：`V11-C-07` 只有 `q + 分页`，不能按知识库 / 类型 / 时间筛选，结果无命中片段高亮 | 功能（v1.1 补强） | V11-C-07 补：查询参数增 `kb_id` / `doc_type`（file / url / qa / note）/ `from` / `to`，返回命中片段与高亮区间（复用 V11-E-02 的高亮工具）；Flutter / 管理后台搜索页筛选条；权限仍按 org + KB 可见性过滤 |
| 12 | **审计日志只在本库，无法外送 SIEM** | 安全（v2 补强） | V2-N-04 补：审计 / 登录 / 管理操作日志支持 Syslog（TCP / TLS，RFC 5424）或通用 Webhook 外送到 SIEM（字段映射文档、本地缓冲 + 失败重试、脱敏规则沿用 V11-N-01）；配置开关与连通性测试 |
| 13 | **移动端安全加固缺基线清单** | 安全（v2 补强） | V2-L-04 补：对齐 OWASP MASVS 基线——本地存储加密清单（secure storage / 缓存目录不落明文）、日志与崩溃上报脱敏、Release 混淆 / 签名校验、可选越狱 / root 环境提示（不强制退出）；出检查清单 |

**本轮不立项（可选方向）**：用户头像上传与个人主页、知识库封面 / 图标、按邮箱域名自动加入组织（与 V2-A-01 SSO / SCIM 一并评估）、站内同事分享对话框、文档内容自动翻译。

**计数（已落地）**：v1 范围不变（45 项；1 处 v1 补强落在 M2-9 / M2-12）；v1.1 新增 4 项（A、C、E、L 各 +1）→ 115 → **119**；v2 新增 0 项 → 65；合计 225 → **229**。补强 8 处（V2-C-03、V11-D-08、V11-M-05、V11-N-05、V11-I-02、V11-C-07、V2-N-04、V2-L-04）。
