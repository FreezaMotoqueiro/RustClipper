#!/usr/bin/env bash
# Instala o programa já compilado em um prefixo.
# Uso: packaging/linux/install.sh BINÁRIO DESTINO [/usr]
set -euo pipefail
here=$(dirname "$(realpath "$0")"); root=$here/../..
bin=$1; dest=$2${3:-/usr}; id=io.github.freezamotoqueiro.RustClipper
install -Dm755 "$bin" "$dest/bin/rustclipper"
install -Dm644 "$here/$id.desktop" -t "$dest/share/applications"
install -Dm644 "$here/$id.metainfo.xml" -t "$dest/share/metainfo"
install -Dm644 "$root/LICENSE" "$dest/share/licenses/rustclipper/LICENSE"
install -Dm644 "$root/docs/dependencias.md" -t "$dest/share/doc/rustclipper"
for size in 16 24 32 48 64 128 256; do
    install -Dm644 "$root/packaging/icons/$size.png" "$dest/share/icons/hicolor/${size}x$size/apps/$id.png"
done
