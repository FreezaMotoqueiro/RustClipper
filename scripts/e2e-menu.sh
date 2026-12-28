#!/usr/bin/env bash
# Coloca o AppImage no menu de aplicativos e retira, em uma pasta de usuário
# temporária. Precisa de desktop-file-validate.
# Uso: scripts/e2e-menu.sh ARQUIVO.AppImage
set -euo pipefail
image=$(realpath "$1")
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
fail() { echo "FALHOU: $*"; exit 1; }
[ -w /dev/fuse ] && command -v fusermount3 >/dev/null || export APPIMAGE_EXTRACT_AND_RUN=1
export HOME="$work/casa com espaço"; mkdir -p "$HOME"
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_STATE_HOME XDG_CACHE_HOME
id=io.github.freezamotoqueiro.RustClipper
entry=$HOME/.local/share/applications/$id.desktop; program=$HOME/.local/bin/RustClipper.AppImage

echo "== adicionar"
cp "$image" "$work/baixado.AppImage"; chmod 755 "$work/baixado.AppImage"
[ "$("$work/baixado.AppImage" integrate)" = "$program" ] || fail "caminho"
cmp "$image" "$program" || fail "cópia"
desktop-file-validate "$entry"
[ -s "$HOME/.local/share/icons/hicolor/256x256/apps/$id.png" ] || fail "ícone"
echo "== abrir pela entrada do menu, sem o arquivo baixado"
mv "$work/baixado.AppImage" "$work/longe"
command=$(sed -n 's/^Exec=\(".*"\) open$/\1/p' "$entry"); [ -n "$command" ] || fail "comando"
sh -c "$command --version" | grep -F rustclipper || fail "não abriu"
echo "== retirar"
"$program" integrate --remove
[ ! -e "$entry" ] && [ ! -e "$program" ] || fail "sobrou arquivo"
echo "TUDO CERTO"
