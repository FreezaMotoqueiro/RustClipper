#!/usr/bin/env bash
# Assina um executável com Authenticode, a partir do Linux, e confere.
# Usa WINDOWS_CERTIFICATE_FILE (.pfx), WINDOWS_CERTIFICATE_PASSWORD e
# WINDOWS_CERTIFICATE_CHAIN (certificados em PEM), definidos por sign-release.sh.
set -euo pipefail
stamps=("${WINDOWS_TIMESTAMP_URL-http://timestamp.digicert.com}" http://timestamp.sectigo.com)
for url in "${stamps[@]}"; do
    # Sem carimbo de tempo, a assinatura deixaria de valer com o certificado.
    when=(-ts "$url"); [ -n "$url" ] || when=()
    if osslsigncode sign -pkcs12 "$WINDOWS_CERTIFICATE_FILE" -readpass <(printf %s "$WINDOWS_CERTIFICATE_PASSWORD") \
        -n RustClipper -i https://github.com/FreezaMotoqueiro/RustClipper -h sha256 "${when[@]}" \
        -in "$1" -out "$1.signed" >"$1.log" 2>&1; then break; fi
    rm -f "$1.signed"
done
if [ ! -e "$1.signed" ]; then cat "$1.log" >&2; echo "::error::$(basename "$1") não foi assinado" >&2; exit 1; fi
if ! osslsigncode verify -CAfile "$WINDOWS_CERTIFICATE_CHAIN" -in "$1.signed" >"$1.log" 2>&1; then
    cat "$1.log" >&2; echo "::error::assinatura inválida em $(basename "$1")" >&2; exit 1
fi
rm "$1.log"
mv "$1.signed" "$1"
echo "assinado: $(basename "$1")"
