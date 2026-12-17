#!/bin/sh
# Bounded user-space Bluetooth rebind. Never restarts Nickel or the WMT stack.
PATH=/sbin:/bin:/usr/sbin:/usr/bin
if [ -n "${MTK_BT_REBIND_LOG:-}" ]; then
    LOG="$MTK_BT_REBIND_LOG"
elif [ -d /mnt/onboard/.adds/koreader ]; then
    LOG=/mnt/onboard/.adds/koreader/mtk-bt-rebind.log
else
    LOG=/tmp/mtk-bt-rebind.log
fi
log() {
    size=0
    [ ! -f "$LOG" ] || size=$(wc -c < "$LOG")
    [ "$size" -ge 65536 ] || printf '[MTK-BT-REBIND] %s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*" >> "$LOG"
}
start_ticks() {
    _st=$(cat "/proc/$1/stat" 2>/dev/null) || return 1
    printf '%s\n' "${_st##*) }" | awk '{print $20}'
}
identity_matches() {
    [ "$(readlink "/proc/$1/exe" 2>/dev/null)" = "$3" ] && [ "$(start_ticks "$1")" = "$2" ]
}
agent_pid() {
    dbus-send --system --print-reply --reply-timeout=1000 --dest=org.freedesktop.DBus / org.freedesktop.DBus.GetConnectionUnixProcessID string:com.kobo.bluetooth.Agent 2>/dev/null | awk '$1=="uint32" {print $2}'
}
owner() {
    dbus-send --system --print-reply --reply-timeout=1000 --dest=org.freedesktop.DBus / org.freedesktop.DBus.GetNameOwner string:com.kobo.mtk.bluedroid 2>/dev/null | sed -n 's/^ *string "\(:[0-9][0-9]*\.[0-9][0-9]*\)"/\1/p'
}
owner_pid() {
    dbus-send --system --print-reply --reply-timeout=1000 --dest=org.freedesktop.DBus / org.freedesktop.DBus.GetConnectionUnixProcessID "string:$1" 2>/dev/null | awk '$1=="uint32" {print $2}'
}
get_powered() {
    [ -n "$1" ] || return 1
    dbus-send --system --print-reply --reply-timeout=1000 "--dest=$1" /org/bluez/hci0 org.freedesktop.DBus.Properties.Get string:org.bluez.Adapter1 string:Powered 2>/dev/null | awk '$1=="variant" && $2=="boolean" {print $3}'
}
set_powered() {
    dbus-send --system --print-reply --reply-timeout=2000 "--dest=$1" /org/bluez/hci0 org.freedesktop.DBus.Properties.Set string:org.bluez.Adapter1 string:Powered "variant:boolean:$2" >/dev/null 2>&1
}
current_proxy_pid() { pidof -s mtkbtd; }
find_launcher() {
    for _l in /usr/local/Kobo/mtkbtd-launcher.sh /usr/local/Kobo/launch-mtkbtd.sh; do
        [ -x "$_l" ] && { printf '%s\n' "$_l"; return 0; }
    done
    return 1
}
terminate_old() { kill -TERM "$1" "$2" 2>/dev/null; }
start_backend() {
    setsid "$1" </dev/null >/dev/null 2>&1 &
}
read_handoff_state() {
    _hf=/tmp/kobo.koplugin-bluetooth-handoff
    [ -f "$_hf" ] || return 1
    _hv=$(cat "$_hf" 2>/dev/null | tr -d '\r\n')
    rm -f "$_hf"
    case "$_hv" in
        mtk:on)  printf 'true\n'; return 0 ;;
        mtk:off) printf 'false\n'; return 0 ;;
    esac
    return 1
}
main() {
    [ "$#" -eq 6 ] || return 2
    for value in "$@"; do case "$value" in ''|*[!0-9]*) return 2;; esac; done
    nickel=$1; nickel_start=$2; old_proxy=$3; proxy_start=$4; old_backend=$5; backend_start=$6
    # Only the exact old processes captured before the new Nickel are ours.
    identity_matches "$old_proxy" "$proxy_start" /usr/local/Kobo/mtkbtd || { log 'skip: old proxy changed'; return 0; }
    identity_matches "$old_backend" "$backend_start" /usr/bin/btservice || { log 'skip: old backend changed'; return 0; }
    launcher=$(find_launcher) || { log 'skip: no mtkbtd launcher found'; return 0; }
    tries=0
    while :; do
        if identity_matches "$nickel" "$nickel_start" /usr/local/Kobo/nickel && [ "$(agent_pid)" = "$nickel" ]; then break; fi
        tries=$((tries+1)); [ "$tries" -lt 30 ] || { log 'abort: new Nickel agent not ready'; return 1; }
        sleep 1
    done
    # Wait for NickelMenu's failsafe window to clear before restarting BT services
    failsafe_tries=0
    while [ -e /usr/local/Kobo/imageformats/libnm.so.failsafe ]; do
        identity_matches "$nickel" "$nickel_start" /usr/local/Kobo/nickel || return 1
        failsafe_tries=$((failsafe_tries+1))
        [ "$failsafe_tries" -lt 25 ] || { log 'warn: failsafe still present after 25s, proceeding'; break; }
        sleep 1
    done
    sleep 2
    identity_matches "$nickel" "$nickel_start" /usr/local/Kobo/nickel || return 1
    identity_matches "$old_proxy" "$proxy_start" /usr/local/Kobo/mtkbtd || return 0
    identity_matches "$old_backend" "$backend_start" /usr/bin/btservice || return 0
    previous_owner=$(owner)
    [ -n "$previous_owner" ] && [ "$(owner_pid "$previous_owner")" = "$old_proxy" ] || { log 'skip: bus owner changed'; return 0; }
    desired=$(read_handoff_state) || desired=$(get_powered "$previous_owner")
    case "$desired" in true|false) ;; *) log 'abort: cannot read original power state'; return 1;; esac
    log "rebind old=$old_proxy/$old_backend for nickel=$nickel powered=$desired"
    terminate_old "$old_proxy" "$old_backend" || true
    tries=0
    while identity_matches "$old_proxy" "$proxy_start" /usr/local/Kobo/mtkbtd || identity_matches "$old_backend" "$backend_start" /usr/bin/btservice; do
        tries=$((tries+1))
        if [ "$tries" -ge 30 ]; then
            identity_matches "$old_proxy" "$proxy_start" /usr/local/Kobo/mtkbtd && kill -KILL "$old_proxy" 2>/dev/null || true
            identity_matches "$old_backend" "$backend_start" /usr/bin/btservice && kill -KILL "$old_backend" 2>/dev/null || true
            break
        fi
        usleep 100000
    done
    tries=0
    while identity_matches "$old_proxy" "$proxy_start" /usr/local/Kobo/mtkbtd || identity_matches "$old_backend" "$backend_start" /usr/bin/btservice; do
        tries=$((tries+1)); [ "$tries" -lt 10 ] || { log 'abort: old service did not exit'; return 1; }
        usleep 100000
    done
    if [ -z "$(current_proxy_pid)" ]; then start_backend "$launcher"; fi
    tries=0
    while :; do
        new_owner=$(owner)
        if [ -n "$new_owner" ] && [ "$new_owner" != "$previous_owner" ]; then
            actual=$(get_powered "$new_owner")
            case "$actual" in true|false) break;; esac
        fi
        tries=$((tries+1)); [ "$tries" -lt 15 ] || { log 'abort: new adapter not ready'; return 1; }
        sleep 1
    done
    if [ "$actual" != "$desired" ]; then
        set_powered "$new_owner" "$desired" || { log 'abort: power restore request failed'; return 1; }
        sleep 1
        [ "$(get_powered "$new_owner")" = "$desired" ] || { log 'abort: power state not restored'; return 1; }
    fi
    log "complete owner=$new_owner powered=$desired"
}
case "$0" in */mtk-bt-rebind.sh|mtk-bt-rebind.sh) main "$@";; esac
