#!/usr/bin/env bash
# Testa scripts/publish-release.sh com um GitHub simulado, uma chave
# descartável e pacotes falsos, em uma cópia do repositório.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
fail() { echo "FALHOU: $*"; exit 1; }
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
mkdir "$work/repo" "$work/bin"
git ls-files -z --cached --others --exclude-standard | tar --null -T - -cf - | tar -xf - -C "$work/repo"
cp scripts/fake-gh.py "$work/bin/gh"; chmod +x "$work/bin/gh"
export PATH="$work/bin:$PATH" GITHUB_REPOSITORY=dono/repositorio
cd "$work/repo"
cargo xtask keys generate --test --output "$work/chave" >crates/rustclipper-updater/keys/release.pub
RUSTCLIPPER_UPDATE_SIGNING_KEY=$(cat "$work/chave"); export RUSTCLIPPER_UPDATE_SIGNING_KEY
cargo xtask set-version 1.2.3
printf '# H\n\n## Não lançado\n\n## 1.2.3 (2027-01-01)\n\n- mudança real\n' >CHANGELOG.md
cargo xtask keys check
d=$work/release; mkdir "$d"
for f in RustClipper-1.2.3-windows-x86_64-setup.exe RustClipper-1.2.3-windows-x86_64-portable.zip \
    RustClipper-1.2.3-linux-x86_64.AppImage RustClipper-1.2.3-linux-x86_64.tar.gz rustclipper-1.2.3-1-x86_64.pkg.tar.zst \
    rustclipper_1.2.3_amd64.deb rustclipper-1.2.3-1.x86_64.rpm; do
    head -c 150000 /dev/urandom >"$d/$f"
done
cargo xtask manifest --dir "$d"; cargo xtask sign --dir "$d"
use() { export FAKE_GH="$work/$1"; mkdir "$FAKE_GH"; }
state() { jq -r "$1" "$FAKE_GH/state.json"; }
publish() { scripts/publish-release.sh v1.2.3 "${1:-aaa}" "$d" >"$work/log" 2>&1; }

echo "== publicação completa"
use a; publish || { cat "$work/log"; fail "publicação"; }
[ "$(state '.releases[0] | "\(.draft) \(.prerelease) \(.make_latest) \(.assets | length)"')" = "false false true 11" ] || fail "$(state .)"
state '.releases[0].body' | grep -q 'mudança real' || fail "notas"
echo "== versão publicada não é alterada"
publish && fail "alterou uma versão publicada"
grep -cE 'DELETE|PATCH' "$FAKE_GH/calls" | grep -qx 1 || fail "chamadas a mais"
echo "== envio interrompido e retomado"
use b; FAKE_GH_FAIL=SHA256SUMS publish && fail "ignorou a falha"
[ "$(state '.releases[0].draft')" = true ] || fail "publicou incompleto"
publish outro && fail "aproveitou o rascunho de outro commit"
publish || { cat "$work/log"; fail "retomada"; }
[ "$(state '.releases | length') $(state '.releases[0].assets | length')" = "1 11" ] || fail "rascunho duplicado"
echo "== arquivo corrompido no envio"
use c; FAKE_GH_CORRUPT=rustclipper_1.2.3_amd64.deb publish && fail "publicou arquivo corrompido"
[ "$(state '.releases[0].draft')" = true ] || fail "publicou"
echo "== correção de uma linha antiga não vira a mais nova"
use d; echo '{"next":1,"releases":[{"id":1,"tag_name":"v2.0.0","draft":false,"prerelease":false,"assets":[]}]}' >"$FAKE_GH/state.json"
publish || { cat "$work/log"; fail "publicação antiga"; }
[ "$(state '.releases[1].make_latest')" = false ] || fail "latest"
echo "== arquivo faltando"
use e; rm "$d"/*.rpm; publish && fail "publicou sem o .rpm"
[ ! -e "$FAKE_GH/calls" ] || fail "falou com o GitHub antes de conferir"
echo "TUDO CERTO"
