#!/usr/bin/env bash
# Teste de ponta a ponta em Linux: processo de captura real, tela real (Xvfb)
# e áudio real (PulseAudio com saída nula). Não precisa de GPU.
# Uso: scripts/e2e.sh [caminho do binário]
set -euo pipefail
bin=$(realpath "${1:-target/debug/rustclipper}")
work=$(mktemp -d)
export RUSTCLIPPER_HOME="$work/home" XDG_RUNTIME_DIR="$work/run" HOME="$work/user"
mkdir -p "$XDG_RUNTIME_DIR" "$HOME" "$RUSTCLIPPER_HOME/config"
chmod 700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY
pids=()
finish() {
    code=$?
    if [ $code -ne 0 ]; then
        echo "--- log da captura"; tail -n 40 "$RUSTCLIPPER_HOME/state/logs/captura.log" || true
        [ -n "${E2E_KEEP:-}" ] && echo "arquivos em $work"
    fi
    for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
    wait 2>/dev/null || true
    [ -n "${E2E_KEEP:-}" ] || rm -rf "$work"
    exit $code
}
trap finish EXIT
step() { echo "== $*"; }
fail() { echo "FALHOU: $*"; exit 1; }
rc() { "$bin" "$@"; }
field() { rc status --json | python3 -c "import json,sys; s=json.load(sys.stdin); print($1)"; }
# Espera até uma expressão sobre o estado (variável s) ser verdadeira.
until_state() {
    for _ in $(seq "${2:-100}"); do
        [ "$(field "$1" 2>/dev/null)" = True ] && return 0
        sleep 0.2
    done
    rc status --json || true
    fail "estado não alcançado: $1"
}
# check ARQUIVO MIN MAX: decodifica tudo e confere duração, largura e áudio.
check() {
    [ -s "$1" ] || fail "arquivo ausente: $1"
    ffmpeg -v error -xerror -i "$1" -f null - || fail "$1 não decodifica"
    ffprobe -v error -show_entries format=duration:stream=codec_type,width,height -of json "$1" |
        python3 -c "
import json,sys
j=json.load(sys.stdin); d=float(j['format']['duration']); t=[s['codec_type'] for s in j['streams']]
print(f'   {d:.2f} s', t, [(s['width'],s['height']) for s in j['streams'] if 'width' in s])
assert $2 <= d <= $3, f'duração {d}'
assert 'audio' in t, 'sem áudio'" || fail "$1"
    level=$(ffmpeg -hide_banner -i "$1" -vn -af volumedetect -f null - 2>&1 | sed -n 's/.*max_volume: \(.*\) dB/\1/p')
    python3 -c "assert $level > -40, 'áudio mudo: $level dB'" || fail "$1 está mudo"
}

# image ARQUIVO LxA: tamanho exato e nenhum pixel transparente.
image() {
    [ "$(ffprobe -v error -show_entries stream=width,height -of csv=s=x:p=0 "$1")" = "$2" ] || fail "tamanho de $1"
    ffmpeg -v error -i "$1" -f rawvideo -pix_fmt rgba - |
        python3 -c "import sys; assert set(sys.stdin.buffer.read()[3::4]) == {255}" || fail "$1 tem transparência"
}
images() { find "$RUSTCLIPPER_HOME/videos" -name '*.png' | wc -l; }
# Seleção de área com o teclado e o mouse de verdade, sobre a tela congelada.
region() {
    rc screenshot --region >"$work/area.txt" 2>&1 & region=$!
    for _ in $(seq 100); do win=$(xdotool search --onlyvisible --name '^RustClipper' 2>/dev/null | tail -1) || true; [ -n "$win" ] && break; sleep 0.1; done
    [ -n "$win" ] || fail "a seleção não abriu: $(cat "$work/area.txt")"
    sleep 1
}
drag() {
    xdotool mousemove "$1" "$2" mousedown 1; sleep 0.1
    xdotool mousemove $((($1 + $3) / 2)) $((($2 + $4) / 2)); sleep 0.1
    xdotool mousemove "$3" "$4"; sleep 0.1; xdotool mouseup 1; sleep 0.2
}

display=":$((RANDOM % 500 + 100))"
Xvfb "$display" -screen 0 1280x720x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!)
export DISPLAY=$display
start_audio() {
    pulseaudio --daemonize=no --exit-idle-time=-1 -n \
        -L "module-null-sink sink_name=saida rate=48000" -L module-native-protocol-unix >/dev/null 2>&1 & pulse=$!
    pids+=("$pulse")
    for _ in $(seq 50); do pactl set-default-source saida.monitor 2>/dev/null && break; sleep 0.1; done
    ffmpeg -v error -re -f lavfi -i "sine=frequency=440:sample_rate=48000,volume=4" -f pulse -ac 2 tom >/dev/null 2>&1 & pids+=($!)
}
start_audio
for _ in $(seq 50); do xdpyinfo >/dev/null 2>&1 && break; sleep 0.1; done
ffplay -v error -f lavfi -i "testsrc2=size=1280x720:rate=60" -noborder >/dev/null 2>&1 & pids+=($!)

step "configuração inicial é exigida"
rc replay enable 2>/dev/null && fail "ligou o replay sem autorização"
cat > "$RUSTCLIPPER_HOME/config/settings.toml" <<T
schema = 1
first_run_done = true
detect_games = false
[video]
fps = 30
[screenshot]
cursor = true
[replay]
seconds = 15
[startup]
replay_on_start = false
[notifications]
enabled = false
[interface]
language = "pt_br"
T

"$bin" daemon & daemon=$!; pids+=("$daemon")
until_state "s['encoders_ready']"
rc daemon 2>/dev/null && fail "segunda instância foi aceita"
rc encoders | sed 's/^/   /'
rc monitors | sed 's/^/   /'

step "captura de tela com o replay e a gravação desligados"
f=$(rc screenshot); image "$f" 1280x720
f=$(rc screenshot --fullscreen); image "$f" 1280x720
f=$(rc screenshot --monitor 1); image "$f" 1280x720
rc screenshot --monitor 7 2>/dev/null && fail "capturou um monitor que não existe"
[ "$(field "s['phase']")" = Idle ] || fail "a captura ficou aberta depois da imagem"
n=$(images); shots=(); for _ in $(seq 10); do rc screenshot >/dev/null & shots+=($!); done; wait "${shots[@]}"
[ "$(images)" = $((n + 10)) ] || fail "capturas seguidas perderam ou sobrescreveram arquivos"

step "captura de área: seleção, ajuste, confirmação e cancelamento"
n=$(images); region; drag 300 200 700 400
xdotool key Right; xdotool key shift+Down; xdotool key Return
wait $region || fail "$(cat "$work/area.txt")"
image "$(head -1 "$work/area.txt")" 400x200
region; drag 300 200 700 400; xdotool key Escape; wait $region || fail "cancelar não é erro"
[ "$(images)" = $((n + 1)) ] || fail "o cancelamento deixou arquivo"

step "replay com histórico parcial"
rc replay enable
until_state "s['replay_available_ms'] > 4000"
f=$(rc replay save); check "$f" 3.5 9
step "gravação e replay ao mesmo tempo, com atalho global"
xdotool key ctrl+shift+r
until_state "s['recording']=='Recording'"
until_state "s['recorded_ms'] > 3000"
f=$(rc replay save --seconds 5); check "$f" 4.9 6.6
step "pausa"
rc recording pause; until_state "s['recording']=='Paused'"
sleep 1; before=$(field "s['recorded_ms']"); sleep 1.5
[ "$(field "s['recorded_ms']")" -le $((before + 50)) ] || fail "gravou durante a pausa"
rc recording resume; sleep 2
rc recording stop; until_state "s['recording']=='Stopped'"
rec=$(find "$RUSTCLIPPER_HOME/videos" -path '*Recordings*' -name '*.mp4')
check "$rec" 4.5 9
[ "$(field "s['replay_enabled'] and s['phase']=='Capturing'")" = True ] || fail "o replay parou junto com a gravação"

step "captura de tela"
lost=$(field "s['outputs'][0]['lost']")
for a in "" --fullscreen "--monitor 1"; do
    # shellcheck disable=SC2086
    f=$(rc screenshot $a); image "$f" 1280x720
done
[ "$(field "s['outputs'][0]['lost']")" = "$lost" ] || fail "a imagem custou quadros à gravação"
[ "$(grep -c 'captura em andamento' "$RUSTCLIPPER_HOME/state/logs/captura.log")" -ge 3 ] || fail "não usou a captura aberta"

step "queda do servidor de áudio não interrompe a captura"
kill $pulse; sleep 2
n=$(field "s['outputs'][0]['encoded']"); sleep 1.5
[ "$(field "s['outputs'][0]['encoded']")" -gt "$n" ] || fail "vídeo parou"
[ "$(field "s['phase']=='Capturing'")" = True ] || fail "captura caiu"

step "queda do processo durante a gravação e recuperação"
rc recording start; until_state "s['recorded_ms'] > 3000"
kill -9 $daemon; wait $daemon 2>/dev/null || true
find "$RUSTCLIPPER_HOME/videos" -name '*.rcpart.mkv' | grep -q . || fail "sem arquivo parcial"
"$bin" daemon & daemon=$!; pids+=("$daemon")
until_state "s['interrupted']==1"
python3 - "$RUSTCLIPPER_HOME/state/rustclipper.sock" <<'P'
import json, socket, struct, sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1])
def call(c):
    b = json.dumps(c).encode(); s.sendall(struct.pack("<II", len(b), 0) + b)
    n, m = struct.unpack("<II", s.recv(8, socket.MSG_WAITALL))
    r = json.loads(s.recv(n, socket.MSG_WAITALL)); s.recv(m, socket.MSG_WAITALL) if m else None
    return r
i = call("Interrupted")["Interrupted"][0]["id"]
assert call({"Recover": i}) == "Ok"
P
until_state "s['media_revision']==1 and s['interrupted']==0"
find "$RUSTCLIPPER_HOME/videos" -name '*.rcpart*' | grep -q . && fail "sobrou arquivo parcial"
for f in "$RUSTCLIPPER_HOME"/videos/RustClipper/*/Recordings/*.mp4; do
    ffmpeg -v error -xerror -i "$f" -f null - || fail "$f"
done
[ "$(find "$RUSTCLIPPER_HOME/videos" -path '*Recordings*' -name '*.mp4' | wc -l)" = 2 ] || fail "gravação não recuperada"

step "início sem servidor de áudio e reconexão automática"
rc replay enable; until_state "s['replay_available_ms'] > 1000 and len(s['audio_errors'])==1"
start_audio; until_state "not s['audio_errors'] and s['audio_levels'].get('system',-100) > -40"
sleep 3; f=$(rc replay save --seconds 2); check "$f" 1.9 4
rc replay disable

step "encerramento finaliza a gravação em andamento"
rc recording start; until_state "s['recorded_ms'] > 1500"
rc quit; wait $daemon
[ "$(find "$RUSTCLIPPER_HOME/videos" -path '*Recordings*' -name '*.mp4' -size +1k | wc -l)" = 3 ] || fail "gravação perdida ao sair"
[ -z "$(ls -A "$RUSTCLIPPER_HOME/cache/replay" 2>/dev/null)" ] || fail "cache de replay não foi limpo"
echo "TUDO CERTO"
