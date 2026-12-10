#!/usr/bin/env bash
# LUTETIUM_V1 D1/BR-05:编译时边闸负控(门禁可失败性留档)。
# 历史审计 V3-01 扩面:四形态负控 —— 注入实验(审计 §5.2)实证旧双闸对
# target 段与改名包形态同盲,封堵后两种形态必须同样被当场拒绝。
# 选型注记:非法边必须选**无环**的 —— 若注入成环边(如 data→gateway),cargo 的循环依赖
#       检测在图构建期就拒绝(也是编译失败,但轮不到守卫说话),负控就验不到守卫本体。
# 判据:各形态注入后必须红(cargo check 输出含 "boundary:" 且 check.mjs 非零);恢复后必须绿。
#       exit 0 = 负控通过。
set -u
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

TARGET="rust/foundation/data/Cargo.toml"
# 脏底板拒绝:备份 = 注入的还原锚,若起点已有未提交改动,负控会把脏态当基准 ——
# 实测教训(残留注入 + 新注入的同包双声明在 cargo 解析期报错,轮不到守卫)。
if [ -n "$(git status --porcelain -- "$TARGET")" ]; then
  echo "FAIL  boundary_negative: $TARGET 有未提交改动 —— 拒绝在脏底板上做负控,先还原再跑"
  exit 1
fi
BACKUP="$(mktemp)"
cp "$TARGET" "$BACKUP"
# 恢复 = 无条件从备份拷贝:多场景负控每段之后都要回到干净态(幂等闩会让
# 第二次起的恢复变 no-op,残留注入会让下一段在混合形态下跑偏)。
restore() { cp "$BACKUP" "$TARGET"; }
cleanup() { restore; rm -f "$BACKUP"; }
trap cleanup EXIT

expect_guard_red() { # $1 = 场景名
  if cargo check -p hermes-router-data 2>&1 | grep -q 'boundary:'; then
    echo "PASS  boundary_negative: $1 —— build.rs 守卫当场拒绝(cargo check 红)"
  else
    echo "FAIL  boundary_negative: $1 —— 违规边未被编译期拒绝,守卫失效,禁合入"
    exit 1
  fi
}

expect_check_mjs_red() { # $1 = 场景名
  if node tools/boundary/check.mjs >/dev/null 2>&1; then
    echo "FAIL  boundary_negative: $1 —— check.mjs 未判红(行级对账闸失效),禁合入"
    exit 1
  else
    echo "PASS  boundary_negative: $1 —— check.mjs 同判红(行级对账闸有效)"
  fi
}

# ── 场景①:普通 [dependencies] 形态(守卫本体;LUTETIUM 原判据)──
# 注入禁止边:foundation 原语层依赖驱动 crate(单驱动 FERRUM_V1 D3 后唯一驱动 =
# universal;家族禁令仍适用;无环 ⇒ 必经守卫)
python3 - "$TARGET" <<'PY'
import sys
p = sys.argv[1]
s = open(p, encoding='utf-8').read()
s = s.replace('[dependencies]', '[dependencies]\nhermes-router-driver-universal = { path = "../../drivers/universal" }', 1)
open(p, 'w', encoding='utf-8').write(s)
PY
expect_guard_red "场景① 普通形态"
restore

# ── 场景②:显式恢复后必须绿(trap 仅兜底异常退出路径)──
restore
if cargo check -p hermes-router-data >/dev/null 2>&1; then
  echo "PASS  boundary_negative: 场景② 恢复后 cargo check 绿(零残留)"
else
  echo "FAIL  boundary_negative: 恢复后仍红 —— 工作树被污染,请手工核查 $TARGET"
  exit 1
fi

# ── 场景③(V3-01):target 段形态 —— [target.'cfg(unix)'.dependencies] 注入同一非法边。
# 旧版双闸对该段同盲(审计注入实验:cargo check exit 0);封堵后守卫 + check.mjs 必须双红。
restore
python3 - "$TARGET" <<'PY'
import sys
p = sys.argv[1]
s = open(p, encoding='utf-8').read()
s += "\n[target.'cfg(unix)'.dependencies]\nhermes-router-driver-universal = { path = \"../../drivers/universal\" }\n"
open(p, 'w', encoding='utf-8').write(s)
PY
expect_guard_red "场景③ target 段形态(V3-01 旧盲区)"
expect_check_mjs_red "场景③ target 段形态(V3-01 旧盲区)"
restore

# ── 场景④(V3-01):改名包形态 —— 键别名绕过 hermes-router- 前缀识别,真实包名在 package 字段。
# 注:必须只注入改名一行 —— 若与场景③的 target 段同时在场,同包双声明会在 cargo 解析期
# 报错(轮不到守卫),负控就验不到守卫本体(与「禁环边」同一纪律)。
restore
python3 - "$TARGET" <<'PY'
import sys
p = sys.argv[1]
s = open(p, encoding='utf-8').read()
s = s.replace('[dependencies]', '[dependencies]\naliased_universal = { package = "hermes-router-driver-universal", path = "../../drivers/universal" }', 1)
open(p, 'w', encoding='utf-8').write(s)
PY
expect_guard_red "场景④ 改名包形态(V3-01 旧盲区)"
expect_check_mjs_red "场景④ 改名包形态(V3-01 旧盲区)"
restore

# ═══ NEODYMIUM_V1(ND-04):核心域负控两案 ══════════════════════════════════
# ADR-ND-1/2:两核心互不依赖(usage→routing 注入 = 当场红)+ 路由核心零 HTTP
# 框架(routing→axum 注入 = forbid_external 当场红)。各自独立底板/备份/恢复,
# 与上方 data 底板互不共享(恢复锚按目标各持一份,零交叉污染)。

neg_target_of() { :; }  # 占位:目标按场景内联声明,便于逐段阅读

nd_scenario() { # $1 场景名  $2 目标 Cargo.toml  $3 注入行  $4 check 的 -p crate
  local name="$1" target="$2" inject="$3" pkg="$4"
  if [ -n "$(git status --porcelain -- "$target")" ]; then
    echo "FAIL  boundary_negative: $name —— $target 有未提交改动,拒绝在脏底板上做负控"
    exit 1
  fi
  local backup
  backup="$(mktemp)"
  cp "$target" "$backup"
  python3 - "$target" "$inject" <<'PY'
import sys
p, inject = sys.argv[1], sys.argv[2]
s = open(p, encoding='utf-8').read()
s = s.replace('[dependencies]', '[dependencies]' + chr(10) + inject, 1)
open(p, 'w', encoding='utf-8').write(s)
PY
  if cargo check -p "$pkg" 2>&1 | grep -q 'boundary:'; then
    echo "PASS  boundary_negative: $name —— build.rs 守卫当场拒绝(cargo check 红)"
  else
    cp "$backup" "$target"; rm -f "$backup"
    echo "FAIL  boundary_negative: $name —— 违规边未被编译期拒绝,守卫失效,禁合入"
    exit 1
  fi
  if node tools/boundary/check.mjs >/dev/null 2>&1; then
    cp "$backup" "$target"; rm -f "$backup"
    echo "FAIL  boundary_negative: $name —— check.mjs 未同判红(行级对账闸失效),禁合入"
    exit 1
  fi
  echo "PASS  boundary_negative: $name —— check.mjs 同判红(行级对账闸有效)"
  cp "$backup" "$target"; rm -f "$backup"
  if cargo check -p "$pkg" >/dev/null 2>&1; then
    echo "PASS  boundary_negative: $name(恢复绿,零残留)"
  else
    echo "FAIL  boundary_negative: $name —— 恢复后仍红,工作树被污染,请手工核查 $target"
    exit 1
  fi
}

# ND-04a:usage→routing 注入 —— 两核心互不依赖(端口住消费方,ADR-ND-1 Option A)
nd_scenario "ND-04a usage→routing 注入红(核心互不依赖)" \
  "rust/core/usage/Cargo.toml" \
  'hermes-router-routing = { path = "../routing" }' \
  "hermes-router-usage"

# ND-04b:routing→axum 注入 —— forbid_external 家族禁令(路由核心零 HTTP 框架)。
# 本案同时是全部 55 条 forbid_external 的可失败性留档:ND-04 负控落地时实证旧形
# 守卫/check.mjs 的 deps 解析只收 hermes-router-* 内部名,外部 crate 家族禁令在两闸
# 结构性 no-op(仅 check_metadata 第三道闸实效)—— 已随本案修复(build.rs 守卫 +
# check.mjs 补外部依赖收集),红判据 = 编译期守卫 + check.mjs 双红。
nd_scenario "ND-04b routing→axum 注入红(forbid_external;守卫缺陷修复留档)" \
  "rust/core/routing/Cargo.toml" \
  'axum = { workspace = true }' \
  "hermes-router-routing"

# ND-04c(GADOLINIUM_V1 D2 · ADR-GD-1):usage→commerce 注入 —— 统计核心零
# 经济域感知(QuotaLedger 端口上移 data 后原实现边退役;再注入必须当场红,
# 防端口上移回潮)。
nd_scenario "ND-04c usage→commerce 注入红(端口上移后零经济域,ADR-GD-1)" \
  "rust/core/usage/Cargo.toml" \
  'hermes-router-commerce = { path = "../../foundation/commerce" }' \
  "hermes-router-usage"

# ── 收尾:恢复后双绿(零残留)──
if cargo check -p hermes-router-data >/dev/null 2>&1 && node tools/boundary/check.mjs >/dev/null 2>&1; then
  echo "PASS  boundary_negative: 收尾恢复双绿(cargo check + check.mjs 零残留)"
else
  echo "FAIL  boundary_negative: 收尾未恢复 —— 工作树被污染,请手工核查 $TARGET"
  exit 1
fi
