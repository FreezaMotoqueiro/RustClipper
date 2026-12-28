#!/usr/bin/env bash
# Gera o zip portátil e o instalador em DESTINO, a partir da pasta com os
# executáveis e as bibliotecas. Não compila: a publicação usa isto de novo
# depois de assinar. Precisa de nsis, zip e python3.
# Uso: packaging/windows/package.sh PASTA DESTINO
#   SIGN=script    assina também o desinstalador e o instalador
set -euo pipefail
stage=$(realpath "$1"); mkdir -p "$2"; out=$(realpath "$2")
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
zip="$out/RustClipper-$version-windows-x86_64-portable.zip"
setup="$out/RustClipper-$version-windows-x86_64-setup.exe"
if [ -e "$zip" ] || [ -e "$setup" ]; then echo "já existem pacotes em $out" >&2; exit 1; fi

# Diz ao atualizador como a cópia foi instalada e quais itens são do programa.
marker() { # FORMATO PASTA [OUTRO_ITEM]
    (cd "$2" && find . -mindepth 1 -maxdepth 1 -printf '%f\n' | sort |
        python3 -c 'import json, sys; print(json.dumps({"schema": 1, "format": sys.argv[1], "version": sys.argv[2],
            "files": sys.stdin.read().split("\n")[:-1] + sys.argv[3:]}))' "$1" "$version" distribution.json "${@:3}" >"$work/marker")
    mv "$work/marker" "$2/distribution.json"
}

mkdir "$work/portable"
cp -r "$stage" "$work/portable/RustClipper"; cp -r "$stage" "$work/installer"
sed "s/VERSION/$version/" packaging/windows/README-portable.txt | sed 's/$/\r/' >"$work/portable/RustClipper/README.txt"
marker portable "$work/portable/RustClipper"
(cd "$work/portable" && zip -qr - RustClipper) >"$zip"

marker installer "$work/installer" Uninstall.exe
# O desinstalador apaga exatamente estes arquivos.
{
    echo '!macro RemoveFiles'
    (cd "$work/installer" && find . -type f -printf '%P\n' | sort) | sed 's|/|\\|g; s|.*|    Delete "$INSTDIR\\&"|'
    (cd "$work/installer" && find . -mindepth 1 -depth -type d -printf '%P\n') | sed 's|/|\\|g; s|.*|    RMDir "$INSTDIR\\&"|'
    echo '!macroend'
} >"$work/files.nsh"
sign=(); [ -z "${SIGN:-}" ] || sign=("-DSIGN=$(realpath "$SIGN")")
makensis -V2 -WX -DVERSION="$version" -DFILE_VERSION="${version%%-*}.0" -DSTAGE="$work/installer" -DOUT="$setup" \
    -DFILES="$work/files.nsh" -DICON="$PWD/packaging/icons/rustclipper.ico" -DIMAGES="$PWD/packaging/windows/images" \
    "${sign[@]}" packaging/windows/installer.nsi
if [ -n "${SIGN:-}" ]; then "$SIGN" "$setup"; fi
