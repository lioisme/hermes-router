#!/usr/bin/env bash
# Boundary gate negative control: prove the compile-time guard and `check.mjs`
# can actually fail. A gate that cannot go red is indistinguishable from a gate
# that is disabled.
#
# Scenarios:
#   ① an unregistered internal edge (identity-types -> driver crate) is rejected
#     by both the build-time guard and `check.mjs`;
#   ② a forbidden external crate (axum in account) is rejected by the
#     build-time guard and `check.mjs`.
#
# Cargo caches build-script output by fingerprint, and the injected dependency
# only changes Cargo.toml; `cargo clean -p` forces the guard to run again.
#
# exit 0 = both guards rejected the injected violation and recovered green.
set -u
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

TARGET=""
BACKUP=""
PACKAGE=""

restore() {
  if [ -n "$BACKUP" ]; then cp "$BACKUP" "$TARGET"; fi
}
cleanup() { restore; [ -n "$BACKUP" ] && rm -f "$BACKUP"; }
trap cleanup EXIT

prepare() { # $1 = manifest, $2 = package
  restore
  [ -n "$BACKUP" ] && rm -f "$BACKUP"
  TARGET="$1"
  PACKAGE="$2"
  if [ -n "$(git status --porcelain -- "$TARGET")" ]; then
    echo "FAIL  boundary_negative: $TARGET has uncommitted changes; restore it first"
    exit 1
  fi
  BACKUP="$(mktemp)"
  cp "$TARGET" "$BACKUP"
}

inject() { # $1 = dependency line
  python3 - "$TARGET" "$1" <<'PY'
import sys
path, line = sys.argv[1], sys.argv[2]
text = open(path, encoding='utf-8').read()
text = text.replace('[dependencies]', f'[dependencies]\n{line}', 1)
open(path, 'w', encoding='utf-8').write(text)
PY
}

expect_cargo_red() { # $1 = scenario
  cargo clean -p "$PACKAGE" >/dev/null 2>&1
  if cargo check -p "$PACKAGE" 2>&1 | grep -q 'boundary:'; then
    echo "PASS  boundary_negative: $1 rejected by the build-time guard"
  else
    echo "FAIL  boundary_negative: $1 was not rejected by the build-time guard"
    exit 1
  fi
}

expect_check_red() { # $1 = scenario
  if node tools/boundary/check.mjs >/dev/null 2>&1; then
    echo "FAIL  boundary_negative: $1 was not rejected by check.mjs"
    exit 1
  else
    echo "PASS  boundary_negative: $1 rejected by check.mjs"
  fi
}

expect_green() {
  # A check run with an injected dependency rewrites Cargo.lock; restoring the
  # manifest must also restore the resolved graph.
  cargo metadata --format-version 1 >/dev/null 2>&1
  if node tools/boundary/check.mjs >/dev/null 2>&1; then
    echo "PASS  boundary_negative: restored tree is green"
  else
    echo "FAIL  boundary_negative: restored tree is not green"
    exit 1
  fi
}

# ① unregistered internal edge: foundation must not depend on a driver crate.
prepare "rust/foundation/identity-types/Cargo.toml" "hermes-router-identity-types"
inject 'hermes-router-driver-openai = { workspace = true }'
expect_cargo_red "unregistered internal edge"
expect_check_red "unregistered internal edge"
restore
expect_green

# ② forbidden external crate: account must not pull axum.
prepare "rust/foundation/account/Cargo.toml" "hermes-router-account"
inject 'axum = "0.8"'
expect_cargo_red "forbidden external crate"
expect_check_red "forbidden external crate"
restore
expect_green

echo "PASS  boundary_negative: both guard paths are fail-able"
