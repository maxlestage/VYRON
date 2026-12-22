#!/usr/bin/env bash
# Prepares a release of VYRON on this computer; publishes nothing.
#
#   scripts/release.sh 0.2.0          a version
#   scripts/release.sh 0.3.0-beta.1   a preview (the preview channel)
#
# Sets the version of the workspace (Cargo.toml, Cargo.lock), puts the
# notes of the release on top of CHANGELOG.md (the titles of the commits
# since the version before it), then shows how to publish: a commit, then
# the tag vX.Y.Z pushed. The CI then builds, tests and checks every
# program and installer, and makes the GitHub release with them, their
# SHA256SUMS and these notes; a preview is marked as such.
set -euo pipefail
cd "$(dirname "$0")/.."

usage() { sed -n '2,13p' scripts/release.sh >&2; exit 2; }
[ $# = 1 ] || usage
version=$1
if ! [[ $version =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z]+(\.[0-9A-Za-z]+)*)?$ ]]; then
    echo "$version: not a version (X.Y.Z or X.Y.Z-preview, e.g. 0.3.0-beta.1)" >&2
    exit 2
fi
tag=v$version
if [ -n "$(git status --porcelain)" ]; then
    echo "The working tree has changes: commit them first." >&2
    exit 1
fi
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
    echo "$tag already exists." >&2
    exit 1
fi
current=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)

# The version of the workspace: its one line in [workspace.package].
sed -i.bak '/^\[workspace.package\]/,/^\[/s/^version = ".*"/version = "'"$version"'"/' Cargo.toml
rm -f Cargo.toml.bak
cargo update --workspace --offline --quiet
cargo run --quiet --locked -p vyron-understand --example release_notes -- "$tag" --changelog CHANGELOG.md

echo
echo "VYRON $current -> $version. Read CHANGELOG.md, then publish:"
echo "  git add Cargo.toml Cargo.lock CHANGELOG.md"
echo "  git commit -m \"Version $version\""
echo "  git tag $tag"
echo "  git push origin HEAD $tag"
