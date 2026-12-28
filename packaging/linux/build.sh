#!/usr/bin/env bash
# Compila e gera os pacotes de Linux em dist/.
# Os pacotes usam a glibc da máquina que compila (Ubuntu 24.04: glibc 2.39).
# Uso: packaging/linux/build.sh [deb] [rpm] [tar] [appimage]   (padrão: todos)
#   PROFILE=quick     compila sem LTO, para testes
#   FEATURES=...      recursos do cargo; a publicação não usa nenhum
set -euo pipefail
cd "$(dirname "$0")/../.."
formats=${*:-deb rpm tar appimage}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# O til ordena uma versão de testes antes da final.
native=${version/-/\~}
profile=${PROFILE:-release}
cargo build --profile "$profile" --locked -p rustclipper-app -p rustclipper-update-helper ${FEATURES:+--features "$FEATURES"}
bin=${CARGO_TARGET_DIR:-target}/$profile
if [ -z "${FEATURES:-}" ] && grep -aq RUSTCLIPPER_TEST_UPDATE "$bin/rustclipper" "$bin/rustclipper-update-helper"; then
    echo "o executável aceita o servidor de testes e não pode ser empacotado" >&2; exit 1
fi
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p dist

deb() {
    packaging/linux/install.sh "$bin" "$work/deb" deb
    mkdir -p "$work/debian" "$work/deb/DEBIAN"
    printf 'Source: rustclipper\nPackage: rustclipper\nArchitecture: amd64\n' >"$work/debian/control"
    local libs
    libs=$(cd "$work" && dpkg-shlibdeps -O -e"$work/deb/usr/bin/rustclipper" -e"$work/deb/usr/lib/rustclipper/rustclipper-update-helper" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
    [ -n "$libs" ] || { echo "dpkg-shlibdeps não encontrou as dependências" >&2; exit 1; }
    install -Dm644 LICENSE "$work/deb/usr/share/doc/rustclipper/copyright"
    cat >"$work/deb/DEBIAN/control" <<C
Package: rustclipper
Version: $native
Architecture: amd64
Maintainer: FreezaMotoqueiro <FreezaMotoqueiro@users.noreply.github.com>
Section: video
Priority: optional
Installed-Size: $(du -sk "$work/deb/usr" | cut -f1)
Depends: $libs, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, gstreamer1.0-plugins-bad, gstreamer1.0-pipewire, gstreamer1.0-pulseaudio, libegl1, libxkbcommon0
Recommends: gstreamer1.0-plugins-ugly, gstreamer1.0-libav, xdg-desktop-portal, pipewire, mesa-va-drivers, pkexec
Homepage: https://github.com/FreezaMotoqueiro/RustClipper
Description: Screen recorder with instant replay
 Records the screen, games and separate audio tracks, and keeps the last
 moments in memory so they can be saved after they happen.
C
    dpkg-deb --root-owner-group --build "$work/deb" "dist/rustclipper_${version}_amd64.deb"
}

rpm() {
    packaging/linux/install.sh "$bin" "$work/rpm-root" rpm
    rpmbuild -bb --quiet --define "_topdir $work/rpm" --define "ver $native" --define "staged $work/rpm-root" \
        --define "_build_id_links none" packaging/linux/rustclipper.spec
    cp "$work"/rpm/RPMS/x86_64/*.rpm "dist/rustclipper-$version-1.x86_64.rpm"
}

tar() {
    local name=RustClipper-$version-linux-x86_64
    packaging/linux/install.sh "$bin" "$work/$name" tarball /
    command tar -C "$work" --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"
}

appimage() { packaging/appimage/build.sh "$bin" "dist/RustClipper-$version-linux-x86_64.AppImage"; }

for f in $formats; do
    echo "== $f"
    "$f"
done
ls -lh dist
