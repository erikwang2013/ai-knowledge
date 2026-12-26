# ai-knowledge 开发任务总清单

> 由 [development-plan.md](development-plan.md) 拆解；v1 每个任务的完整步骤（Files / Interfaces / Step-by-step / Commit）在其里程碑计划文件里；v1.1 / v2 的模块化深拆（每个任务的实现要点与验收）见 [modules.md](modules.md)。
> 状态标记：`[ ]` 未开始 · `[x]` 完成。
> 进度基线（2026-12-26，v1.3.2）：M1（9/9）、M2（15/15）、M3-1～M3-3 已完成并勾选；M3-4～M3-12 与 M4 待开发；M4 部分能力已随 v1.3.0～v1.3.2 提前交付（含 compose 日志上限、nginx 访问日志脱敏、`[db] max_connections`），需按 M4 计划的基线说明收口。

## 执行前准备

- [ ] 本地有 MySQL 8.4（建 `bee_admin_test` 库）、Redis 7、Qdrant（可用 `deploy/docker-compose.yml` 起）
- [ ] 设置环境变量：`BEE_ADMIN_DB_DSN='mysql://…/bee_admin_test'`、`AK_TEST_REDIS_URL='redis://127.0.0.1:6379/15'`、`AK_TEST_QDRANT_URL='http://127.0.0.1:6333'`
- [ ] 已阅读：设计文档（`docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md`）、[feature-aggregation.md](feature-aggregation.md)、[development-plan.md](development-plan.md)

## M1 骨架与账号（[tasks-m1-foundation.md](tasks-m1-foundation.md)）

| # | 任务 | 依赖 | 交付 / 验收 | 状态 |
|---|---|---|---|---|
| M1-1 | 仓库初始化、Cargo workspace 与管理后台接入 | — | `cargo check --workspace` 通过（6 个成员）；`admin/` 改版本依赖 | [x] |
| M1-2 | 新增配置段与 AppState Redis 懒连接 | M1-1 | 配置单测通过；`[redis]/[qdrant]/[storage]/[queue]/[rag]/[app_auth]` 可解析；app JWT 独立密钥校验（缺失/弱/同 admin 拒绝启动）；Redis 惰性连接 | [x] |
| M1-3 | 平台账号与组织数据模型（`ai_store`） | M1-1 | `platform_schema_test`：5 表（含 `app_login_log`）存在 + 唯一键生效 | [x] |
| M1-4 | 平台用户注册 / 登录 / JWT（验证码 + Redis 限流） | M1-2, M1-3 | `platform_auth_test` 通过（含登录日志、app/admin 令牌隔离 401）；既有 `api_core_test` 不回归 | [x] |
| M1-5 | 组织、成员、邀请码与组织设置 | M1-4 | `platform_org_test` 通过（权限/邀请码/过期/最后 owner/跨组织 404）；邀请码默认单次 / 必带过期 / `used_count` 原子自增；加入失败计数与短时锁定 | [x] |
| M1-6 | 管理后台租户与平台用户 API + 菜单种子 | M1-4 | `api_platform_admin_test` 通过（含管理员重置密码）；权限码 `kb:tenant:*` / `kb:user:*` 入种子 | [x] |
| M1-7 | Flutter 工程初始化与登录 / 注册 / 组织切换壳 | M1-4 | `flutter analyze && flutter test` 通过 | [x] |
| M1-8 | 单机基础设施 compose（MySQL / Redis / Qdrant） | M1-1 | `docker compose up -d` 三个服务 healthy | [x] |
| M1-9 | M1 回归与平台负向测试 | M1-4, M1-5, M1-6 | `platform_isolation_test` + 既有 admin 测试全绿 | [x] |

## M2 知识提交与入库（[tasks-m2-ingest.md](tasks-m2-ingest.md)）

| # | 任务 | 依赖 | 交付 / 验收 | 状态 |
|---|---|---|---|---|
| M2-1 | `ai_core` Token 估算与分块器 | M1-1 | `chunk` 测试通过（结构/QA/表格/重叠/超长） | [x] |
| M2-2 | `ai_core` 解析入口 + Markdown/文本/HTML/CSV | M1-1 | `parse_text` 测试通过 | [x] |
| M2-3 | `ai_core` Office 解析（DOCX/PPTX/XLSX） | M2-2 | `parse_office` 测试通过（fixtures；含 zip 炸弹上限）；含 XML 安全（拒绝 DOCTYPE / 实体、嵌套与节点上限、XXE / billion laughs fixture） | [x] |
| M2-4 | `ai_core` PDF 解析（文本层 + NeedsOcr） | M2-2 | `parse_pdf` 测试通过（含扫描件 NeedsOcr）；PDF 页数上限（如 2000 页，超出 `ParseError::TooLarge` → failed + 可读原因） | [x] |
| M2-5 | `ai_core` 稀疏编码、RRF、RetrievalConfig | M2-1 | `sparse_fusion` 测试通过；M1-5 设置改为强类型校验 | [x] |
| M2-6 | `ai_index` 对象存储（local）与 Qdrant REST 适配 | M2-5 | `storage_test`（+ Qdrant 守卫测试）通过；payload 索引已建；`ObjectStore::list_prefix` 可用（供 M2-12 孤儿清扫） | [x] |
| M2-7 | `ai_llm` Embedding 调用（OpenAI 兼容，批量） | M1-1 | `embed_test`（mock）通过 | [x] |
| M2-8 | 知识数据模型与表（KB/文档/分块/解析缓存 + LLM 供应商/模型 + usage 表与共享记账 helper） | M1-3 | `platform_schema_test` 扩展通过；`usage_log` + `usage_daily` 同事务 helper | [x] |
| M2-9 | Redis Streams 队列、`ai_worker` 配置与 `kb_job` | M2-8 | `queue_test`（含 XAUTOCLAIM 回收）、`conf_test` 通过；`enqueue_job` 可用；锁 / 消息回收基于租约心跳（`reclaim_stale` 阈值大于续期间隔；拿不到锁的重复投递不 ACK；`running` 超时周期扫描）；重试退避（`next_attempt_at` / 延迟队列 5s/30s/120s 指数退避，reclaim 尊重退避窗口）；队列定期安全裁剪（仅裁过安全窗口且非 pending 条目）；`kb_job.stream_entry_id` + `kb_requeue_stuck` queued 补偿扫描（每 60s + 启动时，防「插 job 后 XADD 前崩溃」卡死；XADD 失败置 failed） | [x] |
| M2-10 | 知识库管理、文档记录与 QA / 笔记提交 API（含 `/api/v1/app/models`、KB config 变更） | M2-1, M2-6, M2-8, M2-9, M1-5 | `platform_kb_test` 通过（入队 + 重复拒绝 + 跨组织 404 + 配置变更触发全库重建）；删除文档 / KB 后无在途任务写回的孤儿块与向量（行删除或 `version+1` 令在途任务守卫失败）；删除文档 / KB 时按被删分块 `content_hash` 清理 Redis embedding 缓存；提交失败（DB / 入队）对象补偿（无引用才删）与入队失败文档置 failed 可重试 | [x] |
| M2-11 | 文件分片上传（aetherupload）与 URL 提交（SSRF 防护） | M2-10, M2-2, M2-6 | `platform_submit_test` 通过（成功/重定向/私网/重复/白名单）；登记中断补偿（无引用才删上传资源 / parse_cache / parsed 对象） | [x] |
| M2-12 | `ai_worker` 入库流水线 + 消费主循环 | M2-1…M2-9 | `pipeline_test` 通过（幂等、Reindex、NeedsOcr、Retry、缓存、并发锁、并发消费/reclaim）；版本守卫（`version` 未变且 `status IN (1,2)`；条件回写；只清理本次插入的 chunk）；60s 租约心跳（续锁 + 更新 `kb_job.updated_at`）；解析超时；删除中 / 旧版本 reindex / 换配置旧任务用例；失败 `Retry` 走退避延迟重投（不立即重打上游）；删除后 embedding 缓存键清理测试；任务级 panic 捕获（按重试 / 死信处理，worker 不退出）；每小时间隔 `sweep_orphans` 清理超 24h 无引用孤儿对象（raw/parsed/kb） | [x] |
| M2-13 | 分块管理 API 与检索测试 API | M2-10, M2-6, M2-7, M2-9 | `platform_retrieval_test` 通过 | [x] |
| M2-14 | Flutter 知识库、文档与提交知识（aetherupload 分片客户端） | M1-7, M2-10, M2-11 | `flutter analyze && flutter test` 通过 | [x] |
| M2-15 | Flutter 文档详情（分块管理）与检索测试页 | M2-13, M2-14 | `flutter analyze && flutter test` 通过 | [x] |

## M3 问答与总结（[tasks-m3-qa-summary.md](tasks-m3-qa-summary.md)）

| # | 任务 | 依赖 | 交付 / 验收 | 状态 |
|---|---|---|---|---|
| M3-1 | `ai_llm` Chat 流式（OpenAI 兼容 + Anthropic）、Rerank、连通性 | M2-7 | `chat_stream_test` 通过；含 `embedding_probe` 维度探测 | [x] |
| M3-2 | `ai_llm` 限流（信号量 + Redis 令牌桶）、重试退避、超时 | M3-1 | `retry_limit_test` 通过 | [x] |
| M3-3 | 管理后台模型供应商与模型管理 API + 菜单 | M2-8, M3-1, M1-6 | `api_platform_model_test` 通过（掩码/默认模型/连通测试/维度返回/`llm.model_in_use`） | [x] |
| M3-4 | `ai_core` 上下文组装、引用与提示词 | M2-1, M2-5 | `context_prompt` 测试通过（含 `build_rewrite_input`） | [ ] |
| M3-5 | 检索扩展：多 KB 分组、改写（含历史）、rerank | M2-13, M3-1, M3-4 | `platform_retrieval_advanced_test` 通过；旧检索测试不回归 | [ ] |
| M3-6 | 用量、配额与用量统计 API | M2-8, M1-6 | `platform_usage_test` 通过；`usage_log` + `usage_daily` 同事务 | [ ] |
| M3-7 | 聊天会话与 SSE 问答 API | M3-4, M3-5, M3-6, M1-5 | `platform_chat_test` 通过（多轮上下文/无命中/配额/断流/提前结束/分页/心跳/usage 估算兜底）；`done` 事件带 `finish_reason`（=length 标注截断）并落库；会话级 Redis 锁（并发 409 `chat.session_busy`、seq 排序）；上下文总额守卫（按 `context_length` 裁剪或 400 `llm.context_too_long`）；assistant `streaming` 占位 + 2s checkpoint + 硬中断收敛为 `error`（锁 60s TTL 心跳续期）；消息终态与 `record_usage` 同事务 | [ ] |
| M3-8 | 总结（同步 SSE / 异步 map-reduce / 记录与重试） | M3-7, M2-12, M3-6 | `platform_summary_test` 通过；总结 map-reduce 同样续期 `lock:summary` 与 `kb_job.updated_at` 心跳（M2-9 租约机制） | [ ] |
| M3-9 | 管理后台知识库 / 文档 / 任务 / 仪表盘 API | M2-13, M2-9, M3-6, M3-8, M1-6 | `api_platform_kb_test` 通过 | [ ] |
| M3-10 | React 管理后台页面（租户/用户/知识库/模型/任务/用量/仪表盘） | M3-3, M3-6, M3-9, M1-6 | `pnpm install --frozen-lockfile && pnpm build` 通过 | [ ] |
| M3-11 | Flutter 聊天、引用、总结、组织设置与用量 | M3-7, M3-8, M1-7 | `flutter analyze && flutter test` 通过 | [ ] |
| M3-12 | M3 回归：跨租户矩阵、配额、上游失败与取消 | M3-7, M3-8, M3-10, M3-11 | `platform_m3_regression_test` + 全量测试通过 | [ ] |

## M4 上线打磨（[tasks-m4-release.md](tasks-m4-release.md)）

| # | 任务 | 依赖 | 交付 / 验收 | 状态 |
|---|---|---|---|---|
| M4-1 | 安全收尾与全接口限流（含输入长度上限、DNS 重绑定防护） | M3-12 | `platform_security_test` + 既有安全测试通过；补 `/orgs/join`、`/orgs` 创建、文档 / 分块写接口限流与加入失败锁定；统一 `Cache-Control: no-store` 响应头；axum `DefaultBodyLimit` 2MB + 分页 `size` ≤100 / `sort` 白名单 | [ ] |
| M4-2 | 可观测：指标、关键日志与 `/api/v1/ready` 就绪探针 | M3-7, M3-6 | `platform_metrics_test` 通过（含 ready 正常/依赖失败 503）；`X-Request-Id` 全链路（响应头 / 日志 / worker / 错误信封）；全局 panic 捕获返回 500 信封 `common.internal` + request_id | [ ] |
| M4-3 | Dockerfile 与单机全栈 compose（server + worker + nginx，Redis 密码 / 安全头 / 端口收敛） | M1-8, M2-12, M3-9, M3-10, M3-8 | `compose-up.sh` 起全套；health / ready / 注册 / 后台可访问；安全头与 Redis 认证生效；compose 资源 limits（内存 / CPU）与 restart 策略；全部服务 logging 上限（已先行落地 compose）与 nginx `log_format` 脱敏分享 / 验证 / 重置 / 邀请 token 与 query（已先行更新模板）/ Authorization；镜像非 root 用户 uid 10001；server / worker 只读 rootfs（tmpfs /tmp）、`cap_drop: ALL`、`no-new-privileges`；nginx 边缘加固（`server_tokens off`、limit_req / limit_conn、客户端超时、TRACE 405、按 location 包体 50m / 2m） | [ ] |
| M4-4 | 分布式 compose 样例、S3 对象存储（自研 oss）与 env 覆盖 | M4-3, M2-6 | 配置覆盖单测 + `compose config` 通过；oss 镜像构建 / AK 与桶初始化 / S3Store 测试通过（含 `list_prefix` ListObjectsV2）；分布式 compose 副本与组件同样配置资源 limits / restart 策略；Qdrant 启用 API Key 鉴权（`api-key` 头，无 key 401） | [ ] |
| M4-5 | apidoc 注解补全与部署 / 使用文档（含备份恢复 / 迁移 / encrypt_key / 安全部署 / NTP 与组件间 TLS） | M4-3 | `api_apidoc_test` 通过；`docs/deploy.md`、`docs/usage.md`、README 更新；`docs/deploy.md` 含容器加固（非 root / 只读 rootfs / k8s securityContext）与账号注销数据清理口径；`/apidoc` 访问控制（管理员登录或生产关闭） | [ ] |
| M4-6 | 压测脚本与基线 | M4-3 | 脚本可执行，`docs/loadtest.md` 写入实测基线；health p95 ≤ 100ms、retrieve-test p95 ≤ 800ms @20 并发且错误率 < 1%、SSE 10 并发无 5xx | [ ] |
| M4-8 | CI 流水线（rust fmt/clippy/test/audit + web + flutter + docker） | M4-1…M4-6 | `.github/workflows/ci.yml` YAML 校验通过；fmt/clippy 基线已清零；本地跑通 CI 同款命令并完成首次远端运行 | [ ] |
| M4-9 | 定时任务分布式互斥（多副本只执行一次） | M4-3, M1-2 | `platform_job_lock_test` 通过；多副本同一 job 每周期只跑一次 | [ ] |
| M4-7 | v1.4.0（v1 GA）发布检查 | M4-1…M4-6, M4-8…M4-14 | 发布清单全勾；tag `v1.4.0`；CI 全绿与 branch protection 启用；并发删除 / 取消回归；E2E 通过；RAG / 压测基线达标；Beta 报告与 GA 建议完成 | [ ] |
| M4-10 | RAG 质量评测与回归基线（检索召回 / 引用准确率 / 拒答率 / 延迟与成本） | M3-5, M3-7, M3-8, M4-3, M4-8 | 评测脚本 + 示例集 + `docs/rag-eval.md` 可跑通；默认阈值 Recall@5 ≥ 0.85、MRR ≥ 0.70、引用合法率 ≥ 0.98、拒答率 ≥ 0.90、p95 检索 ≤ 800ms；mock 模式进 CI；未达标非零退出 | [ ] |
| M4-11 | 数据库连接池、查询超时与死锁重试（`max_connections` 已先行落地） | M1-2, M4-2 | 配置单测、死锁重试 / 池耗尽 503 `common.dependency_unavailable` 测试通过；并发无连接泄漏；文档与示例配置更新 | [ ] |
| M4-12 | 端到端（E2E）关键路径回归（管理后台 Playwright + Flutter integration_test） | M3-10, M3-11, M4-3, M4-8 | Playwright 管理后台主链与 Flutter 主链可跑通；mock provider 不访问外网；失败留存截图 / trace 且非零退出；接入 CI | [ ] |
| M4-13 | 发布自动化流水线（dry-run、CHANGELOG、tag、镜像校验和、GitHub Release） | M4-7, M4-8 | `release.sh --dry-run` 无副作用；版本 / 脏工作区 / 重复 tag 校验生效；workflow 权限最小化且 YAML 合法；发布文档更新 | [ ] |
| M4-14 | 小范围 Beta 试点与反馈闭环（设计伙伴 onboarding、反馈分级、试点报告与 GA 决策） | M3-10, M3-11, M4-3, M4-10, M4-12 | 5～10 个试点 onboarding；反馈按 P0/P1/P2 分级并每周 triage；P0 清零；输出试点报告与 GA 建议；无客户隐私泄露 | [ ] |

## v1.1 任务总清单（按模块，共 144 个；明细见 [modules.md](modules.md)）

> 由 [modules.md](modules.md) 按模块深拆；v1.1 在 v1.4.0（v1 GA）发布之后推进，任务之间尽量低耦合。依赖列为前置任务或里程碑。

### A. 账号与身份

- [ ] V11-A-01 邮箱绑定与验证（依赖：M4-7, V11-J-08）
- [ ] V11-A-02 邮件自助找回密码（依赖：V11-A-01）
- [ ] V11-A-03 设备与会话管理（依赖：M4-7）
- [ ] V11-A-04 账号注销与个人数据导出（依赖：V11-A-03）
- [ ] V11-A-05 新设备登录邮件提醒（依赖：V11-A-01, V11-A-03, V11-J-08）
- [ ] V11-A-06 密码策略强化（依赖：M4-7）
- [ ] V11-A-07 注册控制（开放 / 仅邀请 / 关闭 + 邮箱域名单）（依赖：M4-7, V11-L-11）
- [ ] V11-A-08 最小企业安全包（OIDC SSO + 强制 MFA + 审计外送）（依赖：V11-A-01, V11-A-03, V11-N-01, V11-N-07）

### B. 组织与权限

- [ ] V11-B-01 知识库级授权（依赖：M4-7）
- [ ] V11-B-02 组织审计日志（依赖：V11-B-01）
- [ ] V11-B-03 邮件邀请成员（依赖：V11-J-08）
- [ ] V11-B-04 组织所有权转让（依赖：V11-B-03）
- [ ] V11-B-05 组织解散 / 删除（依赖：M4-7）
- [ ] V11-B-06 成员批量导入（依赖：V11-B-03）

### C. 知识库与文档

- [ ] V11-C-01 批量 QA / 笔记导入（依赖：M4-7）
- [ ] V11-C-02 知识库导出（依赖：M4-7）
- [ ] V11-C-03 批量操作（依赖：M4-7）
- [ ] V11-C-04 文档管理增强：重命名 / 取消 / 原文下载（依赖：M4-7）
- [ ] V11-C-05 入库进度百分比（依赖：M4-7）
- [ ] V11-C-06 知识库回收站（依赖：M4-7）
- [ ] V11-C-07 全局文档搜索（依赖：V11-B-01）
- [ ] V11-C-08 知识库删除保护与回收站（依赖：M4-7, V11-C-06）
- [ ] V11-C-09 文档投稿审核队列（提交审批）（依赖：M4-7, V11-B-01）
- [ ] V11-C-10 文档有效期与复审提醒（依赖：M4-7, V11-J-09）

### D. 解析与分块

- [ ] V11-D-01 父子分块（依赖：M4-7）
- [ ] V11-D-02 标签 / 元数据 + 检索过滤（依赖：V11-B-01）
- [ ] V11-D-03 PDF 页码定位（依赖：M4-7）
- [ ] V11-D-04 解析失败可读错误码（依赖：M4-7）
- [ ] V11-D-05 PII 脱敏入库选项（依赖：M4-7）
- [ ] V11-D-06 领域词典、同义词与停用词（依赖：M4-7）
- [ ] V11-D-07 入库自动标签与摘要（可选 LLM 步骤）（依赖：V11-D-02, M2-12）
- [ ] V11-D-08 更多文档格式：EPUB / RTF / ODT / EML（依赖：M2-2）
- [ ] V11-D-09 解析健壮性：编码探测、CSV 嗅探与多表输出（依赖：M2-2）

### E. 检索

- [ ] V11-E-01 检索模式切换（依赖：M4-7）
- [ ] V11-E-02 命中片段高亮（依赖：M4-7）
- [ ] V11-E-03 检索结果缓存（依赖：M4-7）
- [ ] V11-E-04 回答缓存（语义缓存，可选开关）（依赖：V11-E-03）
- [ ] V11-E-05 全文检索后端（Elasticsearch / OpenSearch）（依赖：M2-6, V11-M-12）
- [ ] V11-E-06 检索结果去重与多样性（依赖：M3-5）
- [ ] V11-E-07 检索降级与熔断（依赖：M3-5, V11-M-01）
- [ ] V11-E-08 召回排序参数增强与 HyDE 扩展（依赖：M3-5, V11-F-06）

### F. 问答与会话

- [ ] V11-F-01 自动会话标题（依赖：M4-7）
- [ ] V11-F-02 重新生成 / 编辑重发 / 复制回答（依赖：M4-7）
- [ ] V11-F-03 引用预览（依赖：V11-D-03）
- [ ] V11-F-04 建议问题（依赖：M4-7）
- [ ] V11-F-05 自定义提示词与生成参数（依赖：M4-7）
- [ ] V11-F-06 检索过程与耗时展示（依赖：M3-5）
- [ ] V11-F-07 赞踩反馈（依赖：M4-7）
- [ ] V11-F-08 分享链接与公开问答窗（依赖：M4-7）
- [ ] V11-F-09 iframe 嵌入与公开问答窗增强（依赖：V11-F-08）
- [ ] V11-F-10 分享海报（poster-rust）（依赖：V11-F-08, M4-7）
- [ ] V11-F-11 流式断线提示与续传（依赖：M3-7）
- [ ] V11-F-12 会话搜索与会话导出（依赖：M4-7）
- [ ] V11-F-13 长对话上下文压缩（依赖：M3-7）
- [ ] V11-F-14 文档范围问答（依赖：M3-5, M3-7）
- [ ] V11-F-15 引用校验与无依据提示（依赖：M3-7）
- [ ] V11-F-16 问答分析与知识缺口报表（依赖：M4-7, V11-F-07）
- [ ] V11-F-17 反馈闭环：低赞 / 无命中消息转 QA 草稿入库（依赖：V11-F-07, M2-10, V11-B-01）

### G. 总结与报告

- [ ] V11-G-01 总结导出与分享（依赖：V11-F-08，V11-F-10）
- [ ] V11-G-02 总结模板（依赖：V11-F-05）

### H. 模型管理

- [ ] V11-H-01 从供应商自动拉取模型列表（依赖：M4-7）
- [ ] V11-H-02 模型定价与费用估算（依赖：M4-7）
- [ ] V11-H-03 按组织模型白名单（依赖：M4-7）
- [ ] V11-H-04 主备模型与降级 / 熔断（依赖：M4-7）
- [ ] V11-H-05 embedding 维度一键回填（依赖：M3-3）
- [ ] V11-H-06 模型健康检查（依赖：M4-7）
- [ ] V11-H-07 自定义请求头与兼容扩展（依赖：M3-1）
- [ ] V11-H-08 供应商预设模板（依赖：M3-10）
- [ ] V11-H-09 推理模型支持（reasoning / thinking）（依赖：M3-1, M3-7）
- [ ] V11-H-10 供应商多密钥池与轮换（依赖：V11-H-04, V11-H-06）

### I. 用量与配额

- [ ] V11-I-01 细粒度限流（依赖：M4-1）
- [ ] V11-I-02 用量明细导出与周期汇总（依赖：V11-H-02）
- [ ] V11-I-03 配额预警通知（依赖：V11-J-06, V11-J-07, V11-J-09）
- [ ] V11-I-04 分析型存储（ClickHouse）接入（依赖：M3-6, V11-M-12）
- [ ] V11-I-05 高并发用量计数（依赖：M3-6）
- [ ] V11-I-06 存储与文档上限（组织存储配额 + 单文档上限）（依赖：M4-7, M2-10, M2-12）
- [ ] V11-I-07 LLM 成本、延迟与错误率看板（依赖：V11-H-02, V11-M-01, M3-6）

### J. 开放平台与集成

- [ ] V11-J-01 对外 REST API（依赖：M4-7）
- [ ] V11-J-02 API Key 管理（依赖：V11-J-01）
- [ ] V11-J-03 OpenAI 兼容端点（依赖：V11-J-01）
- [ ] V11-J-04 外部知识库 API（对外）（依赖：V11-J-01）
- [ ] V11-J-05 外部知识源接入（对内）（依赖：V11-J-01）
- [ ] V11-J-06 Webhook 事件回调（依赖：M4-7）
- [ ] V11-J-07 站内通知中心（依赖：M4-7）
- [ ] V11-J-08 统一邮件通道与模板（依赖：M4-7）
- [ ] V11-J-09 业务邮件通知事件（依赖：V11-J-08, V11-A-01, V11-J-07）
- [ ] V11-J-10 通知偏好设置（依赖：V11-J-08）
- [ ] V11-J-11 API Key 调用日志与统计（依赖：V11-J-02）
- [ ] V11-J-12 OpenAPI SDK、示例代码与契约回归（依赖：V11-J-01, M4-5, M4-8）

### K. 管理后台（React 运营端）

- [ ] V11-K-01 运营列表页补齐（依赖：M3-10）
- [ ] V11-K-02 开放平台运营页（依赖：V11-J-02）
- [ ] V11-K-03 健康与队列监控页（依赖：M4-2）
- [ ] V11-K-04 模型 / 提示词运营页增强（依赖：V11-H-01, V11-H-03）
- [ ] V11-K-05 管理员跨租户读取审计（依赖：M3-9）
- [ ] V11-K-06 平台公告（面向平台用户）（依赖：M3-10）
- [ ] V11-K-07 管理后台防呆交互规范与组件（依赖：M3-10, V11-N-07）
- [ ] V11-K-08 关停开关与运维状态运营页（依赖：M4-2, M4-3, M4-5）
- [ ] V11-K-09 产品事件埋点与激活漏斗（依赖：M3-7, M3-8, M4-2, V11-F-16）
- [ ] V11-K-10 运行时功能开关动态覆盖（审计 + 过期）（依赖：V11-K-08, V11-M-01, V11-N-07）

### L. 客户端 Flutter

- [ ] V11-L-01 英文 i18n（依赖：M4-7）
- [ ] V11-L-02 暗色模式（依赖：M4-7）
- [ ] V11-L-03 问答体验增强（依赖：V11-F-02, V11-F-04, V11-F-06, V11-F-07）
- [ ] V11-L-04 分享与海报（依赖：V11-F-08, V11-F-10, V11-G-01）
- [ ] V11-L-05 文档管理增强（依赖：V11-C-03, V11-C-04, V11-C-05, V11-C-06）
- [ ] V11-L-06 账号与组织增强（依赖：V11-A-01…A-03, V11-B-02, V11-J-02, V11-J-10, V11-I-02）
- [ ] V11-L-07 流式断线处理（依赖：V11-F-11）
- [ ] V11-L-08 深链与邀请 / 分享链接唤起（依赖：V11-B-03, V11-F-08）
- [ ] V11-L-09 无障碍基础（依赖：V11-L-02）
- [ ] V11-L-10 客户端构建与发布流水线（依赖：M4-8）
- [ ] V11-L-11 客户端版本检查与升级提示（依赖：M4-7, V11-K-06）
- [ ] V11-L-12 移动端系统分享接入（依赖：M2-14, V11-D-02）
- [ ] V11-L-13 客户端防呆交互与草稿保护（依赖：M3-11, V11-N-07）

### M. 平台技术与运维

- [ ] V11-M-01 OpenTelemetry tracing、指标面板与告警（依赖：M4-2）
- [ ] V11-M-04 MySQL 读写分离、Redis 哨兵与 Qdrant 调优样例（依赖：M2-6）
- [ ] V11-M-05 备份自动化（依赖：M4-5）
- [ ] V11-M-06 压测扩展：长稳与故障注入（依赖：M4-6）
- [ ] V11-M-07 k8s manifests（依赖：M4-4）
- [ ] V11-M-08 oss 生产化部署样例（依赖：M4-4）
- [ ] V11-M-09 升级与迁移回归脚本（依赖：M4-5）
- [ ] V11-M-10 优雅停机（依赖：M4-3）
- [ ] V11-M-11 本地演示 Mock 模型 Provider（依赖：M4-3）
- [ ] V11-M-12 事件总线抽象与 NATS JetStream 适配（依赖：M2-9, V11-M-13）
- [ ] V11-M-13 可选组件部署运维样例（ES / ClickHouse / NATS）（依赖：M4-3）
- [ ] V11-M-14 写接口幂等键（Idempotency-Key）（依赖：M4-7）
- [ ] V11-M-15 重建索引不停服（staging 写入 + 原子切换）（依赖：M2-10, M2-12）
- [ ] V11-M-16 队列公平性与按组织并发上限（依赖：M2-9, M2-12）
- [ ] V11-M-17 删除清理与缓存一致性（依赖：M2-12, V11-E-03, V11-E-04）
- [ ] V11-M-18 索引对账与修复工具（依赖：V11-M-15, V11-M-01）
- [ ] V11-M-19 配置自检与运维防呆护栏（依赖：M1-2, M4-5, V11-M-18, V11-N-03）
- [ ] V11-M-20 可复现构建与依赖锁文件治理（依赖：M4-8）
- [ ] V11-M-21 备份恢复演练自动化与 SLO/RTO/RPO 运行手册（依赖：V11-M-05, V11-M-01）
- [ ] V11-M-22 示例知识库与新手引导演示数据（依赖：M4-3, M4-5, V11-M-11）
- [ ] V11-M-23 公开状态页、事故响应与支持入口（依赖：V11-M-01, V11-M-21, V11-K-03）
- [ ] V11-M-24 文档/站点一致性校验与站点发布流水线（依赖：M4-8, M4-13）
- [ ] V11-M-25 公开支持渠道、帮助中心与 SLA 表单化（依赖：V11-M-23, V11-M-21）

### N. 安全与合规

- [ ] V11-N-01 审计与日志保留策略（依赖：M4-7）
- [ ] V11-N-02 备份加密（依赖：V11-M-05）
- [ ] V11-N-03 密钥轮换工具（encrypt_key 重加密）（依赖：M4-5）
- [ ] V11-N-04 CSP 细化（依赖：M4-3）
- [ ] V11-N-05 依赖与镜像安全扫描（依赖：M4-8）
- [ ] V11-N-06 外发链接基准地址与 Host 头防护（public_base_url）（依赖：M4-3）
- [ ] V11-N-07 敏感操作二次验证（step-up / sudo mode）（依赖：M1-4, M1-6）
- [ ] V11-N-08 隐私政策、服务条款与数据处理清单（依赖：M4-5, V11-N-01）
- [ ] V11-N-09 公开分享与对外 API 内容安全 / 滥用处置（基础版）（依赖：V11-F-08, V11-F-09, V11-N-08）

## v2 任务总清单（按模块，共 67 个；明细见 [modules.md](modules.md)）

> v2 为路线图任务，立项前先评估前置条件与投入产出；每个任务独立分批。

### A. 账号与身份

- [ ] V2-A-01 SSO / OIDC / SAML / SCIM（前置：V11-A-03）
- [ ] V2-A-02 用户 MFA（TOTP）（前置：V11-A-03）

### B. 组织与权限

- [ ] V2-B-01 文档级 ACL 与权限感知检索（前置：V11-B-01）
- [ ] V2-B-02 自定义角色与细粒度权限码（前置：V11-B-01）
- [ ] V2-B-03 组织部门 / 用户组与按组授权（前置：V2-B-01）
- [ ] V2-B-04 高危操作审批流（四眼原则）（前置：V11-B-01, V11-B-02）

### C. 知识库与文档

- [ ] V2-C-01 第三方连接器（飞书 / 钉钉 / 企微 / Confluence / Notion / GitLab / 网盘 / Slack / Drive）（前置：V11-C-04）
- [ ] V2-C-02 批量网页爬取（前置：M2-11）
- [ ] V2-C-03 文档版本与重新上传更新（前置：V11-C-06）
- [ ] V2-C-04 文档对比问答（前置：M3-8）
- [ ] V2-C-05 邮箱入库（IMAP / 转发地址）（前置：M2-11）
- [ ] V2-C-06 知识库克隆 / 模板（前置：M2-10, V11-C-02）
- [ ] V2-C-07 第三方知识库迁移导入（前置：V11-C-02, M2-10）
- [ ] V2-C-08 文档在线预览（前置：V11-C-04）
- [ ] V2-C-09 文档相似 / 重复检测（前置：V11-C-07）
- [ ] V2-C-10 公开知识库只读门户（前置：V11-F-08, V11-C-04）
- [ ] V2-C-11 知识库目录、收藏与置顶（前置：M4-7）
- [ ] V2-C-12 知识库跨组织迁移（前置：V11-C-02, V11-B-02）

### D. 解析与分块

- [ ] V2-D-01 OCR / 版面解析可选服务（前置：V11-D-03）
- [ ] V2-D-02 模板分块（论文 / 书 / 法律 / 手册 / 简历 / 邮件）（前置：M2-1）
- [ ] V2-D-03 图片知识库（VLM 描述 + 图片向量）（前置：V2-D-01）
- [ ] V2-D-04 音视频转写入库（前置：M2-12）
- [ ] V2-D-05 GraphRAG / Wiki / RAPTOR 分层摘要（前置：V11-D-01）
- [ ] V2-D-06 插件化解析 / 分块器（前置：M2-2）
- [ ] V2-D-07 格式转换服务（LibreOffice headless 可选）（前置：V11-D-04）

### E. 检索

- [ ] V2-E-01 Agentic 检索 / 多步推理（RAGFlow 式思考深度）（前置：V11-F-06）
- [ ] V2-E-02 跨语言检索（前置：M3-5）
- [ ] V2-E-03 联网搜索增强（前置：M3-7）
- [ ] V2-E-04 学习型稀疏 / ColBERT late interaction（前置：V11-E-01）
- [ ] V2-E-05 知识库自动路由（前置：V11-E-01）
- [ ] V2-E-06 反馈驱动重排（组织开关）（前置：V11-F-07, V2-K-02）

### F. 问答与会话

- [ ] V2-F-01 工作流 / Agent 编排（Dify / FastGPT 式）（前置：M3-5）
- [ ] V2-F-02 多模态问答（前置：V2-D-03）
- [ ] V2-F-03 多模型对比回答（前置：M3-7）
- [ ] V2-F-04 会话级临时文件问答（前置：M2-12, M3-7）

### G. 总结与报告

- [ ] V2-G-01 报告模板与批量生成（前置：V11-G-02）
- [ ] V2-G-02 音频概览 / 思维导图 / 闪卡 / 简报（NotebookLM 类）（前置：M3-8）

### H. 模型管理

- [ ] V2-H-01 视觉 / OCR 模型接入（前置：M3-1）
- [ ] V2-H-02 模型路由策略（前置：V11-H-04）
- [ ] V2-H-03 提示词缓存与批量接口降本（前置：V11-H-02）

### I. 用量与配额

- [ ] V2-I-01 计费与套餐（前置：V11-H-02, V11-I-04）
- [ ] V2-I-02 成本中心 / 预算管理（前置：V11-I-03, V11-I-04）

### J. 开放平台与集成

- [ ] V2-J-01 MCP server（前置：V11-J-01）
- [ ] V2-J-02 MCP client（前置：V2-F-01）
- [ ] V2-J-03 IM 渠道（前置：V11-J-01）
- [ ] V2-J-04 浏览器扩展（前置：V11-J-01）
- [ ] V2-J-05 嵌入挂件（前置：V11-F-09）
- [ ] V2-J-06 定期邮件摘要（周报 / 知识库更新摘要）（前置：V11-J-09）

### K. 管理后台（React 运营端）

- [ ] V2-K-01 运营数据看板（前置：V11-H-02, V11-K-03, V11-I-04）
- [ ] V2-K-02 评测中心（前置：V11-F-07）

### L. 客户端 Flutter

- [ ] V2-L-01 推送通知（FCM / APNs）（前置：V11-J-07）
- [ ] V2-L-02 离线缓存与本地历史（前置：M3-11）
- [ ] V2-L-03 Web / 桌面适配（前置：V11-L-01）
- [ ] V2-L-04 移动端安全加固（前置：V11-A-03, V11-L-02）

### M. 平台技术与运维

- [ ] V2-M-01 多区域 / 多活部署（前置：V11-M-07）
- [ ] V2-M-02 向量库多后端适配（前置：M2-6）
- [ ] V2-M-03 离线索引服务 / 冷热分层（前置：V11-M-08, V11-M-12）

### N. 安全与合规

- [ ] V2-N-01 KMS / Vault 托管密钥（前置：V11-N-03）
- [ ] V2-N-02 字段级加密（前置：V2-N-01）
- [ ] V2-N-03 SAST / DAST 与渗透测试（前置：V11-N-05）
- [ ] V2-N-04 合规工具化（前置：V11-N-01）
- [ ] V2-N-05 内容安全审核（前置：M2-12）
- [ ] V2-N-06 WAF / 边缘 DDoS 防护（前置：M4-3）
- [ ] V2-N-07 数据驻留与多区域合规（前置：V2-M-01）
- [ ] V2-N-08 IP 访问控制（前置：V11-J-02）
- [ ] V2-N-09 上传文件病毒扫描（前置：M2-11）
- [ ] V2-N-10 调用外部模型前 PII 脱敏（前置：V11-D-05）
