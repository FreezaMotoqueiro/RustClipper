#!/usr/bin/env bash
# Assina com Authenticode os pacotes do Windows já testados pelo CI: abre o zip
# portátil, assina os executáveis e monta de novo o zip e o instalador.
#   sign-release.sh PASTA     assina
#   sign-release.sh --check   só confere o certificado
# WINDOWS_CERTIFICATE_BASE64    arquivo .pfx em base64; sem ele, nada é assinado
# WINDOWS_CERTIFICATE_PASSWORD
# WINDOWS_SIGNING_MODE          optional (padrão) ou required, que recusa publicar sem assinatura
set -euo pipefail
fail() { echo "::error::$*" >&2; exit 1; }
target=$1; [ "$target" = --check ] || target=$(realpath "$1")
cd "$(dirname "$0")/../.."
mode=${WINDOWS_SIGNING_MODE:-optional}
case $mode in optional | required) ;; *) fail "WINDOWS_SIGNING_MODE deve ser optional ou required" ;; esac
result() { [ -z "${GITHUB_ENV:-}" ] || echo "WINDOWS_SIGNED=$1" >>"$GITHUB_ENV"; }
if [ -z "${WINDOWS_CERTIFICATE_BASE64:-}" ]; then
    [ "$mode" = optional ] || fail "WINDOWS_SIGNING_MODE exige assinatura, mas falta WINDOWS_CERTIFICATE_BASE64"
    echo "sem certificado do Windows: os executáveis saem sem assinatura digital"
    result false
    exit
fi
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
umask 077
export WINDOWS_CERTIFICATE_PASSWORD=${WINDOWS_CERTIFICATE_PASSWORD:-}
export WINDOWS_CERTIFICATE_FILE=$work/certificate.pfx WINDOWS_CERTIFICATE_CHAIN=$work/chain.pem
base64 -d <<<"$WINDOWS_CERTIFICATE_BASE64" >"$WINDOWS_CERTIFICATE_FILE" 2>/dev/null || fail "WINDOWS_CERTIFICATE_BASE64 não é base64"
unset WINDOWS_CERTIFICATE_BASE64
# Um .pfx exportado por um Windows antigo usa algoritmos que o OpenSSL separa.
read_pfx() {
    openssl pkcs12 -in "$WINDOWS_CERTIFICATE_FILE" -passin env:WINDOWS_CERTIFICATE_PASSWORD -nokeys "$@" 2>/dev/null ||
        openssl pkcs12 -legacy -in "$WINDOWS_CERTIFICATE_FILE" -passin env:WINDOWS_CERTIFICATE_PASSWORD -nokeys "$@" 2>/dev/null
}
read_pfx -clcerts >"$work/own.pem" || fail "o certificado do Windows não abriu; confira o arquivo e a senha"
read_pfx >"$WINDOWS_CERTIFICATE_CHAIN"
openssl x509 -in "$work/own.pem" -noout -checkend 0 >/dev/null || fail "o certificado do Windows venceu"
openssl x509 -in "$work/own.pem" -noout -ext extendedKeyUsage 2>/dev/null | grep -q 'Code Signing' ||
    fail "o certificado não serve para assinar programas"
if [ "$(openssl x509 -in "$work/own.pem" -noout -subject_hash)" = "$(openssl x509 -in "$work/own.pem" -noout -issuer_hash)" ]; then
    echo "::warning::certificado autoassinado: o Windows não o reconhece e o aviso do SmartScreen continua"
fi
if [ "$target" = --check ]; then echo "certificado do Windows conferido"; exit; fi

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
unzip -q "$target/RustClipper-$version-windows-x86_64-portable.zip" -d "$work/zip"
stage=$work/zip/RustClipper
rm "$stage/README.txt" "$stage/distribution.json"
for f in "$stage"/RustClipper*.exe; do packaging/windows/authenticode.sh "$f"; done
SIGN=packaging/windows/authenticode.sh packaging/windows/package.sh "$stage" "$work/out"
mv "$work/out"/* "$target/"
result true
