#!/usr/bin/env bash
# Testa a montagem do instalador e as assinaturas opcionais (Authenticode e GPG)
# com executáveis mínimos e chaves descartáveis. Não usa a rede.
# Precisa de mingw-w64, nsis, zip, unzip, osslsigncode, openssl e gnupg.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
fail() { echo "FALHOU: $*"; exit 1; }
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
setup=RustClipper-$version-windows-x86_64-setup.exe
zip=RustClipper-$version-windows-x86_64-portable.zip
export WINDOWS_TIMESTAMP_URL=''

echo "== pacotes"
mkdir -p "$work/stage/gstreamer-1.0" "$work/stage/licenses"
echo 'int main(void) { return 0; }' >"$work/a.c"
for f in RustClipper RustClipperUpdater; do x86_64-w64-mingw32-gcc "$work/a.c" -o "$work/stage/$f.exe"; done
echo x >"$work/stage/gstreamer-1.0/gstx.dll"; echo x >"$work/stage/x.dll"; echo x >"$work/stage/licenses/x.txt"
packaging/windows/package.sh "$work/stage" "$work/base"
unzip -p "$work/base/$zip" RustClipper/distribution.json | grep -q '"portable"' || fail "marca do portátil"

pfx() { # NOME DIAS USO SENHA
    openssl req -x509 -newkey rsa:2048 -nodes -keyout "$work/$1.key" -out "$work/$1.crt" -days "$2" \
        -subj "/CN=RustClipper TESTE" -addext "extendedKeyUsage=$3" 2>/dev/null
    openssl pkcs12 -export -inkey "$work/$1.key" -in "$work/$1.crt" -passout "pass:$4" | base64 -w0 >"$work/$1.b64"
}
sign() { WINDOWS_CERTIFICATE_BASE64=$(cat "$work/$1.b64") WINDOWS_CERTIFICATE_PASSWORD=$2 packaging/windows/sign-release.sh "$3" >"$work/log" 2>&1; }
refused() { # TRECHO COMANDO...
    if "${@:2}" >>"$work/log" 2>&1; then fail "devia recusar: $1"; fi
    grep -qF "$1" "$work/log" || { cat "$work/log"; fail "outro motivo"; }
}
pfx bom 30 codeSigning segredo-do-teste
pfx web 30 serverAuth segredo-do-teste

echo "== sem certificado"
cp -r "$work/base" "$work/a"
GITHUB_ENV=$work/env packaging/windows/sign-release.sh "$work/a"
grep -qx WINDOWS_SIGNED=false "$work/env" || fail "resultado"
cmp "$work/base/$setup" "$work/a/$setup" || fail "alterou o instalador"
: >"$work/log"; refused 'falta WINDOWS_CERTIFICATE_BASE64' env WINDOWS_SIGNING_MODE=required packaging/windows/sign-release.sh "$work/a"
echo "== certificado que não serve"
refused 'confira o arquivo e a senha' sign bom errada --check
refused 'não serve para assinar' sign web segredo-do-teste --check
grep -q segredo-do-teste "$work/log" && fail "a senha apareceu"
echo "== com certificado"
GITHUB_ENV=$work/env sign bom segredo-do-teste "$work/a" || { cat "$work/log"; fail "assinatura"; }
tail -1 "$work/env" | grep -qx WINDOWS_SIGNED=true || fail "resultado"
[ "$(grep -c '^assinado: ' "$work/log")" = 4 ] || { cat "$work/log"; fail "faltou assinar um arquivo"; }
unzip -q "$work/a/$zip" -d "$work/zip"
for f in "$work/a/$setup" "$work/zip/RustClipper/RustClipper.exe" "$work/zip/RustClipper/RustClipperUpdater.exe"; do
    osslsigncode verify -CAfile "$work/bom.crt" -in "$f" >/dev/null || fail "$f"
done
printf X | dd of="$work/a/$setup" bs=1 seek=100000 conv=notrunc status=none
if osslsigncode verify -CAfile "$work/bom.crt" -in "$work/a/$setup" >/dev/null 2>&1; then fail "aceitou um instalador alterado"; fi

echo "== GPG"
echo pacote >"$work/a/rustclipper-1-x86_64.pkg.tar.zst"
packaging/arch/sign.sh "$work/a"
[ ! -e "$work/a/rustclipper-1-x86_64.pkg.tar.zst.sig" ] || fail "assinou sem chave"
mkdir -m700 "$work/gpg"
gpg() { command gpg --homedir "$work/gpg" --batch --quiet --pinentry-mode loopback --passphrase senha "$@"; }
gpg --quick-generate-key "RustClipper TESTE" ed25519 sign 1d
RUSTCLIPPER_GPG_KEY=$(gpg --armor --export-secret-keys) RUSTCLIPPER_GPG_PASSWORD=senha packaging/arch/sign.sh "$work/a"
gpg --verify "$work/a/rustclipper-1-x86_64.pkg.tar.zst.sig" "$work/a/rustclipper-1-x86_64.pkg.tar.zst" || fail "assinatura GPG"
gpgconf --homedir "$work/gpg" --kill gpg-agent
echo "TUDO CERTO"
