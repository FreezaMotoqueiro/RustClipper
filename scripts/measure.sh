#!/usr/bin/env bash
# Mede CPU e memória do processo de captura em X11 virtual a 1920x1080 e 60 fps.
# Uso: scripts/measure.sh [binário] [segundos com replay ativo]
set -euo pipefail
bin=$(realpath "${1:-target/release/rustclipper}"); secs=${2:-30}
work=$(mktemp -d)
export RUSTCLIPPER_HOME="$work/home" XDG_RUNTIME_DIR="$work/run" HOME="$work/user"
mkdir -p "$XDG_RUNTIME_DIR" "$HOME" "$RUSTCLIPPER_HOME/config"; chmod 700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
pids=()
finish() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done; wait 2>/dev/null || true; rm -rf "$work"; }
trap finish EXIT
export DISPLAY=":$((RANDOM % 500 + 100))"
Xvfb "$DISPLAY" -screen 0 1920x1080x24 -nolisten tcp -noreset >/dev/null 2>&1 & pids+=($!)
for _ in $(seq 50); do xdpyinfo >/dev/null 2>&1 && break; sleep 0.1; done
ffplay -v error -f lavfi -i testsrc2=s=1920x1080:r=60 -noborder -left 0 -top 0 >/dev/null 2>&1 & pids+=($!)
cat >"$RUSTCLIPPER_HOME/config/settings.toml" <<T
schema = 1
first_run_done = true
detect_games = false
[audio.system]
enabled = false
[replay]
seconds = 15
[startup]
replay_on_start = false
[notifications]
enabled = false
T
"$bin" daemon >/dev/null 2>&1 & d=$!; pids+=("$d")
sleep 4
ticks() { awk '{print $14 + $15}' "/proc/$d/stat"; }
memory() { awk '/^(Rss|Pss|Private_Clean|Private_Dirty):/ {v[$1] += $2} END {printf "RSS %d MiB, PSS %d MiB, privada %d MiB", v["Rss:"]/1024, v["Pss:"]/1024, (v["Private_Clean:"]+v["Private_Dirty:"])/1024}' "/proc/$d/smaps_rollup"; }
sample() {
    local a b; a=$(ticks); sleep "$2"; b=$(ticks)
    awk -v n="$1" -v t=$((b - a)) -v s="$2" -v hz="$(getconf CLK_TCK)" 'BEGIN {printf "%s: %.2f%% de um núcleo; ", n, 100 * t / hz / s}'
    memory; echo ", descritores $(ls "/proc/$d/fd" | wc -l)"
}
echo "$(nproc) núcleos, $(sed -n 's/^model name.*: //p' /proc/cpuinfo | head -1)"
sample ocioso 15
"$bin" replay enable; sleep 20
sample "replay, primeira metade" $((secs / 2))
sample "replay, segunda metade" $((secs / 2))
"$bin" status --json | grep -E '"(encoder|path|fps|frames|lost|dropped|latency|bytes|ram|disk)[a-z_]*"' || true
"$bin" quit; wait "$d" || true
