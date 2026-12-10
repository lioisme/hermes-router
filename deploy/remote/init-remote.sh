# Hermes Router 远程服务器初始化脚本(scripts/deploy.ps1 首次部署时自动上传执行;
# 也可手工 bash init-remote.sh <用户名> 单独执行)。
# 幂等:重复运行不破坏既有数据;仅当 .env 缺失时才生成初始配置。
# YTTERBIUM_V1 D2:管理员 = 首个注册用户,旧 ADMIN_EMAIL/ADMIN_PASSWORD 种子面
# 整条退役(config.rs 零读者)—— 本脚本不再收集/写入管理员凭据。
# CALIFORNIUM_V1 D1(CF-01):.env 不预置数据库放行位 —— 数据分叉守卫由
# 安装标记(hermes-router.installed,首启自动落盘)承担,零人工动作。
set -eu

USERNAME="${1:?usage: init-remote.sh <username>}"
DIR="$HOME/hermes-router"

mkdir -p "$DIR/db"
cd "$DIR"

if [ ! -f .env ]; then
  JWT=$(openssl rand -hex 32)
  CHSEC=$(openssl rand -hex 32)
  umask 077
  cat > .env <<EOF
JWT_SECRET=$JWT
HERMES_ROUTER_CHANNEL_SECRET=$CHSEC
HERMES_ROUTER_ENV=production
# ORION_V1 D13:受信代理网段(环回 + RFC1918 + IPv6 ULA;docker/反代后取真实客户端 IP)
HERMES_ROUTER_TRUSTED_PROXIES=127.0.0.0/8,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16,::1/128,fc00::/7
EOF
  chmod 600 .env
  echo "INITIAL_ENV_CREATED (dir=$DIR)"
else
  echo "ENV_EXISTS (kept as-is)"
fi

# docker 组幂等加入(免 sudo 管理 docker;重启 SSH 会话后生效,脚本内用 sudo docker 兜底)
if ! id -nG "$USERNAME" | tr ' ' '\n' | grep -qx docker; then
  sudo usermod -aG docker "$USERNAME" && echo "DOCKER_GROUP_ADDED"
else
  echo "DOCKER_GROUP_EXISTS"
fi

echo "REMOTE_INIT_DONE"
