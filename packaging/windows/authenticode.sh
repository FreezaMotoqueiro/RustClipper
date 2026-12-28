#!/usr/bin/env bash
# Assina um executável com Authenticode, a partir do Linux.
# Usa WINDOWS_CERTIFICATE_FILE (.pfx) e WINDOWS_CERTIFICATE_PASSWORD.
set -euo pipefail
export WINDOWS_CERTIFICATE_PASSWORD
osslsigncode sign -pkcs12 "$WINDOWS_CERTIFICATE_FILE" -readpass <(printf %s "$WINDOWS_CERTIFICATE_PASSWORD") \
    -n RustClipper -i https://github.com/FreezaMotoqueiro/RustClipper -h sha256 \
    -ts http://timestamp.digicert.com -in "$1" -out "$1.signed"
mv "$1.signed" "$1"
