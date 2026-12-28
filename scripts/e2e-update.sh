#!/usr/bin/env bash
# Atualização real de ponta a ponta, da versão 1.0.0-test.1 para a test.2,
# com um servidor local no lugar do GitHub e uma chave de teste.
# Uso: scripts/e2e-update.sh PASTA FORMATO
#   PASTA    saída de scripts/test-versions.sh
#   FORMATO  appimage, deb, rpm ou arch
# deb, rpm e arch instalam no sistema: use em um contêiner, como root.
set -euo pipefail
made=$(realpath "$1"); format=$2
work=$(mktemp -d)
port=${UPDATE_PORT:-8791}; repo=FreezaMotoqueiro/RustClipper
export RUSTCLIPPER_HOME="$work/home" XDG_RUNTIME_DIR="$work/run" HOME="$work/user"
export RUSTCLIPPER_TEST_UPDATE_SERVER="http://127.0.0.1:$port"
RUSTCLIPPER_TEST_UPDATE_KEY=$(cat "$made/teste.pub"); export RUSTCLIPPER_TEST_UPDATE_KEY
mkdir -p "$XDG_RUNTIME_DIR" "$HOME" "$RUSTCLIPPER_HOME/config" "$work/web" "$work/app"; chmod 700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
pids=()
finish() {
    code=$?
    if [ $code -ne 0 ]; then
        tail -n 30 "$RUSTCLIPPER_HOME"/state/logs/*.log || true
        rc update status || true
    fi
    rc quit 2>/dev/null || true
    for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
    [ "$format" = appimage ] || rm -f /usr/bin/pkexec
    if [ -e /usr/bin/pkexec.original ]; then mv /usr/bin/pkexec.original /usr/bin/pkexec; fi
    [ -n "${E2E_KEEP:-}" ] && echo "arquivos em $work" || rm -rf "$work"
    exit $code
}
trap finish EXIT
step() { echo "== $*"; }
fail() { echo "FALHOU: $*"; exit 1; }
rc() { "$bin" "$@"; }
field() { rc status --json | python3 -c "import json,sys; s=json.load(sys.stdin); u=s['updates']; print($1)"; }
until_state() {
    for _ in $(seq "${2:-200}"); do
        [ "$(field "$1" 2>/dev/null)" = True ] && return 0
        sleep 0.2
    done
    field "u" || true
    fail "estado não alcançado: $1"
}
publish() { cp -r "$made/v$1" "$work/web/v$1"; touch "$work/web/v$1"; }
package() { find "$1" -name "$pattern" | head -1; }
record() {
    rc recording start; until_state "s['recorded_ms'] > 1500"; rc recording stop
    until_state "s['recording']=='Stopped'"
}
sums() { find "$RUSTCLIPPER_HOME/videos" -type f -exec sha256sum {} + | sort; }

install_first() {
    local p; p=$(package "$made/v1.0.0-test.1")
    case $format in
    appimage) bin=$work/app/RustClipper.AppImage; cp "$p" "$bin"; chmod 755 "$bin" ;;
    deb) apt-get install -y --allow-downgrades "$p" >/dev/null ;;
    rpm) dnf install -y "$p" >/dev/null ;;
    arch) pacman -U --noconfirm "$p" >/dev/null ;;
    esac
}
bin=/usr/bin/rustclipper
case $format in
appimage) pattern='*.AppImage'; [ -w /dev/fuse ] && command -v fusermount3 >/dev/null || export APPIMAGE_EXTRACT_AND_RUN=1 ;;
deb) pattern='*.deb' ;;
rpm) pattern='*.rpm' ;;
arch) pattern='*.pkg.tar.zst' ;;
esac
if [ "$format" != appimage ]; then
    [ "$(id -u)" = 0 ] || fail "precisa de root"
    # Não há agente de autenticação aqui: um substituto do pkexec responde o
    # que o teste mandar e mantém o endereço do servidor de teste.
    [ -e /usr/bin/pkexec ] && mv /usr/bin/pkexec /usr/bin/pkexec.original
    printf '#!/bin/sh\n[ "$(cat %s 2>/dev/null)" = nao ] && exit 126\nshift\nexec "$@"\n' "$work/resposta" >/usr/bin/pkexec
    chmod 755 /usr/bin/pkexec
fi

python3 "$(dirname "$0")/update-server.py" "$work/web" "$port" "$repo" 2>"$work/web.log" & pids+=($!)
export DISPLAY=":$((RANDOM % 500 + 100))"
Xvfb "$DISPLAY" -screen 0 1280x720x24 -nolisten tcp -noreset >/dev/null 2>&1 & pids+=($!)
cat >"$RUSTCLIPPER_HOME/config/settings.toml" <<T
schema = 1
first_run_done = true
detect_games = false
[video]
fps = 30
[replay]
seconds = 42
[startup]
replay_on_start = false
[notifications]
enabled = false
[interface]
language = "pt_br"
[updates]
enabled = false
channel = "beta"
T

step "instalar a versão 1 e gravar"
install_first
publish 1.0.0-test.1
rc --version | grep -q 1.0.0-test.1 || fail "versão instalada"
"$bin" daemon >/dev/null 2>&1 &
until_state "s['encoders_ready']" 300
[ "$(field "u['kind']")" = "$format" ] || fail "instalação reconhecida como $(field "u['kind']")"
record
before=$(sums); [ -n "$before" ] || fail "sem gravação"
rc update check; until_state "u['phase']=='UpToDate'"

step "pacote adulterado é recusado"
publish 1.0.0-test.2
new=$(package "$work/web/v1.0.0-test.2"); cp "$new" "$work/original"
printf 'x' | dd of="$new" bs=1 seek=500000 conv=notrunc status=none
rc update check; until_state "u['phase']=='UpdateAvailable' and u['offer']['version']=='1.0.0-test.2'"
rc update download; until_state "u['phase']=='Failed'"
field "u['message']"
step "manifesto adulterado é recusado"
m=$work/web/v1.0.0-test.2/update-manifest.json; cp "$m" "$work/m"; sed -i 's/"schema_version": 1/"schema_version":  1/' "$m"
rc update check; until_state "u['phase']=='Failed'"
cp "$work/m" "$m"; cp "$work/original" "$new"
rc --version | grep -q 1.0.0-test.1 || fail "a versão instalada mudou"

step "a instalação espera a gravação e o replay volta ligado"
rc update check; until_state "u['phase']=='UpdateAvailable'"
rc update download; until_state "u['phase']=='ReadyToInstall'"
rc replay enable
rc recording start; until_state "s['recorded_ms'] > 1000"
rc update install; until_state "u['phase']=='WaitingForRecording'"
sleep 2; [ "$(field "s['recording']")" = Recording ] || fail "interrompeu a gravação"
if [ "$format" != appimage ]; then
    echo nao >"$work/resposta"
    rc recording stop; until_state "u['phase']=='ReadyToInstall' and bool(u['message'])"
    field "u['message']"
    rm "$work/resposta"; rc update install
else
    rc recording stop
fi
until_state "s['version']=='1.0.0-test.2' and u['phase']=='Completed'" 600
until_state "s['replay_enabled'] and s['phase']=='Capturing'"
rc --version | grep -q 1.0.0-test.2 || fail "versão depois da atualização"
grep -q 'seconds = 42' "$RUSTCLIPPER_HOME/config/settings.toml" || fail "configurações perdidas"
sums >"$work/after"
while read -r l; do grep -qF "$l" "$work/after" || fail "gravação alterada: $l"; done <<<"$before"
[ "$(wc -l <"$work/after")" = 2 ] || fail "a gravação em andamento não foi guardada"
python3 - "$RUSTCLIPPER_HOME/data/library.sqlite3" <<'P'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
assert c.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
assert c.execute("SELECT count(*) FROM media").fetchone()[0] == 2
P
record
[ -e "$RUSTCLIPPER_HOME/state/update/transaction.json" ] && fail "transação esquecida"
[ -d "$RUSTCLIPPER_HOME/state/update/download" ] && fail "sobrou o pacote baixado"

step "a mesma versão não é oferecida de novo"
rc update check; until_state "u['phase']=='UpToDate'"

if [ "$format" = appimage ]; then
    step "versão que não abre é desfeita"
    CARGO_MANIFEST_DIR=$work/quebrada/xtask; export CARGO_MANIFEST_DIR
    mkdir -p "$work/quebrada/xtask" "$work/web/v1.0.0-test.3" "$work/dir"
    printf '[workspace.package]\nversion = "1.0.0-test.3"\n' >"$work/quebrada/Cargo.toml"
    printf '#!/bin/sh\nexit 1\n' >"$work/dir/AppRun"; chmod 755 "$work/dir/AppRun"
    printf '[Desktop Entry]\nType=Application\nName=x\nIcon=x\nExec=x\n' >"$work/dir/x.desktop"
    head -c 300000 /dev/urandom >"$work/dir/x.png"
    mksquashfs "$work/dir" "$work/fs" -quiet -no-progress >/dev/null
    offset=$("$bin" --appimage-offset); f=$work/web/v1.0.0-test.3/RustClipper-1.0.0-test.3-linux-x86_64.AppImage
    { head -c "$offset" "$bin"; cat "$work/fs"; } >"$f"
    RUSTCLIPPER_UPDATE_SIGNING_KEY=$(cat "$made/teste.key"); export RUSTCLIPPER_UPDATE_SIGNING_KEY
    "$made/xtask" manifest --dir "${f%/*}" --web "$RUSTCLIPPER_TEST_UPDATE_SERVER" --partial
    "$made/xtask" sign --test-key --dir "${f%/*}"; unset CARGO_MANIFEST_DIR
    good=$(sha256sum <"$bin")
    rc update check; until_state "u['phase']=='UpdateAvailable'"
    rc update install; until_state "u['phase']=='RolledBack' and s['version']=='1.0.0-test.2'" 600
    field "u['message']"
    [ "$(sha256sum <"$bin")" = "$good" ] || fail "o AppImage anterior não foi restaurado"
    until_state "s['replay_enabled']"
    record
fi

step "encerrar não instala nada sem pedido"
rc quit; sleep 1
rc --version | grep -q 1.0.0-test.2 || fail "mudou de versão ao encerrar"
echo "TUDO CERTO ($format)"
