# 可选规模组件评估：Elasticsearch / ClickHouse / 消息中间件（2026-12-21）

> 问题：按业务看，是否需要 Elasticsearch、ClickHouse、消息中间件？需要就加进开发规划。
> 结论：**三项都有真实业务场景，但都不进 v1 必选栈**——v1 保持「MySQL 8.4 + Redis 7 + Qdrant + 自研 oss」单机 compose 一键起；三项作为**可选组件 / scale profile** 在 v1.1 增加适配与运维样例，在 v2 的看板 / 计费 / 多区域场景成为默认依赖。
> 配套：[modules.md](modules.md)（任务落点）· [development-plan.md](development-plan.md) · [design §11](../docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md)

## 1. 结论一览

| 组件 | 业务需求（为什么需要） | 选型 | 默认状态 | 落点 |
|---|---|---|---|---|
| **Elasticsearch / OpenSearch**（全文检索引擎） | ① 全局文档搜索 / 会话搜索 / 命中高亮（V11-C-07、V11-F-12、V11-E-02）当前用 MySQL 关键词 + jieba，亿级 chunk 下不可扩展，也没有相关度排序与高亮；② 混合检索的关键词通道在需要中文 analyzer、短语 / 模糊匹配、字段加权时强于 Qdrant sparse（RAGFlow 即 ES + 向量 + RRF）；③ 平台运营的跨租户检索 | OpenSearch 2.x 或 Elasticsearch 8.x（二选一；中文分词 ik / smartcn 插件）；优先复用 `bee_search`（features `elasticsearch` / `opensearch`）的 `SearchEngine` 抽象 | **关闭**（`keyword_backend = qdrant_sparse`，全局搜索走 MySQL 回退） | **V11-E-05** 适配与索引同步 + **V11-M-13** 部署运维样例 |
| **ClickHouse**（分析型列存） | ① `usage_log` / LLM 调用明细（每次问答 / 总结 / 嵌入的 token、耗时、模型、org）在千万用户 × 亿文档规模会到亿级行，MySQL 的存储与多维聚合（用量统计、成本估算、趋势看板）撑不住；② v2 运营看板（V2-K-01）、计费账单（V2-I-01）、成本中心（V2-I-02）；③ 问答质量 / 审计 / 长周期日志分析 | ClickHouse（MergeTree 按天分区 + TTL 180 天；HTTP 接口批量 `INSERT … FORMAT JSONEachRow`）；优先复用 `bee_search` 的 `clickhouse` 驱动，能力不足在 `ai_index::analytics` 做薄封装 | **关闭**（MySQL `usage_daily` 计数 + `usage_log` 明细；配额检查始终读 MySQL 实时计数） | **V11-I-04** 分析存储接入 + **V11-M-13** 部署运维样例；V2-K-01 / V2-I-01 / V2-I-02 前置 |
| **消息中间件**（事件总线） | ① 同一业务事件要扇出给多个消费者：入库完成 → 同步 ES、写 ClickHouse 分析事件、通知 / 邮件 / Webhook、缓存失效；Redis Streams 能做 consumer group 扇出，但大积压、长保留 / 回放（重建 ES / CH 索引）、多服务独立消费组能力弱；② 千万级并发下削峰与可靠投递；③ 把索引同步与分析管道与主链路解耦 | **NATS JetStream**（官方纯 Rust 客户端 `async-nats`，单二进制轻量，Stream + durable pull consumer + 回放 + 集群；RAGFlow 同选）；`EventBus` trait 保留 Redis Streams 默认实现；Kafka 作为文档中的替代选项，不自研适配 | **Redis Streams**（v1 任务队列与事件默认；单机零新增组件） | **V11-M-12** 事件总线抽象 + NATS 适配 + **V11-M-13** 部署运维样例 |

## 2. 为什么不进 v1 必选栈

- v1 验收口径是「docker 部署、登录注册、提交知识、AI 得到知识」：MySQL + Redis + Qdrant + oss 已覆盖主链路（混合检索用 Qdrant dense + sparse + RRF、任务队列用 Redis Streams、用量用 MySQL 日聚合）。
- 三项都是**重型/新增运维面**（JVM/内存、列存磁盘、消息集群），默认塞进 `docker compose up -d` 会让单机门槛与资源占用成倍上升，违背轻量自部署定位。
- 但接口先留好：`keyword_backend`、`[analytics]`、`[mq]` 三处配置 + profile 切换，业务增长时打开开关即可，不需要改业务代码。
- **复用既有 crate**：ES / OpenSearch / ClickHouse 三个驱动的接入优先用 erikwang2013 的 `bee_search`（已有 `elasticsearch` / `opensearch` / `clickhouse` feature 与 `SearchEngine` trait；`SearchQuery` 接受原生 DSL / SQL）；NATS 用官方 `async-nats`。

## 3. 业务规模触发点（什么时候打开哪个）

| 组件 | 建议开启条件 |
|---|---|
| ES / OpenSearch | chunk 总量 > ~500 万，或需要全局跨库搜索 / 高亮 / 中文短语检索；或混合检索关键词召回不满意 |
| ClickHouse | `usage_log` 行数 > ~5000 万，或启用运营看板 / 计费（v2）；或需要多维成本 / 质量分析 |
| NATS JetStream | server/worker 多副本且事件消费者 > 2 类；或需要事件回放重建索引；或 Redis Streams 出现积压 / 内存压力 |

## 4. 新增任务（v1.1，共 4 个；ID 与 [modules.md](modules.md) 一致）

| ID | 模块 | 任务 | 依赖 | 验收要点 |
|---|---|---|---|---|
| V11-E-05 | E 检索 | 全文检索后端（Elasticsearch / OpenSearch）：`ai_index::fulltext::FulltextIndex` trait + 索引（`ak_chunks` / `ak_docs` / `ak_messages`）+ 中文 analyzer（ik / smartcn）+ 入库 / 重建 / 删除同步 + `reindex-search` 对账命令 + `RetrievalConfig.keyword_backend`（`qdrant_sparse` 默认 / `es`）+ 启用后 C-07 全局搜索、F-12 会话搜索、E-02 高亮走 ES | M2-6, V11-M-12 | 守卫测试（`AK_TEST_ES_URL`）：upsert / 搜索 / 高亮 / 删除；ingest 后可搜、删除后消失；`keyword_backend=es` 检索与默认路径可区分且 RRF 正常；对账可重建 |
| V11-I-04 | I 用量与配额 | 分析型存储（ClickHouse）接入：`ai_index::analytics` 薄客户端（批量 JSONEachRow 写入、SQL 查询）+ `usage_events`（按天分区 + TTL 180d）/ `qa_events` 表 + 事件总线 / 批量缓冲写入 + `/api/v1/usage/stats`、`/api/v1/app/usage`、V11-I-02 导出在启用时读 ClickHouse；**配额检查仍读 MySQL `usage_daily`** | M3-6, V11-M-12 | 守卫测试（`AK_TEST_CLICKHOUSE_URL`）：批量写入后聚合与 MySQL 对账一致；统计 / 导出走 ClickHouse；写入失败不影响问答主流程；TTL 生效 |
| V11-M-12 | M 平台技术与运维 | 事件总线抽象与 NATS JetStream 适配：新 crate `crates/ai_bus`（`EventBus` trait、事件信封 `Event { id, kind, org_id, user_id?, ts, payload }`、`RedisStreamsBus` 默认、`NatsBus` 可选）；事件种类与消费组（search-sync / analytics-sink / notify / webhook / email）；幂等消费、重试、`max_deliver` + DLQ、回放；`[mq]` 配置；compose profile `mq` | M2-9, V11-M-13 | 守卫测试（`AK_TEST_NATS_URL`）：两个独立消费组各自消费；失败重试后入 DLQ；默认 Redis 驱动与既有 Streams 测试不回归 |
| V11-M-13 | M 平台技术与运维 | 可选组件部署运维样例（ES / ClickHouse / NATS）：`deploy/docker-compose.scale.yml`（或 distributed compose profiles `search` / `analytics` / `mq`）—— ES/OpenSearch + ik/smartcn 插件、clickhouse-server、nats:2.10-alpine `-js`；卷、healthcheck、资源建议；备份（ES snapshot 到 oss 桶、CH 备份 / TTL、NATS 文件存储卷）；监控与故障排查写入 `docs/deploy.md` | M4-3 | 三个 profile `compose config` 通过；有 Docker 时 up 后健康检查通过；备份步骤可执行 |

依赖关系更新：`V2-K-01`（运营数据看板）、`V2-I-01`（计费与套餐）、`V2-I-02`（成本中心）前置加 `V11-I-04`；`V2-M-03`（离线索引服务）前置加 `V11-M-12`。

## 5. 实现要点

### 5.1 Elasticsearch / OpenSearch（V11-E-05）

- `crates/ai_index/src/fulltext.rs`：`pub trait FulltextIndex`（`ensure_index`、`upsert_chunks(&[FulltextChunk])`、`delete_docs(&[i64])`、`delete_kb(kb_id)`、`delete_org(org_id)`、`search(q, filter, top_k, highlight) -> Vec<FulltextHit>`）；`SearchEngine` 复用 `bee_search`（cargo features `elasticsearch` 或 `opensearch`），中文分析器在索引 mapping 指定：ES 用 `ik_max_word`（索引）/ `ik_smart`（搜索），OpenSearch 用 `smartcn`；无插件时回退标准分析器并在文档注明。
- 索引：`ak_chunks`（`chunk_id` 文档 id、`org_id`、`kb_id`、`doc_id`、`enabled`、`tags`、`content`、`heading_path`）、`ak_docs`（标题 / 描述 / 知识库名，供全局搜索）、`ak_messages`（`message_id`、`session_id`、`org_id`、`user_id`、`role`、`content`）。
- 同步：worker 在入库 / 重建 / 删除路径上调用 `FulltextIndex`（与 Qdrant 写同一幂等键，失败进重试）；`reindex-search` 命令按文档 / 知识库重建索引；删除文档 / KB / 组织同步清理。
- 检索：`RetrievalConfig.keyword_backend`（`qdrant_sparse` 默认 / `es`）；`es` 时混合检索的关键词路改为 ES 查询（同样带 `org_id / kb_id / enabled` 过滤，按 RRF 与 dense 融合）。
- 启用 ES 后端后，V11-C-07 全局文档搜索、V11-F-12 会话搜索、V11-E-02 命中高亮改走 ES（未启用回退 MySQL + 本地分词高亮）。
- 安全：ES/OpenSearch 不对外发布端口，启用鉴权（basic / API key），只通过内网访问。

### 5.2 ClickHouse（V11-I-04）

- `crates/ai_index/src/analytics.rs`：薄 HTTP 客户端（`exec(sql)` 与 `insert_rows(table, &[serde_json::Value])` 走 `INSERT … FORMAT JSONEachRow`）；可复用 `bee_search` 的 `clickhouse` 驱动做建表 / 查询，批量写入用 JSONEachRow 路径。
- 表：
  - `usage_events`：`ts DateTime`、`org_id Int64`、`user_id Int64`、`model_id Int64`、`kind LowCardinality(String)`、`prompt_tokens Int64`、`completion_tokens Int64`、`cost Float64`、`latency_ms UInt32`、`status LowCardinality(String)`、`ref_id Int64`；`ENGINE = MergeTree PARTITION BY toYYYYMMDD(ts) ORDER BY (org_id, ts) TTL ts + INTERVAL 180 DAY`（`ttl_days` 可配）。
  - `qa_events`：`ts`、`org_id`、`user_id`、`session_id`、`kb_count`、`retrieved`、`latency_ms`、`feedback`、`model_id`。
- 写入：`llm_gate::record_usage` 与聊天 / 总结完成处产生 `usage.recorded` / `chat.completed` 事件 → 事件总线 `analytics-sink` 消费组批量写 ClickHouse（失败重试 + 本地重试队列，不阻塞主流程）；未配置事件总线时用进程内批量缓冲（1000 行或 5s flush）。
- 查询：`[analytics] enabled = true` 时 `/api/v1/usage/stats`、`/api/v1/app/usage`、V11-I-02 导出从 ClickHouse 查询并聚合；**配额检查（`check_quota`）始终读 MySQL `usage_daily`**（实时一致，不依赖分析链路延迟）。
- 安全：ClickHouse 不对外发布端口，独立只读 / 写入账号，密码来自 secrets。

### 5.3 消息中间件（V11-M-12）

- 新 crate `crates/ai_bus`：
  - `pub struct Event { id: i64, kind: String, org_id: i64, user_id: i64, ts: i64, payload: serde_json::Value }`（`kind` 如 `ingest.completed`、`doc.deleted`、`chat.completed`、`summary.done`、`usage.recorded`、`quota.warned`、`org.member.changed`）。
  - `pub trait EventBus`：`publish(&self, event: &Event)`；`subscribe(&self, consumer: &str, filter: &[&str]) -> EventStream`；消费者 `ack / nak(requeue)`；`RedisStreamsBus`（stream `ak:events`，每个消费组独立 consumer group，默认）与 `NatsBus`（`async-nats`，JetStream stream `AK_EVENTS`、subjects `ak.events.<domain>.<action>`、durable pull consumer、`max_deliver` 5 → DLQ `ak.events.dlq`、按 stream retention 回放）。
  - 配置 `[mq] driver = redis | nats`、`nats_url`、`stream = AK_EVENTS`、consumer 名（默认 `{service}-{hostname}`）。
- 消费者（幂等：按 `event.id` 或业务唯一键去重）：
  - `search-sync` → 调 `FulltextIndex`（V11-E-05）；
  - `analytics-sink` → 批量写 ClickHouse（V11-I-04）；
  - `notify` → 站内通知（V11-J-07）；
  - `webhook` → Webhook 回调（V11-J-06）；
  - `email` → 邮件发送（V11-J-08）。
- 发布点：ingest / reindex / delete / chat.completed / summary.done / usage.recorded / quota.warned / org.member.changed / share 创建撤销等。
- 队列关系：v1 的 `kb:jobs` 任务队列（Redis Streams）保持不变；NATS 作为**领域事件总线**的可选实现，与任务队列解耦；Kafka 作为后续替代在文档中注明（不自研适配）。

### 5.4 运维（V11-M-13）

- 部署：`deploy/docker-compose.scale.yml` 或 distributed compose 的 `profiles: ["search"] / ["analytics"] / ["mq"]`；
  - `search`：ES 8.x 或 OpenSearch 2.x 单节点（`discovery.type=single-node`、`xpack.security.enabled=true` + 密码注入、`ES_JAVA_OPTS=-Xms1g -Xmx1g` 起）、插件（ik / smartcn）通过镜像构建或安装步骤、卷、healthcheck；
  - `analytics`：`clickhouse/clickhouse-server`（用户密码、卷、healthcheck）；
  - `mq`：`nats:2.10-alpine`（`-js -sd /data`、卷、healthcheck）。
- 备份：ES snapshot 仓库指向自研 oss 桶；ClickHouse 表备份（`clickhouse-backup` 或按分区导出）；NATS JetStream 文件存储卷纳入备份（V11-M-05）。
- 监控：三者的关键指标（ES 集群健康 / 检索延迟，CH 查询与插入，NATS consumer lag / pending）接入 V11-M-01 的 OTel / Prometheus 面板。

## 6. 与其他文档的对应

- 任务落点：[modules.md](modules.md) 的 E（V11-E-05）、I（V11-I-04）、M（V11-M-12、V11-M-13）与依赖更新；[tasks.md](tasks.md) 清单同步重生成（v1.1 92 → 96）。
- 设计变更：[设计文档 §11](../docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md) 增加「可选规模组件」；[docs/technology.md](../docs/technology.md) 更新数据与检索表与「不选」说明；[docs/architecture.md](../docs/architecture.md)、[docs/technical-architecture.md](../docs/technical-architecture.md) 补充可选组件说明。
- 复用：`bee_search`（elasticsearch / opensearch / clickhouse feature）、`rust-scout`（如需搜索抽象）、`async-nats`（NATS 官方 Rust 客户端）。
