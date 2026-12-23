#!/usr/bin/env bash
# A release tried without publishing anything: a version A (0.0.1) installs,
# then becomes the version B (0.0.2), from a false download site on this
# computer and with a key made for the run.
#
#   scripts/rehearsal.sh sources SOURCES            the versions A and B, by scripts/release.sh
#   scripts/rehearsal.sh build SOURCES TARGET OUT   their programs and installers, and the driver
#   scripts/rehearsal.sh msi SOURCES OUT            their .msi, from the programs of Windows in OUT
#   scripts/rehearsal.sh try WAY OUT NOTES REPORT   the rehearsal itself; NOTES is SOURCES/B/notes.md
#
# TARGET is a target of Rust (x86_64-pc-windows-msvc), or "host" for this
# computer. WAY is exe or appimage, which any computer can try; deb, rpm, dmg
# and msi install VYRON and remove it, and want VYRON_REHEARSAL_HERE=yes, on
# a machine that is thrown away.
#
# PROFILE=dev builds faster. What is tried is the last commit. These programs
# trust a trial key: they open no window, and are kept in target/rehearsal,
# away from those for people. Needs what scripts/installers.sh needs.
set -euo pipefail
# Git gives these to a hook and to a `git rebase --exec`, and obeys them
# before the current folder: the commits and the tags below would be made in
# the repository it was started from, not in the copy.
of_git=$(git rev-parse --local-env-vars)
# shellcheck disable=SC2086 # one name for each word
unset $of_git
HERE=$(pwd)
cd "$(dirname "$0")/.."
ROOT=$(pwd)
PROFILE=${PROFILE:-release}
case $PROFILE in dev) FOLDER=debug ;; *) FOLDER=$PROFILE ;; esac

usage() { sed -n '2,18p' "$ROOT/scripts/rehearsal.sh" >&2; exit 2; }
fail() { echo "$1" >&2; exit 1; }
# A path given from where the script was started.
absolute() { case $1 in /* | [A-Za-z]:*) echo "$1" ;; *) echo "$HERE/$1" ;; esac; }
# A path as Cargo takes it: on Windows, not the one of Git Bash.
native() { if command -v cygpath >/dev/null; then cygpath -m "$1"; else echo "$1"; fi; }
new_folder() { [ ! -e "$1" ] || fail "$1 is already there"; mkdir -p "$1"; }

CARGO_TARGET_DIR=$(native "$(absolute "${CARGO_TARGET_DIR:-$ROOT/target/rehearsal}")")
export CARGO_TARGET_DIR
work=$(mktemp -d)
# Out of it first: Windows keeps a folder where something runs.
trap 'cd "$ROOT"; rm -rf "$work" || true' EXIT

# Enters a copy of the last commit that knows no other repository: whatever
# runs in it, there is nowhere to send anything to.
enter_a_copy() {
    if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
        echo "Only what is committed is tried: this folder has changes." >&2
    fi
    git -c advice.detachedHead=false clone --quiet --no-tags "$ROOT" "$work/vyron"
    cd "$work/vyron"
    # Nothing is changed before Git says it works in the copy.
    [ "$(git rev-parse --git-dir)" = .git ] || fail "Git does not work in the copy: $(git rev-parse --git-dir)"
    git remote remove origin
}

set_version() {
    sed -i.bak '/^\[workspace.package\]/,/^\[/s/^version = ".*"/version = "'"$1"'"/' Cargo.toml
    rm -f Cargo.toml.bak
}

# A version made as its owner makes one, up to the tag.
version() {
    local letter=$1 number=$2 said typed
    said=$(scripts/release.sh "$number")
    echo "$said"
    # The commands it says to type, but the one that publishes.
    typed=$(echo "$said" | grep -E '^  git (add|commit|tag) ')
    [ "$(echo "$typed" | wc -l)" -eq 3 ] || fail "scripts/release.sh says other commands"
    bash -euc "$typed"
    mkdir -p "$SOURCES/$letter"
    cp Cargo.toml Cargo.lock CHANGELOG.md "$SOURCES/$letter/"
    cargo run --quiet --locked -p vyron-understand --example release_notes -- \
        "v$number" --from CHANGELOG.md > "$SOURCES/$letter/notes.md"
}

sources() {
    SOURCES=$(absolute "$1")
    new_folder "$SOURCES"
    git rev-parse HEAD > "$SOURCES/commit"
    enter_a_copy
    git config user.name "Nora Petit"
    git config user.email "nora@example.com"
    git config commit.gpgsign false
    git config tag.gpgsign false
    # Below A: release.sh wants a higher number, and a lock file that fits.
    # What the lock file names is downloaded first, since the version is then
    # changed without the network.
    cargo fetch --locked --quiet
    set_version 0.0.0
    cargo update --workspace --offline --quiet
    git add Cargo.toml Cargo.lock
    git commit --quiet -m "Version 0.0.0"

    # The notes of A are the real ones, those of the next version.
    version A 0.0.1
    cat > "$work/notes" <<'EOF'
## Unreleased

### Français

La version B de la répétition.

### English

Version B of the rehearsal.

### Español

La versión B del ensayo.

EOF
    awk '!put && /^## / { while ((getline line < notes) > 0) print line; put = 1 } { print }' \
        notes="$work/notes" CHANGELOG.md > "$work/changelog"
    cp "$work/changelog" CHANGELOG.md
    git add CHANGELOG.md
    git commit --quiet -m "The notes of the version B"
    version B 0.0.2
}

# The files of a version, in place of those of the commit.
become() {
    cp "$SOURCES/$1/Cargo.toml" "$SOURCES/$1/Cargo.lock" "$SOURCES/$1/CHANGELOG.md" .
}

# The versions are those of this commit.
take_sources() {
    SOURCES=$(absolute "$1")
    [ "$(cat "$SOURCES/commit")" = "$(git rev-parse HEAD)" ] \
        || fail "$SOURCES is of another commit: scripts/rehearsal.sh sources"
}

build() {
    local target=$2 out name arch='' exe='' built options letter number program found
    take_sources "$1"
    out=$(absolute "$3")
    new_folder "$out"
    options=(--profile "$PROFILE" --locked)
    if [ "$target" = host ]; then
        target=$(rustc -vV | sed -n 's/^host: //p')
        built=$CARGO_TARGET_DIR/$FOLDER
    else
        options+=(--target "$target")
        built=$CARGO_TARGET_DIR/$target/$FOLDER
    fi
    case $target in
        x86_64-unknown-linux-gnu) name=linux-x86_64 arch=x86_64 ;;
        aarch64-unknown-linux-gnu) name=linux-arm64 arch=aarch64 ;;
        x86_64-apple-darwin) name=macos-x86_64 arch=x86_64 ;;
        aarch64-apple-darwin) name=macos-arm64 arch=arm64 ;;
        x86_64-pc-windows-msvc) name=windows-x86_64 exe=.exe ;;
        *) fail "VYRON is not made for $target" ;;
    esac
    VYRON_COMMIT=$(git rev-parse HEAD)
    VYRON_COMMIT_DATE=$(git log -1 --format=%cs)
    export VYRON_COMMIT VYRON_COMMIT_DATE
    enter_a_copy
    case $name in linux-*)
        if [ -z "${APPIMAGETOOL:-}" ] && ! command -v appimagetool >/dev/null; then
            scripts/appimage-tools.sh "$work/tools"
            export APPIMAGETOOL="$work/tools/appimagetool" APPIMAGE_RUNTIME="$work/tools/appimage-runtime"
        fi ;;
    esac

    cargo build "${options[@]}" -p vyron-update --example rehearsal
    cp "$built/examples/rehearsal$exe" "$out/driver$exe"
    for letter in A B; do
        case $letter in A) number=0.0.1 ;; *) number=0.0.2 ;; esac
        become $letter
        cargo build "${options[@]}" -p vyron-app --features rehearsal
        program=$built/vyron$exe
        # The CI looks for words in the programs for people: were they not in
        # this one, it would see nothing.
        found=0
        scripts/for-people.sh "$program" 2>/dev/null || found=$?
        [ $found = 1 ] || fail "scripts/for-people.sh takes $program for a program for people ($found)"
        mkdir -p "$out/$letter"
        cp "$program" "$out/$letter/vyron-$number-$name$exe"
        # As for a tag, whose files have no commit in their names.
        case $name in
            linux-*) GITHUB_REF=refs/tags/v$number scripts/installers.sh linux "$program" $arch "$out/$letter" ;;
            macos-*) GITHUB_REF=refs/tags/v$number scripts/installers.sh macos "$program" $arch "$out/$letter" ;;
        esac
    done
    ls -l "$out" "$out/A" "$out/B"
}

msi() {
    local out letter
    take_sources "$1"
    out=$(absolute "$2")
    enter_a_copy
    pack() { GITHUB_REF=refs/tags/v$1 scripts/installers.sh windows "$2" "$out/$3"; }
    become A
    pack 0.0.1 "$out/A/vyron-0.0.1-windows-x86_64.exe" A
    become B
    pack 0.0.2 "$out/B/vyron-0.0.2-windows-x86_64.exe" B
    # A preview of B: another program, and the same number once in a .msi.
    set_version 0.0.2-beta.1
    pack 0.0.2-beta.1 "$out/A/vyron-0.0.1-windows-x86_64.exe" S
    for letter in A B S; do ls -l "$out/$letter"; done
}

try() {
    local out driver
    out=$(absolute "$2")
    driver=$out/driver
    [ -e "$driver" ] || driver=$out/driver.exe
    mkdir -p "$(dirname "$(absolute "$4")")"
    "$driver" "$1" "$out" "$(absolute "$3")" "$(absolute "$4")"
}

case ${1:-} in
    sources) [ $# = 2 ] || usage; sources "$2" ;;
    build) [ $# = 4 ] || usage; build "$2" "$3" "$4" ;;
    msi) [ $# = 3 ] || usage; msi "$2" "$3" ;;
    try) [ $# = 5 ] || usage; try "$2" "$3" "$4" "$5" ;;
    *) usage ;;
esac
