[简体中文](README.md) | **English**

# ai-knowledge

**Open-source AI knowledge base platform** — a knowledge base for both individuals and enterprises: upload or submit knowledge, then query and summarize it with AI.

Rust (bee-rust framework) · Flutter client · React admin console (based on [bee-rust-admin](https://github.com/erikwang2013/bee-rust-admin)) · drawing on the best of Dify / FastGPT / RAGFlow · single-host and distributed Docker deployment.

> Current status: v1.3.6 — M1 (foundation and accounts) and M2 (knowledge submission and ingestion) are complete; v1.3.0 added mainstream domestic and international LLM support and admin model management; v1.3.1 completes operations and data governance hardening (DB/uploads backups + checksums + mirror + PITR, usage/job-history retention cleanup, `/metrics` table-size gauges, `erik_` table prefix with automatic migration) and business kill switches (`[features]`, `registration_mode`, `worker_enabled`); v1.3.2 completes global shutdown switches for admin login, non-super admins, platform users, platform login and platform registration; v1.3.3 adds the one-click installer [scripts/install.sh](scripts/install.sh), bilingual install guides, and trims the static site to product overview, install docs, usage guide and released version history; v1.3.4 fixes the URL-fetch SSRF DNS-rebinding window, enforces a 2000-character retrieval-test limit, adds worker pool / snowflake-node overrides, fixes admin console UX and auth retry, fixes English-site navigation/copy/interactions, and adds static-site and installer tests; v1.3.5 adds interactive Flutter captcha and runtime client API base URL (domain) configuration, Android release signing and mobile network policy, outbound Webhook IP pinning, Redis distributed job locks, async local storage, Q&A / note length limits, tighter deploy config permissions, aligned docs / static site and CI mobile checks; v1.3.6 hardens security and operations (LLM provider base URL validation rejects link-local / cloud-metadata / unspecified / multicast targets, LLM HTTP clients disable redirects and error messages no longer include upstream response body excerpts, optional `/metrics` Bearer token, `compose-up.sh` parses `.env` as data / percent-encodes the MySQL password in the DSN / keeps the Redis password in a read-only config file / derives `APP_VERSION` from an exact tag, `install.sh` pins the Docker installer SHA-256 and defaults to cloning the v1.3.6 tag, pre-upgrade backup and rollback steps, `Cargo.lock` and `app/pubspec.lock` tracked again with `--locked` in Docker / CI), fixes worker heartbeat validation, parse concurrency bounds, usage recording timing, reclaim and due-job claiming, SIGTERM graceful shutdown and re-embed hash verification, and improves Flutter document auto-polling / pull-to-refresh, KB detail paging, explicit HTTPS-only rejection in release builds, admin narrow-screen and error UX, captcha keyboard / accessibility and site search error retry. Remaining M3 work (Q&A and summaries) and M4 (launch polish) follow the roadmap; see the [documentation](#documentation) below.

## What is this

ai-knowledge turns scattered material into a knowledge base you can talk to:

Submit documents (PDF, Word, Excel, PPT, Markdown, TXT, HTML, CSV), web pages, Q&A pairs, or notes into your own knowledge base. The platform parses, chunks, and vectorizes them in the background. When you ask a question, hybrid retrieval (vector + full-text) finds the most relevant passages so AI can answer **with citations**, and can also **summarize** documents or topics.

- **Individuals**: sign up and get a personal organization and knowledge base; upload and ask on the go with the Flutter client.
- **Enterprises**: create an enterprise organization, invite members with invite codes, manage them by role; platform operators use the admin console's system pages and model management (`/kb/model`); tenant / platform-user / knowledge-base / usage operations pages are not available yet (tenant and platform-user APIs exist).
- **Open-source self-hosting**: run `./scripts/install.sh` (or `curl -fsSL https://raw.githubusercontent.com/erikwang2013/ai-knowledge/main/scripts/install.sh | bash`) to check dependencies, clone the repository, generate secrets and config, and start the full single-host stack in one command; the same images scale out to distributed replicas.

## Core capabilities (v1)

- **Accounts and organizations** (M1): username + password + graphical captcha registration/login; personal organization created automatically; enterprise organizations, invite codes, roles (owner / admin / member); revocable JWTs (`token_version`).
- **Submitting knowledge** (M2): chunked file uploads (resume, MD5 instant upload, extension allowlist / 50 MB limit), web URLs (SSRF-safe), Q&A pairs (question ≤ 2000 chars, answer ≤ 20000 chars), notes (≤ 100000 chars); values over the limit return 400; per-organization parse-artifact deduplication.
- **Parsing and chunking** (M2): pure-Rust parsers (PDF / DOCX / XLSX / PPTX / MD / TXT / HTML / CSV); structure-aware / QA / table chunking; chunk preview, enable/disable, edit/add/delete (single-chunk re-embedding); retry and reindex on failure; **retrieval testing**.
- **Retrieval** (retrieval test shipped in M2; full chat / multi-KB with M3): dense vector + BM25 sparse hybrid retrieval → RRF; the rerank gateway is ready, query rewrite and the chat pipeline arrive with M3.
- **Q&A and summaries** (M3 planned): SSE streaming answers, citations with source viewing, conversation history; document summaries (map-reduce async jobs for large documents) and topic summaries; explicit "not found" when there are no hits.
- **Model integration** (shipped in v1.3.0): providers / models separated (chat / embedding / rerank); OpenAI-compatible (OpenAI / DeepSeek / Qwen / Zhipu GLM / Kimi / Doubao / MiniMax / Baidu Qianfan / Tencent Hunyuan / SiliconFlow, etc.), Anthropic Messages and Ollama; streaming chat SSE, rerank, connectivity tests; admin page `/kb/model` and APIs `/api/v1/llm-providers`, `/api/v1/llm-models` to configure base URLs and API keys (AES-256-GCM at rest, only the last four characters returned); in-use model protection; organization default models (configured through org APIs for now; no client / admin UI yet).
- **Operations and quotas** (M3 planned): per-call token usage, organization monthly quotas, admin console (tenants, users, knowledge bases, job queue, usage, dashboard).
- **Clients** (Flutter M1/M2: sign in, orgs, knowledge bases, submission, chunk management, retrieval test): Flutter (Android / iOS) for end users; React admin console for platform operators.
- **Security and reliability** (v1.3.0): login / signup / captcha / API rate limits (Redis-shared, `[app_auth] rate_*` and Redis admin login lockout); AES-256-GCM encryption of sensitive fields and model API keys; upload allowlist and URL SSRF guard (connect pinned to the validated IP after DNS checks; web URL fetching allows public addresses only); outbound Webhooks intentionally allow loopback / private targets (for self-hosted / internal receivers) while blocking link-local / unspecified addresses; any blocked resolved address rejects the target, and the connection is pinned to the validated IP with redirects and env proxies disabled to close DNS rebinding; Android release builds require HTTPS (cleartext HTTP only in debug / profile manifests); iOS uses a local-network-only ATS exception (`NSAllowsLocalNetworking`) and keeps arbitrary loads off; production / release deployments should use HTTPS; queue retry backoff / DLQ / version guards; embedding cache TTL jitter, singleflight lock and corrupt-value self-heal; model calls with 60s timeout, retry backoff, concurrency and Redis rate limit; nginx edge rate limits. v1.3.6 adds LLM provider `base_url` validation (rejects link-local / cloud-metadata / unspecified / multicast targets while keeping loopback and private LAN addresses for Ollama / self-hosted models), disables redirects in LLM HTTP clients, and removes upstream response body excerpts from error messages; `/metrics` supports an optional Bearer token (`[metrics] token` or env `BEE_ADMIN_METRICS_TOKEN`; empty keeps the legacy unauthenticated behavior); Flutter release builds reject `http://` with an explicit HTTPS-only message.
- **Operations & data governance** (v1.3.1 / v1.3.2): business kill switches (`[features]` platform API master switch, admin login / non-super-admin shutdown / platform user shutdown / platform login / platform registration, org / KB writes / uploads / URL / Q&A-note / retrieval test / model management / connectivity test, `[app_auth] registration_mode` registration control, `[queue] worker_enabled` worker consumption switch; disabled entries return 503 `feature.disabled`); built-in `db_backup` (mysqldump + `.sha256`), `uploads_backup` (uploads tar.gz + `.sha256`) and `backup_verify` (existence / non-empty / digest / freshness / mirror; failures emit Webhook `backup.failed`); compose separates `backups-data` / `backups-mirror-data` volumes and enables MySQL ROW binlog for PITR; retention jobs `usage_log_clean` and `kb_job_clean` bound table growth; `/metrics` exposes database table sizes / row estimates; all tables use the `erik_` prefix with automatic legacy RENAME migration; scheduled jobs use a Redis distributed mutex across server instances (falling back to in-process mutual exclusion when Redis is unavailable); local object storage uses async non-blocking file I/O. Since v1.3.6 `/metrics` can be protected with `[metrics] token` (or the compose-generated `METRICS_TOKEN`), requiring `Authorization: Bearer` when scraping; on startup the worker validates heartbeat settings (`heartbeat_secs > 0`, heartbeat milliseconds below the 600s lock TTL, `reclaim_idle_ms > heartbeat*1000`), and server / worker handle SIGTERM with graceful shutdown; `compose-up.sh` parses `deploy/.env` line by line as data (never sources it), percent-encodes the MySQL password in the DSN, writes the Redis password into `deploy/conf/redis.conf` (mode 0700 `deploy/conf`, mounted read-only, no longer on the command line / env vars / healthcheck args), and derives `APP_VERSION` from an exact git tag when unset; `install.sh` pins the default Docker installer SHA-256 (custom URLs must supply an explicit checksum) and clones the v1.3.6 tag by default; pre-upgrade backup and rollback steps are in [deploy/README.md](deploy/README.md); `Cargo.lock` and `app/pubspec.lock` are committed and tracked again, and Docker / CI builds use `--locked`; see [docs/operations.md](docs/operations.md).

## Feature map

![Feature map](docs/diagrams/en/features.svg)

Six feature domains and the v1 / v1.1 / v2 roadmap: [docs/features.md](docs/features.md).

## Architecture overview

![Project architecture](docs/diagrams/en/architecture.svg)

In one line: **Flutter / React → nginx → Rust services (server + worker binaries) → MySQL / Redis / Qdrant / object storage → external model services**.

- `server` (`bee_admin`, stateless replicas): accounts and organizations, knowledge base / document / chunk APIs, retrieval test, model provider / model management and connectivity tests (chat SSE and summaries with M3), rate limits / audit / usage quotas and admin APIs.
- `ai_worker` (replicas): consumes Redis Streams (doc/chunk locks, heartbeat renewal, 5/30/120s retry backoff, reclaim, DLQ), parsing cache, chunking, embedding + cache and index writes (map-reduce summaries with M3).
- Three pure-Rust domain libraries: `ai_core` (parsing / chunking / sparse encoding / RRF / retrieval config; prompts and citations with M3), `ai_llm` (model gateway: streaming chat SSE / batched embedding / rerank, Anthropic adapter, retry backoff, concurrency and Redis rate limit, connectivity tests), `ai_index` (Qdrant + local object store; S3 with M4).
- MySQL is the source of truth for business data and chunks; Redis handles cache, queues, locks, rate limiting and captcha; Qdrant stores dense + sparse vectors; object storage keeps originals and parse artifacts (local volume for single-host, self-hosted [oss](https://github.com/erikwang2013/oss) (S3-compatible) for distributed setups).

See [docs/architecture.md](docs/architecture.md) and [docs/technical-architecture.md](docs/technical-architecture.md) for details.

### Request cycles

![Knowledge submission and ingestion request cycle](docs/diagrams/en/request-ingest.svg)

![Retrieval test request cycle](docs/diagrams/en/request-retrieval-test.svg)

Full steps and failure branches: [docs/request-flows.md](docs/request-flows.md).

### Lifecycle

![Document and job lifecycle](docs/diagrams/en/lifecycle.svg)

The document state machine (`pending → parsing → indexing → ready / failed`) and async job lifecycle (`queued → running → done / failed` with locks, backoff, reclaim and DLQ) are implemented in M2; see [docs/request-flows.md](docs/request-flows.md) and [docs/technical-architecture.md](docs/technical-architecture.md).

## Use cases

| Direction | Description |
|---|---|
| Personal knowledge base | Sign up and use; upload material, ask questions, and summarize on mobile; switch between personal and enterprise organizations |
| Enterprise knowledge base | Multi-tenant, members and invite codes, role permissions, organization default models and retrieval settings (configured through org APIs for now), monthly token quotas |
| Private deployment | One-click installer `scripts/install.sh` prepares dependencies and starts MySQL / Redis / Qdrant / server / web (nginx); `ai_worker` ships in the image (started manually for now); the same image scales horizontally to distributed replicas (M4) |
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

#### One-click install

On Linux (recommended) or macOS, install with one command:

```bash
curl -fsSL https://raw.githubusercontent.com/erikwang2013/ai-knowledge/main/scripts/install.sh | bash
```

Or run it inside an existing checkout:

```bash
git clone --depth 1 https://github.com/erikwang2013/ai-knowledge.git
cd ai-knowledge
./scripts/install.sh
```

What the script does:

1. Checks `docker` / `docker compose` / `openssl` / `envsubst` / `curl` (plus `git` in remote mode). On Linux, missing base packages are installed with the system package manager; if Docker or Compose v2 is missing it runs Docker's official install script at `https://get.docker.com` (the default script SHA-256 is pinned and verification failure aborts; override with `AIK_DOCKER_INSTALL_URL`, and custom URLs must explicitly provide `AIK_DOCKER_INSTALL_SHA256`); if the current user cannot access Docker it runs Docker commands through `sudo` for this session and adds the user to the `docker` group (effective after re-login).
2. Uses the current checkout when run inside a repository and derives `APP_VERSION`; when piped from `curl` it clones into `./ai-knowledge` (clones the `v1.3.6` tag by default; override with `--dir` / `--branch`).
3. Calls `deploy/compose-up.sh` to generate random secrets and `deploy/.env` (including the `/metrics` `METRICS_TOKEN`), render `deploy/conf/app.conf` and `deploy/conf/redis.conf`, build images and start MySQL / Redis / Qdrant / server / web (nginx).
4. Polls the health check and prints the admin URL and where to find the initial password.

Automatic dependency installation is Linux-only; on macOS / Windows install Docker Desktop plus `git`, `curl`, `openssl` and `envsubst` first (Homebrew works on macOS), or use the manual deployment below.

Common options:

```bash
./scripts/install.sh --help
./scripts/install.sh --dir /opt/ai-knowledge --branch main   # remote mode: install directory / branch
./scripts/install.sh --no-deps          # fail instead of auto-installing missing dependencies
```

It listens only on `http://127.0.0.1:8081` by default; admin username `admin`, initial password in `deploy/.env` as `INITIAL_ADMIN_PASSWORD` (used only on first database creation; change it right after login).

#### Manual deployment (compose-up.sh)

Prerequisites: Linux / macOS with Docker 24+ and Docker Compose v2, plus `openssl` and `envsubst` (Debian/Ubuntu: `apt-get install -y gettext-base`).

```bash
git clone https://github.com/erikwang2013/ai-knowledge.git
cd ai-knowledge/deploy
./compose-up.sh
```

`compose-up.sh` generates `deploy/.env` with random secrets (including `METRICS_TOKEN`), renders `deploy/conf/app.conf` from `deploy/app.conf.template` (`deploy/conf` is mode 0700 and `app.conf` stays 0644 for container uid 10001, so other host users cannot read secrets), writes the Redis password into the read-only mounted `deploy/conf/redis.conf` (not on the command line / env vars / healthcheck args), validates the secrets, then runs `docker compose up -d --build` to start MySQL / Redis / Qdrant / server / web (nginx). The script parses `deploy/.env` line by line as data (never sources it) and percent-encodes the MySQL password in the DSN; `APP_VERSION` is derived from an exact git tag when unset. It listens only on `http://127.0.0.1:8081` by default.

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
> docker compose run --rm -e AK_SNOWFLAKE_WORKER=2 --entrypoint /app/ai_worker server   # uses the same conf/app.conf and uploads volume
> ```
>
> Without a running worker, submitted documents stay `pending` and never become `ready`. On startup `ai_worker` validates queue heartbeat settings (`heartbeat_secs > 0`, heartbeat milliseconds below the 600s lock TTL, `reclaim_idle_ms > heartbeat*1000`) and supports graceful shutdown on SIGTERM.

See [deploy/README.md](deploy/README.md) for service ports, environment variables, pre-upgrade backup and rollback, reset, worker notes, and troubleshooting; backup/restore, retention and data growth governance are covered in [docs/operations.md](docs/operations.md); for the full configuration reference see [admin/conf/app.conf.example](admin/conf/app.conf.example).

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
# The API base URL (domain / server address) can also be changed at runtime in the client via API domain settings and persisted
# On an Android emulator use http://10.0.2.2:8080 to reach the host (only debug / profile builds allow local HTTP cleartext; Android release builds require HTTPS, iOS has a local-network ATS exception only; production deployments should use HTTPS)
```

Tests and checks:

```bash
cargo test -p bee_admin      # needs BEE_ADMIN_DB_DSN pointing to a *_test database; skips if unset (fails when CI / AK_TEST_STRICT=1)
cargo test -p ai_core -p ai_llm   # pure-Rust domain libs and model gateway
cargo test -p ai_index -p ai_worker  # needs Qdrant / MySQL / Redis test services (AK_TEST_* / BEE_ADMIN_DB_DSN)
cargo check --workspace
cd app && flutter analyze && flutter test
```

`Cargo.lock` and `app/pubspec.lock` are committed and tracked; Docker builds and CI use `--locked`. `scripts/check-site.sh` fails when `site/` is missing (set `AK_ALLOW_NO_SITE=1` to skip explicitly) and verifies every non-404 HTML page is covered by `sitemap.xml` and `search-index.json`.

CI (GitHub Actions) stays manual (`workflow_dispatch`); pushes and pull requests do not trigger it automatically. Before merging or tagging a release, run the full CI manually via the repository's Actions → CI → Run workflow and confirm every job is green. Besides `flutter analyze` / `flutter test`, the Flutter job validates mobile network and signing configuration (Android manifest cleartext policy, iOS ATS, release signing) and builds an Android debug APK; a separate `flutter-ios` job builds the iOS simulator on `macos-latest`; the docker job builds the `admin/web` admin image and validates the compose config.

### First use and API smoke test

1. **Admin console**: open `http://127.0.0.1:8081` (Docker) or `http://127.0.0.1:8080` (local run); admin username `admin`, initial password is the generated `INITIAL_ADMIN_PASSWORD` or `[seed] initial_admin_password` in the config — change it right after login. The console provides system pages (dashboard, admins, roles, menus, departments, login logs, audit logs, dictionaries, jobs, notices, config, exports, notifications, attachments), the profile page and model management `/kb/model`; tenant / platform-user / knowledge-base / usage operations pages are not available yet (tenant and platform-user APIs exist).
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
3. **Model setup and knowledge bases (M2/M3)**: sign in to the admin console at `http://127.0.0.1:8081` → “Model management (`/kb/model`)” to add a provider (base URL + API key, with presets for mainstream international and domestic providers) and models (chat / embedding / rerank), and test connectivity; `GET /api/v1/app/models?org_id=...` lists enabled models. `POST /api/v1/app/kbs` creates a knowledge base; for files call `/api/v1/app/kb-upload/preprocess` → `/api/v1/app/kb-upload/chunk`, then register the document with `POST /api/v1/app/kbs/{kb_id}/documents` (`source_type=file`); URL / Q&A pair / note submissions use the same endpoint. `POST /api/v1/app/kbs/{kb_id}/retrieve-test` runs a retrieval test. A running `ai_worker` is required to consume the queue.
4. **Flutter client**: sign in with a registered account (sign-up / sign-in captcha is interactive: click / rotate / slider, with keyboard and semantic accessibility support); the home page lists your personal/enterprise organizations and lets you switch; the API base URL (domain / server address) can be configured at runtime in the client via API domain settings and persisted (Android debug / profile builds allow local HTTP cleartext, release builds reject `http://` with an explicit HTTPS-only message; iOS only has the ATS `NSAllowsLocalNetworking` local-network exception and does not allow arbitrary HTTP; production deployments should use HTTPS). Knowledge-base list / create / detail (with load-more paging), document submission (file / URL / Q&A / note), document detail (chunk management, auto-polling about every 3 seconds while processing plus pull-to-refresh; chunk edits cannot be dismissed mid-save) and retrieval testing are available; chat, summaries and usage arrive with M3.

The current release (v1.3.6) provides accounts, organizations, members, invite codes, admin tenant/platform-user APIs, mainstream domestic and international model provider / model management (admin `/kb/model` and `/api/v1/llm-providers`, `/api/v1/llm-models` APIs), operations and data governance (verified mirror backups, retention cleanup, metrics, optional `/metrics` Bearer token, `erik_` table prefix migration) and business kill switches, plus knowledge bases, document submission (chunked file / URL / Q&A / note), pure-Rust parsing and chunking, the `ai_worker` ingestion pipeline, chunk management and retrieval-testing APIs and Flutter screens, and the `scripts/install.sh` one-click installer; Q&A, summaries and the remaining admin pages follow in later milestones.

## Documentation

| Document | Contents |
|---|---|
| [docs/planning.md](docs/planning.md) | Project planning: positioning, borrowings from the three references, v1 acceptance, M1–M4 milestones, v1.1 / v2 roadmap, risks |
| [docs/architecture.md](docs/architecture.md) | Project architecture: layers, tenant model, repository structure, single-host and distributed deployment, security |
| [docs/features.md](docs/features.md) | Feature guide: what each module does and where its boundaries are |
| [docs/technical-architecture.md](docs/technical-architecture.md) | Technical architecture: crate layout, data model, async queue, RAG core, model gateway, concurrency and security |
| [docs/request-flows.md](docs/request-flows.md) | Request flows: login/auth, knowledge ingestion, retrieval testing, Q&A SSE, summaries, admin requests |
| [docs/technology.md](docs/technology.md) | Technology choices: where each technology is used, why, and which crates are reused |
| [docs/operations.md](docs/operations.md) | Operations & data governance: backup / restore / PITR, mirror and verification, retention cleanup jobs, table growth monitoring and sharding roadmap |
| [docs/README.md](docs/README.md) | Documentation index and SVG diagram inventory |
| [docs/pet.md](docs/pet.md) | Project pet Mingmou: design, five states, twelve expressions, asset inventory, replacement conventions |
| [Design doc](docs/superpowers/specs/2026-12-21-ai-knowledge-platform-design.md) | Full platform design (data model, API boundaries, settled decisions) |

## Repository structure

```
ai-knowledge/
├── admin/                     # Rust server (bee_admin, extending bee-rust-admin) + web/ admin frontend
│   ├── src/api/v1/app/        # Platform user APIs: auth / orgs / models / kbs / documents / chunks / upload / retrieval
│   ├── src/api/v1/            # Admin APIs (model management / tenants / app users / roles / menus / jobs / audit / config / notify, ...)
│   ├── src/{auth,app_auth,crypto,hid,job_queue,llm_gate,retrieval,url_fetch,security_scan}.rs
│   ├── src/jobs/              # Built-in jobs (backup / retention cleanup / scheduler / kb_requeue_stuck)
│   ├── src/backup/            # DB & uploads backup, sha256 checksum, mirror and verification job
│   ├── tests/                 # Platform and admin integration tests (rate limits / ingest / retrieval / security / isolation)
│   └── web/                   # React 19 + Ant Design 6 admin console (Vite 8; includes /kb/model model management)
├── crates/
│   ├── ai_core/               # Parsers (PDF / DOCX / XLSX / PPTX / MD / TXT / HTML / CSV), chunking, sparse encoding & RRF, retrieval config
│   ├── ai_llm/                # Model gateway: streaming chat SSE · batched embedding · rerank · retry backoff · semaphore · Redis limiter
│   ├── ai_index/              # Qdrant adapter (dense + sparse, emb_{model_id}) + local object store (S3 with M4)
│   ├── ai_store/              # Data models / DDL / snowflake / usage accounting
│   └── ai_worker/             # Worker: Redis Streams queue + ingestion pipeline + re-embed / reindex + lifecycle maintenance
│       ├── src/pipeline/      # ingest / reembed / lock / orphans / common (embed cache singleflight + failure cleanup)
│       └── src/{queue,conf,main}.rs
├── app/                       # Flutter client (Android / iOS)
│   ├── lib/core/              # api_client · session · router · aether_upload chunked client
│   ├── lib/features/          # auth · home · org · kb (KB / submission / chunks / retrieval test)
│   └── test/                  # Flutter unit / screen tests (63)
├── assets/                    # Project pet Mingmou zh/en assets
├── deploy/                    # Single-host compose, config template, compose-up.sh and deployment docs
├── docs/                      # Project docs + docs/diagrams/*.svg (including en/)
├── plan/                      # Development plans / tasks / review matrices (maintained on dev)
├── scripts/                   # One-click installer install.sh, site check check-site.sh, installer test test-install.sh
├── site/                      # Static project site (product / install / usage / releases, zh/en, maintained on dev)
├── Dockerfile                 # Multi-stage server image (server + worker entrypoints, non-root)
├── Cargo.toml                 # Cargo workspace and release profile
└── README.md                  # Chinese README (English version: README.en.md)
```

## Roadmap

- **v1** (in progress; M1, M2 and v1.3.0–v1.3.6 model management, operations hardening, kill switches, one-click install and security/UX fixes complete): Docker deployment, registration/login, submitting knowledge, model integration management, AI Q&A and summaries — four milestones M1–M4; see [docs/planning.md](docs/planning.md).
- **v1.1**: tag / metadata filtering, parent-child chunking, PDF page locations, share links / embeds / posters, external API + API keys + OpenAI-compatible endpoints, knowledge-base-level authorization, organization audit, recycle bin, dark mode, k8s manifests.
- **v2**: third-party connectors and batch crawling, optional OCR / layout analysis service, template chunking, image / audio-video knowledge, GraphRAG / Wiki / RAPTOR, agentic retrieval, web search, MCP, IM channels, SSO / OIDC, document-level ACL, evaluation sets, web client, workflows / agents.

## License

- Project code is open source under [Apache-2.0](LICENSE); third-party components are listed in [NOTICE](NOTICE).
- The admin console (`admin/`) extends [bee-rust-admin](https://github.com/erikwang2013/bee-rust-admin) (Apache-2.0).
- The original project pet Mingmou and its assets (`assets/pet/`, `site/assets/img/{zh,en}/pet/`, `site/assets/img/{zh,en}/og.*`, `assets/favicon.svg`) are original works distributed under Apache-2.0 (see [docs/pet.md](docs/pet.md) §5).
- Visual assets inherited from bee-rust-admin (such as `admin/web/public/keeper*.svg`) are **not open source**; commercial use requires a license, see [ASSETS-LICENSE.md](ASSETS-LICENSE.md).
- The Flutter client (`app/`) includes a copy of the same license at `app/LICENSE`.
- **Commercial licensing**: contact [erik@erik.xyz](mailto:erik@erik.xyz).
## Build and obfuscation

- **Rust**: `[profile.release]` enables LTO, `codegen-units = 1` and `strip = "symbols"` (unwind kept so worker job-level panic isolation still works).
- **Admin console**: `pnpm build` uses Vite production minification (Oxc minify, CSS minify, no sourcemap).
- **Flutter**: release builds can enable obfuscation: `cd app && flutter build apk --release --obfuscate --split-debug-info=build/symbols`; Android release signing is configured through a non-committed `app/android/key.properties` or environment variables (release builds are refused when unset; the debug key is not used); Android release builds require HTTPS (`http://` produces an explicit HTTPS-only message; cleartext HTTP only in debug / profile manifests), while iOS applies an ATS local-network-only exception (`NSAllowsLocalNetworking`) and keeps `NSAllowsArbitraryLoads` off; production / release deployments should use HTTPS.
