# 发布镜像:直接组装 release.yml 产出的预编译静态二进制(与 Release 资产同源)。
# 构建上下文需包含:
#   artifacts/hermes-router-linux-amd64/hermes-router
#   artifacts/hermes-router-linux-arm64/hermes-router
# 用法(release.yml 自动执行):
#   docker buildx build \
#     --platform linux/amd64,linux/arm64 \
#     --build-arg TARGETARCH=amd64|arm64 \
#     -f docker/artifact.Dockerfile docker/
# 多平台构建时 buildx 会对每个平台以对应 TARGETARCH 各构建一次。

FROM scratch

ARG TARGETARCH

COPY artifacts/hermes-router-linux-${TARGETARCH}/hermes-router /hermes-router
COPY artifacts/README.md /README.md
COPY artifacts/LICENSE /LICENSE
COPY artifacts/NOTICE /NOTICE

ENV PORT=2017 \
    BIND_ADDR=0.0.0.0 \
    DATABASE_URL=/data/hermes-router.db \
    MIMALLOC_ALLOW_THP=0 \
    MIMALLOC_PURGE_DELAY=0

EXPOSE 2017
# 不声明 VOLUME:匿名卷会在更新时造成库分叉(与 deploy/Dockerfile 同口径)。
# 首次启动自动建库;健康检查由编排侧 HTTP /ready 承担(scratch 无 shell 工具)。
LABEL org.opencontainers.image.licenses="AGPL-3.0-only"
LABEL org.opencontainers.image.url="https://hermesrouter.org"
LABEL org.opencontainers.image.source="https://github.com/lioisme/hermes-router"

ENTRYPOINT ["/hermes-router"]
