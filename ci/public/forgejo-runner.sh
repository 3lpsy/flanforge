#!/usr/bin/env bash
# The Darwin/ARM64 Forgejo Runner the Tart template build installs; upstream publishes none.
#   released       exits 0 when this repository's GitHub release forgejo-runner-v<version> exists
#   build          cross-builds the pinned upstream source into target/public/ with Go
#   publish DIR    creates that GitHub release from DIR's files unless it already exists
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
pin=ci/forgejo-runner.env
[[ "$(grep -c '^FORGEJO_RUNNER_VERSION=' "$pin")" == 1 && "$(grep -c '^FORGEJO_RUNNER_COMMIT=' "$pin")" == 1 ]] \
    || { echo "forgejo-runner: $pin must pin exactly one version and one commit" >&2; exit 1; }
version="$(sed -n 's/^FORGEJO_RUNNER_VERSION=//p' "$pin")"
commit="$(sed -n 's/^FORGEJO_RUNNER_COMMIT=//p' "$pin")"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$commit" =~ ^[0-9a-f]{40}$ ]] \
    || { echo "forgejo-runner: invalid pin in $pin" >&2; exit 1; }
tag="forgejo-runner-v$version"
asset="forgejo-runner-$version-darwin-arm64"

case "${1:-}" in
    released)
        gh release view "$tag" --repo "${GITHUB_REPOSITORY:?run in GitHub Actions}" >/dev/null 2>&1
        ;;
    build)
        source_dir="$(mktemp -d)"
        trap 'rm -rf -- "$source_dir"' EXIT
        git clone --quiet --depth 1 --branch "v$version" https://code.forgejo.org/forgejo/runner.git "$source_dir/runner"
        actual="$(git -C "$source_dir/runner" rev-parse HEAD)"
        [[ "$actual" == "$commit" ]] || { echo "forgejo-runner: v$version resolved to $actual, not the pinned $commit" >&2; exit 1; }
        GOOS=darwin GOARCH=arm64 CGO_ENABLED=0 make -C "$source_dir/runner" build
        mkdir -p target/public
        install -m 0755 "$source_dir/runner/forgejo-runner" "target/public/$asset"
        file "target/public/$asset" | grep -Eq 'Mach-O.*arm64' \
            || { echo 'forgejo-runner: the build is not a Darwin ARM64 Mach-O binary' >&2; exit 1; }
        (cd target/public && sha256sum "$asset" > "$asset.sha256")
        echo "forgejo-runner: target/public/$asset"
        ;;
    publish)
        dir="${2:?usage: forgejo-runner.sh publish DIR}"
        repository="${GITHUB_REPOSITORY:?run in GitHub Actions}"
        if gh release view "$tag" --repo "$repository" >/dev/null 2>&1; then
            echo "forgejo-runner: $tag already exists; leaving it unchanged"
            exit 0
        fi
        (cd "$dir" && sha256sum --check "$asset.sha256")
        gh release create "$tag" --repo "$repository" --target "${GITHUB_SHA:?}" \
            --title "Forgejo Runner $version for Darwin/ARM64" \
            --notes "Unsigned Darwin/ARM64 cross-build of Forgejo Runner $version from upstream commit \`$commit\`, for the Tart template build." \
            "$dir/$asset" "$dir/$asset.sha256"
        ;;
    *) echo 'usage: forgejo-runner.sh released | build | publish DIR' >&2; exit 2 ;;
esac
