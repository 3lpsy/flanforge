#!/usr/bin/env bash
# Usage: release.sh DIR, on a v<version> tag push in GitHub Actions: creates the tag's GitHub release
# with every file in DIR. A release that already exists is left exactly as it was published.
set -euo pipefail
dir="${1:?usage: release.sh DIR}"
tag="${GITHUB_REF_NAME:?run on a tag push}"
repository="${GITHUB_REPOSITORY:?run in GitHub Actions}"
manifest="$(dirname "${BASH_SOURCE[0]}")/../../Cargo.toml"
version="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\([^"]*\)"$/\1/p' "$manifest" | head -n 1)"
[[ "$tag" == "v$version" ]] || { echo "release: tag $tag does not name the workspace version $version" >&2; exit 1; }
if gh release view "$tag" --repo "$repository" >/dev/null 2>&1; then
    echo "release: $tag already exists; leaving it unchanged"
    exit 0
fi
shopt -s nullglob
files=("$dir"/*)
(( ${#files[@]} > 0 )) || { echo "release: no files in $dir" >&2; exit 1; }
gh release create "$tag" --repo "$repository" --verify-tag --title "${repository#*/} $tag" \
    --notes "Unsigned public build of $tag from this repository's source, with a SHA-256 checksum per file." \
    "${files[@]}"
