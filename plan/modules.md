# ai-knowledge 模块功能深拆与开发任务（v1 映射 · v1.1 · v2）

> 日期：2026-12-21 · 更新：2026-12-26（v1.3.2 复盘补充 7 个任务）· 配套：[development-plan.md](development-plan.md)（v1 实施总纲）· [tasks.md](tasks.md)（总清单）· [gap-review.md](gap-review.md)（缺口复核来源）· [feature-inventory.md](feature-inventory.md)（市场功能盘点）
> 说明：本文把 [gap-review.md](gap-review.md) 的全部建议与功能盘点里的 v1.1 / v2 条目，**按模块拆成具体功能开发任务**；v1 任务已有详细步骤（M1–M4 四个计划文件），本节只做模块映射；v1.1 每个任务给出实现要点与验收；v2 给出交付与前置条件。
> 对象存储约定：S3 兼容存储统一使用自研 [oss](https://github.com/erikwang2013/oss)（S3 兼容的分布式对象存储，替代 MinIO），v1 的 M4-4 落地；`ai_index` 侧是 S3 协议客户端（SigV4、path-style），不依赖 oss 的内部 crate（oss 未发布到 crates.io）。

## 模块总览

| 模块 | 名称 | 子功能 | v1 任务 | v1.1 任务数 | v2 任务数 |
|---|---|---|---|---|---|
| A | 账号与身份 | 注册、登录、验证码、令牌、找回、设备、注销、注册控制、企业 SSO / MFA | M1-4、M1-6、M1-7、M1-9 | 8 | 2 |
| B | 组织与权限 | 组织、成员、邀请码、角色、KB 授权、组织审计、审批流 | M1-3、M1-5、M1-9 | 6 | 4 |
| C | 知识库与文档 | KB 管理、提交、投稿审核、导入导出、批量、回收站、知识库回收站、门户、跨组织迁移、有效期复审 | M2-10、M2-11、M2-13、M2-14 | 10 | 12 |
| D | 解析与分块 | 解析器、分块器、父子分块、标签、词典、自动标签、编码探测、OCR、格式转换、多模态、图谱 | M2-1…M2-5、M2-12 | 9 | 7 |
| E | 检索 | 混合检索、改写、rerank、召回排序参数、模式、高亮、缓存、降级与熔断、反馈重排、Agentic | M2-6、M2-13、M3-4、M3-5 | 8 | 6 |
| F | 问答与会话 | SSE、多轮、生成操作、建议、提示词、反馈、分析、分享 | M3-7、M3-11、M3-12 | 17 | 4 |
| G | 总结与报告 | 文档 / 主题总结、总结记录、模板、报告形态 | M3-8、M3-11 | 2 | 2 |
| H | 模型管理 | 供应商 / 模型、发现、维度、白名单、定价、降级、推理模型、多密钥池 | M3-1、M3-2、M3-3 | 10 | 3 |
| I | 用量与配额 | 用量、配额、限流、预警、存储配额、成本 / 延迟看板、计费 | M3-6、M4-1 | 7 | 2 |
| J | 开放平台与集成 | 对外 API、API Key、OpenAI 兼容、SDK / 契约、外部知识库、Webhook、通知、MCP、IM | —（v1 无对外接口） | 12 | 6 |
| K | 管理后台（React） | 运营页面、监控、关停开关状态 / 动态覆盖、产品分析、读审计、防呆交互、评测中心 | M1-6、M3-3、M3-6、M3-9、M3-10、M4-10 | 10 | 2 |
| L | 客户端 Flutter | 登录、KB、聊天、总结、我的、i18n、暗色、断线、推送、升级检查、系统分享、防呆交互与草稿 | M1-7、M2-14、M2-15、M3-11 | 13 | 4 |
| M | 平台技术与运维 | 队列、Qdrant、存储、可观测、CI、E2E、发布自动化、Beta 试点、文档站点校验 / 发布、可复现构建、备份与恢复演练、公开状态页、帮助中心 / 支持、演示数据、数据库连接池与超时、k8s、幂等、不停服重建、公平队列、配置自检、可选规模组件、多区域 | M1-1、M1-2、M1-8、M2-6、M2-9、M2-12、M3-7、M4-2…M4-9、M4-11、M4-12、M4-13、M4-14 | 23 | 3 |
| N | 安全与合规 | 令牌隔离、登录日志、审计脱敏、端口、TLS、密钥、外发链接、敏感操作二次验证、隐私合规、内容安全 / 滥用处置、合规 | M1-2、M1-4、M2-3、M2-11、M2-12、M3-11、M4-1、M4-3、M4-8 | 9 | 10 |

> 状态标记：`[ ]` 未开始 · `[x]` 完成。v1.1 任务可整体作为 v1.1 里程碑执行；v2 任务按主题分批评估。

---

## A. 账号与身份

**子功能**：注册（用户名 + 密码 + 验证码）、登录 / 登出、JWT 与 `token_version` 失效、改密 / 昵称、管理员重置密码、登录日志、邮箱验证、自助找回密码、设备与会话管理、账号注销与数据导出。

**v1 任务映射**：M1-4（注册 / 登录 / 验证码 / Redis 限流 / 登录日志 / app JWT 独立密钥与 `typ`）、M1-6（管理员重置密码）、M1-7（Flutter 登录注册壳）、M1-9（禁用 / 跨身份回归）。对应 gap-review S1 / S2 / S3 / F3 / F4。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-A-01 | 邮箱绑定与验证 | `user_account` 增 `email`（盲索引/加密列沿用 encryptable-rust 与 admin 写法）、`email_verified_at`；`POST /api/v1/app/me/email` 发起验证（发信走 V11-J-08 统一邮件通道）、`POST /api/v1/app/me/email/verify {token}`（token 只存哈希、15 分钟、限次）；**发信限流：同邮箱 60s 冷却 + 每日上限（如 5 封）+ 按 IP 限流，防邮件轰炸与枚举**；Flutter 我的页入口；验证链接统一由 `[app] public_base_url` 生成（V11-N-06）；token 使用 CSPRNG ≥128 bit、只存哈希、单次使用且原子置 `used_at`；**邮件链接防扫描器预取（第十二轮复核）**：邮件链接指向确认页，GET 只渲染页面不消费 token（带 `Referrer-Policy: no-referrer`），用户点击按钮后由 POST / App 内确认才原子消费 `used_at`；token 不随 GET 落 access log；已被消费时提示并给重新获取入口 | M4-7, V11-J-08 | 发信被 mock SMTP 捕获；错误 / 过期 / 复用 token 400；验证后 `email_verified_at` 非空；超频 429；连续 GET 两次 token 仍有效、POST 一次后失效 |
| V11-A-02 | 邮件自助找回密码 | `password_reset` 表（user_id、token_hash、expires_at、used_at）；`POST /api/v1/app/auth/forgot {email}`（无论邮箱是否存在统一 200，防枚举；**同 A-01 发信限流：邮箱冷却 + 每日上限 + IP 限流**）、`POST /api/v1/app/auth/reset {token,new_password}`（argon2id 重哈希 + `token_version+1`）；注册/登录页入口；重置链接由 `[app] public_base_url` 生成（V11-N-06）；token 使用 CSPRNG ≥128 bit、只存哈希、单次使用（`UPDATE … WHERE used_at IS NULL` 原子消费）；**邮件链接防扫描器预取（第十二轮复核）**：重置链接指向确认页，GET 不消费 token，用户 POST 新密码才原子消费；token 不随 GET 落 access log；已被消费 / 过期给出重新获取入口 | V11-A-01 | 有效 token 重置后旧 token 401、新密码可登；重复/过期 token 400；不存在邮箱也返回 200；超频 429；并发 / 重复使用同一 token 只成功一次；连续 GET 两次 token 仍有效、POST 一次后失效 |
| V11-A-03 | 设备与会话管理 | 新表 `user_session`（id、user_id、device_name/ua、ip、last_active_at、revoked_at）；JWT 增 `sid`，`AppAuth` 校验会话未撤销；`GET /api/v1/app/me/sessions`、`DELETE /api/v1/app/me/sessions/{sid}`（踢出）；非当前设备踢出不影响本机 | M4-7 | 登录生成会话；踢出后该会话 token 401、其它会话不受影响；列表标出当前设备 |
| V11-A-04 | 账号注销与个人数据导出 | `POST /api/v1/app/me/export`（异步任务生成 JSON：账号、组织成员关系、个人组织下的 KB/文档元数据与聊天记录，产物存对象存储、限时下载）；`POST /api/v1/app/me/delete`（要求密码确认；软删用户 + 撤销全部会话；个人组织数据进入清理队列或保留说明按组织所有权处理——若为唯一 owner 且企业组织仍有成员，则要求先移交 owner）；**个人数据清理口径**：注销时删除 / 匿名化个人会话与消息、总结记录、通知与偏好、导出产物与待处理邀请；个人组织数据按清理队列彻底删除（含向量 / 对象）；`usage_log` 保留聚合统计但 `user_id` 置空或假名化；审计 / 登录日志按法定保留期保留且仅限合规查询；文档写明口径与不可恢复提示；**成员移除 / 注销后的资产处置（第十二轮复核）**：账号注销默认吊销本人创建的分享链接与 Webhook，本人创建的 API Key 提示转交 owner 或吊销（与 V11-B-01 / V11-J-02 / V11-J-06 的 `created_by` 联动）；**备份删除口径（第十三轮复核）**：写入独立只追加的 `deletion_ledger`（不进主库备份），文档写明备份保留上限与恢复后重放删除清单（V11-M-05）；**防呆（第十五轮复核）**：`POST /api/v1/app/me/delete` 需带 `X-Sudo-Token`（step-up 二次验证，V11-N-07），客户端确认框列出将注销 / 清理的数据范围；个人组织存在未移交企业资产时先提示处理 | V11-A-03 | 导出文件字段完整且仅本人可下载；注销后旧 token 401、用户名不可复用；唯一 owner 的企业组织拒绝直接注销；注销后个人会话 / 总结 / 偏好不可查；usage_log 无明文 user_id 关联；审计日志保留符合口径；注销后本人创建的分享链接 / Webhook 失效、API Key 按转交或吊销处理；deletion_ledger 记录删除主体与时间 |
| V11-A-05 | 新设备登录邮件提醒 | 登录成功且 `app_login_log` 中该 user+UA/IP 前缀 30 天内首次出现 → 向已验证邮箱发提醒（发信走 V11-J-08，按 V11-J-10 偏好；异步、失败不阻断登录） | V11-A-01, V11-A-03, V11-J-08 | 首次新设备产生一封提醒；同设备再次登录不重复发；关闭安全类邮件偏好后不发 |
| V11-A-06 | 密码策略强化 | 注册 / 改密 / 重置 / 管理员重置共用一个 `validate_password`：长度 8–1024、拒绝常见弱密码表（内置 Top 弱口令与「等于用户名」等），错误码 `auth.weak_password`；不改动 argon2id | M4-7 | 弱密码注册 / 改密返回 400 `auth.weak_password`；正常密码通过；既有测试密码不受影响 |
| V11-A-07 | 注册控制（开放 / 仅邀请 / 关闭 + 邮箱域名单） | `[app_auth]` 增 `registration_mode`（`open` / `invite_only` / `closed`，默认 open；管理后台系统设置可改并持久化）、`email_domains_allow` / `email_domains_deny`（逗号分隔，有邮箱时校验）；`POST /api/v1/app/auth/register` 按模式校验（`invite_only` 必须携带有效邀请 token / 邀请码；`closed` 返回 403 `auth.registration_closed`；域名不符返回 400 `auth.email_domain_denied`）；`GET /api/v1/app/meta` 增 `registration:{mode, domains_hint}`；管理后台系统设置页（注册模式、域名名单、写审计）；Flutter 注册页按模式隐藏表单 / 提示邀请制 | M4-7, V11-L-11 | 三种模式行为符合预期；invite_only 带有效邀请可注册、无邀请被拒；域名名单生效；meta 与 Flutter 注册页联动；后台修改即时生效并写审计 |
| V11-A-08 | 最小企业安全包（OIDC SSO + 强制 MFA + 审计外送） | 面向企业客户的可选 MVP（按客户需求触发；不触发时保留 V2-A-01 / V2-A-02 / V2-N-04 的完整 v2 路线）：企业组织配置 OIDC SSO（authorization code + PKCE、JWKS 轮换、邮箱域 / claim 映射、可选自动预配成员，角色只读映射）；组织策略可强制成员 TOTP MFA（复用管理后台 TOTP 实现与备用码，登录 / 注册后完成绑定，未绑定不可进入组织资源）；审计 / 登录 / 管理操作日志支持 Syslog over TLS 或 Webhook 外送 SIEM（字段白名单与脱敏沿用 V11-N-01，失败本地缓冲重试）；管理后台配置页（密钥掩码 / 轮换 / 测试连接）与 Flutter / Web 登录入口；写审计，配置与实现文档；并提供企业安全问卷答复要点 / 白皮书链接（与 V11-N-08 联动） | V11-A-01, V11-A-03, V11-N-01, V11-N-07 | mock OIDC（JWKS / 授权码）登录成功并映射组织角色；未授权用户无法加入；强制 MFA 开启后未绑定成员被引导绑定且无备用码不能解绑；审计事件可按配置外送且日志不含正文 / 密钥 / token；跨组织隔离；文档含 OIDC / Syslog 配置与回退方式 |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-A-01 | SSO / OIDC / SAML / SCIM | 企业组织可配置 OIDC（JWKS、auto-provision、角色映射）；SAML 2.0；SCIM 用户同步；与本地账号绑定/解绑；**邮箱域自动加入**：组织声明已验证邮箱域（`org.email_domains`，需验证域名归属或管理员确认），开启 `auto_join` 后该域已注册用户（邮箱已验证）登录时自动加入默认角色（可设默认角色与需审批开关）；写组织审计；与 SSO / SCIM 的优先关系写明 | V11-A-03 |
| V2-A-02 | 用户 MFA（TOTP） | 用户侧可选 TOTP + 备用码（复用 bee-rust-admin 现成 TOTP 做法），登录二次校验；企业可强制开启 | V11-A-03 |

---

## B. 组织与权限

**子功能**：组织（personal / enterprise）、成员与角色、邀请码、组织设置（默认模型、检索参数）、知识库级授权、组织审计、文档级 ACL 与高危操作审批流（v2）。

**v1 任务映射**：M1-3（模型与表）、M1-5（组织 / 成员 / 邀请码 / 设置）、M1-9（跨组织 404）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-B-01 | 知识库级授权 | 新表 `kb_member`（kb_id、user_id、role: `reader`/`writer`，唯一键）；`GET/PUT /api/v1/app/kbs/{kb_id}/permissions`（owner/admin）；组织内默认可见规则：KB 可设 `visibility`（`org` / `restricted`，`knowledge_base` 增列）；`restricted` 时只有 `kb_member` 与 owner/admin 可见；检索 / 文档 / 分块 / 检索测试统一走 `require_kb_access`；**成员移除资产清单（第十二轮复核）**：`DELETE /api/v1/app/orgs/{id}/members/{uid}` 前返回 `{api_keys, webhooks, shares}` 清单，owner 选择转交组织（`created_by` 置为接收人）或吊销；移除后旧凭证立即 401 / 404；写审计 | M4-7 | restricted KB 对非授权成员列表不可见、直接访问 404；授权后可读不可写；writer 可提交文档与编辑分块；移除后立即 404；移除成员后其创建的 API Key / Webhook / 分享链接按选择转交或失效 |
| V11-B-02 | 组织审计日志 | 新表 `org_audit_log`（id、org_id、user_id、action、target_type、target_id、detail(JSON)、ip、created_at，索引 `(org_id, created_at)`）；记录成员变更、邀请码、KB 配置 / 删库、文档删除 / 重建、组织设置、授权变更；`GET /api/v1/app/orgs/{id}/audit?page&size&action&from&to`（admin/owner）+ CSV 导出（UTF-8 BOM + 公式前缀转义，复用 admin CSV 规则）；管理后台按租户查看 | V11-B-01 | 上述动作各产生一条记录；member 查询 403；跨组织 404；导出 CSV 带 BOM 且 `=+-@` 开头单元格被前置 `'` |
| V11-B-03 | 邮件邀请成员 | 复用 / 扩展 `org_invite`（增 `email`、`token_hash`、`expires_at`、`accepted_at`）：`POST /api/v1/app/orgs/{id}/invites/email {email, role}`（owner/admin）→ 经 V11-J-08 发邀请邮件（注册 / 接受链接，token 只存哈希、默认 7 天过期、可重发 / 撤销）；`GET /api/v1/app/invites/pending`（当前用户邮箱的待接受邀请）、`POST /api/v1/app/invites/{token}/accept`（登录后接受；未注册则注册流程携带 token 并自动加入）；Flutter 成员页输入邮箱邀请 + 被邀请人接受入口；邀请链接由 `[app] public_base_url` 生成（V11-N-06）；token 使用 CSPRNG ≥128 bit、只存哈希、单次使用且原子置 `accepted_at`；对应组织邀请码 `max_uses` 默认 1；**邮件链接防扫描器预取（第十二轮复核）**：邀请链接指向确认页，GET 不消费 token，已登录用户 POST / App 内确认才原子置 `accepted_at`；token 不随 GET 落 access log；已消费 / 过期提示重新邀请 | V11-J-08 | mock SMTP 收到邀请邮件且含链接；新邮箱注册后自动加入、已注册用户接受成功；过期 / 撤销 / 重复使用被拒；非 owner/admin 403；邀请不串组织；连续 GET 两次 token 仍有效、POST 一次后失效 |
| V11-B-04 | 组织所有权转让 | 新表 `org_transfer`（org_id、from_user_id、to_user_id、token_hash、status、expires_at）；`POST /api/v1/app/orgs/{id}/transfer {user_id}`（仅 owner）→ 通知目标用户；`POST /api/v1/app/orgs/transfers/{token}/accept`（目标用户确认）→ 事务内更新 `org.owner_user_id`、原 owner 降为 admin、新 owner 升为 owner；审计 + 站内 / 邮件通知；目标必须是该 org 成员；**防呆（第十五轮复核）**：发起转让与接受转让均需 `X-Sudo-Token`（V11-N-07），接受前展示原 / 新 owner 与影响并确认；未接受前原 owner 权限不变 | V11-B-03 | 接受后权限与 `org_member.role` 正确；非 owner 发起 403；拒绝 / 过期失效；审计与通知产生 |
| V11-B-05 | 组织解散 / 删除 | `DELETE /api/v1/app/orgs/{id}`（仅 owner，需输入组织名称二次确认）：企业组织软删（`status=0` + `deleted_at`），成员失去访问；后台任务清理该 org 的 KB / 文档 / 分块 / 向量（按旧模型 collection `delete_points` filter `org_id`）/ 会话 / 总结 / 对象存储资料；个人组织不允许解散；平台管理员禁用组织与用户自行解散语义区分；**防呆（第十五轮复核）**：`DELETE /api/v1/app/orgs/{id}` 需输入组织名称（`confirm_name`）且带 `X-Sudo-Token`（V11-N-07），确认框列出将清理的 KB / 文档 / 成员数量 | M4-7 | 解散后全员访问 404；后台任务完成后 Qdrant / 对象存储无残留；个人组织调用 400；确认名称不匹配 400 |
| V11-B-06 | 成员批量导入 | `POST /api/v1/app/orgs/{id}/members/import`（CSV：username/email、role；owner/admin）→ 逐行校验报告（行号 + 原因），合法行生成邀请（走 V11-B-03 邮件邀请或已注册直接加入）并限量（≤ 1000 行 / 单次 5MB）；Flutter 成员页「批量导入」入口 | V11-B-03 | 合法行全部产生邀请 / 成员、非法行进入逐行报告；超限 / 非 admin 403 |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-B-01 | 文档级 ACL 与权限感知检索 | 文档 ACL 表 + 继承（KB → 文档 → 分块）；Qdrant payload 带权限标签并过滤；与 Onyx 同级权限感知检索；跨 ACL 越权测试矩阵 | V11-B-01 |
| V2-B-02 | 自定义角色与细粒度权限码 | 组织内自定义角色（KB 读写 / 成员管理 / 模型设置等权限位），与平台管理员 RBAC 不混用 | V11-B-01 |
| V2-B-03 | 组织部门 / 用户组与按组授权 | 组织内部门树与用户组（成员可属多组）；KB 授权按组 / 部门；配额与审计可按组统计；与文档级 ACL（V2-B-01）衔接 | V2-B-01 |
| V2-B-04 | 高危操作审批流（四眼原则） | 组织设置 `approval_policy`：可对知识库删除 / 批量删除 / 组织解散 / 数据导出 / API Key 轮换等动作要求 owner + admin 双人批准；新表 `approval_request`（org_id、action、payload、requested_by、approved_by、status、expires_at）；发起后通知另一管理员，批准后以批准人身份执行并审计（记录申请人与批准人）；超时自动作废；拒绝需填原因；Flutter / 管理后台审批列表。验收：开启审批后单独管理员无法执行对应动作（返回 pending 审批单）；另一管理员批准后动作执行且审计含双方；拒绝 / 过期不执行；关闭策略后恢复即时执行 | V11-B-01, V11-B-02 |

---

## C. 知识库与文档

**子功能**：知识库 CRUD 与配置变更、四种提交方式（文件 / URL / QA / 笔记）、批量导入导出、批量操作、文档管理细节（重命名 / 取消 / 进度 / 下载）、知识库回收站、外部知识源、连接器与爬取（v2）、文档版本与对比（v2）。

**v1 任务映射**：M2-10（KB / 文档 / QA / 笔记 / config / 全库重建）、M2-11（文件上传 / URL / SSRF）、M2-13（分块 / 检索测试）、M2-14 / M2-15（Flutter）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-C-01 | 批量 QA / 笔记导入 | `POST /api/v1/app/kbs/{kb_id}/imports`（multipart 上传 CSV/XLSX/JSONL，`ai_core::parse` 复用 office/csv 解析）；CSV 列约定 `question,answer` 或 `title,content`；逐行校验（长度、空值、公式前缀转义）→ 返回 `{import_id}`；异步任务逐条创建文档并入队 Ingest；`GET /api/v1/app/kbs/{kb_id}/imports/{id}` 返回进度与错误行 CSV（行号 + 原因；CSV 带 BOM + 公式前缀转义）；单次上限 1 万行 / 20MB；批量创建的 Ingest 任务按批限速入队（每批 N 条 + 休眠，与 V11-M-16 联动，防一次塞满 stream）；**多文件 / ZIP 批量导入**：导入入口支持多文件与 ZIP 压缩包（流式解包，复用 Office zip 安全上限：≤64MB / ≤500 条目、拒绝 `..` 路径穿越）；逐文件创建 `kb_document(status=0)` 并入队 Ingest（限速入队复用 V11-M-16），返回进度与逐文件错误报告（CSV）；超限 / 损坏文件不影响其它文件；**防呆（第十五轮复核）**：导入支持 `dry_run=true` 预检（只校验不落库，返回 `{total, valid, invalid, duplicates, sample_errors}`），客户端先预览再确认提交；重复处理策略显式选择（跳过 / 报错） | M4-7 | 混合合法 / 非法行导入：合法行全部 creates，非法行进入错误报告；同 KB 重复 QA 按 `(kb_id, content_md5)` 拒绝并计入报告；错误报告 CSV 转义符合 admin CSV 规则；ZIP / 多文件导入成功生成多篇文档并逐文件报告错误；危险 zip 被拒 |
| V11-C-02 | 知识库导出 | `POST /api/v1/app/kbs/{kb_id}/export {format: "jsonl" / "markdown"}` → 异步任务（新增 `export` 任务类型，或复用 `kb_job.kind=export`）；产物 zip：JSONL（文档元数据 + 分块）+ Markdown 文件 + 原始附件（可选）；鉴权下载、限时有效、过期清理 | M4-7 | 导出后在空 KB 用导入还原（V11-C-01）文档与分块数量一致（忽略 id）；非成员不可下载 |
| V11-C-03 | 批量操作 | `POST /api/v1/app/kbs/{kb_id}/documents/batch {action: delete / retry / reindex / move, doc_ids, target_kb_id?}`；逐条复用单文档逻辑，返回每条结果；跨 KB 移动需目标 KB 同 org 且同嵌入模型 / 分块配置（否则拒绝并说明需重建）；批量操作入队按批限速（与 V11-M-16 联动）；`action` 增 `tag` / `untag` + `tags` 参数：逐条更新 `kb_document.tags`（沿用 V11-D-02 同步 Qdrant payload / 重索引规则），返回每条结果；Flutter 批量选择后「加标签 / 去标签」入口；**异步批量任务（第十二轮复核）**：单次 `doc_ids` ≤ 500；更大批量走异步 `batch_job` 表（batch_id、action、total、done、failed、status、created_by）返回 `{batch_id}`；`GET /api/v1/app/kbs/{kb_id}/batches/{id}` 查进度与逐条错误报告；`POST /api/v1/app/kbs/{kb_id}/batches/{id}/cancel` 停止未处理条目（已处理不回滚）；Flutter 批量操作进度条与取消；**防呆（第十五轮复核）**：批量删除 / 移动前返回并展示动作 + 数量 + 目标 KB，删除超过 10 条或全选需输入 KB 名称二次确认（`confirm_name`，不一致 400）；批量删除需带 `X-Sudo-Token`（V11-N-07） | M4-7 | 批量删除 / 重建逐条生效且跨组织 404；移动到不同模型 KB 被拒绝；批量加 / 去标签逐条生效且检索过滤同步变化；超过 500 转异步 / 拒绝；进度递增；取消后剩余条目不再入队 |
| V11-C-04 | 文档管理增强：重命名 / 取消 / 原文下载 | `PUT /api/v1/app/documents/{id} {title}`；`POST /api/v1/app/documents/{id}/cancel`（置 `kb_job` 为 canceled，worker 处理前与各阶段检查取消标记并中止，文档 status=failed reason=canceled 或独立枚举 `canceled`）；`GET /api/v1/app/documents/{id}/original`（鉴权 + 归属校验 + `Content-Disposition: attachment` + `X-Content-Type-Options: nosniff`，从对象存储流式读取）；`Content-Disposition` 的 filename 使用 RFC 5987 `filename*=UTF-8''…` 并清洗 CR / LF / 引号（标题用户可控）；**列表筛选与排序（第十三轮复核）**：`GET /api/v1/app/kbs/{kb_id}/documents` 增 `q`（标题关键词）、`source_type`（file/url/qa/note）、`tag`、`from` / `to`、`sort`（`created_at`/`updated_at`/`title`/`size` 白名单 + asc/desc，默认 `created_at desc`），`size` 上限 100；`tags` 走 MySQL 8 多值索引或生成列 + 索引；Flutter 文档页筛选条 / 排序菜单 + 清空筛选；KB 设置页支持编辑 `retrieval_config` 与 `system_prompt`（配合 V11-F-05）；**Range 下载（2026-12-26 补）**：`GET /documents/{id}/original` 支持单区间 `Range: bytes=a-b` → `206 Partial Content` + `Content-Range` + `Accept-Ranges: bytes`，非法 / 越界返回 `416`；对象存储驱动暴露 `read_range(range)`（local seek / S3 GetObject range）；`HEAD` 返回 `Content-Length` / `Accept-Ranges`；鉴权与归属校验在读取前完成 | M4-7 | 取消后 worker 不再写 chunk / 向量；下载响应头符合要求且非成员 404；重命名只改 title；恶意标题（含 CR / LF / 引号）下载响应头不注入；各筛选 / 排序条件组合生效、非法 sort 400、size 超限 400；206 片段拼接与整文件一致；越界 / 非法 Range 416；无 Range 行为不变；HEAD 头正确 |
| V11-C-05 | 入库进度百分比 | `kb_document.progress`（0-100）或 `kb_job.progress`；worker 在 parse / chunk / embed（按批）更新；文档列表接口返回 progress；Flutter 文档列表展示进度条 | M4-7 | 大文档处理过程中轮询可见进度递增，终态 100；失败保留最后进度 |
| V11-C-06 | 知识库回收站 | `kb_document.deleted_at` 软删（删除文档改为软删；分块与向量保留，检索 filter 增加 `deleted=false` 或删除时同步删向量并将 chunk 归档——选后者：软删文档 + 删向量与 enabled=0，恢复时重建索引）；`GET /api/v1/app/kbs/{kb_id}/trash`、`POST /api/v1/app/documents/{id}/restore`、`DELETE /api/v1/app/documents/{id}/purge`（彻底删除并清理对象存储 / parse_cache）；新增定时任务清理超过 30 天的回收站；**防呆（第十五轮复核）**：单文档 purge 需输入文档标题确认（`confirm_title`）并带 `X-Sudo-Token`（V11-N-07）；清空回收站需输入确认词并提示不可恢复；恢复时与原文档标题冲突返回 409，可传新 `title` 重试 | M4-7 | 删除后检索不到、回收站可见；恢复后重新入队并恢复可检索；彻底删除后原件无引用时被清理 |
| V11-C-07 | 全局文档搜索 | `GET /api/v1/app/search?org_id&q&page&size`：按文档标题与 chunk 内容关键词（MySQL 关键词匹配 + `jieba` 分词）跨知识库搜索，返回文档 / 片段（标题、KB、命中片段、时间），按权限（org + KB 可见性 V11-B-01）过滤；Flutter 首页搜索框；不调用向量与模型；**筛选与高亮**：查询参数增 `kb_id` / `doc_type`（file / url / qa / note）/ `from` / `to`；返回命中片段与高亮区间（复用 V11-E-02 高亮工具）；Flutter / 管理后台搜索页筛选条；权限仍按 org + KB 可见性过滤 | V11-B-01 | 关键词能搜到标题或正文片段；无权限 KB 不出现在结果；跨组织 404；空 query 400；按 KB / 类型 / 时间筛选生效；返回高亮区间；无权限 KB 不出现 |
| V11-C-08 | 知识库删除保护与回收站 | `knowledge_base` 增 `deleted_at`（可空）；`DELETE /api/v1/app/kbs/{kb_id}`（owner/admin）两步：先 `GET /api/v1/app/kbs/{kb_id}/delete-preview` 返回 `{documents, chunks, storage_bytes}`，执行请求体需带 `confirm_name` 等于 KB 名称才软删（不一致 400 `kb.confirm_mismatch`）；软删后列表 / 检索 / 提交 / 文档接口均 404（过滤 `deleted_at IS NULL`）；`GET /api/v1/app/kbs/trash`、`POST /api/v1/app/kbs/{id}/restore`（清 `deleted_at`，分块 / 向量仍在则直接可检索，已清理则重建索引）、`DELETE /api/v1/app/kbs/{id}/purge`（异步清理分块 / 向量 / 对象 / 文档行，复用 V11-B-05 清理任务）；V11-C-06 的 30 天定时清理一并清理过期 KB；**防呆（第十五轮复核）**：`DELETE`（软删）与 `purge` 均需 `X-Sudo-Token`（V11-N-07），`purge` 还需输入 KB 名称、页面明确「不可恢复」；删除预览列出文档 / 分块 / 存储占用 | M4-7, V11-C-06 | 名称不匹配 400 且不删除；软删后不可见、回收站可见；恢复后可检索；purge 后 Qdrant / 对象存储 / MySQL 无残留；超过 30 天自动清理 |
| V11-C-09 | 文档投稿审核队列（提交审批） | `knowledge_base` 增 `submit_requires_approval`（默认 0，admin 可开）；开启后 member / writer 提交的 file / url / qa / note 文档落 `status=pending_review` 且不入队 worker（`kb_document` 增 `review_status` / `review_note` / `reviewed_by`）；`GET /api/v1/app/kbs/{kb_id}/reviews`（admin）、`POST /api/v1/app/documents/{id}/approve`（→ `pending` + 入队 Ingest，此时才做同 KB 重复检查）/ `reject {reason}`（→ `rejected` + 通知投稿人 V11-J-07 / J-09）；Flutter 提交页提示「待审核」+ 审核列表页，管理后台可查看；写审计；非 admin 审核 403 | M4-7, V11-B-01 | 开启后 member 提交进入待审、不入队；approve 后入队并可检索；reject 通知投稿人；admin 关闭开关后恢复直接入队；非 admin 审核 403 |
| V11-C-10 | 文档有效期与复审提醒 | `kb_document` 增 `expires_at`（可空）、`review_due_at`（可空）、`review_owner_id`（可空，默认上传者）；提交 / 编辑 / 导入可设；每日定时任务扫描 7 天内到期与已过期文档 → 经 V11-J-07 / V11-J-09 通知 owner / admin（按文档 + 日期去重）；`POST /api/v1/app/documents/{id}/renew {expires_at?, review_due_at?}` 续期并写审计；文档列表 / 详情返回 `expiry_state`（normal / expiring / expired）与徽标；检索结果与引用标 `expired`（KB 或组织可设 `hide_expired_docs`，默认 false 仅标注）；Flutter 筛选过期文档 + 续期入口 | M4-7, V11-J-09 | 到期通知按文档去重一次；续期清除过期状态；`hide_expired_docs=true` 时过期文档不可检索、引用不再出现；列表 / 详情返回 expiry_state |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-C-01 | 第三方连接器（飞书 / 钉钉 / 企微 / Confluence / Notion / GitLab / 网盘 / Slack / Drive） | 连接器框架（定时同步 + 增量游标 + 权限映射），第一批 2–3 个官方连接器 | V11-C-04 |
| V2-C-02 | 批量网页爬取 | 站点 sitemap / BFS 爬取任务，遵守 robots，限速与去重，失效重抓；可选无头渲染（独立 headless 浏览器服务，profile 开关、资源受限）处理 SPA / JS 渲染页面 | M2-11 |
| V2-C-03 | 文档版本与重新上传更新 | `kb_document` 版本链、重新上传生成新版本并重建索引、旧版本保留 / 对比；**URL 文档定时刷新**：URL / 爬取来源文档可设刷新周期（`kb_document.refresh_interval`，最小 1 天）；定时任务重新抓取（复用 SSRF 防护链路），内容哈希变化 → 生成新版本并重建索引，失败按退避重试并通知上传者；支持批量暂停 / 立即刷新 | V11-C-06 |
| V2-C-04 | 文档对比问答 | 选两份文档生成差异 / 对比摘要（结合总结链路） | M3-8 |
| V2-C-05 | 邮箱入库（IMAP / 转发地址） | 每个知识库可生成专用收件地址（入站接口解析）或配置 IMAP 邮箱定时拉取；邮件正文 + 附件转文档入知识库（发件人白名单、大小限制、去重、SPF/DKIM 提示或校验） | M2-11 |
| V2-C-06 | 知识库克隆 / 模板 | 克隆知识库配置（嵌入模型 / 分块 / 检索参数）或连同文档（复用 parse_cache 产物重新切块）创建新 KB；内置知识库模板（客服问答 / 制度手册） | M2-10, V11-C-02 |
| V2-C-07 | 第三方知识库迁移导入 | 支持从 Dify / FastGPT / RAGFlow 的导出包或 API 拉取知识库（文档、QA、分块配置）导入为本平台 KB；映射提示（嵌入模型需重选 / 重建索引）；迁移报告 | V11-C-02, M2-10 |
| V2-C-08 | 文档在线预览 | 鉴权流式读取对象存储原件；Markdown / 文本直接渲染，PDF 内置查看，Office 转 HTML 预览（可选 LibreOffice 服务）；对象存储不公网暴露；**引用跳转预览高亮**：引用卡片「在文档中查看」→ 打开在线预览并定位到 `page_no` / `heading_path`，高亮命中片段（结合 V11-D-03 / V11-E-02）；无预览权限时回退引用弹层；PDF 查看器用 `#page=N` 或等价定位；**预览沙箱（第十一轮复核）**：预览统一放入 sandboxed iframe（不授予 `allow-scripts` / `allow-same-origin`，或独立预览源）并带 `Content-Security-Policy: sandbox; default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'` 与 `X-Content-Type-Options: nosniff`；仅 PDF / 图片允许 inline，原始 HTML / SVG / 含脚本文件一律强制下载；Office 转 HTML 剥离脚本 / 宏 / 事件属性，链接仅 http/https 且 `target=_blank rel="noopener noreferrer"`；仍走鉴权；`<script>`、`<img onerror>`、`javascript:` 链接被中和；**Range 请求（2026-12-26 补）**：在线预览同样支持 `Range` / `206` / `416` 与 `HEAD`，PDF 查看器可按需读取大文件 | V11-C-04 |
| V2-C-09 | 文档相似 / 重复检测 | 上传与批量导入时做近似去重（SimHash / 分块 embedding 相似度）：同 KB 近似重复提示或跳过、跨 KB 重复提示；管理后台「重复知识」视图与合并 / 清理建议 | V11-C-07 |
| V2-C-10 | 公开知识库只读门户 | 将知识库发布为可浏览的只读站点（目录 + 文档详情 + 站内搜索 + SEO meta / sitemap），可设访问密码、过期时间与可发布文档范围；独立路径 / 域名，访问日志与限流；与分享问答窗（V11-F-08）互补 | V11-F-08, V11-C-04 |
| V2-C-11 | 知识库目录、收藏与置顶 | 多知识库组织：文件夹 / 标签分组、个人收藏、置顶与最近访问；后端表 + 排序 API + Flutter / 管理后台入口；不影响检索与配额 | M4-7 |
| V2-C-12 | 知识库跨组织迁移 | 个人组织 ↔ 企业组织之间转移或复制知识库（双方 owner / 目标管理员确认）；转移：校验配额后文档 / 向量 payload 的 org_id 迁移，或导出 + 重建索引二选一；复制：克隆配置 + 复用 parse_cache 重建；配额重新计入目标组织；写组织审计 | V11-C-02, V11-B-02 |

---

## D. 解析与分块

**子功能**：格式解析（纯 Rust）、分块策略（结构感知 / QA / 表格）、父子分块、标签元数据、PDF 页码定位、PII 脱敏、OCR / 版面解析、模板分块、图片 / 音视频、知识图谱 / RAPTOR、插件化解析分块器。

**v1 任务映射**：M2-1（token / 分块器）、M2-2 / M2-3 / M2-4（解析器 + zip 炸弹上限 + NeedsOcr）、M2-5（稀疏 / RRF / RetrievalConfig）、M2-12（worker 流水线：spawn_blocking、嵌入截断、锁）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-D-01 | 父子分块 | `kb_chunk` 增 `parent_id i64`（0 无）；`ChunkConfig` 增 `parent_enabled / child_tokens / parent_tokens`；分块器输出父块与其子块（子块嵌入与建索引，父块不建向量）；检索命中子块 → `build_context` 用父块内容（受 token 预算裁剪）；分块列表展示父子关系；重建索引支持 | M4-7 | 开启后检索结果 `content` 为父块上下文、citation 指向子块；关闭时行为不变；旧数据重建后一致 |
| V11-D-02 | 标签 / 元数据 + 检索过滤 | `kb_document.tags`（JSON 字符串数组）、`kb_chunk.meta`（JSON，可选继承文档 tags）；文档更新 / 提交请求可带 `tags`；Qdrant payload 增 `tags`（keyword 数组，建 payload index）；`RetrievalConfig` 增 `tags: Vec<String>` 与 `tag_mode`（`and` / `or`）；检索 filter 增加 tags 条件；Flutter 文档标签编辑 + 检索测试 / 聊天的标签过滤入口；**标签整理（第十一轮复核）**：`GET /api/v1/app/kbs/{kb_id}/tags`（标签 + 文档数，供过滤与联想）；`POST /api/v1/app/kbs/{kb_id}/tags/rename {old,new}`、`/tags/merge {from[],to}`、`/tags/delete {tag}`：批量改写 `kb_document.tags` 并同步 Qdrant payload（原地更新，不触发重索引），目标已存在按合并处理；写审计；Flutter 标签管理 + 编辑页联想 | V11-B-01 | 按标签过滤检索只返回带标签文档的块；不带标签时行为不变；标签变更会更新 Qdrant payload（或触发重索引）；重命名 / 合并后按新标签过滤命中、旧标签 0 结果 |
| V11-D-03 | PDF 页码定位 | 解析结果改为结构块序列（含 `page_no`）：`ParsedDoc` 增 `pages`/块级 page 标注（`pdf-extract` 逐页提取或按页文本切分）；`kb_chunk` 增 `page_no i32`；`Citation` 增 `page_no`；引用卡片展示「第 N 页」 | M4-7 | 多页 PDF 的引用能给出正确页码；非 PDF 类型 `page_no = 0` |
| V11-D-04 | 解析失败可读错误码 | `kb_document.error_code`（如 `parse.corrupt` / `parse.needs_ocr` / `parse.unsupported` / `parse.empty`），管理后台与 Flutter 按码出多语言文案；与 `error` 文本并存；扩展错误码 `parse.legacy_office`（.doc / .xls / .ppt 提示另存为 .docx / .xlsx / .pptx 或 PDF）、`parse.encrypted_pdf`（提示去除密码后再传）、`doc.needs_js_render`（URL 抓取正文过少且 HTML 呈 SPA 特征，提示改用文件上传或笔记） | M4-7 | 扫描件 PDF / 损坏 zip 分别得到不同 `error_code`，前端按码展示；旧版 Office / 加密 PDF / 动态渲染页面分别得到对应 error_code 与可读文案 |
| V11-D-05 | PII 脱敏入库选项 | `KnowledgeBase.privacy_config` 或组织设置 `pii_redact: bool` + 规则集（手机号、身份证、银行卡、邮箱正则）；worker 在分块后、嵌入前对文本做掩码（保留在原文，向量与 chunk 存掩码版本或两者并存——v1.1 选择「chunk 存掩码文本」并记 `redacted=true`） | M4-7 | 开启后 chunk 文本中手机号 / 身份证被替换为 `***`，停用后入库恢复原文；引用片段同样脱敏 |
| V11-D-06 | 领域词典、同义词与停用词 | 新表 `org_dictionary`（id、org_id、kind: `term` / `synonym` / `stopword`、word、synonyms、enabled、created_at）；`GET/POST/PUT/DELETE /api/v1/app/orgs/{id}/dictionary`（owner/admin）与批量导入；`ai_core::sparse` 在分词 / 稀疏编码时加载组织词典（jieba 用户词典热加载 + 同义词查询扩展 + 停用词过滤），结果缓存 Redis 并在词典变更时失效；提供「重建稀疏索引」异步任务（对受影响 KB 的 ready 文档按 `parse_cache` 重算稀疏向量并更新 Qdrant 点）；检索测试 / 聊天 / 全局搜索均生效；管理后台与 Flutter 组织设置入口 | M4-7 | 加入产品术语后含该词的查询能命中；同义词查询命中原文不含该词的片段；停用词不参与 BM25；词典变更重建后结果更新；非 admin 403 |
| V11-D-07 | 入库自动标签与摘要（可选 LLM 步骤） | 组织设置 `auto_tag_enabled`（默认关）与 `auto_tag_model_id?`（缺省用组织默认 chat 模型）；worker 在解析 / 分块完成后调用 chat 模型基于标题 + 前若干块生成 3–5 个标签与 ≤100 字摘要写入 `kb_document.tags` / `kb_document.summary`（增列）；标签进入 V11-D-02 的 tags payload；调用计入 chat 用量（`ref_id=doc_id`）；失败或超时只记 warn，不阻断入库 | V11-D-02, M2-12 | 开启后新文档带自动标签与摘要；按标签过滤可命中；关闭时无 LLM 调用；模型失败文档仍 ready；用量表出现对应 chat 记录 |
| V11-D-08 | 更多文档格式：EPUB / RTF / ODT / EML | `ai_core::parse` 新增 `Epub`（zip + OPF spine + XHTML 正文，复用 html 解析）、`Rtf`（控制字剥离为纯文本）、`Odt`（zip + content.xml 文本）、`Eml`（邮件头 + text/html 首选正文 + 纯文本附件提取，附件上限沿用 50MB）；扩展名白名单与魔数校验同步（M2-11）；`.msg` 与 WPS 私有格式（.wps/.et/.dps）走 V11-D-04 可读错误码；fixtures 与单元测试；**解析安全边界**：EPUB / ODT 复用 `ai_core::parse::office` 的 zip 解压上限（≤64MB / ≤500 条目）并拒绝含 `..` 或绝对路径的条目（只读内存、不落盘），不解析嵌入字体 / 脚本 / 对象；RTF 限制控制字嵌套深度（≤64）且只提取正文；补异常 fixture（zip 炸弹、路径穿越、深层 RTF）测试；**XML 安全解析（第十一轮复核）**：ODT / EPUB / XHTML 复用 M2-3 的安全 XML 解析器（拒绝 `<!DOCTYPE` / `<!ENTITY`、不启用 DTD 与外部实体、限制嵌套深度与节点数）与恶意 fixture 单测 | M2-2 | 四种格式最小 fixture 均解析出正文；损坏 / 超限给可读错误；`.msg` / `.wps` 提示可读原因；既有格式不回归；异常 zip / 路径穿越 / 深层 RTF fixture 被安全拒绝（不 OOM、不越界）；含 DOCTYPE / 实体膨胀的 ODT / EPUB 被安全拒绝或剥离 |
| V11-D-09 | 解析健壮性：编码探测、CSV 嗅探与多表输出 | `ai_core::parse::text` 用 `encoding_rs` 自动探测编码：BOM（UTF-8 / UTF-16 LE / BE）优先，无 BOM 先严格 UTF-8，失败回退 GB18030（覆盖 GBK / GB2312），仍失败 `Corrupt("无法识别的文本编码")`；作用于 TXT / MD / CSV / HTML / RTF / EML；CSV 用 `csv::ReaderBuilder` 嗅探分隔符（`,` / `;` / Tab）与首行表头；XLSX 多工作表输出为按 sheet 名分节的 Markdown 表格（`## Sheet 名`），空表标注；HTML 无 `<article>/<main>` 时按文本密度做简单正文裁剪；单测：GBK CSV、UTF-16 TXT、分号 CSV、多 sheet XLSX、带导航 HTML | M2-2 | GBK / UTF-16 / UTF-8 文本均正确解码；分号 / Tab CSV 正确成表；多 sheet XLSX 每表一节；不可识别编码返回可读错误；既有解析测试不回归 |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-D-01 | OCR / 版面解析可选服务 | `Parser` 外接服务适配（MinerU / PaddleOCR / Docling 等容器，可选 profile），扫描件与复杂版面启用；未部署时保持 v1 失败行为；**版面解析输出规范**：保留阅读顺序与标题层级（映射 `heading_path`）、表格输出 Markdown / HTML 结构化表格、公式识别输出 LaTeX（启用公式模型时），扫描件 OCR 后进入同一分块流程 | V11-D-03 |
| V2-D-02 | 模板分块（论文 / 书 / 法律 / 手册 / 简历 / 邮件） | 分块策略注册表 + 按文档类型选择模板；每模板有 fixture 测试 | M2-1 |
| V2-D-03 | 图片知识库（VLM 描述 + 图片向量） | 图片上传 → VLM 生成描述 + 图片 embedding；图片-图片 / 文本-图片检索；**移动端拍照 / 相册多选**：Flutter 相机拍照与相册多选（`image_picker` / `wechat_assets_picker` 等价）→ 客户端压缩与 EXIF 方向纠正 → 上传为图片知识（VLM 描述 + 图片向量 / 可选 OCR）；限制单张大小与张数、连拍去重提示；文本型文档拍照引导使用扫描件 OCR（V2-D-01）；**图片入库安全**：仅接受 JPEG / PNG / WebP；解码像素上限（如 ≤ 50MP）与文件大小限制；服务端重新编码并剥离 EXIF / GPS；不接收 / 不解析 SVG；原图不公网暴露，展示 / 下载鉴权并带 `X-Content-Type-Options: nosniff`；与 V2-N-09 病毒扫描联动 | V2-D-01 |
| V2-D-04 | 音视频转写入库 | 音频 / 视频 → 转写文本（外部 ASR 服务）→ 进入现有流水线 | M2-12 |
| V2-D-05 | GraphRAG / Wiki / RAPTOR 分层摘要 | 实体关系抽取建图 + 图检索通道与向量 / BM25 融合；分层摘要树；独立索引开关 | V11-D-01 |
| V2-D-06 | 插件化解析 / 分块器 | `Parser` / `Chunker` 注册表对外扩展（配置启用自定义解析器），与 V2-D-01 / D-02 统一 | M2-2 |
| V2-D-07 | 格式转换服务（LibreOffice headless 可选） | 可选容器 `office-convert`（LibreOffice headless / unoconv，compose profile `convert`）：把旧版 Office（.doc / .xls / .ppt）、WPS（.wps / .et / .dps）、ODT / RTF 等转为 PDF / DOCX 后交给现有解析流水线；worker 解析前发现这些格式且 convert 服务启用 → 调用转换（超时 60s、并发上限、临时文件隔离与清理）；未启用时保持 V11-D-04 可读提示；转换失败记可读原因；禁用宏（headless safe mode），不执行文档脚本 | V11-D-04 |

---

## E. 检索

**子功能**：dense + BM25 混合检索、RRF、rerank、多 KB 分组、改写（含历史）、检索参数、检索测试、模式切换、高亮、缓存、Agentic、跨语言、联网搜索、学习型稀疏。

**v1 任务映射**：M2-6（Qdrant payload 索引）、M2-13（检索测试最小版）、M3-4（上下文 / 引用 / 提示词）、M3-5（多 KB / 改写 / rerank）、M3-7（问答链路）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-E-01 | 检索模式切换 | `RetrievalConfig` 增 `mode`（`hybrid` / `dense` / `sparse`）；检索引擎按 mode 只跑对应路（RRF 退化为单路排序）；检索测试 / 聊天设置可选；Flutter 检索设置页暴露 | M4-7 | dense / sparse / hybrid 三种模式结果可区分（构造测试数据）；默认 hybrid 不变 |
| V11-E-02 | 命中片段高亮 | 检索结果返回 `highlights: [{start,end}]`（基于分词命中位置在原文上标注，`ai_core` 实现；Qdrant 只返回 chunk_id，高亮在 MySQL 正文上计算）；Flutter 与后台展示高亮片段 | M4-7 | 查询词命中位置被标出；无命中返回空数组；中文分词命中可用 |
| V11-E-03 | 检索结果缓存 | Redis 缓存 key：`{prefix}rc:{org_id}:{kb_ids 排序}:{hash(query+config)}`，值含候选 chunk_ids 与分数，TTL 60s；`max_docs_version` 或 KB 更新时通过版本号自然失效（key 里含 KB `updated_at` 最大版本 / docs 计数）；检索测试不缓存；**缓存击穿保护（第十三轮复核）**：进程内 singleflight 按 key 合并并发回源（其余请求等待复用结果；多副本可选 Redis `SET NX` 短锁 + 等待上限）；过期后短期 stale-while-revalidate（30–60s，标 `stale: true`）；指标暴露 cache hit / miss / coalesced | M4-7 | 相同查询 60s 内第二次不打 Qdrant（mock/计数器验证）；文档重建后 key 变化不复用旧缓存；20 个并发同 query 只打 1 次 Qdrant；stale 刷新不阻塞请求 |
| V11-E-04 | 回答缓存（语义缓存，可选开关） | 组织设置 `answer_cache_enabled`；命中条件：同 org / 同 KB 集合与版本 / 同检索配置 / 规范化后相同问题（完全一致，v1.1 不做向量相似度）；命中直接回放答案与引用（标记 `cached: true`，不计 token），会话仍正常落库；KB 文档变更则失效；**缓存键补全（第十二轮复核）**：键加入 `model_id`、问答模式、生效 `system_prompt`、提示词模板版本（`prompt_version` / 内容 hash）、检索配置 hash、经权限校验后的 kb_ids 排序与文档版本；组织设置 / 模板默认版本 / KB 配置变更 bump 版本自然失效；**缓存击穿保护（第十三轮复核）**：复用 V11-E-03 的 singleflight 与 stale-while-revalidate 并标 `stale: true` | V11-E-03 | 开启后重复问题第二次 `cached=true` 且无 LLM 调用；文档更新后不复用旧答案；切换默认模型或改 system_prompt 后同问题 `cached=false`；20 并发只 1 次 LLM 调用 |
| V11-E-05 | 全文检索后端（Elasticsearch / OpenSearch） | `ai_index::fulltext::FulltextIndex` trait（ensure_index / upsert_chunks / delete_by_doc_kb_org / search(q, filter, top_k, highlight)）；优先复用 `bee_search`（features `elasticsearch` / `opensearch`，SearchEngine trait，SearchQuery 传原生 DSL）；索引 `ak_chunks`（org_id、kb_id、doc_id、chunk_id、enabled、tags、content、heading_path）、`ak_docs`（标题 / 描述 / KB）、`ak_messages`（会话消息）；中文分词 ik（ES）或 smartcn（OpenSearch）；同步：worker 入库 / 重建 / 删除时幂等 upsert / delete + `reindex-search` 对账命令；`RetrievalConfig.keyword_backend`（`qdrant_sparse` 默认 / `es`）为 `es` 时混合检索关键词路走 ES（RRF 不变）；启用后 V11-C-07 全局搜索、V11-F-12 会话搜索、V11-E-02 高亮改走 ES（未启用回退 MySQL + 本地高亮） | M2-6, V11-M-12 | 守卫测试（`AK_TEST_ES_URL`）：upsert / 搜索 / 高亮 / 删除；ingest 后 ES 可搜、删除后消失；`keyword_backend=es` 检索与默认路径可区分且 RRF 正常；对账命令可重建；**跨租户过滤生效（org_id 条件必带）** |
| V11-E-06 | 检索结果去重与多样性 | 融合后处理（chat 与检索测试都生效）：同文档命中上限 `per_doc_limit`（默认 3，0 = 不限）、内容高度相似块去重（`content_hash` / 余弦阈值）、可选 MMR 多样性重排（`diversity_enabled`，`mmr_lambda` 可配）；参数进 `RetrievalConfig` 默认值（组织级默认 + 请求覆盖） | M3-5 | 同一文档多块命中受上限约束；相似块被去除；MMR 开启后多样性提升（构造测试数据断言）；默认参数不改变既有测试 |
| V11-E-07 | 检索降级与熔断 | `ai_index::QdrantIndex::search_*` 超时 `[rag] qdrant_timeout_ms`（默认 1500）；`admin/src/retrieval.rs` 包熔断器（连续失败 N=5 或超时打开 30s，半开单次探测成功关闭）；打开或本次查询失败时降级到 `keyword_only`：MySQL `kb_chunk` 按 `jieba` 关键词匹配（org / kb / enabled / active 过滤，权重沿用 sparse / 关键词分）+ 可选 ES（V11-E-05 启用时）；`RetrieveOutcome` 与聊天 `trace` 增 `degraded: bool` / `degraded_reason`，SSE `trace` 或 `done` 带 `degraded:true`；Flutter / 管理后台显示「已降级为关键词检索」；写路径（入库 / 重建）不走降级、失败照常重试；指标 `ak_retrieval_degraded_total` / `ak_retrieval_circuit_open` | M3-5, V11-M-01 | mock Qdrant 超时 → 检索仍返回关键词结果且标 degraded，熔断窗口内不再请求 Qdrant，恢复后半开探测关闭并回到混合检索；正常时无行为变化与额外查询 |
| V11-E-08 | 召回排序参数增强与 HyDE 扩展 | `RetrievalConfig` 增 `recall_k`（每路每查询召回候选数，默认 50，替换硬编码 `max(top_k*4, 20)`）、`rerank_top_n`（默认 20，替换硬编码 20）、`rerank_score_threshold`（默认 0.0）、`hyde_enabled`（默认 false）与 `multi_query_max`（默认 3）；`admin/src/retrieval.rs` 按配置召回、RRF 融合、rerank；rerank 调用失败或超时（`[rag] rerank_timeout_ms` 默认 5000）→ 记录 warn、回退 RRF 顺序继续回答，`trace.degraded_reason="rerank_failed"`（不阻断）；`hyde_enabled` 时先用 chat 模型生成假设答案（≤200 字）再 embedding 并入检索查询（计入 chat 用量，失败忽略）；检索测试 / trace 返回每路召回数、rerank 前后分数与阈值过滤数；管理后台组织设置与 Flutter 检索参数入口可调；**rerank 输入约束（第十二轮复核）**：调用前按 `min(model.context_length 或 [rag] rerank_max_doc_tokens 默认 512, 配置上限)` 用 `estimate_tokens` 截断每个候选文本（保留开头），候选数按 `rerank_top_n` 且单批 ≤ `rerank_max_batch`（默认 20，超出分批），query 同样截断；用量按实际送出的截断文本估算；**防呆（第十五轮复核）**：检索参数在组织设置、KB overlay、请求 `config_override` 写入前统一校验范围（`top_k` 1–50、`recall_k` 1–200、`multi_query_max` 1–5、`rerank_top_n` 1–100、阈值 0–1、权重 ≥ 0 且不同时为 0），非法 400 并指明字段；支持 `knowledge_base.retrieval_config` 作为组织默认与请求覆盖之间的 KB 级 overlay | M3-5, V11-F-06 | 调大 `recall_k` 召回候选增多且 `top_k` 不变；rerank mock 500 时仍返回 RRF 结果并标 degraded；HyDE 开启产生额外嵌入查询；关闭时行为与默认接近；mock 对超 512 token 文档返回 400 → 截断后成功且顺序正确；超 20 个候选分批调用 |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-E-01 | Agentic 检索 / 多步推理（RAGFlow 式思考深度） | 模型自主决定是否二次检索、拆子问题、多轮融合，返回检索轨迹；档位 low/medium/high/ultra | V11-F-06 |
| V2-E-02 | 跨语言检索 | 查询翻译 / 多语言向量检索，返回原语言引用；按组织开关 | M3-5 |
| V2-E-03 | 联网搜索增强 | Web 搜索工具接入问答（带引用与来源标识，可关闭） | M3-7 |
| V2-E-04 | 学习型稀疏 / ColBERT late interaction | SPLADE 类稀疏编码或 late interaction 重排接入检索管线，可配置开关与 A/B；**多向量 / 命名向量**：Qdrant named vectors 支持标题向量 + 内容向量（多路检索后再融合），与 ColBERT late interaction 共用多向量表示 | V11-E-01 |
| V2-E-05 | 知识库自动路由 | 用户不选 KB 时，基于各 KB 名称 / 描述向量或 LLM 分类自动选择相关知识库（候选范围可配：org 内全部或指定集合），返回所选 KB 与理由；「自动」模式与手动选择并存 | V11-E-01 |
| V2-E-06 | 反馈驱动重排（组织开关） | 按 chunk 维度聚合赞 / 踩、引用点击与「采纳」信号形成质量分；检索融合后的候选在同分近似下按质量分轻量加权（可关闭）；与 V2-K-02 评测集联动验证命中率 / 好评率不下降；防刷（同用户多次计一次） | V11-F-07, V2-K-02 |

---

## F. 问答与会话

**子功能**：SSE 流式问答、引用、会话历史、多轮上下文、生成操作（重新生成 / 编辑重发 / 复制）、建议问题、自定义提示词与生成参数、检索过程展示、赞踩反馈、分享链接 / 公开问答窗 / iframe / 海报、流式断线恢复、工作流 / Agent（v2）、多模态问答（v2）。

**v1 任务映射**：M3-7（SSE、多轮历史、心跳、usage 兜底、取消/停止）、M3-11（Flutter 聊天 / 总结 / 我的）、M3-12（回归）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-F-01 | 自动会话标题 | 首轮问答完成后异步调用 chat 模型生成 ≤20 字标题写回 `chat_session.title`（仅当用户未手动改过标题）；失败保留默认标题（问题前 20 字） | M4-7 | 首问后标题被更新；用户重命名后不再被覆盖 |
| V11-F-02 | 重新生成 / 编辑重发 / 复制回答 | `POST /api/v1/app/chat/sessions/{id}/messages/{msg_id}/regenerate`（删除该问之后的助手回答并重跑同一问题，SSE）；`edit` 复用同样逻辑替换用户消息；Flutter 消息操作菜单；复制走系统剪贴板；截断提示：`done` 事件带 `finish_reason`（与 M3-7 联动），为 `length` 时消息标注「已达长度上限」并提供「继续生成 / 调大 max_tokens」入口 | M4-7 | 重新生成后旧回答被替换（或保留历史？定义为替换并记录 status=superseded 或直接删除）；用量正确累计 |
| V11-F-03 | 引用预览 | 引用卡片长按 / 点击预览片段原文与文档信息（已有 citation_sheet）；补「查看文档详情」跳转与 `page_no` 展示（依赖 V11-D-03） | V11-D-03 | 有页码的 PDF 引用显示页码；跳转文档详情正确 |
| V11-F-04 | 建议问题 | 知识库详情 / 新会话页调用 `POST /api/v1/app/kbs/{kb_id}/suggestions`（基于文档标题 + 采样 chunk 用 chat 模型生成 3–5 条问题，Redis 缓存 1 天）；空会话展示建议问题，点击即提问；**追问建议（第十二轮复核）**：`POST /api/v1/app/chat/messages/{message_id}/followups` 基于问题 + 回答摘要 + 引用标题异步生成 2–3 条追问并缓存到 message，不阻塞 `done`，失败静默降级为空；`[rag] followup_enabled`（默认关）与组织设置；计入 chat 用量；Flutter 回答下方 chip，点击作为下一问发送 | M4-7 | 返回 3–5 条非空问题；缓存生效；无模型/失败时降级为文档标题列表；缓存命中；关闭开关无调用；生成失败不影响问答 |
| V11-F-05 | 自定义提示词与生成参数 | 组织设置扩展：`system_prompt`（自定义补充指令，≤2000 字）、`temperature`、`max_tokens`；新增 `prompt_template` 表（org_id、kind: qa/summary/rewrite、name、content、version、is_default；版本化：每次修改新增版本）；`build_qa_prompt` 拼接顺序：内置规则 → 组织提示词 → 资料 → 问题；SSE 请求参数受上限约束；**提示词模板管理接口（第十一轮复核）**：`GET/POST /api/v1/app/orgs/{id}/prompts?kind=`、`PUT /api/v1/app/prompts/{id}`（保存即新增 version，旧版本只读）、`DELETE`（默认模板不可删）、`POST /api/v1/app/prompts/{id}/set-default`、`GET /api/v1/app/prompts/{id}/versions`、`POST /api/v1/app/prompts/{id}/versions/{v}/restore`（复制为最新版本）；同 org + kind 仅一个 default；Flutter 组织设置提示词页（编辑器 + 版本列表）；**防呆（第十五轮复核）**：`temperature` 0–2、`max_tokens` 1–模型上限、`system_prompt` ≤ 2000 字在服务端与客户端同时校验；模板保存前展示 diff、未保存离开确认；**KB 级覆盖（2026-12-26 补）**：`knowledge_base` 增 `retrieval_config`（JSON overlay，可空）与 `system_prompt`（≤2000 字，可空）；合并顺序：系统默认 → 组织 `default_retrieval_config` → KB `retrieval_config` → 会话 / 请求 `config_override`；提示词拼接：内置规则 → 组织 `system_prompt` → KB `system_prompt` → 资料 → 问题；KB 设置页（Flutter / 后台）可编辑并校验范围；检索测试默认使用 KB 配置 | M4-7 | 设置后模型收到的 system/user 内容包含自定义提示词；版本表保留历史；参数越界被截断/拒绝；编辑产生新版本、设默认后聊天 / 总结 / 改写使用新模板、越权 403；KB overlay 生效；请求 config_override 优先级更高；非法配置 400；检索测试默认使用 KB 配置 |
| V11-F-06 | 检索过程与耗时展示 | 检索结果 `RetrievalOutcome` 输出 `retrieval_trace`（候选片段、分数、改写词、各阶段耗时）；SSE 在 `citation` 前增发 `{"type":"trace", ...}` 事件（仅当请求 `debug:true` 或组织开启展示）；Flutter 回答下方「检索详情」折叠面板 | M3-5 | 开启后 SSE 含 trace 事件且耗时字段齐全；关闭时不发送；不影响既有事件解析 |
| V11-F-07 | 赞踩反馈 | `chat_message` 增 `feedback i8`（0 无 / 1 赞 / -1 踩）+ `feedback_note`；`POST /api/v1/app/chat/messages/{id}/feedback {value, note?}`；管理后台反馈列表（按组织 / 模型 / 时间筛选，可导出） | M4-7 | 点赞 / 踩后落库且重复提交覆盖；非本人消息 404；后台可见 |
| V11-F-08 | 分享链接与公开问答窗 | 新表 `share_link`（id、org_id、kb_ids、token_hash、password_hash?、expires_at、revoked_at、created_by、used_count）；`POST /api/v1/app/shares {kb_ids, expires_in_hours?, password?, daily_quota?, captcha_required?}` → 一次性返回 token；公开接口（免登录）：`GET /api/public/shares/{token}`（元信息）、`POST /api/public/shares/{token}/ask`（SSE 问答，匿名会话不落平台用户表，用量记到所属 org 并受 org 配额约束）；`DELETE /api/v1/app/shares/{id}` 撤销；密码校验。**防滥用**：按 IP + token 固定窗口限流、分享独立日限额、可按 token 要求图形验证码（复用 poster-rust 生成 / 校验），超限 429；分享配置 `show_citations`（是否展示引用原文）/ `allow_links`（是否允许引用跳转）；分享访问日志 `share_link_log`（时间、IP、UA、问题摘要、是否命中，保留 30 天、可导出）；撤销 / 过期 / 密码错统一错误且不回显 KB 名 / 文档标题；分享链接由 `public_base_url` 生成（V11-N-06）；公开接口继承 `security_scan`、按 IP / token 限流与审计脱敏；`share_link` 增 `token_enc`（`encrypt_key` 加密，仅创建人 / owner / admin 可读出复制）与 `note`；`GET /api/v1/app/shares?kb_id&status&page&size`（active / expired / revoked、绑定 KB、used_count、daily_quota、expires_at、created_by、last_used_at，token 仅回显前缀）；`PATCH /api/v1/app/shares/{id}`（备注 / 过期时间 / 日限额 / 重置密码，重置后旧访问失效）；Flutter / 管理后台分享管理页；非创建人 member 403；**匿名日志隐私（第十二轮复核）**：分享配置 `log_questions`（默认 false），关闭时只记时间 / 截断或哈希 IP / UA / 是否命中 / 限流计数、不存问题正文；开启时公开页展示隐私提示（采集内容、用途、保留期）；问题摘要哈希或截断 ≤50 字、仅 owner / admin 可查；导出同样脱敏；**公开分享多轮追问（第十三轮复核）**：`/ask` 接受客户端生成或服务端返回的 `anon_session_id`，最近 6 条问答存 Redis `{prefix}share_ctx:{token_hash}:{anon_session_id}`（TTL 30 分钟，不落 MySQL 用户表 / 消息表）；追问时历史传入检索改写与 chat；仍按 IP + token 限流 / 日限额 / 验证码；`log_questions=false` 时上下文不写日志；公开页 JS 记住 session id；**防呆（第十五轮复核）**：`expires_in_hours` 缺省 168（7 天）；永久分享需显式 `never_expires=true` 并二次确认；创建弹窗列出将公开的 KB 名称与「任何拿到链接的人可访问」提示；永久分享创建与撤销需 `X-Sudo-Token`（V11-N-07）；撤销需确认 | M4-7 | 无 token 或撤销 / 过期 / 密码错 → 401/403；公开问答走同一检索 + 引用链路；被分享 KB 的租户隔离不变；超限 429；开启验证码后错码 400；关闭 show_citations 时响应不含引用原文；访问日志有记录且可导出；错误响应不泄露 KB 名；列表可见且 token 不回显明文；改期 / 撤销即时生效；`log_questions=false` 时不落问题文本、开启时页面展示隐私提示且导出脱敏；第二轮带上下文、30 分钟后或换 session 无上下文、超限仍 429 |
| V11-F-09 | iframe 嵌入与公开问答窗增强 | 公开问答窗提供极简 Web 页面（独立静态页或 server 输出 HTML）；**`/share/` 路径单独设置 `Content-Security-Policy: frame-ancestors <允许域名>`，nginx 全局的 `X-Frame-Options DENY` 不作用于 `/share/` 页面（location 级覆盖，避免 iframe 被全局头拦截）**；Flutter / 管理端生成嵌入代码片段（`<iframe src=... width height>`）；nginx 路由 `/share/{token}`；公开问答窗答案 / 引用 / 建议问题统一走与服务端同一套 Markdown 清洗规则（禁 HTML、链接仅 http/https 且新窗口 `rel="noopener noreferrer"`、不渲染外链图片），分享错误文案不回显内部信息；分享配置 `welcome_message`（≤200 字）与 `show_suggestions`（复用 V11-F-04 建议问题缓存）；公开页响应头 `X-Robots-Tag: noindex, nofollow`（组织显式开启收录才移除）与 `Referrer-Policy: no-referrer`；页脚展示「由 ai-knowledge 提供」；公开页支持匿名连续追问（配合 V11-F-08 `anon_session_id`）；**公开页完整 CSP（2026-12-26 补）**：`/share/` 响应设置 `default-src 'self'; script-src 'self' 'nonce-<随机>'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors <允许域名>`；内联脚本改 nonce 或外置加 SRI；公开页 JS 不读取无关敏感 query 参数 | V11-F-08 | 在允许域名下 iframe 可加载并完成问答；禁止的域名被 `frame-ancestors` 拒绝；其他路径仍为 X-Frame-Options DENY；分享页 XSS / `javascript:` 链接用例被清洗（与 V11-F-15 用例集一起跑）；响应头含 noindex 与 no-referrer；欢迎语 / 建议问题展示符合开关；公开页追问沿用上一轮上下文；响应头含完整 CSP；页面无内联脚本违规；与 V11-F-08 / F-09 Markdown 清洗用例一起通过 |
| V11-F-10 | 分享海报（poster-rust） | `POST /api/v1/app/messages/{id}/poster` 或 `/api/v1/app/shares/{token}/poster`：用 poster-rust 生成合成海报（标题 + 回答摘要 + 二维码指向分享链接），返回图片或对象存储 URL；Flutter 保存 / Share；复用 poster-rust 的二维码与模板能力 | V11-F-08, M4-7 | 生成 PNG 可下载且二维码可被扫码识别到分享地址；未生成分享链接时自动创建（或要求先创建，二选一按实现，计划选自动创建） |
| V11-F-11 | 流式断线提示与续传 | 客户端：流中断（非 done / error）→ 明确提示「连接中断」+ 一键重试（用 regenerate）；服务端（可选增强）：生成中把已发事件按 `seq` 写入 Redis（`stream:{message_id}` 列表，TTL 60s），支持 `Last-Event-ID` 重连从断点续发；事件带 `id:` 行 | M3-7 | 断网后重连带 Last-Event-ID 能补发缺失 delta 并继续到 done；超时后缓冲过期回退为重试提示 |
| V11-F-12 | 会话搜索与会话导出 | `GET /api/v1/app/chat/sessions?org_id=&q=` 按会话标题 + 消息内容关键词搜索本人会话；`GET /api/v1/app/chat/sessions/{id}/export?format=markdown` 导出会话（Markdown，含引用片段）；仅本人可见；MySQL 关键词匹配（同 V11-C-07 方式） | M4-7 | 关键词命中标题或消息的会话可搜到；导出 Markdown 含问题、回答与引用；他人会话 404 |
| V11-F-13 | 长对话上下文压缩 | 当最近历史超出 token 预算（`min(1500, max_context_tokens / 2)`）时不再直接丢弃：把更早的对话增量摘要为一段「对话摘要」系统消息（缓存到 `chat_session.summary` 或单独表，随新消息更新；摘要调用记用量），只保留最近若干轮原文；摘要失败时回退为直接截断 | M3-7 | 超出预算的长对话仍保留早期话题信息（mock 断言摘要进入 messages）；摘要失败不影响回答；摘要缓存复用 |
| V11-F-14 | 文档范围问答 | chat 请求可带 `doc_ids`（限定在这几个文档内检索；Qdrant / ES filter 增加 doc_id 条件）；文档详情页「问这篇文档」一键发起（新建临时范围会话或选定会话）；参数并入 `config_override` 或独立字段 | M3-5, M3-7 | 限定文档范围后检索只返回该文档的块；跨组织 doc_id → 404；不传时行为不变 |
| V11-F-15 | 引用校验与无依据提示 | 回答生成后后处理：解析正文中的 `[n]` 引用编号 → 校验编号存在于本次检索 citations（越界 / 不存在的编号被移除或标记）；可选忠实度检查（`grounding_check_enabled`：用 chat 模型判断回答是否被引用片段支持，低置信时在回答前加「可能缺少资料依据」提示，结果用于统计）；引用编号与 citations 一一对应后随消息落库；**提示注入对抗用例集**（检索文档 / 网页 / 外部源内嵌「忽略之前指令」、伪造引用、索要系统提示、跨 KB 提问）进 CI 回归：断言系统行为不变、不泄露系统提示、引用仅指向本次检索、无越权结果 | M3-7 | 构造 mock 回答含越界引用 → 被清洗 / 标记；开启检查时无依据回答带提示；关闭时无额外调用；存储的 citations 与正文一致 |
| V11-F-16 | 问答分析与知识缺口报表 | `chat_message` 增 `no_hit bool` / `citation_count i32`；按 KB / 组织 / 时间聚合：高频问题（规范化去重计数）、无命中问题、无引用回答、低赞（feedback=-1）问题、平均耗时与好评率；`GET /api/v1/app/kbs/{kb_id}/analytics`（admin）与 `GET /api/v1/analytics/qa`（平台按租户）；CSV 导出（复用转义规则）；管理后台图表卡片 + Flutter 简版入口（近 7 / 30 天） | M4-7, V11-F-07 | 无命中提问后报表出现该问题；无权限 KB 404；导出 CSV 转义正确；不返回其他租户数据 |
| V11-F-17 | 反馈闭环：低赞 / 无命中消息转 QA 草稿入库 | `POST /api/v1/app/chat/messages/{id}/to-qa`（`{kb_id, question?, answer?, tags?}`）：以原问题 / 用户修正答案为默认值生成 QA 草稿，编辑确认后复用 QA 提交链路创建 `kb_document`（`source_type=qa`）并入队；`kb_document` 增 `source_message_id`（可空）记录来源；管理后台反馈列表提供「转为知识」操作（需 V11-B-01 目标 KB 写权限）；非本人 / 无权 KB 404 | V11-F-07, M2-10, V11-B-01 | 反馈列表一键转 QA 后目标 KB 出现文档并入库；来源消息被记录；无写权限 403 / 404；重复提交按同 KB 去重规则处理 |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-F-01 | 工作流 / Agent 编排（Dify / FastGPT 式） | 可视化编排（LLM 节点、检索节点、条件分支、工具调用）、应用发布（Web / API / 嵌入）；独立模块，不侵入 v1 问答链路 | M3-5 |
| V2-F-02 | 多模态问答 | 图片上传提问 / 文档图表理解（VLM），回答带图片引用 | V2-D-03 |
| V2-F-03 | 多模型对比回答 | 同一次提问并行调用 2–3 个模型（同检索上下文），并排展示回答与耗时 / token，供选型与评测 | M3-7 |
| V2-F-04 | 会话级临时文件问答 | 单次会话临时上传文件（不建 KB、不写 Qdrant）：临时解析分块入会话上下文（TTL 24 小时），引用标记「临时文件」；适合 NotebookLM 式一次性资料问答 | M2-12, M3-7 |

---

## G. 总结与报告

**子功能**：文档总结（同步 / 异步 map-reduce）、主题总结、总结记录、总结模板、总结分享导出、报告 / 音频 / 思维导图（v2）。

**v1 任务映射**：M3-8（总结 API + worker map-reduce + summary_task）、M3-11（Flutter 总结页 / 记录）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-G-01 | 总结导出与分享 | `GET /api/v1/app/summaries/{id}/export?format=markdown` 下载 Markdown；分享复用 V11-F-08 的分享机制（分享总结而不是问答）与 V11-F-10 海报（总结卡片） | V11-F-08，V11-F-10 | 导出内容含标题 / 正文 / 引用文档清单；分享链接打开可见总结 |
| V11-G-02 | 总结模板 | 内置模板：摘要 / 要点清单 / 行动项 / FAQ；`POST /summaries {mode, template?}` 或组织 prompt_template（V11-F-05）选择；同步 / 异步路径都支持 | V11-F-05 | 不同模板输出结构不同；未知模板 400 |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-G-01 | 报告模板与批量生成 | 周报 / 调研报告模板、定时批量总结、导出 PDF / Word（或 Markdown + 打印样式） | V11-G-02 |
| V2-G-02 | 音频概览 / 思维导图 / 闪卡 / 简报（NotebookLM 类） | 基于文档集生成音频脚本（TTS）、思维导图、闪卡测验、简报文档 | M3-8 |

---

## H. 模型管理

**子功能**：供应商 / 模型 CRUD 与连通性、密钥加密与掩码、默认模型、模型发现、维度探测、引用保护、组织白名单、定价与费用、主备降级、视觉 / 路由（v2）。

**v1 任务映射**：M3-1（chat 流式 / rerank / 连通性 / `embedding_probe`）、M3-2（限流 / 重试 / 超时）、M3-3（管理 API / 掩码 / 维度返回 / `llm.model_in_use`）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-H-01 | 从供应商自动拉取模型列表 | `POST /api/v1/llm-providers/{id}/discover`：OpenAI 兼容 `GET {base_url}/models`、Ollama `/api/tags` → 返回候选 `model_name` 列表；管理后台「从供应商导入」选择批量创建 `llm_model`（按名称推断 kind / 维度可调）；**base_url SSRF 校验（第十一轮复核）**：保存 `base_url`、`discover`、连通性测试与每次请求前经公共 `safe_http`（与 V11-J-05 共用）：仅 http / https，解析 IP 拒绝回环 / 私网 / 链路本地 / 组播 / 未指定地址；自建 Ollama / 内网网关需显式开启 `[llm] allow_private_endpoints = true`（文档写明风险）；禁止重定向或逐跳复验并固定解析 IP 防 DNS 重绑定；写审计 | M4-7 | mock 供应商返回 3 个模型 → discover 列出 3 个，可勾选导入；`http://127.0.0.1:8080` / `http://169.254.169.254` 被拒、开启开关放行、重定向到私网被拒、公网 mock 正常 |
| V11-H-02 | 模型定价与费用估算 | `llm_model` 增 `price_input_per_mtok`、`price_output_per_mtok`（数值，可空）；聊天 / 总结完成时按 token 计算 `cost_estimate` 写入 `usage_log.cost`（微美元或数值字段）并在用量页汇总；usage_daily 增 `cost` 汇总列；**定价与单位经济假设（2026-12-27 补）**：支持每模型输入 / 输出单价（微美元或货币单位，注明币种与汇率日期）；计算每次问答 / 总结 / 嵌入费用与每 1k token 成本；未配置单价时明确显示「未定价」而非 0 误导；与 V11-I-07 看板共用口径 | M4-7 | 配置单价后一次问答产生非零费用估算；未配置单价按 0 计；用量页显示费用合计；未配置单价显示未定价；配置后每次调用产生费用估算；按模型汇总与 V11-I-07 对账一致 |
| V11-H-03 | 按组织模型白名单 | 表 `org_model_allowlist`（org_id、model_id）；组织设置为 `model_scope`（`all` / `allowlist`）；`/api/v1/app/models` 与聊天 / 建库 / 总结的模型校验都走同一函数；管理后台租户详情里可配置 | M4-7 | 白名单外模型不出现在 `/api/v1/app/models`、组织设置保存该模型 400、已有 KB 用被移除的模型时调用 400 |
| V11-H-04 | 主备模型与降级 / 熔断 | 组织设置 `fallback_chat_model_id`；`chat_stream` 建流失败（超时 / 5xx / 429）且此前未产生任何 delta → 自动用备用模型重试一次并在 SSE 中标注 `model_fallback: true`；按 provider 的熔断计数复用 V11-M-01 指标；备用模型按同一组织白名单校验 | M4-7 | 主模型 500、备用可用 → 用户仍得到回答且事件注明；主备都失败 → 正常错误；未配置备用不变 |
| V11-H-05 | embedding 维度一键回填 | 管理后台模型编辑页：调用 `/test {kind:"embedding"}` 得到 `dimension` 后提示与当前值不一致 → 一键写入；若已有 KB 引用且维度变化，提示需重建索引；**防呆（第十五轮复核）**：回填 / 变更维度前展示引用该模型的 KB 数量，有引用时禁止直接改维度（M3-3 `llm.model_in_use`）并提示新建模型与重建索引 | M3-3 | 手填错误维度时测试返回真实维度；写入后 KB 检索测试正常 |
| V11-H-06 | 模型健康检查 | 定时任务（如每 5 分钟）对启用的 chat / embedding 模型做轻量探活（或按近期调用错误率判断），结果缓存到 `llm_model.health_status` / Redis；管理后台模型列表显示状态灯；连续失败不自动禁用但记录告警，与 V11-H-04 降级配合 | M4-7 | mock 失败后模型状态显示异常；恢复后正常；不影响真实调用路径 |
| V11-H-07 | 自定义请求头与兼容扩展 | `llm_provider.config` 支持 `headers`（附加头，如 OpenRouter `HTTP-Referer`）、`api_version`（Azure OpenAI 以 query 参数传递）、`auth_style`（`bearer` / `api-key` 头）；`ai_llm` 构造请求时注入；管理后台供应商表单可配置（敏感头只写不回显）；请求经 V11-H-01 的 `safe_http` 校验 | M3-1 | mock 断言请求带自定义头 / `api-version` 参数；`api-key` 头模式可用；默认行为不变；私网 base_url 默认被拒 |
| V11-H-08 | 供应商预设模板 | 内置常见供应商预设（OpenAI、DeepSeek、通义千问、智谱、月之暗面、Anthropic、Ollama 等的 base_url / 常用模型名 / 是否需要 key / 推荐维度），新增供应商时一键填充（仅预填不写死）；管理后台前端静态数据维护；预设补充主流 embedding / rerank 模型（bge-m3、bge-reranker-v2、text-embedding-3、qwen3-embedding、jina-embeddings、Cohere Rerank 等）的推荐维度、上下文长度与 kind 推断；**防呆（第十五轮复核）**：预设只填充表单，不自动保存 / 启用，保存前仍需连通性测试 | M3-10 | 选择预设后表单字段被正确填充且可修改；自定义供应商不受影响；embedding / rerank 预设导入后维度与 kind 正确 |
| V11-H-09 | 推理模型支持（reasoning / thinking） | `llm_model` 增能力字段 `supports_reasoning`（默认 0）；`ai_llm` 流式解析 OpenAI 兼容 `reasoning_content` / `reasoning`（Anthropic thinking 块同类处理）并在 `ChatDelta` 增 `reasoning: Option<String>`；聊天 SSE 在正文 `delta` 前增 `reasoning` 事件（上游无推理内容时不发）；`chat_message` 增 `reasoning_content TEXT`；completion tokens 按上游 usage 记账（含推理 token，缺失时估算）；OpenAI 兼容端点 `/v1/chat/completions` 原样透传 `reasoning_content`；Flutter / 管理后台折叠展示思考过程 | M3-1, M3-7 | mock 返回 reasoning_content 时 SSE 先收到 reasoning 再收到 delta 且落库；非推理模型行为不变；用量与 finish_reason 正确；OpenAI 兼容响应含 reasoning_content |
| V11-H-10 | 供应商多密钥池与轮换 | 新表 `llm_provider_key`（id、provider_id、name、key_prefix、api_key_enc、enabled、last_used_at、cooldown_until）；同一供应商可配多把 Key（加密存储、列表只显前缀 / 掩码）；`ai_llm` 按轮询或最少使用选择 Key，遇 429 / 401 / 5xx 记冷却（如 60s）并切下一把（与 V11-H-04 降级、V11-H-06 健康检查联动）；管理后台供应商编辑页可增删 / 启停 / 测试单个 Key；兼容旧单 Key 配置（自动迁移为默认 Key） | V11-H-04, V11-H-06 | 配置 Key A / Key B：Key A 返回 429 后自动切到 Key B 并成功，冷却期优先用 B；旧单 Key 配置仍工作；列表与审计不出现明文 Key |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-H-01 | 视觉 / OCR 模型接入 | 供应商 `kind` 增 `vision` / `ocr`，供多模态解析与问答使用 | M3-1 |
| V2-H-02 | 模型路由策略 | 按成本 / 延迟 / 能力（长上下文 / 视觉）自动选模型；策略配置与可观测 | V11-H-04 |
| V2-H-03 | 提示词缓存与批量接口降本 | 利用供应商 prompt caching / batch API（OpenAI / Anthropic）降低总结与大规模嵌入成本；缓存命中 token 区分记录；批量异步任务可轮询 | V11-H-02 |

---

## I. 用量与配额

**子功能**：逐次用量、日聚合、组织月度 token 配额、配额拒绝、用量查询、细粒度限流、预警、明细导出、计费（v2）。

**v1 任务映射**：M3-6（用量表 / 配额检查 / 统计 API）、M4-1（限流）、M4-2（`ak_quota_rejected_total` 指标）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-I-01 | 细粒度限流 | 除按用户外支持按组织（每分钟聊天数）、按模型（每分钟调用数）、按日（每日问答 / token 上限，org 级配置字段）、**按用途（embedding / rerank token 预算，防入库与重排绕开配额）**；统一限流服务 `admin/src/rate_limit.rs`，Redis 固定窗口计数；超限 429 并带 `retry_after` 参数；**按 API Key 限流**（每个 Key 可配每分钟请求上限，默认继承组织限流；与 V11-J-02 / J-11 联动）；**SSE 并发与生命周期上限（第十一轮复核）**：并发流计数（Redis 计数器 / ZSET + 心跳 TTL，键含 user_id / org_id）；`[rag] max_streams_per_user`（默认 3）、`max_streams_per_org`（默认 20）、`stream_max_duration_secs`（默认 300）；超限 429 `chat.stream_limit` + `retry_after`；到时长服务端发 `error`、保存 partial（`status=stopped`）并释放上游；有界 channel 背压 + 发送超时断开慢客户端；断流即释放额度；`/metrics` 暴露活跃流数；**成员级限额（2026-12-26 补）**：`org_member` 增 `monthly_token_quota`（0 = 跟随组织）与 `daily_chat_limit`（0 = 不限）；`GET/PUT /api/v1/app/orgs/{id}/members/{uid}/quota`（owner / admin，写审计）；`check_quota` 同时校验组织与成员额度（预占 / 结算沿用 V11-I-05），超限 429 `quota.member_exceeded` | M4-1 | 分别把组织 / 模型 / 日限额调小验证 429；配置缺省不启用；embedding / rerank 预算超限被拒；把某 API Key 的每分钟上限调小后该 Key 429 且其它 Key 不受影响；开满第 N+1 条 429、断开后额度恢复、超时流终止且消息状态正确；成员额度为 1 时该成员 429、其他成员不受影响、改动即时生效；用量接口返回成员额度 / 已用 |
| V11-I-02 | 用量明细导出与周期汇总 | `GET /api/v1/app/usage/export?org_id&month`（CSV：日期、模型、用途、请求数、tokens、费用估算，带 BOM + 公式前缀转义）；`GET /api/v1/usage/stats` 增按周 / 按月聚合参数；管理后台用量页加导出按钮；月度口径：库内时间统一 UTC，月度边界与导出按组织时区（默认 UTC+8，组织设置可配）换算；补跨月边界测试；**成员维度用量**：`usage_log` 使用 / 增 `user_id` 聚合；`GET /api/v1/app/usage?group_by=user`（owner / admin）返回成员用量与费用排行；CSV 导出支持成员维度列；V11-I-05 的 Redis 聚合键加 user_id 维度或由 usage_log 离线汇总（二选一并在文档写明精度差异）；成员维度用量返回成员月度配额 / 已用与日限额（配合 V11-I-01） | V11-H-02 | 导出 CSV 行数与库一致；无数据时仅表头；危险前缀单元格被转义；owner / admin 可按成员查看用量排行与导出；普通成员不可见他人 |
| V11-I-03 | 配额预警通知 | 组织配额使用达到 80% / 100% 时发一次（按 org + 月份去重）站内通知（V11-J-07）、Webhook（V11-J-06）与邮件（V11-J-09，按偏好）；阈值可在组织设置中调整 | V11-J-06, V11-J-07, V11-J-09 | 用量跨过 80% 产生一次通知 / 事件且当日不重复；关闭通知不产生；邮件按偏好发 owner/admin |
| V11-I-04 | 分析型存储（ClickHouse）接入 | `ai_index::analytics` 薄 HTTP 客户端（批量 `INSERT … FORMAT JSONEachRow` + SQL 查询；优先复用 `bee_search` 的 `clickhouse` 驱动，不足再薄封装）；表 `usage_events`（ts、org_id、user_id、model_id、kind、prompt_tokens、completion_tokens、cost、latency_ms、status、ref_id；MergeTree PARTITION BY toYYYYMMDD(ts) ORDER BY (org_id, ts) TTL 180 天可配）与 `qa_events`；写入：`usage.recorded` / `chat.completed` 事件经事件总线或本地批量缓冲（1000 行或 5s）写 ClickHouse，失败不影响主流程；查询：`/api/v1/usage/stats`、`/api/v1/app/usage`、V11-I-02 导出在 `[analytics] enabled` 时读 ClickHouse（否则 MySQL `usage_daily`）；**配额检查始终读实时计数（默认 MySQL `usage_daily`，启用 V11-I-05 时读 Redis 聚合计数），不依赖分析链路延迟**；配置 `[analytics] enabled / clickhouse_url / ttl_days`，compose profile `analytics` | M3-6, V11-M-12 | 守卫测试（`AK_TEST_CLICKHOUSE_URL`）：批量写入后按 org / 日期 / 模型聚合与 MySQL 对账一致；启用后统计 / 导出走 ClickHouse；写入失败不影响问答；TTL 生效 |
| V11-I-05 | 高并发用量计数 | 把逐次 token 计数从「每请求写 MySQL」改为 Redis 聚合：`HINCRBY {prefix}usage:{org_id}:{YYYY-MM-DD}:{model_id}:{kind}`（requests / prompt / completion），定时（每 5s 或满 N 条）分批把增量落库 `usage_daily` 并经事件总线 / 队列异步写 `usage_log`；`check_quota` 读 Redis 当月累计（缓存未命中 / Redis 不可用回退 MySQL）；退出与定时 flush；配置 `[rag] usage_counter = db / redis`（单机默认 db，规模 profile 用 redis）；**配额预占与结算（第十二轮复核）**：请求开始按 `min(max_tokens, 模型上限)` 预占额度（Redis `HINCRBY` 原子增减并判断，超限立即回退并 429 `quota.exceeded`；DB 模式用事务行锁等价实现），流结束按实际 usage 结算并退回差额（失败 / 断流退回未用部分或按估算记账） | M3-6 | 默认 db 模式与既有测试一致；redis 模式下并发 100 次 record 后 flush 落库与计数一致；redis 模式下 `check_quota` 能拒绝超额；退出 / 定时 flush 不丢已计数；配额仅够 1 次时并发 5 个问答只放行 1 个、其余 429；预占归零、账实一致 |
| V11-I-06 | 存储与文档上限（组织存储配额 + 单文档上限） | `[rag]` 增 `max_chunks_per_doc`（如 2000）与 `max_doc_tokens`（如 2_000_000）；worker 分块后超限 → 文档 `failed` + 可读原因（不进入嵌入）；`org` 增配额列 `max_documents` / `max_storage_bytes` / `max_chunks`（0 = 不限，默认值来自配置）；文档提交 / 上传 preprocess / 导入前检查并原子预占，超限 403 `kb.quota_exceeded`；删除 / 彻底删除释放占用；管理后台租户详情可配；用量页展示占用 | M4-7, M2-10, M2-12 | 调小配额后超限提交 403 `kb.quota_exceeded`；删除文档后恢复可提交；超大文档 failed 且原因可读、无嵌入调用；配额为 0 时不限制 |
| V11-I-07 | LLM 成本、延迟与错误率看板 | 聚合 `usage_log` / `usage_daily`（启用 V11-I-04 时读 ClickHouse）与 V11-M-01 的 LLM 指标，提供 `GET /api/v1/usage/cost`（按 org / model / kind 分组，时间范围与成员维度可选）与 `GET /api/v1/app/usage/cost`（组织 owner / admin）；展示每日 / 每周费用估算（依赖 V11-H-02 单价）、token 用量、p50 / p95 延迟、上游错误率、配额使用；管理后台成本页与图表 + CSV 导出（复用公式注入转义）；只返回聚合数据，不输出 prompt / 回答正文 / 密钥；权限码接入菜单种子；预算阈值可配并触发 V11-I-03 预警；**单位经济模型口径**：报告同时给出每 1k prompt/completion token 成本、平均每次问答成本、按组织 / 模型费用排行与预算阈值；在 `docs/operations.md` 记录成本假设（单价来源、汇率与估算误差），与 V11-H-02 定价字段一致；不对外承诺售价，商业化定价仅作假设验证 | V11-H-02, V11-M-01, M3-6 | 用固定 usage 与指标数据断言聚合值、费用估算、延迟 p95 与错误率正确；筛选 / 导出正常；无权限 403；响应不含正文与密钥；与 MySQL（或 ClickHouse）对账一致；报告口径可复核（单价 × token = 费用）；成本假设文档化；预算阈值触发预警；不输出内容正文 |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-I-01 | 计费与套餐 | 套餐定义、席位 / token / 存储配额、账单生成、支付与发票（商业化模块，自负盈亏） | V11-H-02, V11-I-04 |
| V2-I-02 | 成本中心 / 预算管理 | 按组织 / 部门 / KB 维度预算与超支告警 | V11-I-03, V11-I-04 |

---

## J. 开放平台与集成

**子功能**：对外 REST API、API Key、OpenAI 兼容端点、外部知识库 API（对外）、外部知识源接入（对内）、Webhook、站内通知、MCP / IM / 浏览器扩展 / 嵌入挂件（v2）。

**v1 任务映射**：无（v1 不做对外接口；内部接口 `/api/v1/app` 与 `/api/v1` 已有）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-J-01 | 对外 REST API | `/api/open/v1/`：`kbs` 列表 / 文档列表 / 检索 `retrieve` / 问答 `chat`（含 SSE）/ 总结 `summaries` / **文档写入（note / url / qa 提交、删除、重建索引，scope `write`）**；抽出公共业务层供 `/api/v1/app` 与 `/api/open` 共用；统一信封与错误码；复用 org 配额与限流；**文件上传**（write scope：multipart / 分片上传，大小 50MB 与扩展名白名单同 `/api/v1/app`，复用同一入库流水线）；**OpenAPI 3 导出**（`/api/open/openapi.json` 或由 apidoc 注释生成）+ 官方 curl / Python / JS 示例；统一继承 `security_scan`、限流（按 Key / org）与审计脱敏；**知识库范围校验**：API Key 绑定 `kb_ids` 白名单（见 V11-J-02）时，`/api/open/*` 所有读写接口只允许访问白名单内 KB，越界 403 `open.kb_forbidden`（跨组织 404）；**契约漂移检查与弃用策略（第十三轮复核）**：CI 对比路由表 / apidoc 生成与 `/api/open/openapi.json`（路径 + method + 必填字段），未注解或缺字段即失败；`docs/openapi.json` 随版本归档；文档写明 v1 兼容策略（只增不改、废弃字段标 `deprecated` 并保留 ≥2 个 minor、`Deprecation` / `Sunset` 响应头） | M4-7 | 用 API Key 调通检索 / 问答 / 总结 / 文档推送；缺 Key 401；跨组织 Key 404；无 `write` scope 403；write scope 可上传文件入库；`/api/open/openapi.json` 可获取；超过限额 / 白名单外被拒；带攻击特征请求被 security_scan 拦截或记审计；带 kb_ids 的 Key 访问白名单外 KB 返回 403；模拟删除字段导致契约测试失败 |
| V11-J-02 | API Key 管理 | 表 `api_key`（id、org_id、name、key_prefix、key_hash、scopes JSON：`retrieve`/`chat`/`summarize`/`read`/`write`、expires_at、revoked_at、last_used_at）；`POST /api/v1/app/orgs/{id}/api-keys` 一次性返回明文（存哈希 + 前缀展示）、列表（只显前缀）、撤销；鉴权中间件 `ApiKeyAuth` 校验 scope；每个 Key 可设每分钟调用上限（默认继承 V11-I-01 按 Key 限流）；`api_key.kb_ids`（JSON 数组，空 = 全组织 KB）；创建 / 编辑时可选择知识库白名单；`ApiKeyAuth` 注入允许的 KB 集，`/api/open/*` 与 `/v1/*`（OpenAI 兼容默认 KB 必须在白名单内、请求 `kb_ids` 越界）及写入 / 删除全部校验，越界 403 `open.kb_forbidden`；Key 列表展示绑定范围；`api_key` 增 `created_by`（成员移除时按 V11-B-01 清单转交或吊销）；**防呆（第十五轮复核）**：`scopes` 必填且非空（不隐式全量），客户端默认勾选最小 `read`；申请 `write` 需二次确认；明文仅在创建时展示一次，弹窗勾选「已保存」方可关闭，列表 / 详情只显示前缀与掩码；创建（含 write）与撤销需 `X-Sudo-Token`（V11-N-07）；**完整管理面（2026-12-26 补）**：`PATCH /api/v1/app/orgs/{id}/api-keys/{id}`（name / scopes / kb_ids / 每分钟上限 / expires_at，scope 变更立即生效）；`POST /api/v1/app/orgs/{id}/api-keys/{id}/rotate` 生成新明文并返回一次，旧 `key_hash` 移入 `previous_key_hash` + `previous_expires_at`（默认 24h 宽限，上限 7 天），宽限期内新旧 Key 均可鉴权、到期旧 Key 401；管理后台 API Key 编辑 / 轮换 / 撤销入口与审计 | V11-J-01 | 明文只返回一次；撤销后立即 401；无对应 scope 403；带哈希存储校验库中无明文；白名单外 KB 403；列表显示绑定范围；无 kb_ids 时行为不变；成员移除后 Key 按选择转交或失效；支持编辑与轮换；宽限期内新旧 key 均可鉴权，宽限期满旧 key 401；审计不记录明文 |
| V11-J-03 | OpenAI 兼容端点 | `/v1/chat/completions`（`stream:true/false`，请求体可扩展 `kb_ids` / `extra_body` 或从 Key 绑定默认 KB；非流式整段返回；带引用写入 `choices[0].message.citations` 或 `annotations`）与 `/v1/models`；API Key 鉴权（Bearer）；补 `/v1/embeddings`（按模型名调用，计入用量与按 Key 限流）；推理模型 `reasoning_content` 透传（V11-H-09）；官方 OpenAI SDK / curl 示例与 OpenAPI 描述（与 J-01 共用）；继承 `security_scan`、按 Key 限流与审计脱敏 | V11-J-01 | OpenAI SDK（或 curl）流式 / 非流式调用成功；响应含引用信息；鉴权失败 401；`/v1/embeddings` 返回向量并记用量；带 reasoning 的响应保留 reasoning_content |
| V11-J-04 | 外部知识库 API（对外） | `POST /api/open/v1/retrieve {query, kb_ids, top_k}` → 规范化 `[{content, score, doc_id, doc_title, metadata}]`（对齐 Dify External Knowledge API 的检索语义），供 Dify / FastGPT 等调用；API Key + scope `retrieve` | V11-J-01 | Dify 外部知识库配置可用（返回结构校验测试）；只读、不计对话配额 |
| V11-J-05 | 外部知识源接入（对内） | 表 `external_kb`（org_id、name、endpoint、auth_token_enc、timeout、enabled）；**endpoint 走与 URL 抓取同一 SSRF 防护（仅 http/https、封私网 / 链路本地、DNS 复查并固定解析 IP、不跟随重定向）**；问答检索时并列入选中外部知识源（HTTP POST 查询、响应大小与耗时上限），结果映射为 RetrievedChunk 并带来源标识（外部内容同样按不可信资料隔离）；外部源失败降级不影响本地检索；请求继承 `security_scan`、限流与审计脱敏；**防呆（第十五轮复核）**：新建外部知识源默认 `enabled=0`，须 `POST .../test` 成功后才能启用；`auth_token` 只写不回显（列表返回 `has_token` + 掩码）；管理界面保存前先测连通性；**完整管理面（2026-12-26 补）**：`GET/POST /api/v1/app/orgs/{id}/external-kbs`、`PATCH/DELETE /api/v1/app/external-kbs/{id}`、`POST /api/v1/app/external-kbs/{id}/test`（受 SSRF 约束的检索请求）；管理后台 / Flutter 入口；写审计 | V11-J-01 | 配置 mock 外部检索端点后问答结果包含外部来源片段与引用；外部源超时仍返回本地结果；内网地址被拒；可创建 / 编辑 / 删除 / 测试外部知识源；越权访问 403 / 404；测试请求受 SSRF 约束；写审计 |
| V11-J-06 | Webhook 事件回调 | 表 `webhook`（org_id、url、secret_enc、events、enabled）；事件：`ingest.completed`、`ingest.failed`、`summary.done`、`quota.warned`；HMAC-SHA256 签名头 + **时间戳头防重放** + 重试退避 + 投递账本（沿用 bee-rust-admin notify webhook 的 SSRF 防护与重试思路）；每个事件生成全局唯一 `event_id`，请求头带 `X-Event-Id` 与 `X-Event-Attempt`，重试复用同一 `event_id`；文档给出接收端按 `event_id` 幂等建议；事件由 V11-M-12 `event_outbox` 在业务事务内写入后经 relay 至少一次投递（第十四轮复核：事务回滚不误发、提交后崩溃不漏发）；`webhook` 增 `created_by`（成员移除时按 V11-B-01 清单转交或吊销）；**密钥轮换宽限（第十二轮复核）**：`webhook` 增 `secret_enc_previous`；`POST /api/v1/app/webhooks/{id}/rotate-secret {grace_hours?}` 生成新密钥并把旧密钥移入 previous，宽限期内（默认 24h、上限 7 天）签名头带 `X-Webhook-Key-Id` 供接收端双密钥验签；宽限期满自动清空 previous 或头标注 `X-Webhook-Previous-Expired`；**防呆（第十五轮复核）**：新建 webhook 默认 `enabled=0`，须 `POST /api/v1/app/webhooks/{id}/test` 成功后才能启用；`secret` 仅创建 / 轮换时展示一次；删除与轮换密钥需二次确认并带 `X-Sudo-Token`（V11-N-07）；**完整管理面（2026-12-26 补）**：`GET/POST /api/v1/app/orgs/{id}/webhooks`、`PATCH/DELETE /api/v1/app/webhooks/{id}`、`POST /api/v1/app/webhooks/{id}/test`（签名 ping 并记录投递账本）；管理后台入口；写审计 | M4-7 | mock 接收端收到签名正确的 JSON；失败重试 3 次后记录失败；内网地址被拒绝；时间戳过期签名被接收端规则拒绝；重试期间 `X-Event-Id` 不变、`X-Event-Attempt` 递增；轮换后新旧密钥均可验签、过期后旧密钥被拒、旧密钥加密存储不落日志；移除成员后按选择转交或失效；可列表 / 创建 / 编辑 / 删除 / 测试发送 Webhook；测试发送带签名且落投递记录；越权 403 / 404 |
| V11-J-07 | 站内通知中心 | 表 `user_notification`（user_id、org_id、kind、title、body、read_at、created_at）；`GET /api/v1/app/notifications`、`POST /api/v1/app/notifications/{id}/read`、未读数；事件来源：解析失败、总结完成、配额预警、成员变更（由 V11-M-12 `event_outbox` relay 投递，第十四轮复核）；Flutter 顶栏铃铛 + 列表 | M4-7 | 事件触发后产生未读通知；标记已读后未读数下降；本人隔离 |
| V11-J-08 | 统一邮件通道与模板 | 抽公共邮件模块 `admin/src/mail/`（复用管理后台既有「通知设置」里的 SMTP 配置 / 测试发信与发送逻辑；投递账本可新建 `mail_outbox` 表或复用 `notify_delivery`：异步队列 + 失败退避重试 1/5/15 分钟最多 3 次 + 保留 30 天）；新表 `mail_template`（code、lang zh/en、subject、html、text，内置模板启动幂等补齐）；`mail::send(kind, to, lang, vars)`：模板变量替换、subject 清洗 CRLF 防头注入、地址校验、日志不落正文与 token；管理后台通知设置页展示邮件投递记录（只读）；业务事件的触发经 V11-M-12 `event_outbox`（与业务事务同写，relay 至少一次投递，投递账本去重；第十四轮复核）；**部署文档写明发信域 SPF / DKIM / DMARC 配置建议**；**模板变量按 HTML 上下文转义**（subject 已去 CRLF，text 版本不转义；单测覆盖 `<a>` / `"` / `&`）；链接由 `public_base_url` 生成（V11-N-06）；**退信处理与抑制名单**：SMTP 响应分类——4xx 走既有退避重试，5xx 硬退信不重试并记录 `last_error` 与退信类型；`user_account.email_suppressed`（或投递记录标记）连续硬退信 / 退信后置位，A-01 / A-02 与业务邮件发送前自动检查并跳过；管理后台邮件投递记录显示退信原因；文档写明退信处理与 SPF / DKIM / DMARC 排查 | M4-7 | mock SMTP 收到渲染后的中 / 英文邮件；失败进入重试并记 last_error；subject 带 CRLF 被清洗 / 拒绝；模板缺变量不 panic；管理后台可见投递记录；含 `<a>` / 引号 / `&` 的变量值在 HTML 邮件中被转义；5xx 地址进入抑制名单后不再发送且投递记录可见；4xx 仍按退避重试 |
| V11-J-09 | 业务邮件通知事件 | 接入事件（均按 V11-J-10 偏好与已验证邮箱过滤、发信走 V11-J-08）：解析失败 `doc.failed` → 上传者（文档标题 / 原因 / 知识库 / 提示）；异步总结完成 `summary.done` → 发起人（总结标题 + 200 字预览）；配额预警（V11-I-03）→ org owner/admin；新设备登录（V11-A-05）→ 本人；成员加入（可选）→ org admin；每类模板 zh/en；只发给相关 org 的用户 | V11-J-08, V11-A-01, V11-J-07 | 分别触发上述事件 → mock SMTP 收到对应邮件；关闭偏好或邮箱未验证不发；解析失败只通知上传者，不通知同组织其他人；模板内容不含其他租户信息 |
| V11-J-10 | 通知偏好设置 | 新表 `notify_preference`（user_id + category 唯一：`security` / `ingest` / `summary` / `quota` / `org`，`email_enabled`、`in_app_enabled`）；默认值：security / ingest / quota / org 邮件开、summary 邮件关（站内均开）；`GET/PUT /api/v1/app/me/notify-preferences`；`user_account.lang`（`zh` / `en`，默认 `zh`，Flutter 语言切换同步写入）决定邮件模板语言；Flutter 我的 → 通知设置页 | V11-J-08 | 关闭某一类邮件后该类事件不发邮件但站内通知照发；偏好持久化；非法 category 400；`lang=en` 时收到英文模板 |
| V11-J-11 | API Key 调用日志与统计 | `usage_log` 增可空 `api_key_id`；`/api/open/*` 与 `/v1/*` 请求经中间件记录 `api_key_id`；新增 `api_key_usage_daily`（或 `usage_daily` 增 api_key_id 维度）按日汇总请求数 / token / 错误数；`GET /api/v1/app/orgs/{id}/api-keys/{key_id}/stats` 与 `GET /api/v1/api-keys/stats`；管理后台开放平台页（V11-K-02）按 Key 展示调用量 / token / 错误率 / 最近调用；请求日志不落请求体 | V11-J-02 | 用 Key 调用 retrieve / chat 后统计按 Key 累加；撤销 Key 后不再增长；跨组织不可见；日志无请求体明文 |
| V11-J-12 | OpenAPI SDK、示例代码与契约回归 | 从既有 apidoc / OpenAPI 规格导出稳定机器可读文件 `docs/openapi.json`（或由 CI 生成并归档）；生成或维护最小 TS/JS SDK（可手写薄客户端 + 类型）与 curl / Postman 集合，覆盖认证、KB 检索、问答、文档上传、分享 / 管理 API；CI 契约测试比对实际路由 / 状态码 / 字段与规格（路由表 drift 自动失败）并检查弃用标记；文档站增加「API 接入示例」页；示例不包含真实密钥 / 内部地址 | V11-J-01, M4-5, M4-8 | OpenAPI 文件合法且与路由回归一致；改动路由未更新规格时 CI 失败；示例脚本可在测试环境跑通检索 / 问答 / 上传；无真实凭据；文档入口可访问 |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-J-01 | MCP server | 把知识库检索 / 问答 / 文档列举暴露为 MCP tools（stdio / SSE），供 Cursor、Claude 等客户端接入 | V11-J-01 |
| V2-J-02 | MCP client | 问答 / Agent 可调用外部 MCP 工具（需白名单与审计） | V2-F-01 |
| V2-J-03 | IM 渠道 | 企业微信 / 飞书 / 钉钉 / Slack / Telegram 机器人接入问答（复用对外问答 API）；补微信公众号 / 小程序客服渠道；支持 IM 端「收藏消息到知识库」（按提交人权限与组织选目标 KB，走 V11-J-01 write scope）；**群机器人通知渠道**：企业微信 / 钉钉 / 飞书群机器人 Webhook 作为通知渠道（加签密钥、@ 指定人、消息模板），事件来源复用 V11-J-06 事件与 V11-J-07 通知中心（配额预警、解析失败汇总、周报）；管理后台配置与测试发送 | V11-J-01 |
| V2-J-04 | 浏览器扩展 | 网页划词 / 侧边栏调用知识库检索与问答（API Key） | V11-J-01 |
| V2-J-05 | 嵌入挂件 | 可配置外观 / 域名白名单的 JS 嵌入组件（在 V11-F-09 iframe 基础上） | V11-F-09 |
| V2-J-06 | 定期邮件摘要（周报 / 知识库更新摘要） | 按组织 / 用户订阅周期（周 / 月）发送摘要邮件：新增文档、热门问答、失败任务、用量概览；可退订（通知偏好）；定时任务生成与发送 | V11-J-09 |

---

## K. 管理后台（React 运营端）

**子功能**：租户 / 用户 / 知识库 / 模型 / 任务 / 用量 / 仪表盘页面（v1）、登录日志 / 反馈 / 组织审计 / API Key / 健康监控 / 读审计 / 防呆交互（v1.1）、评测中心 / 运营看板（v2）。

**v1 任务映射**：M1-6（租户 / 用户 API + 菜单）、M3-3（模型管理 API）、M3-6（用量 API）、M3-9（知识库 / 任务 / 仪表盘 API）、M3-10（React 页面）、M4-10（RAG 质量评测基线与评测中心前置）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-K-01 | 运营列表页补齐 | 新增页面：平台用户登录日志（`/api/v1/app-login-logs` 分页筛选 + 导出）、用户反馈列表（聊天反馈筛选 / 导出）、组织审计查询（按租户，复用 V11-B-02 API） | M3-10 | 三个页面可筛选分页导出；权限码接入菜单种子 |
| V11-K-02 | 开放平台运营页 | API Key 列表（只显前缀 / 撤销）、分享链接列表（撤销）、外部知识源配置（展示 / 禁用）、Webhook 投递记录（只读）；API Key 调用量 / 错误率展示（V11-J-11）；**防呆（第十五轮复核）**：密钥类字段只显掩码 / 前缀，一次性明文用需勾选「已保存」的弹窗展示；撤销 / 轮换 / 禁用操作需确认并显示目标名称；接入 V11-K-07 防呆组件 | V11-J-02 | 页面操作生效且写审计；不显示密钥明文 |
| V11-K-03 | 健康与队列监控页 | 聚合展示 `/api/v1/ready` 结果、`/metrics` 关键指标（LLM 调用 / 失败 / token、队列长度（`XLEN` + pending 数）、最近失败 `kb_job`）；只读面板 | M4-2 | 停掉 Qdrant / Redis 后页面显示对应依赖红 / 失败任务列表可见 |
| V11-K-04 | 模型 / 提示词运营页增强 | 供应商模型发现（V11-H-01）、embedding 维度回填（V11-H-05）、组织白名单配置入口（V11-H-03）、组织提示词模板查看；**防呆（第十五轮复核）**：维度回填 / 停用被引用模型前显示受影响 KB / 组织数量并确认；预设只预填不自动启用 | V11-H-01, V11-H-03 | 页面可完成发现导入与白名单配置 |
| V11-K-05 | 管理员跨租户读取审计 | 新表 `admin_read_log`（admin_id、path、org_id、target_type、target_id、created_at）；管理后台查看知识库原文 / 分块 / 会话内容时中间件或 handler 记一条；后台可查询；**导出与批量读取审计（第十三轮复核）**：覆盖管理后台导出接口（action、导出类型、筛选条件摘要、行数 / 字节数、文件名，不记内容）与批量敏感列表查询（租户 / 用户 / 审计 / 反馈）；保留期与 V11-N-01 一致并可导出供合规审计；模型供应商密钥仍只 masking 不返回原文 | M3-9 | 超管查看某 KB 分块后产生读审计记录；普通只读列表不产生噪音（定义只记录敏感内容读取接口）；导出 CSV 产生一条导出审计、普通分页列表不产生噪音、日志不含导出行内容 |
| V11-K-06 | 平台公告（面向平台用户） | 管理后台发布系统公告（标题 / 正文 / 起止时间 / 是否置顶）；`GET /api/v1/app/notices/active` 返回当前有效公告；Flutter 首页顶部横幅 + 通知中心展示；简化版（不建已读表）；**维护模式开关**：开启后 `/api/v1/app/*` 除 `/api/v1/app/meta` 外返回 503 `app.maintenance`（Flutter 进维护页，V11-L-11），管理后台可设提示文案 | M3-10 | 发布后平台用户在有效期内可见；过期不可见；草稿不展示；无权限管理员不可发布 |
| V11-K-07 | 管理后台防呆交互规范与组件 | 抽出 React 通用防呆组件 / hooks 并接入全部管理页：`ConfirmDangerDialog`（展示目标名称 + hashid、影响摘要、默认焦点「取消」、危险按钮红色、可配置输入目标名称确认）、`useDoubleSubmitGuard`（提交中禁用 + loading，防连点）、`useUnsavedChangesGuard`（表单脏检查，路由离开 / 关闭确认）、字段级错误与滚动到首个错误、`SecretOnceDialog`（明文密钥 / token 仅展示一次，勾选「已保存」才可关闭，默认掩码可点按 15 秒自动隐藏）、403 `auth.reauth_required` 弹密码框重试（V11-N-07）；批量表选中时显示数量；覆盖租户 / 用户 / 知识库 / 模型 / 任务 / API Key / Webhook / 分享 / 外部源等页面 | M3-10, V11-N-07 | 危险操作必须经确认框且目标名称可见；连续点击只发一次请求；有未保存修改离开被拦截；密钥不出现在普通列表 / 表单回显中；reauth 弹窗重试成功；组件单测与页面冒烟通过 |
| V11-K-08 | 关停开关与运维状态运营页 | 管理后台新增「运维状态」页（权限码 `system:ops:list`）与只读 API `GET /api/v1/ops/status`：展示 `[features]` 各关停开关当前生效值、来源（默认 / 配置文件 / 环境变量覆盖）、`[app_auth] registration_mode`、`[queue] worker_enabled`；聚合 `/api/v1/ready` 依赖健康、`backup_verify` 最近校验结果、最近失败任务与队列长度（复用 V11-K-03 数据源）；明确提示修改配置后需重启生效，不在本任务承诺免重启动态切换；所有连接串 / 密钥 / token 掩码，不返回敏感值；写读取审计（复用 V11-K-05 规则）；接入 V11-K-07 防呆组件与菜单种子 | M4-2, M4-3, M4-5 | 修改配置并重启后页面值随实际配置变化；依赖故障时对应项显示异常；`registration_mode` / `worker_enabled` 正确展示；无权限 403；响应不含密钥 / 连接串；读取写审计；菜单种子包含权限码 |
| V11-K-09 | 产品事件埋点与激活漏斗 | 轻量产品分析：在服务端关键动作写入 `product_event` / 日聚合表 `product_event_daily`（事件：register / login / create_kb / submit_document / ingest_complete / retrieval_test / chat_ask / chat_answer / feedback / summary_done / share_created / api_key_created；只记 org_id / user_id / 事件枚举 / 时间 / 结果计数，不记文档正文、问题正文或密钥）；`GET /api/v1/analytics/funnel?from&to&group_by` 返回注册 → 建库 → 首次入库 → 首次检索 → 首次问答 → 反馈漏斗与留存概览；管理后台「产品分析」只读页与 CSV 导出；事件表按保留期清理（复用 V11-N-01）；隐私友好：组织可在设置中关闭产品事件统计（基础审计除外），文档说明采集边界 | M3-7, M3-8, M4-2, V11-F-16 | 完成关键动作后漏斗计数增加且与样本一致；不记录消息 / 文档正文与密钥；按租户隔离（跨组织 403/404）；关闭采集后不再写事件；导出 CSV 转义正确；保留清理任务生效 |
| V11-K-10 | 运行时功能开关动态覆盖（审计 + 过期） | 在 V11-K-08 只读状态页基础上增加受限动态覆盖：新表 `feature_override`（name、enabled、reason、expires_at、created_by、created_at、revoked_at）；`GET /api/v1/ops/features` 返回配置值与覆盖值 / 来源 / 过期时间；`PUT /api/v1/ops/features/{name}`（白名单开关名，校验 reason 与 expires_at ≤ 7 天，需 `system:ops:edit` 权限 + `X-Sudo-Token`，写审计）与 `DELETE` 撤销；生效顺序：默认 → 配置文件 → 未过期 override；Redis 短 TTL 缓存 / 失效广播使多副本在 ≤5s 内一致；Redis / DB 异常时安全回退到配置文件值并记录告警；管理后台开关页支持一键紧急止血与撤销；不改写配置文件 | V11-K-08, V11-M-01, V11-N-07 | 覆盖后目标入口立即（≤5s）返回 503 `feature.disabled`；到期自动恢复配置值；撤销立即恢复；非白名单 / 无权限 / 无 sudo 被拒并审计；多副本一致；Redis 故障回退配置值且有告警；审计记录操作者 / 原因 / 过期时间 |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-K-01 | 运营数据看板 | 问答量 / 活跃用户 / 留存 / 成本趋势 / 知识库质量指标（命中率、反馈好评率） | V11-H-02, V11-K-03, V11-I-04 |
| V2-K-02 | 评测中心 | 评测集（问题 + 期望片段 / 参考答案）、自动跑检索命中率与回答评测、A/B 对比、badcase 回流评测集 | V11-F-07 |

---

## L. 客户端 Flutter

**子功能**：登录注册、组织切换、知识库 / 文档 / 上传、聊天 / 引用 / 停止、总结 / 记录、我的 / 用量 / 成员邀请码；i18n、暗色、新功能接入、断线重试、防呆交互与草稿保护、推送 / 离线 / Web 桌面（v2）。

**v1 任务映射**：M1-7（登录注册组织壳）、M2-14（KB 与上传 / aetherupload 客户端）、M2-15（文档详情 / 检索测试）、M3-11（聊天 / 总结 / 我的）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-L-01 | 英文 i18n | 引入 `flutter_localizations` + ARB 文案表（zh / en），所有页面文案走 `AppLocalizations`；设置页语言切换（跟随系统 / 中文 / English）；与后端错误码映射表同步维护 | M4-7 | 切到英文后各主要页面无硬编码中文；`flutter analyze && flutter test` 通过 |
| V11-L-02 | 暗色模式 | 定义 ThemeData light/dark（ColorScheme 映射现有配色），跟随系统 / 手动切换并存本地偏好 | M4-7 | 切换后主要页面颜色正确，无硬编码白底黑字 |
| V11-L-03 | 问答体验增强 | 重新生成 / 编辑重发 / 复制回答、赞踩按钮、建议问题展示、检索详情折叠面板（trace）、引用页码显示、**公式 LaTeX 与代码块高亮渲染（`flutter_math_fork` / `flutter_highlight` 或等价，仍禁用 HTML）**；推理模型思考过程折叠展示（V11-H-09）；回答截断提示（V11-F-02） | V11-F-02, V11-F-04, V11-F-06, V11-F-07 | 每个操作对应接口调用正确；widget 测试覆盖重新生成与反馈；含公式 / 代码的回答正确渲染 |
| V11-L-04 | 分享与海报 | 创建分享链接（可选过期 / 密码）、展示二维码、复制 / 分享链接、保存 / 分享海报（V11-F-10）、总结导出入口；**防呆（第十五轮复核）**：创建分享前展示公开范围（KB 名称）与「拿到链接即可访问」提示，过期时间默认 7 天，永久需显式选择并确认；分享明文 token 仅创建时展示一次并需确认已复制 / 保存；撤销需确认 | V11-F-08, V11-F-10, V11-G-01 | 分享创建后展示二维码；海报保存到相册 / 系统分享 |
| V11-L-05 | 文档管理增强 | 重命名、取消入库、进度条、原文下载（保存 / 打开）、批量选择操作、批量导入入口与错误报告查看、回收站页；**多文件选择、并发上传队列与逐文件重试 / 进度**（复用 aetherupload 客户端） | V11-C-03, V11-C-04, V11-C-05, V11-C-06 | 每个操作对应接口与状态刷新正确；批量选择 UI 可用 |
| V11-L-06 | 账号与组织增强 | 邮箱绑定 / 验证、忘记密码页、设备管理 / 踢出、通知中心（铃铛未读）、通知偏好设置（V11-J-10）、组织审计查看、API Key 管理入口（owner/admin）、用量费用与 CSV 导出；**防呆（第十五轮复核）**：API Key / Webhook 密钥一次性弹窗（勾选已保存才能关闭）、撤销 / 轮换确认；敏感操作触发 403 `auth.reauth_required` 时弹密码框重试（V11-N-07）；移除成员确认框显示其创建的 API Key / Webhook / 分享链接清单 | V11-A-01…A-03, V11-B-02, V11-J-02, V11-J-10, V11-I-02 | 主要流程走通且有 widget 测试；未验证邮箱不展示绑定完成态；偏好开关保存后返回生效 |
| V11-L-07 | 流式断线处理 | SSE 断线检测（无 done / error 结束）→ 消息显示「连接中断」+ 重试按钮（调用 regenerate）；配合 V11-F-11 的 Last-Event-ID 续传（若实现） | V11-F-11 | 模拟断开连接后 UI 显示提示并可重试成功 |
| V11-L-08 | 深链与邀请 / 分享链接唤起 | Android App Links / iOS Universal Links 配置（`/.well-known/assetlinks.json`、`apple-app-site-association`）；处理 `/join/{invite}`、`/share/{token}` 等路径 → 唤起 App 对应页面（邀请接受 / 公开分享查看），未安装回退 Web；分享 / 邀请链接统一使用该域名；链接域统一来自 `[app] public_base_url`（V11-N-06） | V11-B-03, V11-F-08 | 链接能被路由到对应页面（路由测试）；未安装回退页面可用；非法 token 页面友好提示 |
| V11-L-09 | 无障碍基础 | 关键控件语义标签（Semantics）、字体缩放适配（不截断）、颜色对比度检查（含暗色）、流式回答朗读（Semantics liveRegion）、键盘 / 焦点顺序（外接键盘）；列出人工检查清单 | V11-L-02 | 字体放大 200% 无明显截断；TalkBack / VoiceOver 能读出登录、提问、引用等关键控件；清单逐项通过 |
| V11-L-10 | 客户端构建与发布流水线 | CI 增加 Flutter 构建 job：`flutter build apk --split-per-abi` / `appbundle`（Android 签名配置来自 CI secrets，不落库）、iOS 构建文档（需 macOS runner / 证书说明）；版本号统一（`pubspec.yaml` version，构建号自动递增）；产出 artifact 并附校验和；发布标签与变更说明模板 | M4-8 | CI 产出可安装 APK artifact；构建号递增；签名 secrets 未写入仓库 |
| V11-L-11 | 客户端版本检查与升级提示 | 免登录 `GET /api/v1/app/meta` 返回 `{latest_version, min_version, update_url, notes, maintenance:{enabled, message}}`（版本来自 `[app] client_latest_version` / `client_min_version` 或系统配置，管理后台可改）；Flutter 启动 + 前台恢复检查：低于 `min_version` → 强制升级页（不可跳过），否则可关闭的升级提示；`maintenance.enabled` → 维护页（可重试）；维护模式下 `/api/v1/app/*` 除 `/meta` 外 503 `app.maintenance`（与 V11-K-06 联动） | M4-7, V11-K-06 | mock 的 min_version 高于当前版本时进入强制升级页；维护开关打开后普通接口 503 且 App 显示维护页；关闭后恢复；`/meta` 始终可用 |
| V11-L-12 | 移动端系统分享接入 | Android `AndroidManifest` 增 `ACTION_SEND`（`text/plain`、`text/uri-list`、`*/*` 文件）intent-filter，`receive_sharing_intent`（或等价插件）接收；iOS 增 Share Extension target + App Group 共享容器 / 自定义 URL scheme 传参；接收后进入「快速提交」页：自动识别 URL / 文本 / 文件，选组织与知识库（默认上次 KB）、可编辑标题 / 标签；文件走 M2-14 aetherupload 分片上传，文本 / URL 复用 `POST /api/v1/app/kbs/{kb_id}/documents`；未登录先登录后继续；完成后提示并跳转文档详情 | M2-14, V11-D-02 | 从浏览器 / 文件管理器分享 URL、文本、文件可进入 App 快速提交并成功入库；未登录中断可续；取消返回不产生数据 |
| V11-L-13 | 客户端防呆交互与草稿保护 | Flutter 通用防呆组件 / 守卫：`ConfirmDangerDialog`（目标名称 + 影响、默认取消、危险样式、可选输入名称确认）、提交按钮 loading / 防重复提交、`PopScope` 未保存离开确认（KB / 文档 / 分块 / QA / 笔记 / 提示词 / 组织设置）、聊天输入按会话草稿保存与恢复、QA / 笔记表单草稿本地保存与清理、字段内联错误 + 滚动到首个错误、文件选择预检（类型 / 大小 / 空文件）与上传中离开确认、组织切换清空路由栈与 provider 缓存、403 `auth.reauth_required` 密码重试弹窗（V11-N-07）；widget 测试覆盖以上路径 | M3-11, V11-N-07 | 连点提交只触发一次请求；有未保存内容返回被确认拦截；草稿返回后恢复；切换组织后不残留上一组织页面 / 数据；reauth 弹窗重试成功；widget 测试覆盖连点、脏检查、草稿、组织切换 |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-L-01 | 推送通知（FCM / APNs） | 解析失败、总结完成、被 @ / 组织通知推送；通知权限管理 | V11-J-07 |
| V2-L-02 | 离线缓存与本地历史 | 最近会话 / 知识库列表本地缓存，弱网可读；离线只读 | M3-11 |
| V2-L-03 | Web / 桌面适配 | 响应式布局、桌面快捷键、Flutter Web 构建接入 nginx（含 CORS 白名单） | V11-L-01 |
| V2-L-04 | 移动端安全加固 | 生物识别 / PIN 应用锁（可配超时自动锁定与后台切换锁定）；截屏保护开关（Android FLAG_SECURE / iOS 遮罩）；复制回答后剪贴板敏感内容提示与定时清理；复用 V11-A-03 会话 / 设备列表展示；锁定状态不展示缓存会话明文；**MASVS 基线**：对齐 OWASP MASVS 检查清单——本地存储加密清单（secure storage / 缓存目录不落明文）、日志与崩溃上报脱敏、Release 混淆 / 签名校验、可选越狱 / root 环境提示（不强制退出）；出检查清单 | V11-A-03, V11-L-02 |

---

## M. 平台技术与运维

**子功能**：骨架 / 配置 / 队列 / 存储 / 可观测 / CI / 备份 / 部署（v1）、OTel / 缓存 / 读写分离 / 备份自动化 / 压测 / k8s / oss 生产化 / 配置自检（v1.1）、多区域 / 多向量库 / 离线索引（v2）。

**v1 任务映射**：M1-1（workspace / admin 接入）、M1-2（配置）、M1-8（基础设施 compose）、M2-6（对象存储 + Qdrant + payload 索引）、M2-9（Streams + XAUTOCLAIM）、M2-12（worker 流水线 / 并发 / 锁 / spawn_blocking）、M3-7（SSE 心跳 / usage 兜底）、M4-2（metrics + ready）、M4-3（Dockerfile + 全栈 compose + 安全基线）、M4-4（分布式 compose + **oss** + S3Store + env 覆盖）、M4-5（文档）、M4-6（压测）、M4-8（CI）。对应 gap-review T1–T11。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-M-01 | OpenTelemetry tracing、指标面板与告警 | 接入 `tracing-opentelemetry`（OTLP exporter，可配置关闭）；HTTP / LLM / worker 关键 span 携带 org_id / job_id；Prometheus 抓取 `/metrics`（或 OTel metrics）样例 + Grafana dashboard JSON（`deploy/grafana/`）；worker 指标（队列深度、任务耗时直方图、死信数）写入 Redis 汇总或独立端点；**告警规则**（Prometheus / Grafana alert：5xx 率、LLM 失败率、队列积压 / 死信、磁盘、证书到期 → 运维 Webhook）；tracing / 日志字段对 `authorization` / `api_key` / `token` / `password` 脱敏（与 V11-N-01 联动）；**请求 ID 全链路（第十二轮复核）**：`X-Request-Id` 中间件——接受合法值 `[A-Za-z0-9_-]{8,64}`（非法则重新生成防日志注入），响应头回显，写入 tracing span 与 nginx `$request_id`；`kb_job` 入队携带 `request_id`，worker 日志与 LLM 调用 span 继承；SSE `error` 事件与 JSON 错误信封附带 `request_id`；**运维端点访问控制（第十二轮复核）**：`/metrics` 只在独立内网端口或配置 `metrics_token`（`Authorization: Bearer`）时可读，nginx 不反代 `/metrics`，指标不含 org / user 等高基数标签；告警阈值与 V11-M-21 的 SLO 定义对齐：月可用性 < 99.5%、API 5xx ≥ 0.5%、检索 p95 > 800ms、聊天首 token p95 > 5s、队列积压 / 死信、备份校验失败 | M4-2 | 开启后 OTLP collector/mock 收到 span；Grafana JSON 可导入；告警规则文件可加载；关闭时无额外开销；同一请求 server / worker 日志与响应头一致、非法头被替换；未带 token 访问 `/metrics` 401、公网 nginx 路径 404；Prometheus 抓取与 Grafana dashboard / 告警规则可导入；按 SLO 阈值触发测试告警；多副本 worker 指标可见 |
| V11-M-04 | MySQL 读写分离、Redis 哨兵与 Qdrant 调优样例 | 配置支持只读 DSN（`[db] read_dsn`，读查询路由：报表 / 列表走只读池）；Qdrant collection 量化（scalar/binary）与 on_disk 参数在 `ensure_collection` 可配置；**补充 Redis 哨兵 / 集群连接配置样例与文档（按 bee_cache 支持的形式）**；**大表按月分区策略（`chat_message` / `usage_log` / `app_login_log` / `org_audit_log`）**；文档写明容量与调参建议；**Qdrant 向量存储治理**：补充集群部署样例（`shards` / `replicas` / WAL / snapshot 创建与恢复）、容量估算公式（向量数 × (维度 × 4 字节 + sparse 索引 + payload 索引) × 副本数）、按 collection / org 的点数与体积统计（与 V11-M-18 对账报告共用）；文档给出 HNSW `m` / `ef_construct`、量化与 on_disk 的组合建议；**Redis 故障降级矩阵（第十二轮复核）**：安全关键（登录 / 注册 / 找回 / 验证码 / 分享密码与限额 / API Key 鉴权限流 / 写接口幂等）fail-closed——Redis 不可用返回 503 `common.dependency_unavailable` + `Retry-After`，绝不跳过；只读缓存（检索 / 回答 / 建议 / embedding）fail-open 回源；会话撤销（V11-A-03）以 MySQL 为准可回退；故障注入测试（关 Redis）验证登录 / 分享 503 且普通缓存接口仍可用；文档写明恢复步骤与告警；包含 Qdrant API Key / TLS 与单机差异说明 | M2-6 | 配只读 DSN 后读接口走只读池（日志 / 测试可验证）；量化配置生效且检索结果一致；Redis 哨兵样例可连接（有环境时）；分区 DDL 样例可执行；集群样例与容量估算文档齐全；统计命令输出点数 / 体积；关 Redis 后安全关键接口 503、缓存接口回源成功；文档写明降级矩阵 |
| V11-M-05 | 备份自动化 | `scripts/backup/backup.sh`：MySQL（复用 db_backup 或 mysqldump）+ uploads / oss 数据目录/桶的备份与保留轮换（保留 N 份）+ 校验脚本；`docs/deploy.md` 更新恢复演练步骤（含 Qdrant 全量重建脚本 `scripts/rebuild-index` 或管理命令）；**附带孤儿对象与过期导出产物清理任务**（v1 已有 M2-12 基础孤儿对象清扫；本任务扩展导出产物清理并接入备份校验）；**异地备份目标**：备份产物可选上传到 S3 兼容目标（oss 独立桶 / 云 S3，`rclone` / `aws s3 cp`，凭据走 env / `deploy/.env` 不落日志），先按 V11-N-02 加密再上传；保留策略与远端桶生命周期一致；恢复演练支持从对象存储拉取最新备份；**备份清单与一致性（第十一轮复核）**：每次备份产出 `manifest.json`（run_id、UTC 起止、MySQL GTID / binlog 位点或一致性快照点、对象清单 / 数量 / 总字节 / 每文件 sha256、加密算法与 nonce、工具版本）并与数据一起加密；导出与文件快照同一时间窗（短暂停写或只读锁 + InnoDB 一致性快照，写进文档）；恢复脚本先校验 manifest 文件齐全与 sha256 → 恢复 MySQL → 恢复对象 → 跑 `reconcile --fix`；**恢复重放删除清单（第十三轮复核）**：恢复后自动重放 `deletion_ledger`（见 V11-A-04）删除 / 匿名化已删主体数据并 `purge_caches` / `reconcile`；文档写明备份保留上限与最终清除口径 | M4-5 | 脚本跑通生成备份并可恢复演练；保留策略生效；清理任务不误删仍被引用的对象；配置远端目标后备份加密上传成功；可从对象存储恢复；日志不含凭据；删除 / 篡改任一副本校验失败拒绝恢复；从旧备份恢复并重放后已删组织数据不可查、reconcile 无残留；恢复演练步骤写入 `docs/deploy.md` |
| V11-M-06 | 压测扩展：长稳与故障注入 | 扩展 `scripts/loadtest/`：30–60 分钟长稳场景（内存 / 连接泄漏观察）；故障注入脚本/说明：停 Redis / Qdrant / oss、上游超时、worker 中途 kill 后自动恢复（XAUTOCLAIM / 启动重置） | M4-6 | 长稳期间无内存持续增长 / 错误率达标；kill worker 后任务自动恢复完成 |
| V11-M-07 | k8s manifests | `deploy/k8s/`：namespace、ConfigMap、Secret（示例，不入库真实值）、MySQL/Redis/Qdrant/oss 外置说明、server/worker Deployment（副本 + 探针 `/api/v1/ready`）、Service、Ingress（SSE 注解）、PVC（uploads）、HPA 示例；`deploy/README.md` 部署步骤；**弹性与可用性**：worker 用 KEDA `ScaledObject`（Redis Stream 长度 / pending 数或 `kb_job` queued 数）扩缩，server 用 HPA（CPU / RPS）；PodDisruptionBudget（`minAvailable: 1`）、`topologySpreadConstraints` 跨节点打散；liveness 用 `/api/v1/health`、readiness 用 `/api/v1/ready` 区分；k8s `securityContext`：`runAsNonRoot: true`、`allowPrivilegeEscalation: false`、`readOnlyRootFilesystem: true`、`capabilities.drop: [ALL]`；/tmp 用 emptyDir；**Qdrant 鉴权（2026-12-26 补）**：k8s Secret 注入 `QDRANT_API_KEY`，`ai_index::QdrantIndex` 请求携带 `api-key` 头；Service 仅集群内可达；TLS / Ingress 隔离说明；未带 key 访问 Qdrant 401 | M4-4 | `kubectl apply --dry-run=client -f deploy/k8s/` 通过；文档步骤完整；`kubectl apply --dry-run=client` 通过；清单含 KEDA / HPA / PDB / 拓扑打散示例；清单含 securityContext（非 root / 禁提权 / 只读 rootfs / drop ALL） |
| V11-M-08 | oss 生产化部署样例 | `deploy/oss/`：多节点 / 纠删码 / 版本控制 / 生命周期 / 桶策略配置样例（引用 oss 官方文档与配置项，钉版本）；备份说明（oss 数据 + 控制根）；与 ai-knowledge 的 AK/SK 权限收敛（限定单桶） | M4-4 | 样例配置可被 oss 对应版本加载校验（或在文档中标注对应版本验证结果）；单桶 AK 权限最小化 |
| V11-M-09 | 升级与迁移回归脚本 | 提供升级流程脚本 / 检查清单（备份 → 拉镜像 → 启动自动建表/加列 → 健康检查 → 负向冒烟）；演示一次从 v1.0 数据升级；**版本化迁移（第十一轮复核）**：`schema_migrations`（version、name、checksum、applied_at）；`migrations/NNNN_*.sql` 编号有序、可重复执行（`IF NOT EXISTS` / 幂等，DDL 按 MySQL 8 原子 DDL 组织）；启动时校验库版本 ≤ 代码版本（库更新于代码则拒绝启动并提示）；`bee_admin migrate --status / --dry-run`；破坏性迁移单独编号并写明备份前置；CI 用 v1.0 备份库跑升级测试；**防呆（第十五轮复核）**：破坏性迁移需先 `--dry-run` 输出 SQL 与影响，校验存在预迁移备份清单（否则需显式 `--allow-destructive`），交互或 `--yes` 确认后才执行 | M4-5 | 在 v1.0 备份数据上执行升级脚本后服务可用、数据完整；重复执行无副作用、checksum 漂移告警、旧代码遇新库拒绝启动 |
| V11-M-10 | 优雅停机 | server：收到 SIGTERM 后停止接收新连接，等待在途请求与 SSE 流结束（上限 30s，超时强杀；SSE 中断走既有 stopped 保存逻辑）；worker：停止拉取新任务，等待当前并发任务完成（上限 60s）后退出；compose 配置 `stop_grace_period`、k8s 配置 `terminationGracePeriodSeconds`；测试模拟 SIGTERM 验证进行中请求完成 | M4-3 | 发 SIGTERM 时进行中的 SSE 问答正常到 done（或记录 stopped）后进程退出；worker 当前任务完成不丢；超时强杀不留脏状态 |
| V11-M-11 | 本地演示 Mock 模型 Provider | 可选 compose profile `mock-llm`：一个 OpenAI 兼容的确定性假模型服务（`/v1/models`、`/v1/chat/completions` 流式 / 非流式、`/v1/embeddings` 固定维度哈希向量、`/rerank`），用于开箱演示、冒烟、压测与本地开发（不用于生产）；文档写明启用方式 | M4-3 | 无真实模型 key 时按文档启用 mock profile 可完成「提交知识 → 问答 → 总结」全链路演示；关闭 profile 不影响正常部署 |
| V11-M-12 | 事件总线抽象与 NATS JetStream 适配 | 新 crate `crates/ai_bus`：`EventBus` trait（publish / subscribe(consumer, filter) + ack / nak）+ 事件信封 `Event { id, kind, org_id, user_id, ts, payload }`；默认 `RedisStreamsBus`（stream `ak:events`，每消费组独立 consumer group）；可选 `NatsBus`（`async-nats`，JetStream stream `AK_EVENTS`、subjects `ak.events.>`、durable pull consumer、`max_deliver` + DLQ、按 retention 回放）；事件与消费组：`search-sync`（ES 同步）、`analytics-sink`（ClickHouse）、`notify`、`webhook`、`email`；发布点：ingest / reindex / delete / chat.completed / summary.done / usage.recorded / quota.warned / org.member.changed；**事务 outbox（第十四轮复核）**：新表 `event_outbox`（id、event_id、org_id、kind、payload(JSON)、status、attempts、next_attempt_at、created_at），发布方在业务事务内与业务行同事务写入；relay（定时任务 / worker）扫描待投递行 → 调 EventBus `publish`（按 `event_id` 至少一次）→ 成功置 sent、失败按退避重试、超限进 DLQ；消费者按 `event_id` 幂等（业务唯一键 / 去重表）；事务回滚不产生事件、提交后 relay 前崩溃仍会投递；消费幂等；配置 `[mq] driver = redis / nats`、`nats_url`、`stream`；compose profile `mq` | M2-9, V11-M-13, V11-J-06, V11-J-07, V11-J-08 | 守卫测试（`AK_TEST_NATS_URL`）：一条事件被两个独立消费组各自消费；失败重试后进入 DLQ；`driver=redis` 默认行为与既有 Streams 测试不回归；信封序列化稳定；**outbox 测试**：事务回滚不产生事件、提交后 relay 前 kill 重启仍投递一次、重复投递按 `event_id` 去重、超限进 DLQ |
| V11-M-13 | 可选组件部署运维样例（ES / ClickHouse / NATS） | `deploy/docker-compose.scale.yml`（或 distributed compose 的 profiles `search` / `analytics` / `mq`）：ES 8.x 或 OpenSearch 2.x 单节点（ik / smartcn 中文分词插件安装步骤、鉴权、堆内存、卷、healthcheck）、`clickhouse/clickhouse-server`（账号密码、卷、healthcheck）、`nats:2.10-alpine`（`-js`、**token / 用户密码鉴权**、卷、healthcheck）；备份（ES snapshot 到 oss 桶、ClickHouse 备份 / TTL、NATS 文件存储卷）；资源建议与监控、故障排查写入 `docs/deploy.md` | M4-3 | 三个 profile `compose config` 通过；有 Docker 时 up 后健康检查通过；备份步骤可执行 |
| V11-M-14 | 写接口幂等键（Idempotency-Key） | 中间件支持 `Idempotency-Key` 请求头（≤128 字符）：Redis `SET {prefix}idem:{actor}:{method}:{path}:{key} NX EX 86400` 占位（值含请求体 hash 与处理状态）；覆盖 `POST /api/v1/app/chat/sessions/{id}/messages`、`POST /api/v1/app/summaries`、`POST /api/v1/app/kbs/{kb_id}/documents`、反馈、`POST /api/v1/app/shares`、批量操作与 `/api/open` 写接口；重复 Key 且请求体相同 → 返回首次结果（或 409 `common.idempotency_conflict` 若请求体不同）；处理中 → 409 `common.idempotency_in_progress`；SSE 接口记录 message_id 后同 Key 直接返回已落库消息或提示；Flutter 自动生成 key 并在重试时复用；TTL 24h | M4-7 | 相同 Key 重发聊天 / 总结只产生一条消息 / 一个任务且只扣一次配额；不同请求体同 Key 409；过期后同 Key 可重用；未带 Key 行为不变 |
| V11-M-15 | 重建索引不停服（staging 写入 + 原子切换） | 重建（`PUT /kbs/{id}/config` 同模型变更与 `POST /kbs/{id}/reindex`）期间旧版本继续可检索：worker 的新块 / 新 Qdrant 点先写 staging（`kb_chunk.active=0`、payload `active=false` + `doc_version`），旧块 / 旧点保持 active；单文档全部写入完成后事务内把该文档新块置 active=1、旧块删除 / 置废，并 `Qdrant set_payload` 把新点切 active=true、删除旧点；失败回滚删除 staging 块与点；检索 filter 增 `active=true`；换嵌入模型：`knowledge_base` 增 `new_embedding_model_id` / `reindex_started_at`，新模型 collection 写 staging，全部完成后切换 `embedding_model_id` 指针并清旧模型该 KB 点；切换前查询继续用旧模型 | M2-10, M2-12 | 重建进行中查询仍命中旧块、无空结果窗口；完成后只返回新块；中途失败可回滚且旧版本仍可用；换模型切换前后均可检索 |
| V11-M-16 | 队列公平性与按组织并发上限 | worker 取任务按组织公平：每 org 在途（running）任务计数（Redis 或 `kb_job` 索引 `(org_id, status)`），`[queue] max_inflight_per_org`（默认 2，0 不限）；调度时轮转跳过已达上限的组织（延迟重投或按 org 分片 stream，选实现简单的一种并写入文档）；V11-C-01 / V11-C-03 批量操作限速入队；`kb_job` 增 `(org_id, status)` 索引；指标暴露每 org 队列深度 | M2-9, M2-12 | 组织 A 批量入队 100 个任务、组织 B 同时入队 2 个 → B 的任务先于 A 的剩余任务被处理；单 org 在途数不超过配置上限；上限为 0 时回到 FIFO |
| V11-M-17 | 删除清理与缓存一致性 | 统一 `purge_caches(org / kb / docs)`：回答缓存（V11-E-04）、检索缓存（V11-E-03）、建议问题缓存（V11-F-04）、embedding 缓存（`{prefix}emb:{model_id}:{content_hash}`，按被删分块内容哈希删除）在删除文档 / 知识库 / 回收站 purge / 组织解散 / 账号注销时调用；`V11-E-03 / E-04` 缓存键包含 KB 文档版本，删除 / 回收站 / 恢复均 bump 版本；文档写明各缓存 TTL 与删除语义；测试：删除后同问不再命中回答 / 检索缓存，Redis 无对应 embedding 键 | M2-12, V11-E-03, V11-E-04 | 删除文档 / KB / 解散组织后相关缓存键不存在；同问题再次提问不返回已删来源；恢复后缓存重新计算可用 |
| V11-M-18 | 索引对账与修复工具 | 管理命令 / CLI `bee_admin reconcile [--org id] [--kb id] [--fix]`：按 KB 统计 active `kb_chunk` 数 vs Qdrant 点（payload `org_id` / `kb_id` / `enabled` / `active`）数，抽样校验 payload 与 `chunk_id` 对应，列出孤儿点（Qdrant 有、MySQL 无）与缺失点（MySQL 有、Qdrant 无）；`--fix`：删除孤儿点、为缺失块补建（按块 `content_hash` 取缓存或重嵌入后 upsert，必要时提示重建索引）；每周定时任务出报告（指标 `ak_index_drift_chunks`），管理后台 K-03 可手动触发；测试：人为删点 / 造孤儿点后 `--fix` 收敛一致；**防呆（第十五轮复核）**：默认只读报告（不自动 `--fix`）；`--fix` 必须先打印计划删除 / 补建数量并要求 `--yes`，定时任务只出报告不改数据，写操作日志与审计 | V11-M-15, V11-M-01 | 对账报告准确列出孤儿 / 缺失数量；`--fix` 后两边数量与 payload 抽样一致且检索正常；漂移指标可见 |
| V11-M-19 | 配置自检与运维防呆护栏 | 管理命令 `bee_admin config check [--conf <path>] [--check-deps]`：加载并输出生效配置（密钥 / 密码 / token 全部掩码），复用 M1-2 交叉校验器逐项校验并列出问题（非零退出）；`--check-deps` 对 MySQL / Redis / Qdrant / 对象存储做 1s 超时连通检查并输出结果；检测高危开发开关（`captcha=false`、`allow_loopback_fetch=true`、`allow_private_endpoints=true`、占位密钥）输出明确 warn，启动时同样打印；统一 CLI 危险操作确认 helper（非交互无 `--yes` 拒绝执行），供 `reconcile --fix` / `reencrypt` / 迁移脚本复用；**配置项与实现一致性（2026-12-26 补）**：核对文档 / 示例中的配置项是否实际生效（如未实现的 JWT 双密钥宽限、邮箱域名单、队列 admin 侧字段），未生效项要么接入实现要么在示例中标记为保留并在启动时提示，避免“配置写了但不生效” | M1-2, M4-5, V11-M-18, V11-N-03 | 非法配置退出非零且输出具体字段与原因；输出中不含明文密钥；`--check-deps` 能区分各依赖可用性；高危开关给出 warn；无 `--yes` 的非交互危险命令被拒绝；单测覆盖掩码与校验规则复用 |
| V11-M-20 | 可复现构建与依赖锁文件治理 | 重新评估 v1.1.1「锁文件不入库」策略并给出明确方案（二选一）：A. 将 `Cargo.lock`、`app/pubspec.lock` 纳入版本控制（与已入库的 `admin/web/pnpm-lock.yaml` 一致），发布分支归档锁文件；B. 维持不入库但在 CI 以固定工具链生成并归档锁文件与校验和，发布镜像必须带锁构建；固定 `rust-toolchain.toml` / Node（corepack）/ Flutter 版本；CI 使用 `cargo build --locked`、`pnpm install --frozen-lockfile`、可复现的 `flutter pub get`；接入 SBOM 与依赖审计（V11-N-05）并记录在 `docs/deploy.md` / `CONTRIBUTING.md`；构建同 commit 两次的依赖清单一致 | M4-8 | 在干净环境按文档执行 CI 同款命令可构建且依赖版本固定；`Cargo.lock` / `pubspec.lock` 缺失或被篡改时 CI 失败并提示；两次构建生成的依赖 / SBOM 对比一致；文档写明锁文件策略与恢复方法 |
| V11-M-21 | 备份恢复演练自动化与 SLO/RTO/RPO 运行手册 | 新增 `scripts/backup/restore-drill.sh`（或管理命令）：在隔离目录 / 独立库中从最新 MySQL dump 恢复（附 binlog PITR 示例）、解压 uploads 备份（或从 S3/oss 拉取）、按 V11-M-05 清单重建 Qdrant 索引、拉起 server/worker 后执行行数 / 校验和 / 关键表抽样与检索测试冒烟；输出演练报告（耗时、校验结果、失败项）并支持 `--fail-on-error` 非零退出；可手动触发或按季度定时任务执行，失败触发 V11-M-01 告警；扩展 `docs/operations.md`（或独立 runbook 文档）明确 SLO / RTO / RPO、故障分级、告警阈值、恢复步骤与季度演练清单；**默认 SLO / RTO / RPO（写入运行手册，可按部署调整）**：可用性 99.5%/月（分布式可配 99.9%）；API 5xx 率 < 0.5%；检索测试 p95 ≤ 800ms；聊天首 token p95 ≤ 5s（参考模型）；RPO：MySQL 每日全量 + binlog PITR ≤ 15 分钟、uploads ≤ 24 小时；RTO：单机 ≤ 4 小时、分布式 ≤ 1 小时；告警阈值与季度演练清单同文档 | V11-M-05, V11-M-01, V11-M-09 | 在隔离环境运行脚本可从备份恢复出可登录、可检索、可问答的实例；报告记录 RTO 与校验结果；故意损坏备份时演练失败并告警；文档包含 SLO / RTO / RPO 与恢复步骤；不影响生产数据；运行手册明确 SLO/RTO/RPO 数值与假设；演练报告记录实际 RTO 并与目标对比；超阈值触发告警 |
| V11-M-22 | 示例知识库与新手引导演示数据 | 新增 `scripts/demo/seed-demo.sh` 或 `bee_admin seed demo`（默认只在显式命令 / 非生产配置下运行）：幂等创建演示账号 / 演示组织 / 知识库与若干示例文档（Markdown、QA 对、笔记等，不依赖外网抓取）、示例检索问题；`--reset` 需显式确认后清理重建；与 V11-M-11 的 Mock Provider 配合，实现开箱可跑「建库 → 入库 → 检索测试 → 问答 → 总结」；Flutter / 管理后台首次使用引导提示（可为静态引导卡片）与 docs/README 快速开始引用；不写入真实密钥 / 客户数据；验收脚本覆盖幂等、重置确认与生产禁用提示 | M4-3, M4-5, V11-M-11 | 全新单机环境按文档执行演示数据命令后可使用演示账号登录并完成检索 / 问答 / 总结（Mock 或真实模型）；重复执行不产生重复数据；`--reset` 未确认不执行；生产配置默认禁用并告警；仓库内无真实凭证 |
| V11-M-23 | 公开状态页、事故响应与支持入口 | 公开 `/status` 页面（静态 / 服务端渲染，缓存快照，不依赖管理后台登录）：展示当前整体可用性、依赖健康摘要（MySQL / Redis / Qdrant / 对象存储，脱敏不含连接串）、维护窗口与事故记录（计划 / 进行中 / 已恢复）；管理后台维护状态公告与事故记录（标题、级别、影响范围、更新时间、状态，写审计）；支持入口（支持邮箱 / issue 链接 / 反馈表单配置）；服务异常时状态页仍可由轻量静态快照返回；`docs/incident-runbook.md`（或扩展 operations.md）定义事故分级、响应流程、对内 / 对外通告模板与复盘模板；与 V11-M-01 告警 / V11-M-21 演练联动；支持 SLA 口径与支持入口：定义支持渠道（邮箱 / issue 链接 / 反馈表单）、响应时间目标（P0 阻断 24h 内响应、P1 3 个工作日内计划、P2 按里程碑）、服务时间与升级路径；状态页与事故公告模板同步这些级别 | V11-M-01, V11-M-21, V11-K-03 | `/status` 不登录可读且仅含脱敏摘要；维护 / 事故发布后公开页可见、恢复后标为已恢复；管理后台公告操作写审计；不泄露内部主机 / 密钥 / 错误栈；服务降级时页面有可读兜底；支持入口链接可配置；支持入口可用且支持 SLA 文档化；状态页公告与事故分级一致；P0/P1 响应时限可审计 |
| V11-M-24 | 文档/站点一致性校验与站点发布流水线 | 新增 `scripts/check-docs-site.py`（或等价脚本）：校验 `plan/tasks.md` 任务 ID 唯一 / 数量与 `modules.md` / `traceability.md` / `development-plan.md` 一致；校验 `site/search-index.json` 合法、站点页面导航/内部链接/版本与任务计数一致、关键安全/操作说明存在；接入 M4-8 CI 作为 required check；新增站点发布脚本 / 工作流（只从 dev 的 `site/` 发布到 `package.erik.xyz`，dry-run、权限最小化、缓存刷新、上一版回滚、发布前校验）；文档写明流程与回滚；不提交任何密钥 | M4-8, M4-13 | 故意改错任务计数 / 坏链接 / 非法 JSON 时脚本非零退出并被 CI 拦截；发布 dry-run 无副作用；发布后站点版本/计数与仓库一致；回滚到上一版可执行；日志无密钥 |
| V11-M-25 | 公开支持渠道、帮助中心与 SLA 表单化 | 在站点 / 文档 / 管理后台落地帮助中心：快速开始、FAQ、常见错误排查、API 文档入口、示例与视频链接；公开支持入口（issue 模板 / 支持邮箱 / 反馈表单），可接站内通知与 Webhook；支持请求记录与状态跟踪（可含匿名 / 登录提交），按 V11-M-23 的 SLA 分级（P0 24h 响应、P1 3 工作日内给计划、P2 按里程碑），支持请求导出（脱敏）；与状态页 / 事故公告联动；文档写明支持渠道、服务时间与隐私边界 | V11-M-23, V11-M-21 | 帮助中心可访问且覆盖快速开始 / FAQ / 排障 / API 入口；支持入口可提交并生成可追踪记录；SLA 口径页面可见；导出不含敏感信息；状态页 / 事故公告链接一致 |

> 说明：SSE 断线续传的 Redis 事件缓冲与 `Last-Event-ID` 读取在 V11-F-11 内实现（M 节点不再单列）。

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-M-01 | 多区域 / 多活部署 | 多地域只读副本、数据复制与路由、容灾切换演练 | V11-M-07 |
| V2-M-02 | 向量库多后端适配 | trait 化向量库接口 + pgvector / Milvus / Elasticsearch 适配器（各带契约测试） | M2-6 |
| V2-M-03 | 离线索引服务 / 冷热分层 | 大批量离线重建 / 导入的独立批处理；对象存储冷热分层与归档恢复 | V11-M-08, V11-M-12 |

---

## N. 安全与合规

**子功能**：令牌隔离、登录日志、重置密码、审计脱敏、Redis 认证、端口收敛、安全头 / TLS、X-Real-IP、压缩炸弹、Markdown 安全、依赖审计、encrypt_key、对象存储暴露面、敏感操作二次验证、PII 脱敏、保留策略、备份加密、密钥轮换、CSP 细化、KMS、SAST/DAST、合规、内容审核、WAF、数据驻留。

**v1 任务映射**：M1-2 / M1-4（S1 独立 app JWT 密钥 + `typ` + 登录日志 S2）、M1-6（S3 管理员重置密码）、M2-3（S8 zip 炸弹）、M2-11（SSRF）、M2-12（S8 spawn_blocking / 嵌入截断）、M3-11（S9 Markdown 链接与禁用 HTML）、M4-1（S4 审计脱敏 / 全接口限流 / S7 X-Real-IP 信任说明）、M4-3（S5 Redis 认证 / 端口收敛 / S6 安全头 / TLS 示例 / S12 对象存储不暴露）、M4-5（S13 encrypt_key 备份说明 / 备份恢复）、M4-8（S11 cargo audit）。

### v1.1 任务

| ID | 具体功能任务 | 实现要点（接口 / 文件 / 数据） | 依赖 | 验收 |
|---|---|---|---|---|
| V11-N-01 | 审计与日志保留策略 | 新增保留配置（`[retention]` 或系统配置）：`chat_message`、`usage_log`、`app_login_log`、`org_audit_log` 按天清理；由 admin 定时任务（复用 jobs 注册机制）每天跑一次；默认值：聊天记录不自动删（0=永久）、usage_log 180 天、登录日志 180 天；**访问日志脱敏**：nginx `log_format` 配合 `map` 将 `/api/public/shares/<token>` 路径重写为 `/api/public/shares/***`，不记录 Authorization 与 query 中的 `token` / `api_key`（与 M4-3 联动）；`share_link_log` 保留 30 天；**日志字段白名单与数据最小化（第十二轮复核）**：不记录消息正文 / 检索片段 / 完整 prompt / 向量 / 文件内容，只记录 id、长度、token 数、hash、错误码、request_id；LLM 上游错误体截断（≤200 字符）并脱敏后再记录；敏感调试日志默认关闭并需显式配置（文档警示）；`tracing` 层字段级脱敏兜底；**kb_job 保留（第十三轮复核）**：`kb_job` 终态记录保留 90 天、死信 / 失败任务保留 180 天，由每日清理任务按批删除，文档写明保留期；**访问日志脱敏范围（2026-12-26 补）**：nginx `map` 覆盖 `^/api/public/shares/[^/]+`、`^/share/[^/]+`、`^/(verify|reset|join)(/|$)` → `***`；日志统一不记录 query string 中的 `token` / `api_key` / `code` / `invite`（或整段 query 走白名单），确认页优先使用 URL fragment 或 POST | M4-7 | 把某类保留天数设为 1 并在库中造旧数据 → 任务后旧数据被清、新数据保留；0 表示不删；日志中不含明文分享 token / Authorization / api_key；canary 字符串走问答 + 解析失败 + 上游 500 后应用与 nginx 日志均不含 canary；旧 kb_job 按保留期清理；请求 `/share/<token>`、`/verify?token=…`、`/reset?token=…`、`/join?invite=…` 后访问日志不含明文 token / query 值 |
| V11-N-02 | 备份加密 | 备份脚本产物用 `age` 或对称密钥（openssl enc / GPG，按环境选择）加密，密钥从环境变量注入；文档写明解密恢复命令 | V11-M-05 | 备份文件非明文可读；用密钥可解出并恢复 |
| V11-N-03 | 密钥轮换工具（encrypt_key 重加密） | CLI 子命令或管理命令 `bee_admin reencrypt --old <key> --new <key>`（或独立 bin）：事务分批把 `llm_provider.api_key_enc`（及未来加密列）用新密钥重加密，先演练后写入；失败可回滚；文档说明双密钥窗口；`reencrypt --dry-run` 先列出所有加密 / 受保护列（`llm_provider.api_key_enc`、`llm_provider_key.api_key_enc`、`external_kb.auth_token_enc`、`webhook.secret_enc`、`user_account.email` 等按实际 schema 枚举）并逐一处理；支持 `jwt_secret_previous` / `secret_previous` 双密钥宽限（新签用新密钥，旧密钥在宽限期内仍验签，过期后 401）；**防呆（第十五轮复核）**：必须先 `--dry-run` 查看受影响行 / 列与数量，实际写入需显式 `--yes`（非交互缺 `--yes` 直接退出）；检测到无备份清单时告警并要求确认 | M4-5 | 旧密钥数据用新密钥重加密后服务正常解密（连通性测试通过）；错误密钥拒绝执行；dry-run 列全加密列；旧 token 宽限期内可验、过期后 401 |
| V11-N-04 | CSP 细化 | 管理后台构建产物固定 hash / nonce 注入，去掉 `script-src 'unsafe-inline'`（如 antd 内联样式仅保留 style 放宽）；nginx 模板更新；Flutter Web（若用）同样处理；同时覆盖公开分享页 `/share/` 的完整 CSP（nonce / connect-src / base-uri / form-action，配合 V11-F-09） | M4-3 | 浏览器控制台无 CSP 违规；`script-src` 不含 unsafe-inline |
| V11-N-05 | 依赖与镜像安全扫描 | CI 增加 Dependabot / Renovate 配置；Docker 基础镜像定期更新；`cargo deny` 或 `cargo audit` 保留；**容器镜像扫描（Trivy / Docker Scout）**；记录第三方许可证清单（THIRD_PARTY_LICENSES）；**SBOM 与镜像签名**：CI 生成 SBOM（syft / CycloneDX，随 release 归档）；镜像 `cosign sign` 签名并发布校验和；发布检查 `cosign verify` 通过后才允许打 tag；文档写明验证命令；**三端许可证清单**：SBOM / 许可证清单覆盖 Rust（cargo deny / cyclonedx）、admin web（npm license-checker / cyclonedx-npm）、Flutter（pub 等价工具）三端；CI 每周定时重扫；高风险许可证（AGPL / SSPL 等）人工复核清单写入 `THIRD_PARTY_LICENSES`；**三端依赖漏洞扫描**：CI 增 `osv-scanner`（扫 Cargo.lock / package-lock.json / pubspec.lock 或 SBOM）或等价 `npm audit` + `flutter pub outdated` 解析，high / critical 阻断、其余告警；每周定时重扫并自动开 issue；与 SBOM / 许可证清单同一 job 产出 | M4-8 | 依赖更新 PR 自动创建；许可清单生成；镜像扫描无高危阻断项；release 附 SBOM；`cosign verify` 通过；文档含验证命令；三端 SBOM 与许可证清单产出；周扫任务运行；高风险许可有复核记录；三端漏洞扫描进 CI 与周扫；高危阻断 |
| V11-N-06 | 外发链接基准地址与 Host 头防护（public_base_url） | `[app]` 增 `public_base_url`（如 `https://ai.example.com`；启动校验为合法绝对 URL；缺失回退 `http_addr` 并 warn）；新增 `admin/src/links.rs` 统一生成外发链接，所有邮件 / 找回 / 邀请 / 分享 / 海报二维码 / 深链（V11-A-01、V11-A-02、V11-B-03、V11-J-08、V11-F-08、V11-F-10、V11-L-08）必须经它生成，**忽略请求 `Host` / `X-Forwarded-Host` / `Forwarded`**；`/share/` 与公开 API 默认不启用 CORS（如需浏览器直连按组织配置允许来源白名单）；测试：伪造 Host 头请求找回 / 邀请后 mock 邮件与分享链接域名仍为 `public_base_url` | M4-3 | 伪造 Host 请求后外发链接域名不变；public_base_url 缺失 / 非法时启动行为符合约定；CORS 默认无响应头、配置白名单后仅允许来源生效 |
| V11-N-07 | 敏感操作二次验证（step-up / sudo mode） | `POST /api/v1/app/me/reauth {password}` 与 `POST /api/v1/auth/reauth {password}` 校验密码（复用登录失败限流 / 锁定）后签发短期 `sudo_token`（Redis `{prefix}sudo:{scope}:{user_id}` 存哈希，TTL 15 分钟，绑定用户与身份类型）；受保护操作需带 `X-Sudo-Token`：组织解散 / 所有权转让（发起与接受）/ 账号注销 / API Key 创建（含 write）与撤销 / 永久分享创建与撤销 / Webhook 密钥轮换 / KB 改嵌入模型 / KB 删除 / 批量删除 / 文档与 KB purge / 管理后台重置用户密码 / 禁用租户 / 删除或停用被引用模型；缺失、过期或 scope 不符返回 403 `auth.reauth_required`（错误码见 development-plan §3.5），密码错按登录失败计数；Flutter / 管理后台收到该错误码弹密码框重试一次并携带 header；写审计；测试：无 sudo 403、reauth 后成功、15 分钟过期 403、错误密码锁定、不能跨用户使用 | M1-4, M1-6 | 上述受保护端点无 `X-Sudo-Token` 均 403 `auth.reauth_required`；reauth 成功后可完成对应操作；过期 / 换用户 / 换身份类型失效；错误密码受登录限流与锁定；审计记录 reauth 与敏感操作；客户端可弹框重试成功 |
| V11-N-08 | 隐私政策、服务条款与数据处理清单 | 新增 `PRIVACY.md`（或 `docs/privacy.md`）、`TERMS.md` 与 `docs/data-processing.md`：覆盖收集的数据类别（账号 / 邮箱 / 日志 / 文档 / 聊天 / 用量）、用途、保留期限与现有清理任务（V11-N-01 / M2-12）的对应、第三方模型上游处理与跨境提示、导出 / 删除流程（V11-A-04）、公开分享隐私提示（V11-F-08）、Cookie / 统计说明；提供自托管与云服务两套可替换模板与上线前合规检查清单；README 与站点文档入口链接；与 M4-5 部署文档 / V11-J-08 邮件模板引用保持一致；明确模板不构成法律意见，正式对外发布前需法务复核；**企业与合规交付包（2026-12-27 补）**：增加 `SECURITY_WHITEPAPER.md`（架构 / 隔离 / 加密 / 备份 / 漏洞响应 / 子处理者清单）、`DPA.md` 模板（数据处理协议要点、子处理者、跨境、删除与审计）与 Trust Center / 安全问卷答复模板（可对应 V11-A-08 企业安全包）；README 与文档索引入口 | M4-5, V11-N-01, V11-A-04 | 文档完整列出数据类别 / 用途 / 保留期 / 删除与导出 / 第三方处理；README 与文档索引有入口；与现有配置及清理任务一致（例如保留天数）；分享页隐私提示可配置引用；上线检查清单可勾选；无真实客户数据或密钥；隐私政策 / 服务条款 / DPA / 安全白皮书 / 数据处理清单齐备且相互一致；安全问卷可按模板答复；对外发布前完成法务复核记录 |
| V11-N-09 | 公开分享与对外 API 内容安全 / 滥用处置（基础版） | 公开分享与 Open API 上线前的安全底线：`POST /api/public/shares/{token}/report`（匿名举报，限流 + 验证码可选）与 `POST /api/v1/app/shares/{id}/block`（创建人 / owner 立即封禁并撤销）；`share_blocklist` / `api_key_blocklist`（按分享 token 哈希 / IP / API Key 前缀封禁，带原因、过期时间与审计）；管理后台滥用处置列表（查看举报、封禁 / 解封，写审计）；可选内容审核 hook（关键词 / 外部审核 / LLM 审核，命中拦截或打标，配置 `[moderation] enabled`，不阻塞正常流量）；公开接口输出复用 Markdown 清洗与敏感字段过滤；分享页展示隐私提示与举报入口（配合 V11-N-08 / V11-F-08）；与 V2-N-05 的完整内容审核服务衔接 | V11-F-08, V11-F-09, V11-N-08 | 举报后可查询且限流；封禁后该分享 / IP / API Key 立即 401/403 并恢复可审计；解封恢复；审核 hook 命中按配置拦截或打标；公开答案 / 引用走同一清洗规则；管理后台仅授权角色可操作且写审计 |

### v2 任务

| ID | 具体功能任务 | 交付 / 验收 | 前置 |
|---|---|---|---|
| V2-N-01 | KMS / Vault 托管密钥 | 加密列 / 对象存储密钥由外部 KMS 托管（可插拔 key provider），替代配置文件明文密钥 | V11-N-03 |
| V2-N-02 | 字段级加密 | 敏感字段（聊天内容 / 文档正文）可选字段级加密存储与检索兼容方案 | V2-N-01 |
| V2-N-03 | SAST / DAST 与渗透测试 | CI 集成静态扫描 + 定期 DAST（ZAP 等）；第三方渗透测试报告与修复闭环；**LLM 相关测试项**：间接提示注入、跨租户越权检索、系统提示泄露、模型输出 XSS 用例纳入 DAST / 渗透测试范围（与 V11-F-15 用例集互补） | V11-N-05 |
| V2-N-04 | 合规工具化 | 数据导出 / 删除请求工作流、审计证据包、等保 / SOC2 / GDPR / PIPL 对照表与日志留存；**审计日志外送**：审计 / 登录 / 管理操作日志支持 Syslog（TCP / TLS，RFC 5424）或通用 Webhook 外送到 SIEM（字段映射文档、本地缓冲 + 失败重试、脱敏规则沿用 V11-N-01）；配置开关与连通性测试 | V11-N-01 |
| V2-N-05 | 内容安全审核 | 上传内容与模型输出的审核服务接入（可配置开关与供应商），命中拦截 / 打标 | M2-12 |
| V2-N-06 | WAF / 边缘 DDoS 防护 | 部署文档级方案（云 WAF / ModSecurity / 限流网关），与应用层限流互补 | M4-3 |
| V2-N-07 | 数据驻留与多区域合规 | 按租户选择数据驻留区域、跨区复制约束与审计 | V2-M-01 |
| V2-N-08 | IP 访问控制 | 管理后台登录 / 敏感接口可配置 IP 允许列表；API Key 可绑定 IP / CIDR 白名单；来源 IP 只信 nginx 注入头；命中拒绝记录审计 | V11-J-02 |
| V2-N-09 | 上传文件病毒扫描 | 可选接入 ClamAV（容器）或外部扫描服务：上传完成后异步扫描，命中隔离并把文档标记 failed + 通知；配置开关与扫描超时 | M2-11 |
| V2-N-10 | 调用外部模型前 PII 脱敏 | 与 V11-D-05 共用规则集，在组装 prompt / 检索上下文发送给外部模型前对手机号 / 身份证 / 邮箱等掩码（按组织 / 供应商开关；自托管模型可关）；回答与引用按配置展示原文或掩码；日志不落未脱敏内容 | V11-D-05 |

---

## 与既有文档的对应

- **v1 全部任务**：见 [development-plan.md](development-plan.md) 与 [tasks.md](tasks.md) 的 M1–M4（本文 v1 映射列出的 M 编号即其任务；gap-review 的 v1 补充已并入对应 M 任务）。
- **v1.1 全部任务**：本文各模块 v1.1 表（共 144 个任务）；总清单见 [tasks.md](tasks.md) 的 v1.1 节。
- **v2 全部任务**：本文各模块 v2 表（共 67 个任务）；总清单见 [tasks.md](tasks.md) 的 v2 节。
- **可选规模组件评估**（Elasticsearch/OpenSearch、ClickHouse、消息中间件 NATS）：见 [scale-infrastructure.md](scale-infrastructure.md)（对应 V11-E-05、V11-I-04、V11-M-12、V11-M-13）。
- **需求来源**：[gap-review.md](gap-review.md)（缺口复核）、[feature-inventory.md](feature-inventory.md)（市场盘点）、[feature-aggregation.md](feature-aggregation.md)（三家聚合）。
- **复核建议对照**：见 [traceability.md](traceability.md)（每轮复核建议 → 具体任务 ID 的完整映射、模块分布与维护约定）。
- **对象存储**：S3 兼容对象存储使用 [erikwang2013/oss](https://github.com/erikwang2013/oss)（v1 的 M4-4 落地；v1.1 的 V11-M-08 做生产化样例）。
