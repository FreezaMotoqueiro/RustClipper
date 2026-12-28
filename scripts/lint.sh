#!/usr/bin/env bash
# Conferências que não compilam o programa: scripts, workflows, dependências
# e arquivos de empacotamento. Baixa as ferramentas em versões fixas.
# Precisa de: cargo, curl, python3 com yaml, shellcheck, desktop-file-utils e appstream.
set -euo pipefail
cd "$(dirname "$0")/.."
tools=${XDG_CACHE_HOME:-$HOME/.cache}/rustclipper-build/tools; mkdir -p "$tools"
tool() { # NOME ENDEREÇO SHA256
    if ! echo "$3  $tools/$1.tar.gz" | sha256sum -c --status 2>/dev/null; then
        curl -fsSL --retry 3 -o "$tools/$1.tar.gz" "https://github.com/$2"
        echo "$3  $tools/$1.tar.gz" | sha256sum -c --quiet
    fi
    tar -xzf "$tools/$1.tar.gz" -C "$tools" --no-anchored --no-same-owner --transform 's|.*/||' "$1"
}
tool actionlint rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz \
    8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8
tool cargo-deny EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz \
    f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c
tool cargo-machete bnjbvr/cargo-machete/releases/download/v0.10.1/cargo-machete-v0.10.1-x86_64-unknown-linux-musl.tar.gz \
    785d381985140ffa172246d82089adeb7f2eb9c774d961c48f77a4494023afb5

echo "== scripts"
shellcheck -S warning scripts/*.sh packaging/*/*.sh
python3 - scripts/*.py packaging/windows/*.py <<'P'
import ast, sys
for f in sys.argv[1:]:
    ast.parse(open(f).read(), f)
P
echo "== workflows"
"$tools/actionlint"
python3 - <<'P'
import glob, re, yaml
for f in glob.glob(".github/**/*.yml", recursive=True) + glob.glob("packaging/flatpak/*.yml"):
    yaml.safe_load(open(f))
for f in glob.glob(".github/workflows/*.yml"):
    for line in open(f):
        m = re.search(r"uses:\s*(?:&\w+\s+)?(\S+)", line)
        if m and not m[1].startswith(("./", "*")) and not re.search(r"@[0-9a-f]{40}$", m[1]):
            raise SystemExit(f"{f}: {m[1]} não está fixada por SHA")
P
echo "== chaves privadas"
# Mostra só o nome do arquivo, nunca o conteúdo.
private=$(git ls-files --cached --others --exclude-standard | grep -iE '\.(pfx|p12)$|\.(private|secret|minisign)\.key$|\.private\.pem$|(^|/)rustclipper\.key$' || true)
private+=$(git grep -lIE --untracked 'BEGIN ([A-Z]+ )*PRIVATE KEY|encrypted secret key|^RWRTY0Iy' -- ':!scripts/lint.sh' || true)
if [ -n "$private" ]; then echo "chave privada no repositório: $private" >&2; exit 1; fi
if grep -vE '^(#.*|RW[A-Za-z0-9+/]{54}|)$' crates/rustclipper-updater/keys/release.pub >/dev/null; then
    echo "release.pub tem uma linha que não é uma chave pública" >&2; exit 1
fi
if grep -i teste crates/rustclipper-updater/keys/release.pub >/dev/null; then echo "release.pub tem uma chave de teste" >&2; exit 1; fi
echo "== integração com o sistema"
desktop-file-validate packaging/linux/*.desktop
appstreamcli validate --no-net packaging/linux/*.metainfo.xml
python3 -c '
import sys, xml.dom.minidom
xml.dom.minidom.parse(sys.argv[1])' packaging/linux/*.policy
echo "== versões"
cargo xtask check-versions
echo "== dependências"
"$tools/cargo-machete" --skip-target-dir
"$tools/cargo-deny" --all-features check
echo "TUDO CERTO"
