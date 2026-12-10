#!/system/bin/sh
# Hermes Router uninstall hook: stop the gateway, then remove runtime data.
DATADIR=/data/adb/hermes-router
PIDFILE=$DATADIR/server.pid
[ -f "$PIDFILE" ] && kill "$(cat "$PIDFILE")" 2>/dev/null
pkill -x hermes-router 2>/dev/null
rm -rf "$DATADIR"
