#!/usr/bin/env bash
# Container images from public base images, no registry login needed to build.
#   image.sh build NAME DOCKERFILE CONTEXT [docker build args...]   builds NAME:candidate
#   image.sh push NAME   on a v<version> tag in GitHub Actions, pushes NAME:candidate to ghcr.io/<owner>/NAME
# A push tags :<version> and :v<version>, and :latest while the tag is the newest v* tag; a version
# that already exists in the registry is never overwritten.
set -euo pipefail
engine="${CONTAINER_ENGINE:-docker}"
command="${1:-}"
name="${2:-}"
[[ "$name" =~ ^[a-z0-9][a-z0-9._-]*$ ]] || { echo 'usage: image.sh build NAME DOCKERFILE CONTEXT | push NAME' >&2; exit 2; }
case "$command" in
    build)
        dockerfile="${3:?usage: image.sh build NAME DOCKERFILE CONTEXT}"
        context="${4:?usage: image.sh build NAME DOCKERFILE CONTEXT}"
        "$engine" build --file "$dockerfile" --tag "$name:candidate" "${@:5}" "$context"
        ;;
    push)
        tag="${GITHUB_REF_NAME:?run on a tag push}"
        [[ "$tag" =~ ^v([0-9]+\.[0-9]+\.[0-9]+)$ ]] || { echo "image: $tag is not a v<version> tag" >&2; exit 1; }
        version="${BASH_REMATCH[1]}"
        owner="${GITHUB_REPOSITORY_OWNER:?run in GitHub Actions}"
        image="ghcr.io/${owner,,}/$name"
        printf '%s' "${GH_TOKEN:?}" | "$engine" login ghcr.io --username "${GITHUB_ACTOR:?}" --password-stdin
        if "$engine" manifest inspect "$image:$version" >/dev/null 2>&1; then
            echo "image: $image:$version already exists; leaving it unchanged"
            exit 0
        fi
        tags=("$version" "v$version")
        newest="$(gh api --paginate "repos/${GITHUB_REPOSITORY:?}/git/matching-refs/tags/v" --jq '.[].ref' \
            | sed -n 's|^refs/tags/\(v[0-9]*\.[0-9]*\.[0-9]*\)$|\1|p' | sort -V | tail -n 1)"
        [[ "$newest" != "$tag" ]] || tags+=(latest)
        for each in "${tags[@]}"; do
            "$engine" tag "$name:candidate" "$image:$each"
            "$engine" push "$image:$each"
        done
        ;;
    *) echo 'usage: image.sh build NAME DOCKERFILE CONTEXT | push NAME' >&2; exit 2 ;;
esac
