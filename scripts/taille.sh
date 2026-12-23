#!/usr/bin/env bash
# The size of the programs just built, next to the ones packaging/tailles.txt
# keeps:
#
#   scripts/taille.sh packages
#
# where `packages` holds a folder per package, as the CI makes them
# (packages/vyron-0.1.0-abc1234-linux-x86_64/vyron). Prints each one (and adds it to the
# summary of the CI job), and fails when a program is more than 3 % bigger.
# A package that is not there was not built: said, and passed over.
set -euo pipefail

packages=${1:?the folder of the packages}
most=3
sizes="$(cd "$(dirname "$0")/.." && pwd)/packaging/tailles.txt"
seen=0
failed=0

while read -r name known; do
  case "$name" in '' | '#'*) continue ;; esac
  program=
  for file in "$packages"/vyron-*"$name"/vyron "$packages"/vyron-*"$name"/vyron.exe; do
    if [ -f "$file" ]; then program=$file; fi
  done
  if [ -z "$program" ]; then
    echo "$name: not built"
    continue
  fi
  seen=$((seen + 1))
  size=$(wc -c < "$program" | tr -d ' ')
  line=$(LC_ALL=C awk -v name="$name" -v size="$size" -v known="$known" 'BEGIN {
    printf "%s: %.1f MB (%d bytes), %+.2f %% from the %.1f MB kept", name, size / 1e6, size, (size - known) * 100 / known, known / 1e6 }')
  echo "$line"
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then echo "- $line" >> "$GITHUB_STEP_SUMMARY"; fi
  if [ $((size * 100)) -gt $((known * (100 + most))) ]; then
    echo "::error::$name is more than $most % bigger. If it has a reason to be, write $size in packaging/tailles.txt"
    failed=1
  fi
done < "$sizes"

if [ "$seen" -eq 0 ]; then
  echo "::error::no program of packaging/tailles.txt in $packages"
  exit 1
fi
exit "$failed"
