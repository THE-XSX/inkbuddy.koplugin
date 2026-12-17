#!/bin/sh

SCRIPT_DIR="$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)"
if [ "${SCRIPT_DIR}" != "/tmp" ]; then
    cp -pf "$0" "/tmp/inkbuddy.sh"
    chmod 755 "/tmp/inkbuddy.sh"
    exec "/tmp/inkbuddy.sh" "$@"
fi

APP_DIR="/mnt/onboard/.adds/alpine"
BIN="${APP_DIR}/inkbuddy"
PID_FILE="/tmp/inkbuddy.pid"
FBINK=""
for cand in "/mnt/onboard/.adds/alpine/fbink" "/mnt/onboard/.adds/koreader/fbink" "/usr/bin/fbink" "/usr/local/bin/fbink"; do
    if [ -x "${cand}" ]; then
        FBINK="${cand}"
        break
    fi
done
if [ -z "${FBINK}" ] && command -v fbink >/dev/null 2>&1; then
    FBINK="$(command -v fbink)"
fi

FONT_CJK=""
for fcand in \
    "/mnt/onboard/.adds/alpine/fonts/NotoSansCJKsc-Regular.otf" \
    "/mnt/onboard/.adds/koreader/fonts/noto/NotoSansCJKsc-Regular.otf" \
    "/mnt/onboard/fonts/NotoSansCJKsc-Regular.otf" \
    "/usr/local/Kobo/fonts/NotoSansCJK-Regular.ttc"; do
    if [ -f "${fcand}" ]; then
        FONT_CJK="${fcand}"
        break
    fi
done

if [ -f "${PID_FILE}" ] && kill -0 "$(cat "${PID_FILE}" 2>/dev/null)" 2>/dev/null; then
    exit 0
fi
echo $$ > "${PID_FILE}"

# Siphon Nickel's runtime environment before stopping it
if pkill -0 nickel; then
    # Never kill Nickel while NickelMenu's 20s failsafe rename is still active
    _w=0
    while [ -e /usr/local/Kobo/imageformats/libnm.so.failsafe ] && [ $_w -lt 20 ]; do
        sleep 1
        _w=$((_w + 1))
    done

    NPID="$(pidof -s nickel)"
    if [ -n "${NPID}" ] && [ -r "/proc/${NPID}/environ" ]; then
        eval "$(tr '\0' '\n' < "/proc/${NPID}/environ" | grep -E '^(DBUS_SESSION_BUS_ADDRESS|NICKEL_HOME|WIFI_MODULE|LANG|INTERFACE|PLATFORM|PRODUCT|QT_GSTREAMER_PLAYBIN_AUDIOSINK|QT_GSTREAMER_PLAYBIN_AUDIOSINK_DEVICE_PARAMETER|BATTERY|UBOOT_MMC|UBOOT_RECOVERY)=' | sed "s/'/'\\\\''/g; s/=\(.*\)/='\1'/; s/^/export /")"
    fi
    sync
    killall -q -TERM nickel hindenburg sickel fickel strickel fontickel adobehost foxitpdf iink dhcpcd-dbus QtWebEngineProcess
    i=0
    while pkill -0 nickel && [ $i -lt 25 ]; do
        usleep 100000
        i=$((i + 1))
    done
    if pkill -0 nickel || pkill -0 sickel || pkill -0 hindenburg; then
        killall -q -KILL nickel sickel hindenburg 2>/dev/null || true
        usleep 300000
    fi
    rm -f /tmp/nickel-hardware-status
fi

export NICKEL_HOME="${NICKEL_HOME:-/mnt/onboard/.kobo}"
export INTERFACE="${INTERFACE:-eth0}"
export WIFI_MODULE="${WIFI_MODULE:-8189fs}"
export PLATFORM="${PLATFORM:-mx6ull-ntx}"
if [ -z "${PRODUCT}" ] && [ -x /bin/kobo_config.sh ]; then
    PRODUCT="$(/bin/kobo_config.sh 2>/dev/null)"
fi
export PRODUCT="${PRODUCT:-luna}"
export LANG="${LANG:-en_US.UTF-8}"
export PATH="/sbin:/bin:/usr/sbin:/usr/bin:/usr/lib:"
if [ -z "${DBUS_SESSION_BUS_ADDRESS}" ]; then
    DBUS_SOCK="$(ls -1t /tmp/dbus-* 2>/dev/null | head -n 1)"
    if [ -n "${DBUS_SOCK}" ]; then
        export DBUS_SESSION_BUS_ADDRESS="unix:path=${DBUS_SOCK}"
    else
        DBUS_SESSION_BUS_ADDRESS="$(/bin/dbus-daemon --session --print-address --fork)"
        export DBUS_SESSION_BUS_ADDRESS
    fi
fi

# Copy binary to /tmp so /mnt/onboard never blocks USBMS or unmount
cp -pf "${BIN}" /tmp/inkbuddy
chmod 755 /tmp/inkbuddy

/tmp/inkbuddy

if [ -x "${FBINK}" ]; then
    if [ -n "${FONT_CJK}" ] && [ -f "${FONT_CJK}" ]; then
        "${FBINK}" -q -c -pmM -W DU -t "regular=${FONT_CJK},size=16" "正在返回阅读..."
    else
        "${FBINK}" -q -c -pmM -W DU "Returning to Kobo..."
    fi
fi
rm -f /tmp/inkbuddy "${PID_FILE}"

# Cleanly tear down Wi-Fi before restarting Nickel
if grep -q "^${WIFI_MODULE} " "/proc/modules"; then
    killall -q -TERM restore-wifi-async.sh enable-wifi.sh obtain-ip.sh 2>/dev/null || true
    if [ -x "/sbin/dhcpcd" ]; then
        dhcpcd -d -k "${INTERFACE}" 2>/dev/null || true
    fi
    killall -q -TERM udhcpc default.script dhcpcd 2>/dev/null || true
    wpa_cli -i "${INTERFACE}" terminate 2>/dev/null || true
    killall -q -TERM wpa_supplicant 2>/dev/null || true
    ifconfig "${INTERFACE}" down 2>/dev/null || true
    case "${WIFI_MODULE}" in
        "wlan_drv_gen4m")
            # MTK combo chip: power off radio via /dev/wmtWifi without unloading module
            [ -e /dev/wmtWifi ] && echo 0 >/dev/wmtWifi 2>/dev/null || true
            ;;
        "moal")
            usleep 200000
            rmmod moal 2>/dev/null || true
            if grep -q "^mlan " "/proc/modules"; then
                usleep 200000
                rmmod mlan 2>/dev/null || true
            fi
            ;;
        *)
            usleep 200000
            rmmod "${WIFI_MODULE}" 2>/dev/null || true
            if grep -q "^sdio_wifi_pwr " "/proc/modules"; then
                usleep 200000
                rmmod sdio_wifi_pwr 2>/dev/null || true
            fi
            ;;
    esac
fi

if ! pkill -0 koreader; then
    if [ -e "/etc/init.d/display-init.sh" ]; then
        if [ -e "/usr/bin/hwdetect" ]; then
            . /usr/libexec/platform/utils.sh
            PRODUCT="$(get_product_name)"
        else
            PRODUCT=$(hwdetect.sh)
        fi
        export PRODUCT
        animator.sh /etc/images/"${PRODUCT}"-on-*.raw.gz &
    elif [ -e "/etc/init.d/on-animator.sh" ]; then
        (usleep 200000; /etc/init.d/on-animator.sh) &
    fi

    if [ -e "/etc/init.d/z-nickel-hardware-status" ]; then
        unset LD_LIBRARY_PATH
        if grep -q "pulseaudio" "/etc/rc.local" 2>/dev/null; then
            killall pulseaudio 2>/dev/null || true
        fi
        if grep -q "speech-dispatcher" "/etc/rc.local" 2>/dev/null; then
            killall speech-dispatcher 2>/dev/null || true
        fi
        /etc/init.d/z-nickel-hardware-status
        sync
        /etc/rc.local
    else
        rm -f /tmp/nickel-hardware-status
        mkfifo /tmp/nickel-hardware-status
        sync
        export LD_LIBRARY_PATH="/usr/local/Kobo"
        if [ "${PLATFORM}" = "mt8113t-ntx" ]; then
            export QT_GSTREAMER_PLAYBIN_AUDIOSINK="${QT_GSTREAMER_PLAYBIN_AUDIOSINK:-mtkbtmwrpcaudiosink}"
        else
            export QT_GSTREAMER_PLAYBIN_AUDIOSINK="${QT_GSTREAMER_PLAYBIN_AUDIOSINK:-alsasink}"
        fi
        export QT_GSTREAMER_PLAYBIN_AUDIOSINK_DEVICE_PARAMETER="${QT_GSTREAMER_PLAYBIN_AUDIOSINK_DEVICE_PARAMETER:-bluealsa:DEV=00:00:00:00:00:00}"
        export LIBC_FATAL_STDERR_=1
        cd /
        /usr/local/Kobo/hindenburg &
        if [ "${PLATFORM}" = "mt8113t-ntx" ]; then
            _proc_start_ticks() {
                _st=$(cat "/proc/$1/stat" 2>/dev/null) || return 1
                printf '%s\n' "${_st##*) }" | awk '{print $20}'
            }
            _clean_preload=""
            if [ -n "${LD_PRELOAD:-}" ]; then
                _old_ifs=$IFS
                IFS=':'
                for _p in $LD_PRELOAD; do
                    case "$_p" in
                        ''|*libkobo-wmt-handoff-v2.so) ;;
                        *) _clean_preload="${_clean_preload:+${_clean_preload}:}$_p" ;;
                    esac
                done
                IFS=$_old_ifs
                if [ -n "$_clean_preload" ]; then export LD_PRELOAD="$_clean_preload"; else unset LD_PRELOAD; fi
            fi
            _mtk_handoff_so=""
            if [ -r /mnt/onboard/.adds/koreader/libs/libkobo-wmt-handoff-v2.so ]; then
                _mtk_handoff_so=/mnt/onboard/.adds/koreader/libs/libkobo-wmt-handoff-v2.so
            else
                for _cand in "/mnt/onboard/.adds/alpine/libkobo-wmt-handoff-v2.so"; do
                    if [ -r "$_cand" ] && cp -f "$_cand" /tmp/libkobo-wmt-handoff-v2.so 2>/dev/null; then
                        chmod 755 /tmp/libkobo-wmt-handoff-v2.so 2>/dev/null || true
                        _mtk_handoff_so=/tmp/libkobo-wmt-handoff-v2.so
                        break
                    fi
                done
            fi
            _mtk_rebind_sh=""
            for _cand in "/mnt/onboard/.adds/koreader/mtk-bt-rebind.sh" "/mnt/onboard/.adds/alpine/mtk-bt-rebind.sh"; do
                if [ -x "$_cand" ]; then
                    _mtk_rebind_sh="$_cand"
                    break
                fi
            done
            _mtk_proxy="$(pidof -s mtkbtd)"
            _mtk_backend="$(pidof -s btservice)"
            _mtk_proxy_start=""; _mtk_backend_start=""
            if [ -n "$_mtk_proxy" ]; then _mtk_proxy_start="$(_proc_start_ticks "$_mtk_proxy")"; fi
            if [ -n "$_mtk_backend" ]; then _mtk_backend_start="$(_proc_start_ticks "$_mtk_backend")"; fi
            if [ -n "$_mtk_handoff_so" ]; then
                KOREADER_MTK_HANDOFF=1 KOREADER_MTK_PSM_PID="$(pidof -s mtk_stp_psm)" \
                KOREADER_MTK_BTM_PID="$(pidof -s mtk_stp_btm)" KOREADER_MTK_LAUNCHER_PID="$(pidof -s wmt_launcher)" \
                LD_PRELOAD="${_mtk_handoff_so}${_clean_preload:+:$_clean_preload}" /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
            else
                /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
            fi
            _mtk_nickel=$!
            _mtk_nickel_start="$(_proc_start_ticks "$_mtk_nickel")"
            if [ -n "$_mtk_rebind_sh" ] && [ -n "$_mtk_proxy_start" ] && [ -n "$_mtk_backend_start" ] && [ -n "$_mtk_nickel_start" ]; then
                setsid timeout 95 "$_mtk_rebind_sh" "$_mtk_nickel" "$_mtk_nickel_start" "$_mtk_proxy" "$_mtk_proxy_start" "$_mtk_backend" "$_mtk_backend_start" </dev/null >/dev/null 2>&1 &
            fi
        else
            /usr/local/Kobo/nickel -platform kobo -skipFontLoad &
        fi
        [ "${PLATFORM}" != "freescale" ] && udevadm trigger &
    fi
fi

exit 0
