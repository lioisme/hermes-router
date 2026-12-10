#!/usr/bin/env bash
# hermes-router 远端一键回退 —— 在部署前调用:对「二进制 + 数据库 + 应用配置」做
# 一致性快照,使随后的一次部署可以一条命令整体退回本快照状态。
#
# 用法(服务器端,部署前执行):
#   bash rollback-snapshot.sh [快照名]      # 缺省 = 时间戳
#   bash rollback-snapshot.sh               # 由 deploy 流水线在停机窗口内调用
#
# 设计契约:
#   * 快照 = 目录 ~/hermes-router/snapshots/<名>/,内含:
#       - bin/            当前运行二进制(sha256)
#       - db/             数据库完整拷贝(WAL 一致化 checkpoint 后拷三件套 + 主密钥)
#       - manifest.json   快照元数据(git 版本/二进制 sha/迁移尾号/数据行数/时间)
#   * 数据库拷贝前必须已停容器(禁第二写者);本脚本只取证拷贝,不动服务。
#   * 数据库一致性:停机后用 PRAGMA wal_checkpoint(TRUNCATE) 归并 WAL,
#     再整体拷贝 hermes-router.db{,-wal,-shm} 与 *.secret(若存在)。
#   * 快照目录只增不删;回退 = restore-snapshot.sh 指向某快照。
set -eu
cd "$HOME/hermes-router"

NAME="${1:-snap-$(date +%Y%m%d-%H%M%S)}"
DIR="snapshots/$NAME"
[ -e "$DIR" ] && { echo "SNAPSHOT_EXISTS: $DIR (换名字或先人工处置)" >&2; exit 30; }
mkdir -p "$DIR/bin" "$DIR/db"

# ── 容器状态取证(不要求已停;但 DB 一致性要求已停,见下) ──
if docker ps --filter name=hermes-router --format '{{.Names}}' 2>/dev/null | grep -q hermes-router; then
  echo "WARN: container still running — DB snapshot may capture a dirty WAL; stop container first for a consistent snapshot" >&2
fi

# ── 二进制侧 ──
cp -p hermes-router-server "$DIR/bin/hermes-router" 2>/dev/null || true
BIN_SHA=""
[ -f "$DIR/bin/hermes-router" ] && BIN_SHA=$(sha256sum "$DIR/bin/hermes-router" | cut -d' ' -f1)
# 同时保留当前 .new(若存在,属上次部署残留)
[ -f hermes-router.new ] && cp -p hermes-router-server.new "$DIR/bin/hermes-router.new" 2>/dev/null || true

# ── 数据库侧(WAL 归并 + 整体拷贝,读只不写) ──
DB=hermes-router.db
if [ -f "db/$DB" ]; then
  # 归并 WAL(停机后安全;运行中为尽力而为,已告警)
  python3 - <<'PY' 2>/dev/null || true
import sqlite3
try:
    c = sqlite3.connect("file:db/hermes-router.db?mode=ro", uri=True)
    c.execute("PRAGMA wal_checkpoint(TRUNCATE)")
    c.close()
except Exception:
    pass
PY
  for f in db/hermes-router.db db/hermes-router.db-shm db/hermes-router.db-wal; do
    [ -f "$f" ] && cp -p "$f" "$DIR/db/" 2>/dev/null || true
  done
  [ -f db/hermes-router.secret ] && cp -p db/hermes-router.secret "$DIR/db/" 2>/dev/null || true
  # IRIDIUM_V1 D1.7(IR-A08):JWT 签名密钥与库同代次(缺它 = 恢复后全员掉登录)
  [ -f db/hermes-router.jwt-secret ] && cp -p db/hermes-router.jwt-secret "$DIR/db/" 2>/dev/null || true
fi

# ── 迁移尾号 / 数据行数(只读取证,写入 manifest) ──
python3 - "$DIR" "$BIN_SHA" <<'PY'
import json, os, sqlite3, sys, datetime

d = sys.argv[1]
bin_sha = sys.argv[2] or ""
meta = {
    "name": os.path.basename(d),
    "created": datetime.datetime.now().isoformat(timespec="seconds"),
    "binary_sha256": bin_sha,
    "binary_present": os.path.exists(os.path.join(d, "bin", "hermes-router")),
    "db_files": sorted(os.listdir(os.path.join(d, "db"))) if os.path.isdir(os.path.join(d, "db")) else [],
}

dbp = os.path.join(d, "db", "hermes-router.db")
if os.path.exists(dbp):
    try:
        con = sqlite3.connect("file:%s?mode=ro" % dbp, uri=True)
        c = con.cursor()
        try:
            meta["migration_max_host"] = c.execute(
                "SELECT MAX(version) FROM _sqlx_migrations WHERE version<1000").fetchone()[0]
        except Exception:
            pass
        for t in ("users", "call_logs", "channels", "subscriptions"):
            try:
                meta["count_%s" % t] = c.execute('SELECT COUNT(*) FROM "%s"' % t).fetchone()[0]
            except Exception:
                pass
        meta["quick_check"] = c.execute("PRAGMA quick_check").fetchone()[0]
        con.close()
    except Exception as e:
        meta["quick_check"] = "ERR %s" % e
    meta["db_sha256"] = ""
    import hashlib
    h = hashlib.sha256()
    with open(dbp, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    meta["db_sha256"] = h.hexdigest()

with open(os.path.join(d, "manifest.json"), "w") as f:
    json.dump(meta, f, indent=2, ensure_ascii=False)
print(json.dumps(meta, indent=2, ensure_ascii=False))
PY

# ── 快照清单校验文件 ──
( cd "$DIR" && find . -type f ! -name manifest.json -print0 | sort -z \
    | xargs -0 sha256sum > sha256sums.txt )

echo "SNAPSHOT_OK: $DIR"
cat "$DIR/manifest.json"
