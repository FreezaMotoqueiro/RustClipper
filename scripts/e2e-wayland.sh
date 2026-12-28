#!/usr/bin/env bash
# Wayland de verdade: compositor sway sem monitor físico, xdg-desktop-portal,
# PipeWire e captura pelo portal ScreenCast.
# Uso: scripts/e2e-wayland.sh [caminho do binário]
set -euo pipefail
if [ -z "${E2E_BUS:-}" ]; then
    # shellcheck disable=SC2093
    work=$(mktemp -d)
    mkdir -p "$work/run"; chmod 700 "$work/run"
    code=0
    E2E_BUS=1 E2E_WORK="$work" XDG_RUNTIME_DIR="$work/run" HOME="$work/user" \
        dbus-run-session -- "$0" "$(realpath "${1:-target/debug/rustclipper}")" || code=$?
    rm -rf "$work"
    exit $code
fi
bin=$1; work=$E2E_WORK
export RUSTCLIPPER_HOME="$work/home" XDG_CONFIG_HOME="$HOME/.config" XDG_CURRENT_DESKTOP=sway XDG_SESSION_TYPE=wayland
mkdir -p "$RUSTCLIPPER_HOME/config" "$XDG_CONFIG_HOME/xdg-desktop-portal" "$XDG_CONFIG_HOME/xdg-desktop-portal-wlr"
unset DISPLAY WAYLAND_DISPLAY
pids=()
finish() {
    code=$?
    [ $code -eq 0 ] || { tail -n 30 "$RUSTCLIPPER_HOME/state/logs/captura.log"; tail -n 15 "$work"/*.log; } 2>/dev/null || true
    for ((i = ${#pids[@]} - 1; i >= 0; i--)); do kill "${pids[$i]}" 2>/dev/null || true; done
    wait 2>/dev/null || true
    exit $code
}
trap finish EXIT
fail() { echo "FALHOU: $*"; exit 1; }
start() { local n=$1; shift; "$@" >"$work/$n.log" 2>&1 & pids+=($!); }

printf '[preferred]\ndefault=wlr\n' >"$XDG_CONFIG_HOME/xdg-desktop-portal/portals.conf"
printf '[screencast]\nchooser_type=none\noutput_name=HEADLESS-1\nmax_fps=30\n' >"$XDG_CONFIG_HOME/xdg-desktop-portal-wlr/config"
# Sem o Bluetooth, o WirePlumber dispensa o logind (ausente em contêineres).
mkdir -p "$XDG_CONFIG_HOME/wireplumber/bluetooth.lua.d"
printf 'bluez_monitor.enabled = false\nbluez_midi_monitor.enabled = false\n' >"$XDG_CONFIG_HOME/wireplumber/bluetooth.lua.d/80-off.lua"
printf 'output HEADLESS-1 resolution 1280x720\ndefault_border none\n' >"$work/sway.conf"

start pipewire pipewire
for _ in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/pipewire-0" ] && break; sleep 0.1; done
start wireplumber wireplumber
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 start sway sway -c "$work/sway.conf"
for _ in $(seq 50); do WAYLAND_DISPLAY=$(cd "$XDG_RUNTIME_DIR" && ls -d wayland-? 2>/dev/null | head -1) || true; [ -n "$WAYLAND_DISPLAY" ] && break; sleep 0.1; done
export WAYLAND_DISPLAY
dbus-update-activation-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_RUNTIME_DIR XDG_CONFIG_HOME
SDL_VIDEODRIVER=wayland start ffplay ffplay -v error -f lavfi -i "color=red:s=1280x720:r=30"
# Sem GPU o xdg-desktop-portal-wlr de fábrica recusa a captura por memória comum;
# XDPW aponta para uma cópia sem essa exigência.
start wlr "${XDPW:-/usr/libexec/xdg-desktop-portal-wlr}" -l INFO
sleep 0.5
start portal /usr/libexec/xdg-desktop-portal -v
sleep 1.5

cat >"$RUSTCLIPPER_HOME/config/settings.toml" <<T
schema = 1
first_run_done = true
detect_games = false
[capture]
mode = "monitor"
[video]
fps = 30
[audio.system]
enabled = false
[screenshot]
cursor = true
remember_region = true
last_region = ["1280x720", { x = 100, y = 80, width = 640, height = 360 }]
[startup]
replay_on_start = true
T
start daemon "$bin" daemon
daemon=${pids[-1]}
for _ in $(seq 100); do "$bin" status --json 2>/dev/null | grep -q '"replay": "active"' && break; sleep 0.1; done
"$bin" status
log=$RUSTCLIPPER_HOME/state/logs/captura.log
# aviso SIM|NAO: o canto da tela real mostra, ou não, o aviso sobre o vermelho.
notice() {
    for _ in $(seq 30); do
        grim -t ppm - | python3 -c "
import sys; d=sys.stdin.buffer.read()[15:]
p=[d[(y*1280+x)*3:][:3] for y in range(30,60,5) for x in range(1000,1240,20)]
sys.exit(('SIM' if sum(c[0]<120 for c in p)>30 else 'NAO')!='$1')" && return 0
        sleep 0.2
    done
    return 1
}
red() { # a imagem inteira é vermelha: sem aviso nem transparência
    ffmpeg -v error -i "$1" -f rawvideo -pix_fmt rgba - | python3 -c "
import sys; d=sys.stdin.buffer.read(); assert len(d)==1280*720*4, len(d)
assert min(d[0::4])>200 and max(d[1::4])<70 and set(d[3::4])=={255}" || fail "imagem $1"
}
notice SIM || fail "o aviso não apareceu na tela"
f=$("$bin" screenshot); red "$f"
notice SIM || fail "sem aviso da captura"
f=$("$bin" screenshot --fullscreen); red "$f"
[ "$(grep -c 'captura em andamento' "$log")" = 2 ] || fail "não usou a sessão aberta"
[ "$("$bin" status --json | grep -c '"phase": "Capturing"')" = 1 ] || fail "a captura parou"
"$bin" screenshot --region >"$work/area.txt" 2>&1 & region=$!
sleep 2; wtype -s 500 -k Escape -s 200; wait $region || fail "$(cat "$work/area.txt")"
[ "$(find "$RUSTCLIPPER_HOME/videos" -name '*.png' | wc -l)" = 2 ] || fail "o cancelamento deixou arquivo"
"$bin" screenshot --region >"$work/area.txt" 2>&1 & region=$!
sleep 2; wtype -s 500 -k Return -s 200; wait $region || fail "$(cat "$work/area.txt")"
f=$(head -1 "$work/area.txt")
[ "$(ffprobe -v error -show_entries stream=width,height -of csv=p=0 "$f")" = 640,360 ] || fail "área $f"
# O replay adiante só deve ter a tela sem a seleção.
sleep 6
"$bin" replay save --seconds 3; "$bin" recording start; sleep 3; "$bin" recording stop; sleep 1
"$bin" replay disable; sleep 1
f=$(timeout 20 "$bin" screenshot) || fail "o portal não respondeu depois do fim da captura"; red "$f"
for _ in 1 2; do
    "$bin" replay enable
    for _ in $(seq 50); do "$bin" status --json | grep -q '"phase": "Capturing"' && break; sleep 0.1; done
    "$bin" status --json | grep -q '"phase": "Capturing"' || fail "a captura não voltou"
    "$bin" replay disable; sleep 0.5
done
"$bin" quit; wait "$daemon"
grep "imagem da tela" "$log"
grep "captura iniciada" "$RUSTCLIPPER_HOME/state/logs/captura.log"
n=0
while read -r f; do
    n=$((n + 1)); ffprobe -v error -show_entries stream=codec_name,width,height:format=duration -of csv=p=0 "$f"
    ffmpeg -nostdin -v error -ss 1 -i "$f" -frames:v 1 -vf crop=2:2:640:360 -f rawvideo -pix_fmt rgb24 - | python3 -c "
import sys; p=sys.stdin.buffer.read()[:3]; assert p[0]>200 and p[1]<70 and p[2]<70, tuple(p)" || fail "cor em $f"
done < <(find "$RUSTCLIPPER_HOME/videos" -name '*.mp4')
[ $n = 2 ] || fail "esperava 2 vídeos, há $n"
echo "TUDO CERTO"
