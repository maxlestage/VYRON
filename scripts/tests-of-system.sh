#!/usr/bin/env bash
# Runs the tests on a system the "Software" job of the CI is not on:
#
#   scripts/tests-of-system.sh windows
#   scripts/tests-of-system.sh windows interface
#   scripts/tests-of-system.sh windows git
#   scripts/tests-of-system.sh macos
#   scripts/tests-of-system.sh macos waiting      (or windows waiting)
#
# On Windows the crate of the interface and that of Git have a job each:
# `windows` runs the tests of all the others, `windows interface` and `windows
# git` those it left out.
#
# The crates that still wait there (crates/vyron-core/tests/set_aside.toml)
# are left out too. On Windows everything must at least build: a change that
# does not would reach master otherwise. On macOS the packages were just built
# from it.
#
# With `waiting`, only the crates that wait are tried, one after the other,
# and what fails is told, not held against anyone: it always succeeds.
set -euo pipefail
cd "$(dirname "$0")/.."

usage() { sed -n '2,8p' "$0" >&2; exit 2; }
system=${1:-}
only=${2:-}
case "$system $only" in
  "windows " | "macos " | "windows waiting" | "macos waiting" | "windows interface" | "windows git") ;;
  *) usage ;;
esac
# The only place that says it: what one job leaves out, another runs, asked by
# the word before the crate.
apart=
if [ "$system" = windows ]; then apart="interface=vyron-ui git=vyron-git"; fi
list=crates/vyron-core/tests/set_aside.toml
line=$(sed -n '/^\[waiting\]/,/^$/p' "$list" | grep -E "^$system = \[.*\]\$") || {
  # Said, rather than taken for "nothing waits".
  echo "$list says nothing of $system on one line" >&2
  exit 1
}
left=()
count=0
crates=$(echo "$line" | sed 's/^[^[]*\[//; s/\]$//' | tr -d '" ' | tr ',' ' ')
for crate in $crates; do
  left+=(--exclude "$crate")
  count=$((count + 1))
done

# Git Bash sets these two; a Windows where VYRON is opened from the menu does
# not have them, and a test must not pass thanks to them.
if [ "$system" = windows ]; then unset HOME SHELL; fi

out=$(mktemp)
trap 'rm -f "$out"' EXIT
# In the log, and on the page of the run.
say() {
  echo "$1"
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then echo "$1" >> "$GITHUB_STEP_SUMMARY"; fi
}
# How many tests `cargo test` says that passed, or failed.
sum() {
  awk -v what="$1" '/^test result:/ { for (i = 2; i <= NF; i++) if (index($i, what) == 1) n += $(i - 1) } END { print n + 0 }' "$out"
}

if [ "$only" = waiting ]; then
  if [ "$count" -eq 0 ]; then say "$system: no crate waits"; exit 0; fi
  say "**$system: $count crates still wait.** What follows is told, not checked. Without a last line that counts them, the time ran out."
  say ""
  # The words are looked for below: no colors in them.
  export CARGO_TERM_COLOR=never
  # Those that need the least come first: the CI stops this after a while, and
  # the window alone could take all of it.
  sorted=$(for crate in $crates; do
    needs=$(cargo tree --locked --prefix none -p "$crate" 2> /dev/null | sort -u | wc -l) || needs=0
    echo "$needs $crate"
  done | sort -n | awk '{ print $2 }')
  good=0
  for crate in $sorted; do
    code=0
    start=$SECONDS
    # One command for each: a crate that does not build hides no other.
    cargo test --locked --no-fail-fast -p "$crate" 2>&1 | tee "$out" || code=$?
    failed=$(sum failed)
    say "- $crate: $(sum passed) passed, $failed failed, $((SECONDS - start)) s"
    if [ "$code" -eq 0 ]; then good=$((good + 1)); continue; fi
    sed -n 's/^test \(.*\) \.\.\. .*FAILED.*$/\1/p' "$out" | sort -u | while read -r name; do say "  - \`$name\`"; done
    # It does not build, or a test stopped its whole program: no name says so.
    { grep -E '^error|process didn.t exit successfully' "$out" || true; } |
      { grep -vE '^error: (test failed|[0-9]+ targets? failed)' || true; } | sed -n '1,5p' |
      while read -r why; do say "  - ${why//\`/}"; done
  done
  say "- $good of $count crates pass"
  exit 0
fi

if [ -n "$only" ]; then
  mine=
  for one in $apart; do
    if [ "${one%%=*}" = "$only" ]; then mine=${one#*=}; fi
  done
  # Red, rather than a job that passes and has run nothing.
  if [ -z "$mine" ]; then echo "$only is the word of no crate" >&2; exit 1; fi
  case " $crates " in *" $mine "*)
    echo "$mine waits on $system: it has no test to pass" >&2
    exit 1 ;;
  esac
  tests=(-p "$mine" --locked)
  told="$mine alone"
else
  tests=(--workspace --locked)
  told="$count crates to come"
  if [ -n "$apart" ]; then
    for one in $apart; do
      left+=(--exclude "${one#*=}")
      told="$told, ${one#*=} in its own job"
    done
    cargo build --workspace --locked
  fi
  # The Bash of macOS (3.2) takes an empty list for a variable never set.
  tests+=(${left[@]+"${left[@]}"})
fi
cargo test "${tests[@]}" --no-run
# Everything is built: a red test, or the next push that stops this run, no
# longer keeps rust-cache from saving it. Said sooner, it would save a part
# only, and never the rest: the same Cargo files give the same key.
if [ -n "${GITHUB_ENV:-}" ]; then echo "CACHE_ON_FAILURE=true" >> "$GITHUB_ENV"; fi

code=0
# `tee` always succeeds: with `pipefail`, the answer is that of the tests.
cargo test "${tests[@]}" --no-fail-fast 2>&1 | tee "$out" || code=$?
passed=$(sum passed)
say "$system: $passed tests passed, $told"
if [ "$code" -eq 0 ] && [ "$passed" -eq 0 ]; then
  echo "no test ran" >&2
  exit 1
fi
exit "$code"
