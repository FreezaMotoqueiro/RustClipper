#!/usr/bin/env bash
# Gera, a partir do Linux, o executável, o zip portátil e o instalador do Windows.
# Precisa de: rustup target x86_64-pc-windows-gnu, mingw-w64 (com gendef), nsis,
# zip, pkg-config, python3 e pip.
# Uso: packaging/windows/build.sh   (resultado em dist/)
#   PROFILE=quick     compila sem LTO, para testes
#   FEATURES=...      recursos do cargo; a publicação não usa nenhum
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
work=${WORK:-target/windows-package}
rm -rf "${work:?}/stage" "${work:?}/lib"
mkdir -p "$work/lib/pkgconfig" "$work/stage" dist
work=$(realpath "$work"); stage="$work/stage"

echo "== GStreamer"
python3 -m pip download --quiet --no-deps --only-binary=:all: --platform win_amd64 --python-version 3.12 \
    --require-hashes -r packaging/windows/requirements.txt -d "$work/wheels"
python3 packaging/windows/stage.py "$work/wheels" "$stage"

echo "== bibliotecas de importação"
# nome-do-pc  dll
while read -r pc dll; do
    (cd "$work/lib" && gendef - "$stage/$dll.dll" >"$pc.def" 2>/dev/null &&
        x86_64-w64-mingw32-dlltool -d "$pc.def" -D "$dll.dll" -l "lib$pc.dll.a")
    version_pc=1.28.10; [[ $pc == g*-2.0 && $pc != gst* ]] && version_pc=2.80.0
    printf 'Name: %s\nDescription: %s\nVersion: %s\nLibs: -L%s -l%s\n' "$pc" "$pc" "$version_pc" "$work/lib" "$pc" \
        >"$work/lib/pkgconfig/$pc.pc"
done <<'L'
glib-2.0 glib-2.0-0
gobject-2.0 gobject-2.0-0
gio-2.0 gio-2.0-0
gmodule-2.0 gmodule-2.0-0
gstreamer-1.0 gstreamer-1.0-0
gstreamer-base-1.0 gstbase-1.0-0
gstreamer-app-1.0 gstapp-1.0-0
gstreamer-video-1.0 gstvideo-1.0-0
gstreamer-audio-1.0 gstaudio-1.0-0
gstreamer-pbutils-1.0 gstpbutils-1.0-0
L

echo "== executáveis"
profile=${PROFILE:-release}
PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_LIBDIR="$work/lib/pkgconfig" \
    cargo build --profile "$profile" --locked --target x86_64-pc-windows-gnu -p rustclipper-app \
    -p rustclipper-update-helper ${FEATURES:+--features "$FEATURES"}
bin="${CARGO_TARGET_DIR:-target}/x86_64-pc-windows-gnu/$profile"
cp "$bin/rustclipper.exe" "$stage/RustClipper.exe"
cp "$bin/rustclipper-update-helper.exe" "$stage/RustClipperUpdater.exe"
if [ -z "${FEATURES:-}" ] && grep -aq RUSTCLIPPER_TEST_UPDATE "$stage"/RustClipper*.exe; then
    echo "o executável aceita o servidor de testes e não pode ser empacotado" >&2; exit 1
fi
mkdir -p "$stage/licenses"
cp LICENSE "$stage/licenses/RustClipper.txt"
cp docs/dependencias.md "$stage/licenses/dependencias.txt"
cp crates/rustclipper-ui/assets/Inter-LICENSE.txt "$stage/licenses/Inter.txt"

echo "== zip portátil e instalador"
rm -f dist/RustClipper-"$version"-windows-x86_64-{portable.zip,setup.exe}
packaging/windows/package.sh "$stage" dist
ls -lh dist
