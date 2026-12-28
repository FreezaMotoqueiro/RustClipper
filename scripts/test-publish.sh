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
cargo xtask keys check --test-key
echo "== chave de teste não assina uma versão oficial"
if cargo xtask keys check 2>/dev/null; then fail "aceitou uma chave de teste"; fi
if RUSTCLIPPER_UPDATE_SIGNING_KEY='' cargo xtask keys check --test-key 2>/dev/null; then fail "aceitou um secret vazio"; fi

export SOURCE_DATE_EPOCH=1800000000 RETRY_WAIT=0
packages() { # PASTA NOVA
    mkdir "$1"
    for f in RustClipper-1.2.3-windows-x86_64-setup.exe RustClipper-1.2.3-windows-x86_64-portable.zip \
        RustClipper-1.2.3-linux-x86_64.AppImage RustClipper-1.2.3-linux-x86_64.tar.gz \
        rustclipper-1.2.3-1-x86_64.pkg.tar.zst rustclipper_1.2.3_amd64.deb rustclipper-1.2.3-1.x86_64.rpm; do
        head -c 150000 /dev/urandom >"$1/$f"
    done
}
prepare() { cargo xtask manifest --dir "$d" --tag "${1:-v1.2.3}" && cargo xtask sign --test-key --dir "$d"; }
d=$work/release; packages "$d"; prepare
use() { export FAKE_GH="$work/$1"; mkdir "$FAKE_GH"; }
state() { jq -r "$1" "$FAKE_GH/state.json"; }
publish() { scripts/publish-release.sh publish "${2:-v1.2.3}" "${1:-aaa}" "$d" >"$work/log" 2>&1; }
ok() { publish "$@" || { cat "$work/log"; fail "$*"; }; }
refused() { # TRECHO [TAG]
    if publish aaa "${2:-v1.2.3}"; then fail "devia recusar"; fi
    grep -qF "$1" "$work/log" || { cat "$work/log"; fail "outro motivo"; }
}
is() { # ESTADO [TAG]
    [ "$(scripts/publish-release.sh state "${2:-v1.2.3}" aaa 2>"$work/log" || echo erro)" = "$1" ] || { cat "$work/log"; fail "estado $1"; }
}
page() { # DIFERENÇAS
    jq -cn "{next: 100, releases: [{id: 1, tag_name: \"v1.2.3\", target_commitish: \"main\", draft: false, prerelease: false, assets: []} + $1]}" >"$FAKE_GH/state.json"
}

echo "== publicação completa"
use a; is new; ok
[ "$(state '.releases[0] | "\(.draft) \(.prerelease) \(.make_latest) \(.assets | length)"')" = "false false true 17" ] || fail "$(state .)"
state '.releases[0].body' >"$work/body"
grep -q 'mudança real' "$work/body" || fail "notas"
grep -q 'download/v1.2.3/RustClipper-1.2.3-windows-x86_64-setup.exe' "$work/body" || fail "link"
[ "$(state '.releases[0].assets[-1].name')" = update-manifest.json.sig ] || fail "ordem de envio"
echo "== versão completa não é alterada nem compilada de novo"
is complete; ok
grep -cE 'DELETE|PATCH' "$FAKE_GH/calls" | grep -qx 1 || fail "chamadas a mais"
echo "== arquivo público alterado"
i=$(state '.releases[0].assets[0].id'); cp "$FAKE_GH/$i" "$work/original"
printf X >>"$FAKE_GH/$i"; is erro; cp "$work/original" "$FAKE_GH/$i"
echo "== arquivo público apagado"
jq 'del(.releases[0].assets[0])' "$FAKE_GH/state.json" >"$work/s"; cp "$work/s" "$FAKE_GH/state.json"
refused 'perdeu arquivos'
echo "== falha passageira no envio"
use t; FAKE_GH_FAIL_ONCE=SHA256SUMS ok; is complete
echo "== envio interrompido e retomado"
use b; if FAKE_GH_FAIL=SHA256SUMS publish; then fail "ignorou a falha"; fi
[ "$(state '.releases[0].draft')" = true ] || fail "publicou incompleto"
is draft
if publish outro; then fail "aproveitou o rascunho de outro commit"; fi
ok
[ "$(state '.releases | length') $(state '.releases[0].assets | length')" = "1 17" ] || fail "rascunho duplicado"
echo "== arquivo corrompido no envio"
use c; if FAKE_GH_CORRUPT=rustclipper_1.2.3_amd64.deb publish; then fail "publicou arquivo corrompido"; fi
[ "$(state '.releases[0].draft')" = true ] || fail "publicou"
echo "== correção de uma linha antiga não vira a mais nova"
use d; page '{tag_name: "2.0.0"}'; ok
[ "$(state '.releases[1].make_latest')" = false ] || fail "latest"

echo "== página publicada à mão sem instaladores"
use m; page '{body: "texto do mantenedor"}'; is incomplete; ok; is complete
[ "$(state '.releases[0] | "\(.id) \(.make_latest) \(.assets | length)"')" = "1 true 17" ] || fail "$(state .)"
state '.releases[0].body' | grep -q 'texto do mantenedor' || fail "perdeu o texto da página"
echo "== página pública que não pode ser completada"
use i; page '{immutable: true}'; is erro; refused imutável
use h; page '{assets: [{id: 5, name: "RustClipper-Setup.exe", uploader: {login: "alguem"}}]}'; refused 'à mão'
use x; page '{assets: [{id: 5, name: "outro.exe"}]}'; refused 'não são deste processo'
echo "== publicação à mão interrompida, com pacotes compilados de novo"
use n; page '{}'
if FAKE_GH_FAIL=update-manifest.json publish; then fail "ignorou a falha"; fi
state '.releases[0].assets[] | select(.state == "uploaded") | "\(.id) \(.name)"' >"$work/before"; is incomplete
d=$work/release2; packages "$d"
scripts/publish-release.sh adopt v1.2.3 aaa "$d"; prepare
ok; is complete
[ "$(state '.releases[0].assets | length')" = 17 ] || fail "quantidade"
state '.releases[0].assets[] | "\(.id) \(.name)"' >"$work/after"
[ "$(grep -cxFf "$work/before" "$work/after")" = "$(wc -l <"$work/before")" ] || fail "trocou um arquivo público"
echo "== tag sem v, e a mesma versão com e sem v"
use sem-v; page '{tag_name: "1.2.3"}'; is incomplete 1.2.3
refused 'já existe na tag 1.2.3'
d=$work/release3; packages "$d"; prepare 1.2.3; ok aaa 1.2.3
state '.releases[0].body' | grep -q 'download/1.2.3/' || fail "links da tag sem v"
echo "== assinatura GPG do pacote do Arch"
d=$work/release4; packages "$d"; echo assinatura >"$d/rustclipper-1.2.3-1-x86_64.pkg.tar.zst.sig"; prepare
use g; ok; is complete
[ "$(state '.releases[0].assets | length')" = 18 ] || fail "assinatura GPG"
echo "== arquivo faltando"
use e; mv "$d/rustclipper-1.2.3-1.x86_64.rpm" "$work/"; if publish; then fail "publicou sem o .rpm"; fi
[ ! -e "$FAKE_GH/calls" ] || fail "falou com o GitHub antes de conferir"
echo "TUDO CERTO"
