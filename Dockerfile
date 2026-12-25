# ai-knowledge 服务端镜像（bee_admin + ai_worker 两个二进制）
#
# 构建（在仓库根目录执行）：
#   docker build --build-arg APP_VERSION=v0.1.0 -t ai-knowledge-server:v0.1.0 .
# 运行（配置通过 BEE_ADMIN_CONF 挂载，默认见 deploy/app.conf.template）：
#   docker run -d -p 127.0.0.1:8080:8080 \
#     -v ./conf/app.conf:/app/conf/app.conf:ro ai-knowledge-server:dev

# 基础镜像可用 --build-arg 覆盖（如慢网络下改用镜像站）
ARG RUST_IMAGE=rust:1-bookworm
ARG RUNTIME_IMAGE=debian:bookworm-slim

# ── 构建阶段 ───────────────────────────────────────────────
FROM ${RUST_IMAGE} AS rust-builder
WORKDIR /src

# 版本号注入：compose 用 --build-arg APP_VERSION=<tag> 传；admin/build.rs 只在
# BRA_VERSION 变化时重跑，所以必须在 COPY 源码之前声明并设成 ENV
ARG APP_VERSION=dev
ENV BRA_VERSION=${APP_VERSION}
# 部分网络环境（代理/NAT）下 HTTP/2 多路复用会让 sparse index 更新卡住，禁用后走多连接稳定
ENV CARGO_HTTP_MULTIPLEXING=false

# 先拷贝清单/源码，再构建两个二进制（ai_worker 目前是占位入口，随镜像一起交付）
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY admin/Cargo.toml admin/build.rs ./admin/
COPY admin/src ./admin/src
RUN cargo build --release -p bee_admin -p ai_worker

# ── 运行阶段 ───────────────────────────────────────────────
FROM ${RUNTIME_IMAGE}
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates tzdata curl \
    && rm -rf /var/lib/apt/lists/*

# 非 root 运行（uid/gid 10001）；/app/conf 与 /app/uploads 由 compose 挂载
RUN groupadd --gid 10001 app \
    && useradd --uid 10001 --gid 10001 --home-dir /app --shell /usr/sbin/nologin --no-create-home app

WORKDIR /app
COPY --from=rust-builder /src/target/release/bee_admin /src/target/release/ai_worker ./
COPY LICENSE NOTICE ASSETS-LICENSE.md ./
RUN mkdir -p /app/uploads /app/conf && chown -R 10001:10001 /app

USER 10001:10001
ENV BEE_ADMIN_CONF=/app/conf/app.conf
EXPOSE 8080
CMD ["/app/bee_admin"]
