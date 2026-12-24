# hermes-router 多阶段构建:前端构建产物经 rust-embed 内嵌进后端二进制
# (生产=单二进制内嵌 SPA;STATIC_DIR 仍可在运行时覆盖)
# 发布镜像(ghcr.io/lioisme/hermes-router)由 release.yml 以预编译二进制组装,
# 见 docker/artifact.Dockerfile;本文件用于源码构建与 CI 验证。

# ── 阶段 0:前端构建(Vite 产物,供 rust-embed 编译期内嵌)────────────────
# 前端已分仓(hermes-web):经 buildx 命名上下文注入,与 hermes-core /
# hermes-driver 同一形态(见 compose 的 additional_contexts / CI 的 --build-context)。
FROM node:22-alpine AS web
WORKDIR /hermes-web
COPY --from=hermes-web package.json package-lock.json ./
RUN npm ci
COPY --from=hermes-web . .
RUN npm run build

# ── 阶段 1:后端构建(musl 静态链接,rustls 免 openssl)────────────────
FROM rust:1.96.0-alpine AS builder
RUN apk add --no-cache musl-dev build-base git cmake perl linux-headers
WORKDIR /hermes-router
COPY Cargo.toml Cargo.lock rust-toolchain.toml LICENSE NOTICE ./
COPY rust/ rust/
COPY tools/ tools/
# 命名源码上下文保持与 hermes-core 相邻路径和唯一类型来源。
COPY --from=hermes-core Cargo.toml Cargo.lock rust-toolchain.toml /hermes-core/
COPY --from=hermes-core rust/ /hermes-core/rust/
COPY --from=hermes-core tools/ /hermes-core/tools/
# 公开厂商驱动仓(与 hermes-core 同级的 path 依赖)。
COPY --from=hermes-driver Cargo.toml Cargo.lock rust-toolchain.toml /hermes-driver/
COPY --from=hermes-driver drivers/ /hermes-driver/drivers/
COPY --from=hermes-driver tools/ /hermes-driver/tools/
# rust-embed 在编译期读取 webui/dist,目录缺失会硬失败(预期行为)
COPY --from=web /hermes-web/dist webui/dist
RUN cargo build --release -p hermes-router-server

# ── 阶段 2:运行镜像(仅二进制)──────────────────────────────────────
FROM alpine:3.20
# OGANESSON_V1 T5.3(F16):非 root 运行(固定 uid/gid 10001;与 k8s
# securityContext 同值)。绑定挂载宿主目录时须让 uid 10001 可写(见 OPERATIONS)。
RUN apk add --no-cache ca-certificates tzdata \
    && addgroup -S -g 10001 hermes \
    && adduser -S -u 10001 -G hermes hermes \
    && mkdir -p /data /logs \
    && chown -R hermes:hermes /data /logs
WORKDIR /app
COPY --from=builder --chown=hermes:hermes /hermes-router/target/release/hermes-router /app/hermes-router
COPY --from=builder /hermes-router/LICENSE /LICENSE
COPY --from=builder /hermes-router/NOTICE /NOTICE
USER hermes
ENV PORT=2017 \
    BIND_ADDR=0.0.0.0 \
    DATABASE_URL=/data/hermes-router.db \
    MIMALLOC_ALLOW_THP=0 \
    MIMALLOC_PURGE_DELAY=0
LABEL org.opencontainers.image.licenses="AGPL-3.0-only"
LABEL org.opencontainers.image.url="https://hermesrouter.org"
LABEL org.opencontainers.image.source="https://github.com/lioisme/hermes-router"
EXPOSE 2017
# BERKELIUM_V1 D11(第九十四次业主令⑪):探针统一 /ready(真实 DB 往返)——
# 旧 /health 是静态串(进程活着但服务不可达时仍 200);超时 3s < busy_timeout(10s)
# ⇒ 写锁窗内三连败 = docker 误杀重启(间歇不可达机制①)。15s 超时 + 30s 启动窗
# 覆盖迁移/冷启动;三处口径(Dockerfile/compose/k8s)同批对齐。
HEALTHCHECK --interval=15s --timeout=15s --retries=3 --start-period=30s \
    CMD wget -qO- http://127.0.0.1:2017/ready || exit 1
CMD ["./hermes-router"]
