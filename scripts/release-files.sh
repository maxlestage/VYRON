#!/usr/bin/env bash
# Puts the files of a release together (the release job of ci.yml):
#
#   scripts/release-files.sh ARTIFACTS VERSION OUT
#
# ARTIFACTS is the folder where the artifacts of the CI were downloaded: the
# folder of each system (vyron-VERSION-linux-x86_64...) and the installers.
# OUT, which must not exist yet, gets the 25 files people download: an archive
# and the program alone for each system, the installers, each asked for by its
# name, and an archive for each server and worker of a team. The manifest of the update and SHA256SUMS come after.
# crates/vyron-update/tests/packages.rs tries this script: a release is not
# the first time it runs.
set -euo pipefail
[ $# = 3 ] || { sed -n '2,12p' "$0" >&2; exit 2; }
artifacts=$1 version=$2 out=$3
scripts=$(cd "$(dirname "$0")" && pwd)
unix=(linux-x86_64 linux-arm64 macos-arm64 macos-x86_64)
# As crates/vyron-update (release_files) and scripts/installers.sh name them.
installers=(
    "vyron_${version}_amd64.deb" "vyron_${version}_arm64.deb"
    "vyron-$version-1.x86_64.rpm" "vyron-$version-1.aarch64.rpm"
    "VYRON-$version-x86_64.AppImage" "VYRON-$version-aarch64.AppImage"
    "VYRON-$version-arm64.dmg" "VYRON-$version-x86_64.dmg"
    "VYRON-$version-x86_64.msi"
)
wrong() { echo "::error::25 files expected: $1" >&2; exit 1; }
if [ -e "$out" ]; then echo "$out is already there" >&2; exit 1; fi

# Everything is asked before anything is moved or copied. The installers, by
# their names: a count alone takes one of another version for the one that is
# missing, and those who have VYRON would find no file for their system.
found=()
while IFS= read -r file; do
    known=
    for name in "${installers[@]}"; do
        if [ "${file##*/}" = "$name" ]; then known=yes; fi
    done
    [ -n "$known" ] || wrong "$file is not one of version $version"
    found+=("$file")
done < <(find "$artifacts" -type f \
    \( -name '*.deb' -o -name '*.rpm' -o -name '*.AppImage' -o -name '*.dmg' -o -name '*.msi' \))
for name in "${installers[@]}"; do
    times=0
    for file in ${found[@]+"${found[@]}"}; do
        [ "${file##*/}" = "$name" ] || continue
        times=$((times + 1))
        [ -s "$file" ] || wrong "$name is empty"
    done
    [ $times = 1 ] || wrong "$name is there $times times"
done

programs=()
for name in "${unix[@]}"; do programs+=("$artifacts/vyron-$version-$name/vyron"); done
programs+=("$artifacts/vyron-$version-windows-x86_64/vyron.exe")
"$scripts/for-people.sh" "${programs[@]}"

# What a team runs besides: its server, and the computers that work for it.
team=(server-linux-x86_64 server-linux-arm64
    worker-linux-x86_64 worker-linux-arm64 worker-macos-arm64 worker-windows-x86_64)
for name in "${team[@]}"; do
    exe=
    case $name in *windows*) exe=.exe ;; esac
    file="$artifacts/team-${name%%-*}-$version-${name#*-}/vyron-${name%%-*}$exe"
    [ -s "$file" ] || wrong "$file is not there"
done

mkdir -p "$out"
out=$(cd "$out" && pwd)
# The folder in an archive has no version in its name.
for name in "${unix[@]}" windows-x86_64; do
    mv "$artifacts/vyron-$version-$name" "$artifacts/vyron-$name"
done
for name in "${unix[@]}"; do
    chmod +x "$artifacts/vyron-$name/vyron"
    tar -C "$artifacts" -czf "$out/vyron-$version-$name.tar.gz" "vyron-$name"
    # The program alone: what a VYRON unpacked from the archive updates
    # itself with (crates/vyron-update).
    cp "$artifacts/vyron-$name/vyron" "$out/vyron-$version-$name"
done
(cd "$artifacts" && zip -qr "$out/vyron-$version-windows-x86_64.zip" vyron-windows-x86_64)
cp "$artifacts/vyron-windows-x86_64/vyron.exe" "$out/vyron-$version-windows-x86_64.exe"
for name in "${team[@]}"; do
    what=${name%%-*} system=${name#*-}
    mv "$artifacts/team-$what-$version-$system" "$artifacts/vyron-$name"
    case $name in
        *windows*) (cd "$artifacts" && zip -qr "$out/vyron-$what-$version-$system.zip" "vyron-$name") ;;
        *)
            chmod +x "$artifacts/vyron-$name/vyron-$what"
            tar -C "$artifacts" -czf "$out/vyron-$what-$version-$system.tar.gz" "vyron-$name"
            ;;
    esac
done
# One after the other: `find -exec` would hide a copy that failed, on a disk
# that is full, and a file cut short would be signed.
for file in "${found[@]}"; do cp "$file" "$out/"; done

# As numbers: the wc of macOS puts spaces before its own.
if [ "$(find "$out" -type f | wc -l)" -ne 25 ]; then
    ls -l "$out" >&2
    wrong "see the list above"
fi
chmod +x "$out"/*.AppImage
