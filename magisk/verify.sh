#!/system/bin/sh
# Device-side health check: /ready probe + log tail.
DATADIR=/data/adb/hermes-router
LOG=$DATADIR/server.log
CONF=$DATADIR/config.env
PORT=2017
[ -f "$CONF" ] && . "$CONF"
PORT="${PORT:-2017}"

BB=/data/adb/magisk/busybox
if [ -x "$BB" ]; then
    BODY=$($BB wget -qO- "http://127.0.0.1:$PORT/ready" 2>&1)
else
    BODY=$(curl -fsS "http://127.0.0.1:$PORT/ready" 2>&1)
fi

case "$BODY" in
    *'"ready"'*|*'"status":"ok"'*|*ok*)
        echo "READY  http://127.0.0.1:$PORT/ready -> $BODY" ;;
    *)
        echo "NOT READY  http://127.0.0.1:$PORT/ready -> $BODY" ;;
esac

echo "---- server.log (tail) ----"
tail -n 40 "$LOG" 2>/dev/null
echo "---- process ----"
pidof hermes-router 2>/dev/null || echo "hermes-router not running"
