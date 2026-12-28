#!/usr/bin/env bash
# Fontes de captura em X11 com três monitores lógicos: separados, combinados,
# região e janela, comparando as cores do vídeo com o que estava na tela.
# Uso: scripts/e2e-sources.sh [caminho do binário]
set -euo pipefail
bin=$(realpath "${1:-target/debug/rustclipper}")
work=$(mktemp -d)
export RUSTCLIPPER_HOME="$work/home" XDG_RUNTIME_DIR="$work/run" HOME="$work/user"
mkdir -p "$XDG_RUNTIME_DIR" "$HOME" "$RUSTCLIPPER_HOME/config"; chmod 700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY
pids=()
finish() {
    code=$?
    [ $code -eq 0 ] || tail -n 25 "$RUSTCLIPPER_HOME/state/logs/captura.log" || true
    for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
    wait 2>/dev/null || true
    rm -rf "$work"
    exit $code
}
trap finish EXIT
fail() { echo "FALHOU: $*"; exit 1; }
export DISPLAY=":$((RANDOM % 500 + 100))"
Xvfb "$DISPLAY" -screen 0 1600x1000x24 -nolisten tcp -noreset >/dev/null 2>&1 & pids+=($!)
for _ in $(seq 50); do xdpyinfo >/dev/null 2>&1 && break; sleep 0.1; done
openbox >/dev/null 2>&1 & pids+=($!)
xrandr --setmonitor A 800/210x600/160+0+0 screen
xrandr --setmonitor B 800/210x600/160+800+0 none
xrandr --setmonitor C 1600/420x400/110+0+600 none
fill() { ffplay -v error -f lavfi -i "color=$1:s=$2x$3:r=30" -noborder -left "$4" -top "$5" -window_title "$6" >/dev/null 2>&1 & pids+=($!); }
fill red 800 600 0 0 vermelho; fill lime 800 600 800 0 verde; fill blue 1600 400 0 600 azul
sleep 1.5
"$bin" monitors >/dev/null 2>&1 || true

# config MODO [linhas extras da seção capture]
config() {
    cat > "$RUSTCLIPPER_HOME/config/settings.toml" <<T
schema = 1
first_run_done = true
detect_games = false
[capture]
mode = "$1"
cursor = false
${2:-}
[video]
fps = 30
[audio.system]
enabled = false
[startup]
replay_on_start = false
[notifications]
enabled = false
T
}
run() {
    "$bin" daemon >/dev/null 2>&1 & d=$!; pids+=("$d")
    for _ in $(seq 60); do "$bin" status --json 2>/dev/null | grep -q '"encoders_ready": true' && break; sleep 0.1; done
    "$bin" recording start; sleep 3.5; "$bin" quit; wait $d
}
# color ARQUIVO X Y esperado(r|g|b)
color() {
    ffmpeg -nostdin -v error -ss 1 -i "$1" -frames:v 1 -vf "crop=2:2:$2:$3" -f rawvideo -pix_fmt rgb24 - | python3 -c "
import sys; p=sys.stdin.buffer.read()[:3]; w='rgb'.index('$4'); assert p[w]>200 and all(v<70 for i,v in enumerate(p) if i!=w), tuple(p)" || fail "cor em $1 ($2,$3)"
}
# point IMAGEM X Y cor
point() { ffmpeg -nostdin -v error -i "$1" -vf "crop=2:2:$2:$3" -f rawvideo -pix_fmt rgb24 - | python3 -c "
import sys; p=sys.stdin.buffer.read()[:3]; w='rgb'.index('$4'); assert p[w]>200 and all(v<70 for i,v in enumerate(p) if i!=w), tuple(p)" || fail "cor em $1 ($2,$3)"; }
seconds() { ffprobe -v error -show_entries format=duration -of csv=p=0 "$1"; }
size() { ffprobe -v error -show_entries stream=width,height -select_streams v -of csv=p=0 "$1"; }
files() { find "$RUSTCLIPPER_HOME/videos" -name '*.mp4' | sort; }
reset() { rm -rf "$RUSTCLIPPER_HOME/videos"; }

echo "== monitor"
config monitor 'monitors = ["B"]'; run
f=$(files); [ "$(size "$f")" = 800,600 ] || fail "tamanho $(size "$f")"; color "$f" 400 300 g; reset
echo "== monitores separados"
config separate_monitors 'monitors = ["A", "B", "C"]'; run
[ "$(files | wc -l)" = 3 ] || fail "esperava 3 arquivos: $(files)"
sizes=""; while read -r f; do sizes+="$(size "$f") "; seconds "$f"; done < <(files)
[ "$sizes" = "800,600 800,600 1600,400 " ] || fail "tamanhos $sizes"
mapfile -t v < <(files); color "${v[0]}" 400 300 r; color "${v[1]}" 400 300 g; color "${v[2]}" 800 200 b; reset
echo "== monitores combinados em posições escolhidas"
config combined_monitors $'monitors = ["A", "B"]\nlayout = { A = [800, 0], B = [0, 0] }'; run
f=$(files); [ "$(size "$f")" = 1600,600 ] || fail "tamanho $(size "$f")"; color "$f" 400 300 g; color "$f" 1200 300 r; seconds "$f"; reset
echo "== região"
config region $'monitors = ["A"]\nregion = { x = 100, y = 50, width = 400, height = 300 }'; run
f=$(files); [ "$(size "$f")" = 400,300 ] || fail "tamanho $(size "$f")"; color "$f" 200 150 r; reset
echo "== janela"
id=$(xwininfo -name verde | sed -n 's/.*Window id: \(0x[0-9a-f]*\).*/\1/p')
config window "window = $((id))"; run
f=$(files); [ "$(size "$f")" = 800,600 ] || fail "tamanho $(size "$f")"; color "$f" 400 300 g; reset
echo "== captura de tela por monitor e de uma área que passa por dois"
config monitor 'monitors = ["A"]'
"$bin" daemon >/dev/null 2>&1 & d=$!; pids+=("$d")
for _ in $(seq 60); do "$bin" status --json 2>/dev/null | grep -q '"encoders_ready": true' && break; sleep 0.1; done
f=$("$bin" screenshot); [ "$(size "$f")" = 800,600 ] || fail "$(size "$f")"; point "$f" 400 300 r
f=$("$bin" screenshot --monitor 2); [ "$(size "$f")" = 800,600 ] || fail "$(size "$f")"; point "$f" 400 300 g
f=$("$bin" screenshot --monitor C); [ "$(size "$f")" = 1600,400 ] || fail "$(size "$f")"; point "$f" 800 200 b
"$bin" screenshot --region >"$work/area.txt" 2>&1 & region=$!
for _ in $(seq 100); do xdotool search --onlyvisible --name '^RustClipper' >/dev/null 2>&1 && break; sleep 0.1; done
sleep 1
xdotool mousemove 700 500 mousedown 1; sleep 0.1; xdotool mousemove 800 600; sleep 0.1
xdotool mousemove 1000 700; sleep 0.1; xdotool mouseup 1; sleep 0.2; xdotool key Return
wait $region || fail "$(cat "$work/area.txt")"
f=$(head -1 "$work/area.txt"); [ "$(size "$f")" = 300,200 ] || fail "área $(size "$f")"
point "$f" 20 20 r; point "$f" 200 20 g; point "$f" 150 150 b
"$bin" quit; wait $d; reset
echo "== monitor ausente não é trocado por outro"
config monitor 'monitors = ["X"]'; run
[ -z "$(files)" ] || fail "gravou outro monitor"
echo "TUDO CERTO"
