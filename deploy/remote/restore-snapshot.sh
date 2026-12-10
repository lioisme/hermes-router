#!/usr/bin/env bash
# hermes-router 远端一键回退 —— 从某份快照整体恢复「二进制 + 数据库 + 配置」到
# 快照时点的一致状态,再重建镜像起容器过健康门禁(失败自动回滚到上一份快照)。
#
# 用法(服务器端):
#   bash restore-snapshot.sh [快照名]      # 缺省 = 最近一份
# 快照由 rollback-snapshot.sh 产出,住 ~/hermes-router/snapshots/。
#
# 设计契约:
#   * 整体一致回退 = 二进制 + 数据库同代次成对恢复(混代 = 新代码读已删列 /
#     旧代码读已加列 ⇒ 启动失败或静默错账,宁可成对回退也不单腿)。
#   * 数据库恢复前必须停容器(禁第二写者);本脚本先停后换再起。
#   * 恢复出的二进制作为 hermes-router.new 走既有 apply-release.sh
#     的互斥/备份/原子换入/健康门禁/自动回滚全套,不另立一条上线腿。
#   * 数据库被替换前,其旧代次已自动快照(db 侧),人工另有 db.bak-* 兜底。
set -eu
cd "$HOME/hermes-router"

# ── 定位快照 ──
if [ -n "${1:-}" ]; then
  NAME="$1"
else
  NAME=$(ls -1 snapshots 2>/dev/null | sort | tail -1 || true)
  [ -n "$NAME" ] || { echo "NO_SNAPSHOT: snapshots/ empty" >&2; exit 31; }
fi
DIR="snapshots/$NAME"
[ -d "$DIR" ] || { echo "SNAPSHOT_NOT_FOUND: $DIR" >&2; exit 32; }
[ -f "$DIR/manifest.json" ] || { echo "SNAPSHOT_INCOMPLETE: no manifest" >&2; exit 33; }
[ -f "$DIR/bin/hermes-router" ] || { echo "SNAPSHOT_INCOMPLETE: no binary" >&2; exit 34; }
[ -f "$DIR/db/hermes-router.db" ] || { echo "SNAPSHOT_INCOMPLETE: no db" >&2; exit 35; }

# ── 校验快照完整性(逐枚 sha256) ──
( cd "$DIR" && sha256sum -c sha256sums.txt >/dev/null ) \
  || { echo "SNAPSHOT_CORRUPT: sha256sums mismatch in $DIR" >&2; exit 36; }
echo "restore: snapshot $NAME (sha ok)"
python3 - "$DIR/manifest.json" <<'PY'
import json, sys
m = json.load(open(sys.argv[1]))
for k in ("created", "binary_sha256", "migration_max_host", "quick_check"):
    print("  %s: %s" % (k, m.get(k, "?")))
PY

# ── 部署互斥锁(与 apply-release 同锁,防并发发版撕裂) ──
exec 9>deploy.lock
flock -n 9 || { echo "DEPLOY_LOCKED: another deployment in progress" >&2; exit 20; }

# ── 停容器(换库前必须无写者;不 -v、不 down,仅 stop) ──
if docker ps --filter name=hermes-router --format '{{.Names}}' | grep -q hermes-router; then
  echo "stopping container"
  docker compose stop >/dev/null 2>&1 || docker stop hermes-router >/dev/null
  sleep 2
fi

# ── 数据库恢复(先快照旧代次兜底,再整体替换) ──
STAMP=$(date +%Y%m%d-%H%M%S)
if [ -f db/hermes-router.db ]; then
  mkdir -p "snapshots/db-pending-$STAMP"
  cp -p db/hermes-router.db "snapshots/db-pending-$STAMP/" 2>/dev/null || true
  [ -f db/hermes-router.secret ] && cp -p db/hermes-router.secret "snapshots/db-pending-$STAMP/" 2>/dev/null || true
  # IRIDIUM_V1 D1.7(IR-A08):JWT 签名密钥必须与库同代次 —— 缺它则恢复后
  # 全部 access/refresh 验签失败 / ver 失配，表现为「全员被登出且无法自救」。
  [ -f db/hermes-router.jwt-secret ] && cp -p db/hermes-router.jwt-secret "snapshots/db-pending-$STAMP/" 2>/dev/null || true
fi
rm -f db/hermes-router.db db/hermes-router.db-shm db/hermes-router.db-wal
cp -p "$DIR/db/hermes-router.db" db/hermes-router.db
[ -f "$DIR/db/hermes-router.secret" ] && cp -p "$DIR/db/hermes-router.secret" db/hermes-router.secret || true
[ -f "$DIR/db/hermes-router.jwt-secret" ] && cp -p "$DIR/db/hermes-router.jwt-secret" db/hermes-router.jwt-secret || true
echo "db restored from $DIR/db"
# CURIUM_V1 D1(CU-05):恢复后在场计数回显(与启动日志的 pending-restore
# 计数双保险;实例数与快照 manifest 不符时人工必查)。
python3 -c "import sqlite3;c=sqlite3.connect('file:db/hermes-router.db?mode=ro',uri=True);print('restored provider_instances =', c.execute('SELECT COUNT(*) FROM provider_instances').fetchone()[0])" 2>/dev/null \
  || echo "restored provider_instances = unavailable (table absent in snapshot)"

# ── 二进制恢复(走既有 apply-release 腿:自检/备份/原子换入/健康门禁/自动回滚) ──
cp -p "$DIR/bin/hermes-router" hermes-router.new
chmod 755 hermes-router.new

# apply-release.sh 需要 hermes-router.new 存在(已置);它负责重建镜像与起容器
if ! bash apply-release.sh 60; then
  echo "RESTORE_APPLY_FAILED: apply-release returned non-zero (auto-rollback may have fired)" >&2
  exit 37
fi

echo "RESTORE_OK: $NAME"
curl -s --max-time 5 http://127.0.0.1:2017/health
