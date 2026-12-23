#!/usr/bin/env bash
# Says beside a commit, on GitHub, where VYRON was checked: the statuses
# "VYRON / macOS" and "VYRON / Windows" (the words: scripts/system-state.py).
#
#   scripts/say-systems.sh not-yet COMMIT        when a run starts
#   scripts/say-systems.sh run COMMIT [MERGED]   when it ends
#
# "Not checked yet" comes first, so it stays true when nothing comes after
# it: a run is stopped by the next push. MERGED is the commit the merge
# made, when it made one. Needs GH_TOKEN, GITHUB_REPOSITORY, GITHUB_RUN_ID.
set -euo pipefail
cd "$(dirname "$0")/.."

usage() { sed -n '5,6p' "$0" >&2; exit 2; }
what=${1:-}
commit=${2:-}
merged=${3:-}
[ -n "$commit" ] || usage
run="${GITHUB_SERVER_URL:-https://github.com}/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID"
failed=0
checked_before=

# say COMMIT SYSTEM STATE WORDS. The same commit can have several runs (its
# branch, then a tag): one that did not check a system undoes neither what
# another one checked there, nor the defect it found.
say() {
  local context="VYRON / $2" known
  if [ "$3" = pending ]; then
    known=$(gh api "repos/$GITHUB_REPOSITORY/commits/$1/status?per_page=100" \
      --jq ".statuses[] | select(.context == \"$context\") | .state") || return 1
    case $known in
      success | failure | error)
        echo "$context: $known already, kept"
        if [ "$known" = success ]; then checked_before="$checked_before $2"; fi
        return 0 ;;
    esac
  fi
  gh api "repos/$GITHUB_REPOSITORY/statuses/$1" -f state="$3" -f context="$context" \
    -f description="$4" -f target_url="$run" > /dev/null || return 1
  echo "$context: $3, $4"
}

# say_all COMMIT < LINES: one that cannot be said does not hold the others.
say_all() {
  local system answer state words
  while IFS=$'\t' read -r system answer state words; do
    say "$1" "$system" "$state" "$words" < /dev/null || {
      echo "::error::VYRON / $system could not be said on $1"
      failed=1
    }
  done
}

case $what in
  not-yet)
    lines=$(python3 scripts/system-state.py --not-yet)
    say_all "$commit" <<< "$lines"
    ;;
  run)
    list=crates/vyron-core/tests/set_aside.toml
    jobs=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID/jobs?per_page=100" --paginate --slurp)
    lines=$(python3 scripts/system-state.py "$list" <<< "$jobs")
    say_all "$commit" <<< "$lines"
    summary=${GITHUB_STEP_SUMMARY:-/dev/null}
    while IFS=$'\t' read -r system answer state words; do
      echo "- **$system** : $words" >> "$summary"
      [ "$system" = macOS ] && [ "$state" = pending ] || continue
      # Another run of this commit checked it there.
      case $checked_before in *macOS*) continue ;; esac
      echo "::warning::macOS: $words"
      [ "$answer" = no-machine ] || continue
      cat >> "$summary" << 'WORDS'

Aucune machine macOS n'est venue. Ce commit n'est pas vérifié sur macOS. Pour réessayer : « Re-run failed jobs ».

No macOS machine came. This commit is not checked on macOS. To try again: “Re-run failed jobs”.

No llegó ninguna máquina macOS. Este commit no está comprobado en macOS. Para volver a intentarlo: «Re-run failed jobs».

WORDS
    done <<< "$lines"
    if [ -n "$merged" ] && [ "$merged" != "$commit" ]; then
      after=$(python3 scripts/system-state.py "$list" --merged <<< "$jobs")
      say_all "$merged" <<< "$after"
    fi
    ;;
  *) usage ;;
esac
exit "$failed"
