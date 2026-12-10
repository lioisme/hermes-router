# 服务器端上线脚本(scripts/deploy.ps1 每次发版调用;也可手工 bash apply-release.sh [健康超时秒])。
# 职责:部署互斥锁 → 执行性自检 → 滚动备份 → 原子换入 → 重建容器 → 健康门禁 → 失败自动回滚。
# 设计契约:二进制为 musl 静态链接,宿主架构必须匹配(aarch64/x86_64);容器端口 2017。
# UNQUADBIUM_V1 令③:一次性迁移已由 deploy.ps1 在推送后、换入前以新二进制
#   执行(`hermes-router migrate`;服务器侧零自动迁移)。结构漂移 = migrate
#   对账拒绝,按 deploy/README 的一次性手工迁移处置;库快照 = SQLite 在线备份
#   (单一致性文件),仍是回滚依据。
# CURIUM_V1 D1(令① / CU-01..03)门禁升级,五闸缺一即回滚:
#   ① `/health` → **`/ready`**(真链路探针;静态 /health 空库照样过闸 = 实例
#      「每次更新后消失」事故的门禁共因,deploy/README 自证其结构性失明);
#   ② **数据在场闸**:换入后 `provider_instances_active_total` 不得低于换入前
#      只读快照计数 —— 匿名卷分叉/空库启动由此现形(数据不删自明);
#   ③ **挂载断言**:容器 `/data` 必须映射宿主 `hermes-router/db`(禁 `VOLUME /data`
#      匿名卷分叉;镜像侧声明已删,compose 为挂载唯一权威);
#   ④ **密钥健康**:`master_secret_degraded=true` 判失败(存量密文行在而密钥来源
#      为 auto-generated/unset = 旧密钥文件丢失,凭据面将整体 fail-closed);
#   ⑤ **快照硬失败**:库快照任一步失败 = 部署中止(快照是回滚依据,禁空壳)。
set -eu
cd "$HOME/hermes-router"
TIMEOUT="${1:-60}"

# ── 部署互斥锁(防并发发版撕裂状态)────────────────────────────────────
exec 9>deploy.lock
flock -n 9 || { echo "DEPLOY_LOCKED: another deployment in progress" >&2; exit 20; }

[ -f hermes-router.new ] || { echo "MISSING: hermes-router.new" >&2; exit 21; }

# MEITNERIUM_V1:根证书束进构建上下文(scratch 零 CA ⇒ bunproxy 验签恒败)。
if [ -f /etc/ssl/certs/ca-certificates.crt ]; then
  cp -f /etc/ssl/certs/ca-certificates.crt ca-certificates.crt
elif [ -f /etc/ssl/cert.pem ]; then
  cp -f /etc/ssl/cert.pem ca-certificates.crt
else
  echo "MISSING: host CA bundle (/etc/ssl/certs/ca-certificates.crt)" >&2
  exit 23
fi
chmod 755 hermes-router.new

# ── 执行性自检:错架构二进制 exec 必败,先拦下避免旧版已被顶掉才发现 ──
if ! ./hermes-router.new --version >/dev/null 2>&1; then
  echo "EXEC_CHECK_FAILED: binary cannot run on this host (arch/libc mismatch?)" >&2
  exit 22
fi

# ── 滚动备份(保留最近 3 份;回滚与跨迁移手工兜底的数据备份都以此为源)──
if [ -f hermes-router ]; then
  mkdir -p backups
  cp hermes-router "backups/hermes-router.$(date +%Y%m%d-%H%M%S)"
  # 只清自己滚备的二进制文件;证据目录(pre_repair_*/pre_migrate_* 等 ops 快照)
  # 与 db.bak-* 不在清理口径内(测试腿 apply-test.sh:266 同款;2026-11-08 生产腿
  # 根修:未限定模式把目录快照喂给 rm -f ⇒ 换仓前硬失败)
  ( cd backups && ls -1t hermes-router.* 2>/dev/null | tail -n +4 | xargs -r rm -f )
fi

# ── PLUMBUM_V1 D13(令⑮ / 审计 PB-80):**换入前库快照(硬失败)** ────────
# 事故实证:快速回退时「二进制回退了、库没有」= 代次错配(crash loop);而
# 迁移含 DROP COLUMN 后「回退二进制」本身不可执行。故每次上线前无条件留一份
# 数据库快照(secret/jwt 同批,保证快照自洽)。
# CURIUM_V1 D1:任一步失败 = 部署中止(exit 25)—— 快照是回滚的唯一依据,
# `|| true` 空壳化已被取缔(root 属主库文件等故障必须现形,禁带病上线)。
# EINSTEINIUM_V1 D1(EI-04):快照改 **SQLite 在线备份 API**(单一致性目标文件),
# 旧运行中 `cp -a` 三件分别拷贝可能在写入窗内自相矛盾 —— 快照是回滚唯一依据,
# 不能是「三件碰巧同代」的概率产物。
if [ -f db/hermes-router.db ]; then
  # Snapshot root is configurable; the default lives outside the deployment directory.
  SNAP_ROOT="${HERMES_ROUTER_SNAPSHOT_ROOT:-$HOME/hermes-router-snapshots/prod}"
  if ! mkdir -p "$SNAP_ROOT" 2>/dev/null || [ ! -w "$SNAP_ROOT" ]; then
    SNAP_ROOT="."
    echo "SNAPSHOT_ROOT_FALLBACK: 快照根不可写,退回 $PWD"
  fi
  SNAP="$SNAP_ROOT/db.bak-$(date +%Y%m%d-%H%M%S)"
  mkdir -p "$SNAP"
  if ! python3 - "$SNAP" <<'PY'
import os, sqlite3, sys
snap = sys.argv[1]
src = sqlite3.connect("file:db/hermes-router.db?mode=ro", uri=True, timeout=10)
dst = sqlite3.connect(os.path.join(snap, "hermes-router.db"))
with dst:
    src.backup(dst)
check = dst.execute("PRAGMA quick_check").fetchone()[0]
dst.close()
src.close()
if check != "ok":
    print("SNAPSHOT_CORRUPT: quick_check=%s" % check)
    raise SystemExit(25)
PY
  then
    rm -rf "$SNAP"
    echo "SNAPSHOT_FAILED: online db backup" >&2
    exit 25
  fi
  if [ -f db/hermes-router.secret ]; then
    cp -a db/hermes-router.secret "$SNAP/" || { echo "SNAPSHOT_FAILED: secret copy" >&2; exit 25; }
  fi
  if [ -f db/hermes-router.jwt-secret ]; then
    cp -a db/hermes-router.jwt-secret "$SNAP/" || { echo "SNAPSHOT_FAILED: jwt-secret copy" >&2; exit 25; }
  fi
  echo "DB_SNAPSHOT=$SNAP"
fi

# ── 换入前数据在场基线(只读;表不存在 = 旧库,在场闸自动降级为非负校验)──
PRE_COUNT=$(python3 -c "import sqlite3;c=sqlite3.connect('file:$HOME/hermes-router/db/hermes-router.db?mode=ro',uri=True);print(c.execute('SELECT COUNT(*) FROM provider_instances WHERE is_active=1').fetchone()[0])" 2>/dev/null || true)
if [ -n "$PRE_COUNT" ]; then
  echo "PRE_INSTANCES=$PRE_COUNT"
else
  echo "PRE_INSTANCES_UNAVAILABLE (old schema; presence gate degrades to non-negative check)"
fi

# ── 一次性迁移(UNQUADBIUM 令③)已在 deploy.ps1 推送阶段执行;此处零迁移零账本操作 ──

# ── 原子换入 + 重建镜像启动容器 ──────────────────────────────────────
mv -f hermes-router.new hermes-router
if ! docker compose up -d --build >/tmp/hermes-router-deploy.log 2>&1; then
  tail -20 /tmp/hermes-router-deploy.log >&2
  exit 23
fi

# ── 健康门禁:/ready 真链路 × 数据在场 × 挂载断言 × 密钥健康 ───────────
DEADLINE=$(( $(date +%s) + TIMEOUT ))
GATE_REASON=""
while [ "$(date +%s)" -lt "$DEADLINE" ]; do
  READY_JSON="$(curl -s --max-time 3 http://127.0.0.1:2017/ready || true)"
  if [ -n "$READY_JSON" ]; then
    GATE_REASON=$(printf '%s' "$READY_JSON" | python3 -c '
import json, sys
try:
    d = json.loads(sys.stdin.read())
except Exception:
    print("PARSE_FAIL"); sys.exit()
bad = []
if d.get("ready") is not True:
    bad.append("not_ready")
if d.get("db") != "ok":
    bad.append("db_not_ok")
if d.get("master_secret_degraded") is True:
    bad.append("master_secret_degraded")
pre = int(sys.argv[1]) if len(sys.argv) > 1 and sys.argv[1].isdigit() else None
n = d.get("provider_instances_active_total")
if pre is not None:
    if not isinstance(n, int) or n < 0:
        bad.append("instances_unavailable")
    elif n < pre:
        bad.append("instances_regressed(%d->%d)" % (pre, n))
print("OK" if not bad else "GATE_FAIL:" + ",".join(bad))
' "$PRE_COUNT" 2>/dev/null || echo "GATE_FAIL:gate_script_error")
    # Mount assertion: /data must be a bind mount to hermes-router/db; an
    # anonymous volume means a forked database.
    MOUNTS="$(docker inspect hermes-router --format '{{range .Mounts}}{{.Source}}:{{.Destination}} {{end}}' 2>/dev/null || true)"
    case "$MOUNTS" in
      *"/hermes-router/db:/data "*) : ;;
      *) if [ "$GATE_REASON" = "OK" ] || [ -z "$GATE_REASON" ]; then
           GATE_REASON="GATE_FAIL:mount_fork_detected($MOUNTS)"
         fi ;;
    esac
    if [ "$GATE_REASON" = "OK" ]; then
      echo "APPLY_OK"
      echo "$READY_JSON"
      # ASTATINE_V1 D1:无主连接计数只报告、不自动指派(部署日志即审计面)。
      HEALTH_JSON="$(curl -s --max-time 3 http://127.0.0.1:2017/health || true)"
      echo "channels_owner_null_total=$(printf '%s' "$HEALTH_JSON" | grep -o '"channels_owner_null_total":[0-9]*' | cut -d: -f2)"
      exit 0
    fi
    echo "gate not satisfied: $GATE_REASON (retrying until deadline)" >&2
  fi
  sleep 3
done

# ── 健康失败 → 自动回滚到最近备份 ────────────────────────────────────
echo "HEALTH_FAILED after ${TIMEOUT}s${GATE_REASON:+; reason=$GATE_REASON}; rolling back" >&2
tail -20 /tmp/hermes-router-deploy.log >&2 || true
LATEST=$(ls -1t backups 2>/dev/null | head -1 || true)
if [ -n "${LATEST:-}" ]; then
  cp "backups/$LATEST" hermes-router.new
  chmod 755 hermes-router.new
  mv -f hermes-router.new hermes-router
  if ! docker compose up -d --build >/tmp/hermes-router-rollback.log 2>&1; then
    tail -20 /tmp/hermes-router-rollback.log >&2
    echo "ROLLBACK_START_FAILED" >&2
    exit 24
  fi
  RB_DEADLINE=$(( $(date +%s) + 60 ))
  while [ "$(date +%s)" -lt "$RB_DEADLINE" ]; do
    if curl -sf --max-time 3 http://127.0.0.1:2017/ready >/dev/null 2>&1; then
      echo "ROLLED_BACK_OK (restored: $LATEST)" >&2
      exit 24
    fi
    sleep 3
  done
  echo "ROLLED_BACK_FAILED: old binary also unhealthy, inspect manually" >&2
else
  echo "NO_BACKUP_AVAILABLE" >&2
fi
exit 24
