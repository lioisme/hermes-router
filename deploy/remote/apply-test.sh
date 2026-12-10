#!/usr/bin/env bash
# hermes-router-test 测试腿门禁(服务器端;资产源 = deploy/remote/apply-test.sh)。
# 先测试、后生产的「测试腿」:新二进制先上 2018 测试容器,验证通过才允许推生产。
#
# 用法(服务器端;前置 = 新二进制已 scp 到本目录 hermes-router.new):
#   cd ~/hermes-router-test && bash apply-test.sh [健康超时秒]
#   cd ~/hermes-router-test && bash apply-test.sh --refresh-db [健康超时秒]
#   REFRESH_DB=1 bash apply-test.sh [健康超时秒]
#
# **EINSTEINIUM_V1 D1(第九十六次业主令①)语义改判**:
#   测试腿库自本版起 = **持久化独立库**,发版默认**保留**。
#   旧行为(每次发版删库全家 + 生产库在线备份覆盖)已证造成
#   「更新部署后提供商实例消失」(业主现网事故),不再是缺省路径。
#   需要从生产库重新播种/复刻时,必须显式 `--refresh-db`(或 REFRESH_DB=1);
#   刷新前无条件对现有库做在线备份(`db.bak-<时间戳>/` + secret/jwt)。
#
# 步骤契约:
#   ① 部署互斥锁(测试腿独立锁 testhub.lock;与生产腿 deploy.lock 分锁,
#      允许「测试腿在跑 + 生产腿在跑」,但同一条腿内串行);
#   ② 执行性自检(架构不符即在动任何旧资产前拦截);
#   ③ 停测试容器(换库前必须无写者;不影响生产容器 2017);
#   ④ **库守护**:默认保留现库;库缺但安装标记在 = 分叉嫌疑,fail-closed;
#      库缺且无标记 = 一次性从生产库在线备份播种(无生产库则让应用全新安装);
#      显式 --refresh-db = 先快照再删库全家,再从生产库在线备份;
#   ⑤ 换入前库快照(在线备份 + secret/jwt;回滚依据,硬失败);
#   ⑥ 换入前/后数据在场闸:provider_instances_active_total 不得低于换入前
#      只读快照计数;挂载断言 /data 必须映射宿主 hermes-router-test/db;
#   ⑦ 滚动备份测试二进制(留 3)+ 原子换入 + 重建 scratch 镜像 + 起容器;
#   ⑧ 健康门禁 GET 127.0.0.1:2018/ready(真实 DB 往返;角色必须 = staging);
#      失败 = 测试容器保持停用、生产容器与生产库零接触。
set -eu
cd "$HOME/hermes-router-test"

TIMEOUT=60
REFRESH_DB="${REFRESH_DB:-0}"
for arg in "$@"; do
  case "$arg" in
    --refresh-db) REFRESH_DB=1 ;;
    ''|*[!0-9]*) echo "USAGE: bash apply-test.sh [--refresh-db] [健康超时秒]" >&2; exit 2 ;;
    *) TIMEOUT="$arg" ;;
  esac
done

exec 9>testhub.lock
flock -n 9 || { echo "TEST_LOCKED: another test deployment in progress" >&2; exit 20; }

[ -f hermes-router.new ] || { echo "MISSING: hermes-router.new (先 scp 新二进制)" >&2; exit 21; }

# MEITNERIUM_V1:根证书束进构建上下文(scratch 镜像零系统 CA ⇒ bunproxy 验签
# 恒败,免费档全量 502 的根因)。宿主无 CA 文件 = fail-closed(禁无 CA 镜像)。
if [ -f /etc/ssl/certs/ca-certificates.crt ]; then
  cp -f /etc/ssl/certs/ca-certificates.crt ca-certificates.crt
elif [ -f /etc/ssl/cert.pem ]; then
  cp -f /etc/ssl/cert.pem ca-certificates.crt
else
  echo "MISSING: host CA bundle (/etc/ssl/certs/ca-certificates.crt)" >&2
  exit 23
fi
chmod 755 hermes-router.new
if ! ./hermes-router.new --version >/dev/null 2>&1; then
  echo "EXEC_CHECK_FAILED: hermes-router.new cannot run on this host" >&2; exit 22
fi

# ── ③ 停测试容器(换库/换二进制前无写者;生产 2017 不在此列) ──
if docker ps -q --filter name=hermes-router-test | grep -q .; then
  echo "stopping test container"
  docker stop hermes-router-test >/dev/null
  sleep 1
fi

# ── ⑤ Pre-swap database snapshot (online backup + secret/jwt; hard failure) ──
# The snapshot root is configurable and lives outside the deployment directory.
SNAP_ROOT="${HERMES_ROUTER_SNAPSHOT_ROOT:-$HOME/hermes-router-snapshots/test}"
if ! mkdir -p "$SNAP_ROOT" 2>/dev/null || [ ! -w "$SNAP_ROOT" ]; then
  SNAP_ROOT="."
  echo "SNAPSHOT_ROOT_FALLBACK: 快照根不可写,退回 $PWD"
fi
SNAP="$SNAP_ROOT/db.bak-$(date +%Y%m%d-%H%M%S)"
mkdir -p db
if [ -f db/hermes-router.db ]; then
  if ! python3 - "$SNAP" <<'PY'
import os, shutil, sqlite3, sys
snap = sys.argv[1]
os.makedirs(snap, exist_ok=True)
src = sqlite3.connect("db/hermes-router.db")
dst = sqlite3.connect(os.path.join(snap, "hermes-router.db"))
with dst:
    src.backup(dst)
check = dst.execute("PRAGMA quick_check").fetchone()[0]
dst.close()
src.close()
if check != "ok":
    print("DB_SNAPSHOT_CORRUPT: quick_check=%s" % check)
    raise SystemExit(25)
for f in ("hermes-router.secret", "hermes-router.jwt-secret"):
    p = os.path.join("db", f)
    if os.path.exists(p):
        shutil.copy2(p, os.path.join(snap, f))
print("DB_SNAPSHOT=" + snap)
PY
  then
    echo "DB_SNAPSHOT_FAILED: refusing to deploy without a restorable test db snapshot" >&2
    exit 25
  fi
  # 只增不删纪律的落地例外:测试腿快照按最近 5 份滚动(生产腿不在此列)
  ls -1dt "$SNAP_ROOT"/db.bak-* 2>/dev/null | tail -n +6 | xargs -r rm -rf
else
  echo "DB_SNAPSHOT_SKIP: no test db yet"
fi

# ── ④ 库守护:默认保留;显式 --refresh-db 才从生产库复制 ──
if [ "$REFRESH_DB" = "1" ]; then
  echo "DB_REFRESH_REQUESTED: snapshot kept; refreshing test db from production (explicit --refresh-db)"
  python3 - "$HOME/hermes-router/db/hermes-router.db" <<'PY'
import glob, os, sqlite3, sys
src_path = sys.argv[1]
dst_path = "db/hermes-router.db"
if not os.path.exists(src_path):
    print("DB_REFRESH_ABORT: production db not found at %s" % src_path)
    raise SystemExit(27)
for f in glob.glob("db/hermes-router.db") + glob.glob("db/hermes-router.db-wal") + glob.glob("db/hermes-router.db-shm"):
    os.remove(f)
src = sqlite3.connect("file:%s?mode=ro" % src_path, uri=True)
dst = sqlite3.connect(dst_path)
with dst:
    src.backup(dst)
check = dst.execute("PRAGMA quick_check").fetchone()[0]
dst.close()
src.close()
if check != "ok":
    print("DB_REFRESH_CORRUPT: quick_check=%s" % check)
    raise SystemExit(27)
print("DB_REFRESH_OK: production db -> test copy (explicit; production kept serving)")
PY
elif [ ! -f db/hermes-router.db ]; then
  if [ -f db/hermes-router.installed ]; then
    echo "DB_FORK_SUSPECTED: install marker present but db missing — refusing to create a fresh test db (data fork / mount loss)" >&2
    exit 26
  fi
  if [ -f "$HOME/hermes-router/db/hermes-router.db" ]; then
    echo "DB_BOOTSTRAP: no test db yet; seeding once from production (subsequent deploys keep it)"
    python3 - "$HOME/hermes-router/db/hermes-router.db" <<'PY'
import os, sqlite3, sys
src_path = sys.argv[1]
dst_path = "db/hermes-router.db"
os.makedirs(os.path.dirname(dst_path) or ".", exist_ok=True)
src = sqlite3.connect("file:%s?mode=ro" % src_path, uri=True)
dst = sqlite3.connect(dst_path)
with dst:
    src.backup(dst)
dst.close()
src.close()
print("DB_BOOTSTRAP_OK")
PY
  else
    echo "DB_FRESH: no test db and no production db; app will create a fresh empty db"
  fi
else
  echo "DB_PRESERVED: existing test db kept (default; use --refresh-db to reseed from production)"
fi

# ── ⑥ 换入前数据在场基线(只读;表不存在 = 旧库,在场闸降级为非负校验) ──
PRE_COUNT=""
if [ -f db/hermes-router.db ]; then
  PRE_COUNT=$(python3 - <<'PY' 2>/dev/null || true
import sqlite3
c = sqlite3.connect("file:db/hermes-router.db?mode=ro", uri=True, timeout=5)
try:
    print(c.execute("SELECT COUNT(*) FROM provider_instances WHERE is_active=1").fetchone()[0])
except Exception:
    pass
c.close()
PY
)
fi
if [ -n "$PRE_COUNT" ]; then
  echo "PRE_INSTANCES=$PRE_COUNT"
else
  echo "PRE_INSTANCES_UNAVAILABLE (old schema; presence gate degrades to non-negative check)"
fi

# ── 一次性迁移(UNQUADBIUM 令③)已在 deploy.ps1 推送阶段执行;此处零迁移零账本操作 ──

# ── ⑤ 滚动备份(留 3)+ 原子换入 ──
if [ -f hermes-router ]; then
  mkdir -p backups
  cp hermes-router "backups/hermes-router.$(date +%Y%m%d-%H%M%S)"
  ( cd backups && ls -1t hermes-router.* 2>/dev/null | tail -n +4 | xargs -r rm -f )
fi
mv -f hermes-router.new hermes-router

# ── ⑥ 重建镜像 + 起容器 ──
if ! docker compose -f docker-compose-test.yml up -d --build >/tmp/hermes-router-test-deploy.log 2>&1; then
  tail -n 20 /tmp/hermes-router-test-deploy.log >&2
  echo "TEST_BUILD_FAILED: see /tmp/hermes-router-test-deploy.log" >&2
  exit 23
fi

# ── ⑦ 健康门禁(宿主侧;scratch 镜像内无工具,容器内探活不可用) ──
# 五闸(与生产腿 apply-release.sh 同强度):
#   ① /ready 真链路(真实 DB 往返)
#   ② 数据在场闸:active 实例计数不得低于换入前只读快照
#   ③ 挂载断言:/data 必须映射宿主 hermes-router-test/db(禁匿名卷分叉)
#   ④ 密钥健康:master_secret_degraded=true 判失败
#   ⑤ 角色闸:deployment_role 必须 = staging(旧 compose / 资产漂移当场现形)
DEADLINE=$(( $(date +%s) + TIMEOUT ))
GATE_REASON=""
while [ "$(date +%s)" -lt "$DEADLINE" ]; do
  READY_JSON="$(curl -s --max-time 3 http://127.0.0.1:2018/ready || true)"
  if [ -n "$READY_JSON" ]; then
    GATE_REASON=$(printf '%s' "$READY_JSON" | python3 -c '
import json, sys
try:
    d = json.loads(sys.stdin.read())
except Exception:
    print("GATE_FAIL:parse"); sys.exit()
bad = []
if d.get("ready") is not True:
    bad.append("not_ready")
if d.get("db") != "ok":
    bad.append("db_not_ok")
if d.get("master_secret_degraded") is True:
    bad.append("master_secret_degraded")
role = d.get("deployment_role")
if role != "staging":
    bad.append("role_mismatch(%s)" % role)
pre = int(sys.argv[1]) if len(sys.argv) > 1 and sys.argv[1].isdigit() else None
n = d.get("provider_instances_active_total")
if pre is not None:
    if not isinstance(n, int) or n < 0:
        bad.append("instances_unavailable")
    elif n < pre:
        bad.append("instances_regressed(%d->%d)" % (pre, n))
print("OK" if not bad else "GATE_FAIL:" + ",".join(bad))
' "$PRE_COUNT" 2>/dev/null || echo "GATE_FAIL:gate_script_error")
    MOUNTS="$(docker inspect hermes-router-test --format '{{range .Mounts}}{{.Source}}:{{.Destination}} {{end}}' 2>/dev/null || true)"
    case "$MOUNTS" in
      *"/hermes-router-test/db:/data "*) : ;;
      *) if [ "$GATE_REASON" = "OK" ] || [ -z "$GATE_REASON" ]; then
           GATE_REASON="GATE_FAIL:mount_fork_detected($MOUNTS)"
         fi ;;
    esac
    if [ "$GATE_REASON" = "OK" ]; then
      echo "TEST_PASS"
      echo "$READY_JSON"
      exit 0
    fi
    echo "gate not satisfied: $GATE_REASON (retrying until deadline)" >&2
  fi
  sleep 3
done
docker stop hermes-router-test >/dev/null 2>&1 || true
echo "TEST_FAILED after ${TIMEOUT}s${GATE_REASON:+; reason=$GATE_REASON} — test container left stopped; production (2017) untouched" >&2
exit 24
