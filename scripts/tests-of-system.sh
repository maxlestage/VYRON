#!/usr/bin/env bash
# Runs the tests on a system the "Software" job of the CI is not on:
#
#   scripts/tests-of-system.sh windows
#   scripts/tests-of-system.sh macos
#
# The crates that still wait there (crates/vyron-core/tests/set_aside.toml)
# are left out. On Windows they must at least build: a change that does not
# would reach master otherwise. On macOS the packages were just built from
# them.
set -euo pipefail
cd "$(dirname "$0")/.."

case ${1:-} in windows | macos) system=$1 ;; *) sed -n '2,5p' "$0" >&2; exit 2 ;; esac
list=crates/vyron-core/tests/set_aside.toml
line=$(sed -n '/^\[waiting\]/,/^$/p' "$list" | grep -E "^$system = \[.*\]\$") || {
  # Said, rather than taken for "nothing waits".
  echo "$list says nothing of $system on one line" >&2
  exit 1
}
left=()
count=0
for crate in $(echo "$line" | sed 's/^[^[]*\[//; s/\]$//' | tr -d '" ' | tr ',' ' '); do
  left+=(--exclude "$crate")
  count=$((count + 1))
done

# Git Bash sets these two; a Windows where VYRON is opened from the menu does
# not have them, and a test must not pass thanks to them.
if [ "$system" = windows ]; then unset HOME SHELL; fi

if [ "$system" = windows ] && [ "$count" -gt 0 ]; then
  cargo build --workspace --locked
fi

tests=(--workspace --locked)
# The Bash of macOS (3.2) takes an empty list for a variable never set.
tests+=(${left[@]+"${left[@]}"})
cargo test "${tests[@]}" --no-run
# Everything is built: a red test, or the next push that stops this run, no
# longer keeps rust-cache from saving it. Said sooner, it would save a part
# only, and never the rest: the same Cargo files give the same key.
if [ -n "${GITHUB_ENV:-}" ]; then echo "CACHE_ON_FAILURE=true" >> "$GITHUB_ENV"; fi

out=$(mktemp)
trap 'rm -f "$out"' EXIT
code=0
# `tee` always succeeds: with `pipefail`, the answer is that of the tests.
cargo test "${tests[@]}" --no-fail-fast 2>&1 | tee "$out" || code=$?
passed=$(awk '/^test result:/ { for (i = 2; i <= NF; i++) if ($i ~ /^passed/) n += $(i - 1) } END { print n + 0 }' "$out")
said="$system: $passed tests passed, $count crates to come"
echo "$said"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then echo "$said" >> "$GITHUB_STEP_SUMMARY"; fi
if [ "$code" -eq 0 ] && [ "$passed" -eq 0 ]; then
  echo "no test ran" >&2
  exit 1
fi
exit "$code"
