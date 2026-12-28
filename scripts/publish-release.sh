#!/usr/bin/env bash
# Publica no GitHub uma pasta já assinada, com GH_TOKEN e GITHUB_REPOSITORY.
#   publish-release.sh state TAG COMMIT         em que ponto está a publicação
#   publish-release.sh adopt TAG COMMIT PASTA   antes do manifesto: aproveita os
#                                               pacotes que uma tentativa interrompida já publicou
#   publish-release.sh publish TAG COMMIT PASTA envia, confere e publica
# Estados: new (sem página), draft (rascunho deste commit), incomplete (página
# pública sem todos os arquivos) e complete (nada a fazer).
# Pode ser repetido depois de uma falha. Um arquivo já público nunca é trocado.
set -euo pipefail
action=$1; tag=$2; commit=$3
[ $# -lt 4 ] || dir=$(realpath "$4")
cd "$(dirname "$0")/.."
repo=$GITHUB_REPOSITORY; version=${tag#v}
uploads=${UPLOADS_URL:-https://uploads.github.com}
work=$(mktemp -d); trap 'rm -rf "${work:?}"' EXIT
fail() { echo "::error::$*" >&2; exit 1; }
newer="Publique uma versão nova pelo botão Nova versão (docs/RELEASE.md)."
[ "$(cargo xtask version)" = "$version" ] || fail "$tag não é a versão deste código"
last=update-manifest.json.sig # enviado por último: sem ele, a publicação não terminou

cargo xtask assets >"$work/assets-list"
grep -v '^opcional ' "$work/assets-list" >"$work/wanted"
sed 's/^opcional //' "$work/assets-list" >"$work/allowed"

find_release() {
    local page=1
    : >"$work/releases"
    while gh api "repos/$repo/releases?per_page=100&page=$page" >"$work/page" || fail "o GitHub não respondeu"
        [ "$(jq length "$work/page")" -gt 0 ]; do
        jq -c '.[]' "$work/page" >>"$work/releases"; page=$((page + 1))
    done
    # A mesma versão com e sem `v` é a mesma publicação.
    jq -r --arg v "$version" --arg t "$tag" \
        'select((.tag_name | ltrimstr("v")) == $v and .tag_name != $t) | .tag_name' "$work/releases" >"$work/twins"
    [ ! -s "$work/twins" ] || fail "a versão $version já existe na tag $(head -1 "$work/twins"). $newer"
    mine=$(jq -c --arg t "$tag" 'select(.tag_name == $t)' "$work/releases")
    state=new; id=
    [ -n "$mine" ] || return 0
    [ "$(wc -l <<<"$mine")" = 1 ] || fail "há mais de uma página de $tag; apague os rascunhos que sobram"
    id=$(jq .id <<<"$mine")
    if [ "$(jq .draft <<<"$mine")" = true ]; then
        [ "$(jq -r .target_commitish <<<"$mine")" = "$commit" ] ||
            fail "o rascunho de $tag é de outro commit ou foi criado à mão; apague-o antes"
        state=draft
        return
    fi
    # Um envio que não terminou aparece com outro estado e não conta.
    jq -r '.assets[] | select((.state // "uploaded") == "uploaded") | .name' <<<"$mine" | sort >"$work/have"
    extra=$(sort "$work/allowed" | comm -13 - "$work/have" | paste -sd' ')
    missing=$(sort "$work/wanted" | comm -23 - "$work/have" | paste -sd' ')
    [ -z "$extra" ] || fail "$tag já foi publicada com arquivos que não são deste processo: $extra. $newer"
    if [ -z "$missing" ]; then state=complete; return; fi
    [ "$(jq '.immutable // false' <<<"$mine")" = false ] || fail "$tag está incompleta e é imutável. $newer"
    if grep -qxF "$last" "$work/have"; then fail "$tag perdeu arquivos depois de publicada: $missing. $newer"; fi
    # Só continua o que este processo mesmo enviou.
    people=$(jq -r '.assets[] | select((.uploader.login // "") != "github-actions[bot]") | .name' <<<"$mine" | paste -sd' ')
    [ -z "$people" ] || fail "arquivos anexados à mão em $tag: $people. $newer"
    state=incomplete
}

download() { # LISTA_JSON PASTA [NOMES]
    local asset name
    while read -r asset name; do
        if [ -n "${3:-}" ] && ! grep -qxF "$name" "$3"; then continue; fi
        gh api "repos/$repo/releases/assets/$asset" -H 'Accept: application/octet-stream' >"$2/$name"
    done < <(jq -r '.[] | select((.state // "uploaded") == "uploaded") | "\(.id) \(.name)"' <<<"$1")
}

send() { # ARQUIVO
    local name try leftover
    name=$(basename "$1")
    for try in 1 2 3; do
        if gh api -X POST "$uploads/repos/$repo/releases/$id/assets?name=$name" \
            -H 'Content-Type: application/octet-stream' --input "$1" --jq '"\(.name) \(.size)"'; then return 0; fi
        # Uma falha no meio do envio deixa um pedaço, que impede repetir.
        leftover=$(gh api "repos/$repo/releases/$id/assets?per_page=100" |
            jq -r --arg n "$name" '.[] | select(.name == $n and (.state // "uploaded") != "uploaded") | .id')
        [ -z "$leftover" ] || gh api -X DELETE "repos/$repo/releases/assets/$leftover"
        sleep $((try * ${RETRY_WAIT:-5}))
    done
    fail "$name não foi enviado"
}

if [ "$action" = state ]; then
    find_release
    if [ "$state" = complete ]; then
        mkdir "$work/received"; download "$(jq -c .assets <<<"$mine")" "$work/received"
        cargo xtask verify --dir "$work/received" --tag "$tag" >&2
    fi
    echo "$state"
    exit
fi

if [ "$action" = adopt ]; then
    find_release
    if [ "$state" = incomplete ]; then
        # Os nomes fixos são refeitos a partir dos originais pelo manifesto.
        (cd "$dir" && ls) >"$work/packages"
        sed -n 's/^opcional //p' "$work/assets-list" >>"$work/packages"
        download "$(jq -c .assets <<<"$mine")" "$dir" "$work/packages"
    fi
    exit
fi
[ "$action" = publish ] || fail "ação desconhecida: $action"

echo "== conferência local"
cargo xtask verify --dir "$dir" --tag "$tag"

echo "== página da versão"
find_release
echo "situação: $state"
manual=
case $state in
complete) echo "$tag já está completa; nada a fazer"; exit ;;
draft) for asset in $(jq '.assets[].id' <<<"$mine"); do gh api -X DELETE "repos/$repo/releases/assets/$asset"; done ;;
new)
    id=$(gh api -X POST "repos/$repo/releases" -f tag_name="$tag" -f target_commitish="$commit" \
        -f name="RustClipper $version" -F draft=true --jq .id) ;;
incomplete)
    for asset in $(jq '.assets[] | select((.state // "uploaded") != "uploaded") | .id' <<<"$mine"); do
        gh api -X DELETE "repos/$repo/releases/assets/$asset"
    done
    mkdir "$work/public"; download "$(jq -c .assets <<<"$mine")" "$work/public"
    for f in "$work/public"/*; do
        [ -e "$f" ] || continue
        # Uma assinatura refeita tem outros bytes; vale a que já está pública.
        case $f in *.json.sig | */SHA256SUMS.sig) cp "$f" "$dir/" ;; esac
        cmp -s "$f" "$dir/$(basename "$f")" || fail "$(basename "$f") já está público com outro conteúdo. $newer"
    done
    cargo xtask verify --dir "$dir" --tag "$tag"
    manual=$(jq -r '.body // ""' <<<"$mine") ;;
esac

echo "== envio"
# Pacotes, cópias com nome fixo e, por último, o que o atualizador procura.
awk '/^(SHA256SUMS|update-manifest)/ { next } { sub(/^opcional /, ""); print }' "$work/assets-list" >"$work/order"
printf '%s\n' SHA256SUMS SHA256SUMS.sig update-manifest.json "$last" >>"$work/order"
while read -r name; do
    if [ ! -e "$dir/$name" ] || [ -e "$work/public/$name" ]; then continue; fi
    send "$dir/$name"
done <"$work/order"

echo "== conferência do que foi recebido"
gh api "repos/$repo/releases/$id/assets?per_page=100" >"$work/assets"
jq -r '.[] | "\(.name) \(.size)"' "$work/assets" | sort >"$work/remote"
(cd "$dir" && stat -c '%n %s' -- * | sort) >"$work/local"
diff "$work/local" "$work/remote" || fail "nomes ou tamanhos diferentes no GitHub"
mkdir "$work/received"; download "$(cat "$work/assets")" "$work/received"
cargo xtask verify --dir "$work/received" --tag "$tag"

echo "== notas"
gh api -X POST "repos/$repo/releases/generate-notes" -f tag_name="$tag" -f target_commitish="$commit" --jq .body >"$work/generated"
signed=(); [ "${WINDOWS_SIGNED:-false}" != true ] || signed=(--windows-signed)
cargo xtask notes --generated "$work/generated" --tag "$tag" --assets "$work/remote" "${signed[@]}" >"$work/notes"
# O que o mantenedor escreveu na página continua nela.
if [ -n "$manual" ]; then printf '\n---\n\n%s\n' "$manual" >>"$work/notes"; fi

echo "== publicação"
prerelease=false; latest=false
if [[ $version == *-* ]] || [ "$(jq '.prerelease // false' <<<"${mine:-null}")" = true ]; then
    prerelease=true
else
    # Uma correção de uma linha antiga não passa a ser a mais nova.
    newest=$({ jq -r 'select((.draft or .prerelease) | not) | .tag_name | ltrimstr("v")' "$work/releases" |
        grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' || true; echo "$version"; } | sort -V | tail -1)
    [ "$newest" = "$version" ] && latest=true
fi
jq -n --rawfile body "$work/notes" --argjson pre $prerelease --arg latest $latest \
    '{body: $body, prerelease: $pre, make_latest: $latest, draft: false}' >"$work/patch"
gh api -X PATCH "repos/$repo/releases/$id" --input "$work/patch" --jq .html_url
[ "$(gh api "repos/$repo/releases/$id" --jq '"\(.draft) \(.assets | length)"')" = "false $(wc -l <"$work/local")" ] ||
    fail "o GitHub não confirmou a publicação"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    { echo "### $tag publicada"; sed -n '/^| /p' "$work/notes"; } >>"$GITHUB_STEP_SUMMARY"
fi
