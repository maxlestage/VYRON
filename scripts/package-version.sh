#!/usr/bin/env bash
# The version the packages carry:
#
#   scripts/package-version.sh          in the names of the files
#   scripts/package-version.sh system   as Debian and RPM compare it
#
# In the names: 0.1.0 for a release (the CI on a tag vX.Y.Z); 0.1.0-abc1234
# for a trial package, whose commit tells it from another one of the same
# version; 0.1.0-unknown when the commit is not known. The commit is
# VYRON_COMMIT when it is set, as for the program (crates/vyron-app/build.rs),
# else the one Git has checked out.
#
# For the system: each package must replace the one before it. A trial one
# comes after the trial ones of older commits, before the version its
# sources prepare (0.1.0~git20261223101500.abc1234), and after it once it is
# out (0.1.0+git...): CHANGELOG.md, which scripts/release.sh writes, has its
# notes then.
set -euo pipefail
cd "$(dirname "$0")/.."

case ${1:-name} in name|system) ;; *) sed -n '2,6p' "$0" >&2; exit 2 ;; esac
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
# Debian and RPM put a version with ~ before the same one without: a
# preview (0.3.0-beta.1) comes before its release.
case $version in *-*) system="${version%%-*}~${version#*-}" ;; *) system=$version ;; esac
case ${GITHUB_REF:-} in
    # That the tag is this version, ci.yml checks.
    refs/tags/v*)
        if [ "${1:-name}" = system ]; then echo "$system"; else echo "$version"; fi
        exit ;;
esac
# Only the repository of VYRON: not one its sources were unpacked in.
own=
if prefix=$(git rev-parse --show-prefix 2>/dev/null) && [ -z "$prefix" ]; then own=yes; fi
commit=${VYRON_COMMIT:-}
if [ -z "$commit" ] && [ -n "$own" ]; then
    commit=$(git rev-parse -q --verify HEAD || true)
fi
if [ -n "$commit" ]; then commit=$(echo "$commit" | cut -c1-7); else commit=unknown; fi
if [ "${1:-name}" = name ]; then
    echo "$version-$commit"
    exit
fi
when=0
if [ -n "$own" ]; then
    when=$(TZ=UTC git log -1 --format=%cd --date=format-local:%Y%m%d%H%M%S 2>/dev/null || echo 0)
fi
sign='~'
if grep -qF "## VYRON $version - " CHANGELOG.md 2>/dev/null; then sign=+; fi
echo "$system${sign}git$when.$commit"
