#!/usr/bin/env bash
# Gera duas versões de teste assinadas com uma chave descartável, para
# scripts/e2e-update.sh. Nada daqui serve para publicar: os executáveis são
# compilados com o recurso `test-server`.
# Uso: scripts/test-versions.sh SAÍDA FORMATO...
#   FORMATO: appimage, deb, rpm, arch ou windows
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD; out=$(realpath -m "$1"); shift
port=${UPDATE_PORT:-8791}
export PROFILE=quick FEATURES=test-server
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/target}
mkdir -p "$out"
cargo build --quiet --locked -p xtask
cp "$CARGO_TARGET_DIR/debug/xtask" "$out/xtask"
if [ ! -e "$out/teste.key" ]; then
    "$out/xtask" keys generate --test --output "$out/teste.key" >"$out/teste.pub"
fi
RUSTCLIPPER_UPDATE_SIGNING_KEY=$(cat "$out/teste.key"); export RUSTCLIPPER_UPDATE_SIGNING_KEY
# Sempre na mesma pasta, para a segunda versão aproveitar a compilação.
tree=$out/fonte
for v in 1.0.0-test.1 1.0.0-test.2; do
    rm -rf "$tree"; mkdir -p "$tree"
    git ls-files -z --cached --others --exclude-standard | tar --null -T - -cf - | tar -xf - -C "$tree"
    CARGO_MANIFEST_DIR=$tree/xtask "$out/xtask" set-version $v
    export RUSTCLIPPER_COMMIT=teste
    for f in "$@"; do
        case $f in
        windows) "$tree/packaging/windows/build.sh" ;;
        arch)
            chown -R "${BUILDER:-$(id -un)}" "$tree"
            (cd "$tree/packaging/arch" && if [ -n "${BUILDER:-}" ]; then
                su "$BUILDER" -c "env PROFILE=$PROFILE FEATURES=$FEATURES RUSTCLIPPER_COMMIT=teste makepkg -d --nocheck --noconfirm"
             else makepkg -d --nocheck --noconfirm; fi)
            mkdir -p "$tree/dist"; cp "$tree"/packaging/arch/*.pkg.tar.zst "$tree/dist/"
            ;;
        *) "$tree/packaging/linux/build.sh" "$f" ;;
        esac
    done
    CARGO_MANIFEST_DIR=$tree/xtask "$out/xtask" manifest --dir "$tree/dist" --web "http://127.0.0.1:$port" --partial
    CARGO_MANIFEST_DIR=$tree/xtask "$out/xtask" sign --test-key --dir "$tree/dist"
    rm -rf "${out:?}/v$v"; mv "$tree/dist" "$out/v$v"
done
rm -rf "$tree"
ls -l "$out"/v*
