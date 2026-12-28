#!/usr/bin/env bash
# Publica no GitHub uma pasta já assinada: rascunho, envio, conferência do que
# o GitHub recebeu e só então a publicação. Pode ser repetido depois de uma
# falha: continua o rascunho do mesmo commit e nunca altera o que já foi publicado.
# Uso: scripts/publish-release.sh TAG COMMIT PASTA   (com GH_TOKEN e GITHUB_REPOSITORY)
set -euo pipefail
tag=$1; commit=$2; dir=$(realpath "$3")
cd "$(dirname "$0")/.."
repo=$GITHUB_REPOSITORY; version=${tag#v}
uploads=${UPLOADS_URL:-https://uploads.github.com}
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
fail() { echo "::error::$*" >&2; exit 1; }
[ "$(cargo xtask version)" = "$version" ] || fail "$tag não é a versão deste código"

echo "== conferência local"
cargo xtask verify --dir "$dir"

echo "== rascunho"
page=1; : >"$work/releases"
while gh api "repos/$repo/releases?per_page=100&page=$page" >"$work/page" && [ "$(jq length "$work/page")" -gt 0 ]; do
    jq -c '.[]' "$work/page" >>"$work/releases"; page=$((page + 1))
done
mine=$(jq -c --arg t "$tag" 'select(.tag_name == $t)' "$work/releases")
if [ -n "$mine" ]; then
    [ "$(wc -l <<<"$mine")" = 1 ] || fail "há mais de um rascunho de $tag; apague os que sobram"
    [ "$(jq .draft <<<"$mine")" = true ] || fail "$tag já foi publicada e não pode ser alterada"
    [ "$(jq -r .target_commitish <<<"$mine")" = "$commit" ] || fail "o rascunho de $tag é de outro commit; apague-o antes"
    id=$(jq .id <<<"$mine")
    echo "continuando o rascunho $id"
    for asset in $(jq '.assets[].id' <<<"$mine"); do gh api -X DELETE "repos/$repo/releases/assets/$asset"; done
else
    id=$(gh api -X POST "repos/$repo/releases" -f tag_name="$tag" -f target_commitish="$commit" \
        -f name="RustClipper $version" -F draft=true --jq .id)
fi

echo "== envio"
for f in "$dir"/*; do
    gh api -X POST "$uploads/repos/$repo/releases/$id/assets?name=$(basename "$f")" \
        -H 'Content-Type: application/octet-stream' --input "$f" --jq '"\(.name) \(.size)"'
done

echo "== conferência do que foi recebido"
gh api "repos/$repo/releases/$id/assets?per_page=100" >"$work/assets"
jq -r '.[] | "\(.name) \(.size)"' "$work/assets" | sort >"$work/remote"
(cd "$dir" && stat -c '%n %s' -- * | sort) >"$work/local"
diff "$work/local" "$work/remote" || fail "nomes ou tamanhos diferentes no GitHub; o rascunho não foi publicado"
mkdir "$work/received"
while read -r asset name; do
    gh api "repos/$repo/releases/assets/$asset" -H 'Accept: application/octet-stream' >"$work/received/$name"
done < <(jq -r '.[] | "\(.id) \(.name)"' "$work/assets")
cargo xtask verify --dir "$work/received"

echo "== notas"
gh api -X POST "repos/$repo/releases/generate-notes" -f tag_name="$tag" -f target_commitish="$commit" --jq .body >"$work/generated"
cargo xtask notes --generated "$work/generated" >"$work/notes"

echo "== publicação"
prerelease=false; latest=false
if [[ $version == *-* ]]; then
    prerelease=true
else
    # Uma correção de uma linha antiga não passa a ser a mais nova.
    newest=$({ jq -r 'select((.draft or .prerelease) | not) | .tag_name' "$work/releases" | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' || true
        echo "$tag"; } | sort -V | tail -1)
    [ "$newest" = "$tag" ] && latest=true
fi
jq -n --rawfile body "$work/notes" --argjson pre $prerelease --arg latest $latest \
    '{body: $body, prerelease: $pre, make_latest: $latest, draft: false}' >"$work/patch"
gh api -X PATCH "repos/$repo/releases/$id" --input "$work/patch" --jq .html_url
