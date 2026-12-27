#!/usr/bin/env bash
# Compila e gera .deb, .rpm (se houver rpmbuild) e .tar.gz em dist/.
# Os pacotes usam a glibc da máquina que compila: gere cada um na versão mais
# antiga da distribuição que se quer atender.
# Uso: packaging/linux/build.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo build --release --locked -p rustclipper-app
bin=${CARGO_TARGET_DIR:-target}/release/rustclipper
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p dist

packaging/linux/install.sh "$bin" "$work/deb"
mkdir -p "$work/debian" "$work/deb/DEBIAN"
printf 'Source: rustclipper\nPackage: rustclipper\nArchitecture: amd64\n' >"$work/debian/control"
libs=$(cd "$work" && dpkg-shlibdeps -O -e"$work/deb/usr/bin/rustclipper" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
install -Dm644 LICENSE "$work/deb/usr/share/doc/rustclipper/copyright"
cat >"$work/deb/DEBIAN/control" <<C
Package: rustclipper
Version: $version
Architecture: amd64
Maintainer: FreezaMotoqueiro <FreezaMotoqueiro@users.noreply.github.com>
Section: video
Priority: optional
Installed-Size: $(du -sk "$work/deb/usr" | cut -f1)
Depends: $libs, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, gstreamer1.0-plugins-bad, gstreamer1.0-pipewire, gstreamer1.0-pulseaudio, libegl1, libxkbcommon0
Recommends: gstreamer1.0-plugins-ugly, gstreamer1.0-libav, xdg-desktop-portal, pipewire, mesa-va-drivers
Homepage: https://github.com/FreezaMotoqueiro/RustiClipper
Description: Screen recorder with instant replay
 Records the screen, games and separate audio tracks, and keeps the last
 moments in memory so they can be saved after they happen.
C
dpkg-deb --root-owner-group --build "$work/deb" "dist/rustclipper_${version}_amd64.deb"

if command -v rpmbuild >/dev/null; then
    packaging/linux/install.sh "$bin" "$work/rpm-root"
    rpmbuild -bb --quiet --define "_topdir $work/rpm" --define "ver $version" --define "staged $work/rpm-root" \
        --define "_build_id_links none" packaging/linux/rustclipper.spec
    cp "$work"/rpm/RPMS/x86_64/*.rpm dist/
fi

name=rustclipper-$version-linux-x86_64
packaging/linux/install.sh "$bin" "$work/$name" /
tar -C "$work" --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"
ls -lh dist
