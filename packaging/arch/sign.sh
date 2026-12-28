#!/usr/bin/env bash
# Assina com GPG o pacote do Arch de uma pasta. Opcional: sem
# RUSTCLIPPER_GPG_KEY (chave privada em texto) não faz nada.
# Uso: packaging/arch/sign.sh PASTA   (senha em RUSTCLIPPER_GPG_PASSWORD)
set -euo pipefail
if [ -z "${RUSTCLIPPER_GPG_KEY:-}" ]; then echo "sem chave GPG: o pacote do Arch sai sem assinatura GPG"; exit; fi
GNUPGHOME=$(mktemp -d); export GNUPGHOME
trap 'gpgconf --kill gpg-agent; rm -rf "${GNUPGHOME:?}"' EXIT
gpg --batch --quiet --import <<<"$RUSTCLIPPER_GPG_KEY"
unset RUSTCLIPPER_GPG_KEY
for f in "$1"/*.pkg.tar.zst; do
    gpg --batch --quiet --yes --pinentry-mode loopback --passphrase-fd 0 --detach-sign --output "$f.sig" "$f" \
        <<<"${RUSTCLIPPER_GPG_PASSWORD:-}"
    gpg --batch --quiet --verify "$f.sig" "$f"
    echo "assinado: $(basename "$f")"
done
