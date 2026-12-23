#!/usr/bin/env bash
# Whether programs are for people:
#
#   scripts/for-people.sh PROGRAM...
#
# 0: they are. 1: one was built for a rehearsal of a release, which trusts a
# trial key and opens no window: it says so itself, and those words are
# looked for in it. 2: one is missing or cannot be read, which is not a yes.
set -euo pipefail
[ $# -gt 0 ] || { sed -n '2,8p' "$0" >&2; exit 2; }
for program in "$@"; do
    [ -f "$program" ] && [ -s "$program" ] || { echo "$program: no program there" >&2; exit 2; }
    # The C locale: the grep of macOS may refuse bytes that are not text.
    found=0
    LC_ALL=C grep -a -q -F "built for a rehearsal" "$program" || found=$?
    case $found in
        1) ;;
        0) echo "::error::$program was built for a rehearsal: it is not for people" >&2; exit 1 ;;
        # grep itself failed.
        *) echo "$program: cannot be read" >&2; exit 2 ;;
    esac
done
