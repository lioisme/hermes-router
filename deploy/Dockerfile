# Hermes Router 服务器端部署镜像:组装本地交叉编译的 aarch64-musl 静态二进制。
# 零网络拉取(FROM scratch),构建上下文仅需 hermes-router 一个文件。
# 由 scripts/deploy.ps1 自动执行,手工用法见 deploy/README.md。
#
# CURIUM_V1 D1(令① / CU-01):**不声明 VOLUME** —— compose 是挂载唯一权威。
# 旧 `VOLUME /data` 声明会在任何一次未带 bind mount 的容器创建时 fork 出匿名卷,
# 应用 `create_if_missing` 在空库上平滑自建 = 「更新后实例消失」事故的数据分叉面。

FROM scratch

COPY hermes-router /hermes-router
# MEITNERIUM_V1:根证书束(scratch 零系统 CA ⇒ bunproxy BoringSSL 验签恒败,
# 免费档全量 502 的根因)。由 apply 脚本从宿主 /etc/ssl/certs 提取进构建上下文;
# 缺文件时构建失败 = fail-closed(禁无 CA 镜像上跑)。
COPY ca-certificates.crt /etc/ssl/certs/ca-certificates.crt

ENV PORT=2017 \
    BIND_ADDR=0.0.0.0 \
    DATABASE_URL=/data/hermes-router.db

EXPOSE 2017

ENTRYPOINT ["/hermes-router"]
