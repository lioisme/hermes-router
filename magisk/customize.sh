#!/system/bin/sh
# Magisk install hook: ABI 校验 + 权限位(toybox zip 解包不保证可执行位)。

case "$ARCH" in
    arm64) EXPECT=arm64-v8a ;;
    x64)   EXPECT=x86_64 ;;
    *)     abort "! Unsupported architecture: $ARCH (module ships arm64-v8a and x86_64 only)" ;;
esac

PACKAGED="$(cat "$MODPATH/abi" 2>/dev/null)"
[ "$PACKAGED" = "$EXPECT" ] || abort "! Wrong module ABI: package is '$PACKAGED', device needs '$EXPECT'"

ui_print "- Hermes Router module for $EXPECT"
ui_print "- Installing gateway, config example and verification script"

set_perm_recursive "$MODPATH" 0 0 0755 0644
set_perm "$MODPATH/service.sh" 0 0 0755
set_perm "$MODPATH/uninstall.sh" 0 0 0755
set_perm "$MODPATH/verify.sh" 0 0 0755
[ -f "$MODPATH/bin/hermes-router" ] && set_perm "$MODPATH/bin/hermes-router" 0 0 0755
[ -f "$MODPATH/bin/libc++_shared.so" ] && set_perm "$MODPATH/bin/libc++_shared.so" 0 0 0755

ui_print "- After reboot: http://<device-ip>:2017"
ui_print "- Config: /data/adb/hermes-router/config.env"
ui_print "- Check:  sh $MODPATH/verify.sh"
