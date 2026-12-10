#!/usr/bin/env bash
# 生产腿门禁(服务器端;资产源 = deploy/remote/promote-prod.sh)。
# 「没问题后在推送生产容器」的可执行形式。步骤:
#   ① 测试腿(2018)在役且 /ready ok(真实 DB 往返,比静态 /health 强);
#   ② 测试腿**测过**的二进制 == 即将上生产的候选二进制(逐位 sha256,
#      防止「测了 A 却上了 B」);
#   ③ 部署前数据库取证:生产库在线备份进 db.bak-<ts>/(跨代迁移不可逆,
#      生产侧失败时的人工回退基线;备份 API 只读源,不占生产写锁,生产全程在线);
#   ④ 混合代次 ledger 对齐(2026-10-16 NAS 遗留:生产库 ledger 停在 74,
#      物理 schema 残留 DDL+settings ⇒ 新二进制重放相应迁移即
#      「table already exists」回滚)。对齐 = 停生产(单一写者)后逐枚**验证效应
#      确在**才记入 _sqlx_migrations(判据表 v2:076–079 效应 + 080/086/088/089
#      残留 DDL 代次 + commerce 链 2014(效应完成态),079 按列标记判;
#      checksum = 迁移文件字节 SHA-384);
#      效应缺失 ⇒ 拒绝造假账,退出(不回退生产库,只留 ③ 的快照供人工)。
#   ⑤ 放行既有 apply-release.sh(互斥/自检/滚动备份/原子换入/健康门禁/自动回滚)。
#
# 用法(服务器端;前置 = 候选二进制已 scp 到 ~/hermes-router/hermes-router.new):
#   cd ~/hermes-router && bash promote-prod.sh [健康超时秒]
set -eu
cd "$HOME/hermes-router"
TIMEOUT="${1:-60}"

# ── ① 测试腿在役(/ready = 真实 DB 往返) ──
curl -sf --max-time 5 http://127.0.0.1:2018/ready >/dev/null 2>&1 \
  || { echo "PROMOTE_BLOCKED: test leg (127.0.0.1:2018 /ready) not healthy — run bash ~/hermes-router-test/apply-test.sh first" >&2; exit 31; }
echo "PROMOTE_CHECK: test leg (2018) ready"

# ── ② 版本一致:测过的 == 要上的 ──
[ -f "$HOME/hermes-router-test/hermes-router" ] \
  || { echo "PROMOTE_BLOCKED: no tested binary at ~/hermes-router-test/hermes-router" >&2; exit 32; }
[ -f hermes-router.new ] \
  || { echo "MISSING: hermes-router.new (先 scp 候选二进制到 ~/hermes-router/)" >&2; exit 33; }
TEST_SHA=$(sha256sum "$HOME/hermes-router-test/hermes-router" | cut -d' ' -f1)
NEW_SHA=$(sha256sum hermes-router.new | cut -d' ' -f1)
[ "$TEST_SHA" = "$NEW_SHA" ] \
  || { echo "PROMOTE_BLOCKED: tested version != production candidate (tested=$TEST_SHA new=$NEW_SHA)" >&2; exit 34; }
echo "PROMOTE_CHECK: tested version == candidate ($NEW_SHA)"

# ── ③ 部署前数据库取证(在线备份,生产全程在线) ──
TS=$(date +%Y%m%d-%H%M%S)
mkdir -p "db.bak-$TS"
python3 - "db/hermes-router.db" "db.bak-$TS/hermes-router.db" <<'PY'
import sqlite3, sys
src = sqlite3.connect("file:%s?mode=ro" % sys.argv[1], uri=True)
dst = sqlite3.connect(sys.argv[2])
with dst:
    src.backup(dst)
dst.close(); src.close()
print("DB_SNAPSHOT_OK: db.bak-%s (pre-promote consistent evidence)" % sys.argv[2])
PY

# ── ④ 停生产 + 混合代次 ledger 对齐(单一写者窗口) ──
echo "stopping production for ledger alignment"
docker stop hermes-router >/dev/null 2>&1 || true
sleep 1
python3 - <<'PY'
import sqlite3
DB = "db/hermes-router.db"
con = sqlite3.connect(DB)
c = con.cursor()
def has_table(t): return c.execute("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?", (t,)).fetchone()[0]
def has_index(t): return c.execute("SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name=?", (t,)).fetchone()[0]
def has_col(t, col): return any(r[1] == col for r in c.execute("PRAGMA table_info(%s)" % t))
def has_key(k): return c.execute("SELECT COUNT(*) FROM system_settings WHERE key=?", (k,)).fetchone()[0]
def in_ledger(v): return c.execute("SELECT COUNT(*) FROM _sqlx_migrations WHERE version=?", (v,)).fetchone()[0]
# version → (description, checksum=SHA-384(文件字节), 效应判据)
# 表 v2(2026-10-18 修订):① 079 判据降为 billing_tier 列标记 —— standard_tier_*
#   三键由 082(HYDRARGYUM 令①)物理退役、wallet_hold_* 三键由 2014(POLONIUM
#   预扣退役)物理删除,键缺失是现行链正常形态;079.sql 是链内该列唯一来源。
# ② 新增残留 DDL 代次 080/086/088/089(gen-09x 试装 + 事故纪元快照遗留)。
# ③ 新增 commerce 链 2014:效应完成态判据(archive ≥1 行 ∧ 源表已 DROP ∧ 四键已删);
#   半途态拒账,人工补完效应后再跑。
#   checksums 按当前 git HEAD 重取;日后改动表内任一迁移文件须同步重取本表。
MIGS = [
  (76, "ytterbium model vendor rules",
     "33dd143b3eff8a7662550812bf1ef2026b79448fbff20bd4210c0b61d43bbe86f02c4fd1472f1ddff5dacd4db889b6b7",
     lambda: has_table("model_vendor_rules") and has_index("idx_model_vendor_rules_active")),
  # MAGPIE_ZCODE 波次:v17 已移除 GitHub/通用前置代理两键;历史迁移 077 不再作为
  # 当前链的验收谓词(避免对已移除功能做存在性断言)。
  (77, "ytterbium price sync proxy settings (retired in v17)",
     "67fffba62f68090c61465beed49de8e2a3ba8ac58923617ee8229612857ce773609c20dda49fbad3de394e074eaf4382",
     lambda: True),
  (78, "lutetium plan multiplier",
     "1454994cbbad50a914e2b6979ffe1503871baeff07ae0aca3be9beadbed9294de5c6f0e6e6e7c940e97ffc91dc59ec63",
     lambda: has_col("plan_virtual_models", "multiplier_permille")),
  (79, "lutetium tier and standard gate",
     "8c4f6ab1499334f26c95a29fca908a1b224fe56ff89860726339e17725ad596b52429d75cb04a27c29488ad048b99a3b",
     lambda: has_col("call_logs", "billing_tier")),
  (80, "lutetium wallet usage kind",
     "7becfddc86b34025f8aa73ff9860cd43e38b5d09810711a8021aaa140febcfb4ffc0882b781363e9951b10cb112f4719",
     lambda: has_col("wallet_transactions", "kind") and not has_table("wallet_tx_080_rebuild")),
  (86, "hydrargyum upstream detail",
     "734eeff47693637b69feaff1d5d826f9f21e87e0fed7a5e81e4528680c050ea68adf3ce0e236d4d9116297feffb7369c",
     lambda: has_col("call_logs", "upstream_detail")),
  (88, "hydrargyum error registry",
     "351ca6a16b3f6cc99d84dcc009e3f6f365ed2ca32092bf9273e15d4df21e15fa8dbe4ca155fe43cbc72d71d7a1bc81bb",
     lambda: has_table("error_registry")
             and c.execute("SELECT COUNT(*) FROM error_registry").fetchone()[0] >= 1),
  (89, "hydrargyum error rule outputs",
     "3a8d3cc75cbca140c5adef7448a67c6b27e2bad313f904f485c5821b757a804ac0949bde161dec6499d4bdaed70c7b8a",
     lambda: has_col("error_rules", "stable_code")
             and has_col("error_rules", "message_override")
             and has_col("error_rules", "client_visible")),
  # ③ 2026-10-18 实拦(测试腿 /ready 超时根因):生产 comm 链 ledger 缺 2013/2014,
  #   但 2014 效应已物理完成(wallet_holds_archive 归档 415 行 + wallet_holds 已
  #   DROP + 四键已删)⇒ 逐枚验证效应确在才记账,重放即跳过 2014;2013 为纯
  #   IF NOT EXISTS DDL,由文件重放重建空表(惰性残留,新二进制零消费)。
  #   半途态(archive 已建但 wallet_holds 未 DROP)⇒ 判据不满足即拒账,人工
  #   补完 2014 效应后再跑。
  (2014, "polonium retire wallet holds",
     "c8aa041f15122f468e2b1b2dd3c834893b680964d77c880a87a9b358252705116a81c768e346e3fe618ed23b635e0091",
     lambda: has_table("wallet_holds_archive")
             and c.execute("SELECT COUNT(*) FROM wallet_holds_archive").fetchone()[0] >= 1
             and not has_table("wallet_holds")
             and not has_key("wallet_hold_enabled")),
]
for v, desc, cs, fx in MIGS:
    if in_ledger(v):
        continue
    if not fx():
        print("LEDGER_ALIGN_ABORT: v%d effects absent but unrecorded; refusing to fabricate ledger" % v)
        print("PRODUCTION LEFT STOPPED — restore with: docker compose up -d (old binary) ; pre-promote snapshot db.bak-%s available" % "see above")
        con.close()
        raise SystemExit(35)
    c.execute(
        "INSERT INTO _sqlx_migrations(version, description, installed_on, success, checksum, execution_time) "
        "VALUES (?, ?, CURRENT_TIMESTAMP, 1, ?, 0)",
        (v, desc, bytes.fromhex(cs)))
    print("LEDGER_ALIGN: recorded v%d as applied (effects verified present)" % v)
con.commit()
con.close()
print("LEDGER_ALIGN_OK")
PY

# ── ⑤ 放行:既有生产腿(起容器 + 健康门禁 + 自动回滚) ──
echo "PROMOTE_OK: running production apply-release (health gate + auto-rollback)"
bash apply-release.sh "$TIMEOUT"
