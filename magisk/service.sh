#!/system/bin/sh
# Hermes Router gateway boot service (late_start service context).
MODDIR=${0%/*}
DATADIR=/data/adb/hermes-router
CONF=$DATADIR/config.env
LOG=$DATADIR/server.log
BIN=$MODDIR/bin/hermes-router
PIDFILE=$DATADIR/server.pid
# Android release binaries link libc++_shared.so; ship it beside the binary.
chmod 755 "$BIN" 2>/dev/null || true
export LD_LIBRARY_PATH="$MODDIR/bin${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

mkdir -p "$DATADIR"
[ -f "$CONF" ] || cp "$MODDIR/config.env.example" "$CONF"
[ -f "$LOG" ] || : > "$LOG"
echo "==== $(date) service start (module $MODDIR) ====" >> "$LOG"

# Wait for boot completion.
while [ "$(getprop sys.boot_completed)" != "1" ]; do sleep 2; done

# 1) 迁移/收编必须成功才启动:旧库代次落后、结构漂移都在这里 fail-closed
#    (migrate 幂等;同代次 = 结构对账)。
export DATABASE_URL="$DATADIR/hermes-router.db"
if ! "$BIN" migrate --db "$DATABASE_URL" >> "$LOG" 2>&1; then
    echo "==== $(date) MIGRATION FAILED - gateway not started ====" >> "$LOG"
    exit 1
fi

# 2) 启动守护:进程退出后 5s 重启;配置每次重启时重新 source。
(
    while true; do
        # shellcheck disable=SC1090
        . "$CONF"
        export PORT="${PORT:-2017}"
        export BIND_ADDR="${BIND_ADDR:-0.0.0.0}"
        export DATABASE_URL="${DATABASE_URL:-$DATADIR/hermes-router.db}"
        export MIMALLOC_ALLOW_THP="${MIMALLOC_ALLOW_THP:-0}"
        echo "==== $(date) starting hermes-router (port $PORT) ====" >> "$LOG"
        "$BIN" >> "$LOG" 2>&1
        code=$?
        echo "==== $(date) hermes-router exited ($code); restart in 5s ====" >> "$LOG"
        sleep 5
    done
) &
echo $! > "$PIDFILE"
