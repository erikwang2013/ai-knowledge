[简体中文](README.md) | **English**

# ai-knowledge

**Open-source AI knowledge base platform** — a knowledge base for both individuals and enterprises: upload or submit knowledge, then query and summarize it with AI.

Rust (bee-rust framework) · Flutter client · React admin console (based on [bee-rust-admin](https://github.com/erikwang2013/bee-rust-admin)) · drawing on the best of Dify / FastGPT / RAGFlow · single-host and distributed Docker deployment.

> Current status: v1.2.0 — M1 (foundation and accounts) and M2 (knowledge submission and ingestion) are complete: accounts/organizations/invite codes, knowledge-base and document APIs, four knowledge sources, pure-Rust parsing and chunking, the `ai_worker` ingestion pipeline (Redis Streams queue → embeddings → Qdrant), chunk management and retrieval testing, Flutter knowledge-base screens, and single-host Docker deployment. M3–M4 (Q&A and summaries, launch polish) follow the roadmap; see the [documentation](#documentation) below.

## What is this

ai-knowledge turns scattered material into a knowledge base you can talk to:

Submit documents (PDF, Word, Excel, PPT, Markdown, TXT, HTML, CSV), web pages, Q&A pairs, or notes into your own knowledge base. The platform parses, chunks, and vectorizes them in the background. When you ask a question, hybrid retrieval (vector + full-text) finds the most relevant passages so AI can answer **with citations**, and can also **summarize** documents or topics.

- **Individuals**: sign up and get a personal organization and knowledge base; upload and ask on the go with the Flutter client.
- **Enterprises**: create an enterprise organization, invite members with invite codes, manage them by role; platform operators manage tenants, models, quotas, and usage in the admin console.
- **Open-source self-hosting**: one `./compose-up.sh` starts the full single-host stack; the same images scale out to distributed replicas.

## Core capabilities (v1)

- **Accounts and organizations**: username + password + graphical captcha registration/login; personal organization created automatically; enterprise organizations, invite codes, roles (owner / admin / member); revocable JWTs.
- **Submitting knowledge**: chunked file uploads (resume, MD5 instant upload, magic-number checks), web URLs, Q&A pairs, notes; per-organization parse-artifact deduplication.
- **Parsing and chunking**: pure-Rust parsers; structure-aware / QA / table chunking; chunk preview, enable/disable, edit/add/delete (single-chunk re-embedding); retry and reindex on failure; **retrieval testing**.
- **Retrieval**: dense vector + BM25 sparse hybrid retrieval → RRF → optional rerank; multi-KB queries (grouped by embedding model); query-rewrite toggle.
- **Q&A and summaries**: SSE streaming answers, citations with source viewing, conversation history; document summaries (map-reduce async jobs for large documents) and topic summaries; explicit "not found" when there are no hits.
- **Model integration**: providers / models separated (chat / embedding / rerank); OpenAI-compatible, Anthropic, Ollama; encrypted API keys; organization default models.
- **Operations and quotas**: per-call token usage, organization monthly quotas, admin console (tenants, users, knowledge bases, job queue, usage, dashboard).
- **Clients**: Flutter (Android / iOS) for end users; React admin console for platform operators.

## Architecture overview

![Project architecture](docs/diagrams/en/architecture.svg)

In one line: **Flutter / React → nginx → Rust services (server + worker binaries) → MySQL / Redis / Qdrant / object storage → external model services**.

- `server` (`bee_admin`, stateless replicas): accounts and organizations, knowledge base / document APIs, Q&A SSE, summaries / retrieval tests, usage quotas, and admin APIs.
- `ai_worker` (replicas): consumes Redis Streams to parse documents, chunk, embed, and write indexes, plus map-reduce summaries for long documents.
- Three pure-Rust domain libraries: `ai_core` (parsing / chunking / RRF / prompts / citations), `ai_llm` (model gateway), `ai_index` (Qdrant + object storage adapters).
- MySQL is the source of truth for business data and chunks; Redis handles cache, queues, captcha, and rate limiting; Qdrant stores dense + sparse vectors; object storage keeps originals and parse artifacts (local volume for single-host, self-hosted [oss](https://github.com/erikwang2013/oss) (S3-compatible) for distributed setups).

See [docs/architecture.md](docs/architecture.md) and [docs/technical-architecture.md](docs/technical-architecture.md) for details.

## Use cases

| Direction | Description |
|---|---|
| Personal knowledge base | Sign up and use; upload material, ask questions, and summarize on mobile; switch between personal and enterprise organizations |
| Enterprise knowledge base | Multi-tenant, members and invite codes, role permissions, organization default models and retrieval settings, monthly token quotas |
| Private deployment | Single-host `docker compose` in one command for MySQL / Redis / Qdrant / server / web (nginx); `ai_worker` ships in the image (started manually for now); the same image scales horizontally to distributed replicas (M4) |
| Open-source extension | Apache-2.0; Rust backend (bee-rust) + React admin console + Flutter client; prefers erikwang2013's crates |
| Future extensions (v1.1 / v2) | External API + API keys (including OpenAI-compatible), share links / embeds / posters, tag metadata filtering, parent-child chunking, connectors, OCR parsing, GraphRAG, MCP, workflow / agents, and more |

## Project pet · Mingmou

<img src="assets/pet/en/mingmou-onduty.svg" width="150" alt="Mingmou (on duty)">

**Mingmou** is ai-knowledge's night-watch owl: bright eyes stay on citations and sources, seeing first when something is missing from the index. Five states follow platform scenarios and twelve expressions respond to your clicks; on the [project site](site/en/index.html) it is the hero, the verifier on the 404 page, and the text-free "back to top" button. Chinese and English each have their own asset set (`assets/pet/zh/` and `assets/pet/en/`); the site keeps its own copies (`site/assets/img/`) and neither references the other.

| On duty `(⌐■_■)` | Verifying `(・_・)?` | Superuser `(＾▽＾)` | Dozing `(-_-)zZ` | Alarmed `(⊙_⊙)!` |
|---|---|---|---|---|
| <img src="assets/pet/en/mingmou-onduty.svg" width="80" alt="On duty"> | <img src="assets/pet/en/mingmou-verifying.svg" width="80" alt="Verifying"> | <img src="assets/pet/en/mingmou-superuser.svg" width="80" alt="Superuser"> | <img src="assets/pet/en/mingmou-dozing.svg" width="80" alt="Dozing"> | <img src="assets/pet/en/mingmou-alarmed.svg" width="80" alt="Alarmed"> |
| Knowledge base ready | Checking citations | Cross-tenant inspection | Quiet at night | Prompt injection blocked |

Full design, the twelve-expression table, asset inventory, and replacement conventions: [docs/pet.md](docs/pet.md).

## Tech stack

- **Server**: Rust 2024 · bee_rust 1.6.2 (axum 0.8) · bee_orm (MySQL 8.4) · bee_config (INI) · bee_logs (tracing)
- **Data and retrieval**: MySQL 8.4 · Redis 7 (cache / Streams queue / rate limiting) · Qdrant (dense + sparse) · object storage: local volume / self-hosted oss (S3-compatible) / cloud S3
- **Models**: OpenAI-compatible API / Anthropic / Ollama; unified `ai_llm` gateway
- **Reused crates (crates.io)**: `snowflake-id-rust` · `hashids-rust` · `aetherupload-rust` · `poster-rust` · `security-rust` · `jwt-rust` · `encryptable-rust` · `apidoc-rust` · `bee_*`
- **Clients**: Flutter 3.x (Android / iOS) · React 19 + Ant Design 6 (admin console)
- **Deployment**: multi-stage Docker image (server + worker entrypoints) · docker compose · nginx

## Installation and usage

### Option A: Single-host Docker deployment (recommended)

Prerequisites: Linux / macOS with Docker 24+ and Docker Compose v2, plus `openssl` and `envsubst` (Debian/Ubuntu: `apt-get install -y gettext-base`).

```bash
git clone https://github.com/erikwang2013/ai-knowledge.git
cd ai-knowledge/deploy
./compose-up.sh
```

`compose-up.sh` generates `deploy/.env` with random secrets, renders `deploy/conf/app.conf` from `deploy/app.conf.template`, validates the secrets, then runs `docker compose up -d --build` to start MySQL / Redis / Qdrant / server / web (nginx). It listens only on `http://127.0.0.1:8081` by default.

Common operations:

```bash
cd deploy
docker compose ps                        # status (mysql/redis/qdrant/server should be healthy)
docker compose logs -f --tail=100 server # server logs
curl -fsS http://127.0.0.1:8081/api/v1/health    # health check: OK
curl -fsS http://127.0.0.1:8081/api/v1/version   # version
./compose-up.sh --reset                  # remove containers and data volumes (type RESET to confirm)
docker compose down                      # stop and keep data volumes
```

> **Worker**: knowledge ingestion (parse → chunk → embed → Qdrant) is performed by `ai_worker`. The image includes `/app/ai_worker`, but the single-host compose does not yet run it as a long-lived service (planned in M4-3); start it in another terminal under `deploy/` when you need ingestion:
>
> ```bash
> docker compose run --rm --entrypoint /app/ai_worker server   # uses the same conf/app.conf and uploads volume
> ```
>
> Without a running worker, submitted documents stay `pending` and never become `ready`.

See [deploy/README.md](deploy/README.md) for service ports, environment variables, upgrades / backups / reset, worker notes, and troubleshooting; for the full configuration reference see [admin/conf/app.conf.example](admin/conf/app.conf.example).

### Option B: Run from source (development)

Prerequisites: Rust 1.85+ (edition 2024), MySQL 8.4, Redis 7, Qdrant; Node 22 + pnpm for the admin frontend; Flutter 3.x for the Flutter client.

```bash
# 1) Start local infrastructure (MySQL / Redis / Qdrant, bound to 127.0.0.1 only)
cd deploy
cp .env.example .env        # at least set MYSQL_ROOT_PASSWORD and REDIS_PASSWORD
docker compose up -d mysql redis qdrant
cd ..

# 2) Prepare server config; edit DB DSN, Redis password, JWT / app JWT secrets, encrypt_key, etc.
cp admin/conf/app.conf.example admin/conf/app.conf
# Note: placeholders such as change-me are rejected at startup; for local debugging you may set
# [auth] captcha=false and [app_auth] captcha=false

# 3) Start the server (default 0.0.0.0:8080 or the http_addr in app.conf)
BEE_ADMIN_CONF=admin/conf/app.conf cargo run -p bee_admin
# On first start it creates tables, seeds menus/permissions and the initial admin
# (username admin, password from [seed] initial_admin_password)

# 4) Start the worker (ingestion: parse → chunk → embed → Qdrant; shares the same config)
AK_CONF=admin/conf/app.conf cargo run -p ai_worker

# 5) (Optional) Admin frontend dev server (/api proxied to 127.0.0.1:8080)
cd admin/web && pnpm install && pnpm dev

# 6) (Optional) Flutter client
cd app && flutter pub get && flutter run --dart-define=API_BASE_URL=http://127.0.0.1:8080
# On an Android emulator use http://10.0.2.2:8080 to reach the host
```

Tests and checks:

```bash
cargo test -p bee_admin      # needs BEE_ADMIN_DB_DSN pointing to a *_test database; DB tests skip if unset
cargo test -p ai_core -p ai_llm   # pure-Rust domain libs and model gateway
cargo test -p ai_index -p ai_worker  # needs Qdrant / MySQL / Redis test services (AK_TEST_* / BEE_ADMIN_DB_DSN)
cargo check --workspace
cd app && flutter analyze && flutter test
```

### First use and API smoke test

1. **Admin console**: open `http://127.0.0.1:8081` (Docker) or `http://127.0.0.1:8080` (local run); admin username `admin`, initial password is the generated `INITIAL_ADMIN_PASSWORD` or `[seed] initial_admin_password` in the config — change it right after login. The console manages admins, roles, menus, plus tenant and platform-user APIs.
2. **Platform user API** (prefix `/api/v1/app`, with its own identities and JWT separate from admin `/api/v1`): with captcha disabled you can register, log in, and read your profile directly:

```bash
BASE=http://127.0.0.1:8081   # use http://127.0.0.1:8080 when running the server directly
curl -sS -X POST "$BASE/api/v1/app/auth/register" \
  -H 'Content-Type: application/json' \
  -d '{"username":"alice","password":"password123","captcha_id":"","captcha":""}'
# returns data.token; then:
curl -sS "$BASE/api/v1/app/me" -H "Authorization: Bearer <token>"
```

   With captcha enabled, first call `GET /api/v1/app/captcha/new` for `captcha_id` and `image`, then submit the answer as `captcha` in the register/login request; the admin console uses `GET /api/v1/captcha/new` and `POST /api/v1/auth/login`.
3. **Knowledge bases and submission (M2)**: first create an enabled embedding model in the `llm_provider` / `llm_model` tables (model management APIs and admin pages arrive with M3; `GET /api/v1/app/models?org_id=...` lists enabled models). `POST /api/v1/app/kbs` creates a knowledge base; for files call `/api/v1/app/kb-upload/preprocess` → `/api/v1/app/kb-upload/chunk`, then register the document with `POST /api/v1/app/kbs/{kb_id}/documents` (`source_type=file`); URL / Q&A pair / note submissions use the same endpoint. `POST /api/v1/app/kbs/{kb_id}/retrieve-test` runs a retrieval test. A running `ai_worker` is required to consume the queue.
4. **Flutter client**: sign in with a registered account; the home page lists your personal/enterprise organizations and lets you switch. Knowledge-base list / create / detail, document submission (file / URL / Q&A / note), document detail (chunk management) and retrieval testing are available; chat, summaries and usage arrive with M3.

The current release (v1.2.0, milestone M2) provides accounts, organizations, members, invite codes, admin tenant/platform-user APIs, plus knowledge bases, document submission (chunked file / URL / Q&A / note), pure-Rust parsing and chunking, the `ai_worker` ingestion pipeline, chunk management and retrieval-testing APIs and Flutter screens; Q&A, summaries and model-management admin pages arrive in M3.

## Documentation

| Document | Contents |
|---|---|
| [docs/planning.md](docs/planning.md) | Project planning: positioning, borrowings from the three references, v1 acceptance, M1–M4 milestones, v1.1 / v2 roadmap, risks |
| [docs/architecture.md](docs/architecture.md) | Project architecture: layers, tenant model, repository structure, single-host and distributed deployment, security |
| [docs/features.md](docs/features.md) | Feature guide: what each module does and where its boundaries are |
| [docs/technical-architecture.md](docs/technical-architecture.md) | Technical architecture: crate layout, data model, async queue, RAG core, model gateway, concurrency and security |
| [docs/request-flows.md](docs/request-flows.md) | Request flows: login/auth, knowledge ingestion, retrieval testing, Q&A SSE, summaries, admin requests |
| [docs/technology.md](docs/technology.md) | Technology choices: where each technology is used, why, and which crates are reused |
| [docs/README.md](docs/README.md) | Documentation index and SVG diagram inventory |
| [docs/pet.md](docs/pet.md) | Project pet Mingmou: design, five states, twelve expressions, asset inventory, replacement conventions |
| [Design doc](docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md) | Full platform design (data model, API boundaries, settled decisions) |

## Repository structure

```
ai-knowledge/
├── admin/                 # Rust server (bee_admin, extending bee-rust-admin) + web/ admin frontend
├── crates/
│   ├── ai_core/           # parsers (PDF / DOCX / XLSX / PPTX / MD / TXT / HTML / CSV), chunking, sparse encoding & RRF, retrieval config
│   ├── ai_llm/            # model provider gateway (OpenAI-compatible embedding batches; streaming chat / rerank with M3)
│   ├── ai_index/          # Qdrant adapter + object storage adapter (local volume; S3 with M4)
│   └── ai_worker/         # worker binary: Redis Streams queue + parse → chunk → embed → index (map-reduce summaries with M3)
├── app/                   # Flutter client (Android / iOS)
├── deploy/                # single-host compose, config template and one-command startup script (server Dockerfile at repo root)
├── docs/                  # project docs and docs/diagrams/*.svg
├── site/                  # project static site (Chinese/English, served directly by nginx)
└── README.md              # Chinese README (English version: README.en.md)
```

## Roadmap

- **v1** (in progress, M1 and M2 complete): Docker deployment, registration/login, submitting knowledge, AI Q&A and summaries — four milestones M1–M4; see [docs/planning.md](docs/planning.md).
- **v1.1**: tag / metadata filtering, parent-child chunking, PDF page locations, share links / embeds / posters, external API + API keys + OpenAI-compatible endpoints, knowledge-base-level authorization, organization audit, recycle bin, dark mode, k8s manifests.
- **v2**: third-party connectors and batch crawling, optional OCR / layout analysis service, template chunking, image / audio-video knowledge, GraphRAG / Wiki / RAPTOR, agentic retrieval, web search, MCP, IM channels, SSO / OIDC, document-level ACL, evaluation sets, web client, workflows / agents.

## License

- Project code is open source under [Apache-2.0](LICENSE); copyright notices and third-party components are listed in [NOTICE](NOTICE).
- The admin console (`admin/`) extends [bee-rust-admin](https://github.com/erikwang2013/bee-rust-admin) (Apache-2.0).
- The original project pet Mingmou and its assets (`assets/pet/`, `site/assets/img/{zh,en}/pet/`, `site/assets/img/{zh,en}/og.*`, `assets/favicon.svg`) are original works distributed under Apache-2.0 (see [docs/pet.md](docs/pet.md) §5).
- Visual assets inherited from bee-rust-admin (such as `admin/web/public/keeper*.svg`) are **not open source**; commercial use requires a license, see [ASSETS-LICENSE.md](ASSETS-LICENSE.md).
- The Flutter client (`app/`) includes a copy of the same license at `app/LICENSE`.
