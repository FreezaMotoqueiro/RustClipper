#!/usr/bin/env bash
# Instala o programa já compilado em um prefixo.
# Uso: packaging/linux/install.sh PASTA_DOS_BINÁRIOS DESTINO FORMATO [/usr]
# FORMATO: arch, aur, deb, rpm, appimage, tarball ou flatpak.
set -euo pipefail
here=$(dirname "$(realpath "$0")"); root=$here/../..
bin=$1; dest=$2${4:-/usr}; format=$3; id=io.github.freezamotoqueiro.RustClipper
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)
install -Dm755 "$bin/rustclipper" "$dest/bin/rustclipper"
install -Dm644 "$here/$id.desktop" -t "$dest/share/applications"
install -Dm644 "$here/$id.metainfo.xml" -t "$dest/share/metainfo"
install -Dm644 "$root/LICENSE" "$dest/share/licenses/rustclipper/LICENSE"
install -Dm644 "$root/docs/dependencias.md" -t "$dest/share/doc/rustclipper"
for size in 16 24 32 48 64 128 256; do
    install -Dm644 "$root/packaging/icons/$size.png" "$dest/share/icons/hicolor/${size}x$size/apps/$id.png"
done
# Diz ao atualizador como esta cópia foi instalada.
install -d "$dest/share/rustclipper"
printf '{"schema":1,"format":"%s","version":"%s"}\n' "$format" "$version" >"$dest/share/rustclipper/distribution.json"
chmod 644 "$dest/share/rustclipper/distribution.json"
case $format in
arch | deb | rpm)
    install -Dm755 "$bin/rustclipper-update-helper" -t "$dest/lib/rustclipper"
    install -Dm644 "$here/$id.policy" -t "$dest/share/polkit-1/actions"
    ;;
appimage) install -Dm755 "$bin/rustclipper-update-helper" -t "$dest/lib/rustclipper" ;;
esac
