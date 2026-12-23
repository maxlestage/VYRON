#!/usr/bin/env bash
# Puts the last measures the CI made in site/mesures.json, for the website
# (.github/workflows/pages.yml): those of the newest commit that has some, in
# what is checked out, with its history. An old build run again changes nothing. Without any, or when they cannot
# be had, the file of the repository stays, and the run says so.
#
#   GH_TOKEN=… GITHUB_REPOSITORY=owner/name scripts/mesures-publiees.sh [OUT]
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-site/mesures.json}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
keep() { echo "::notice::$1: the site keeps the measures of the repository"; exit 0; }

# Only builds of this very repository: a fork names its own artifacts.
gh api "repos/$GITHUB_REPOSITORY/actions/artifacts?name=mesures&per_page=100" --jq '
  [.artifacts[] | select(.expired | not) | select(.workflow_run.head_repository_id == .workflow_run.repository_id)]
  | sort_by(.created_at) | reverse | .[] | "\(.id) \(.workflow_run.head_sha)"' > "$work/list" ||
  keep "the artifacts cannot be listed"

# From the newest commit to the oldest; for one commit, its last artifact first.
git rev-list --date-order HEAD |
  awk -v list="$work/list" '
    BEGIN { while ((getline line < list) > 0) { split(line, f, " "); of[f[2]] = of[f[2]] line "\n" } }
    $1 in of { printf "%s", of[$1] }' > "$work/order"

while read -r id sha; do
  gh api "repos/$GITHUB_REPOSITORY/actions/artifacts/$id/zip" > "$work/mesures.zip" ||
    { echo "::warning::the measures of ${sha:0:7} cannot be read"; continue; }
  unzip -p "$work/mesures.zip" mesures.json > "$work/mesures.json" &&
    scripts/mesures-site.py --check "$work/mesures.json" &&
    [ "$(jq -r .commit "$work/mesures.json")" = "${sha:0:7}" ] ||
    { echo "::warning::the measures of ${sha:0:7} are not ones the site can show"; continue; }
  cp "$work/mesures.json" "$out"
  echo "measures of ${sha:0:7}"
  exit 0
done < "$work/order"
keep "no measures of a build of this branch"
