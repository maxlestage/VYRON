#!/usr/bin/env bash
# Deploys the site on Heroku, with no build on Heroku (as mon-cv-facile does):
# the ready-made `facile` program (Linux x86_64) and the site are put in a
# slug, sent through the Platform API, then released.
#
#   HEROKU_API_KEY=... scripts/deploy-heroku.sh [app-name]      (vyron by default)
#
# Run by .github/workflows/heroku.yml on every update of master.
# The Heroku app is created (region eu, stack heroku-24) if it does not exist.
set -euo pipefail

APP="${1:-${HEROKU_APP_NAME:-vyron}}"
API="https://api.heroku.com"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

auth=()
if [ -n "${HEROKU_API_KEY:-}" ]; then auth=(-H "Authorization: Bearer $HEROKU_API_KEY"); fi
heroku() { # heroku METHOD PATH [JSON]
  curl -fsS -X "$1" "$API$2" "${auth[@]}" \
    -H "Accept: application/vnd.heroku+json; version=3" -H "Content-Type: application/json" \
    ${3:+-d "$3"}
}
field() { python3 -c "import json,sys; print(json.load(sys.stdin)$1)"; }

# 1. The facile program: the one of the PATH, otherwise Rythme's installer.
FACILE="$(command -v facile || true)"
if [ -z "$FACILE" ]; then
  echo "-----> Installing Rythme and Facile"
  curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh -s -- --dir "$WORK/tools"
  "$WORK/tools/rythme" install facile
  FACILE="$WORK/tools/facile"
fi
echo "-----> $("$FACILE" version)"
"$FACILE" check "$ROOT/site"
"$FACILE" test "$ROOT/site"

# 2. The Heroku app.
if ! heroku GET "/apps/$APP" > /dev/null 2>&1; then
  echo "-----> Creating the app $APP"
  heroku POST /apps "{\"name\":\"$APP\",\"region\":\"eu\",\"stack\":\"heroku-24\"}" > /dev/null
fi
web_url="$(heroku GET "/apps/$APP" | field "['web_url']")"
heroku PATCH "/apps/$APP/config-vars" "{\"FACILE_ENV\":\"production\",\"SITE_URL\":\"${web_url%/}\"}" > /dev/null

# 3. The slug: ./app/bin/facile and the files of the site.
mkdir -p "$WORK/app/bin"
cp "$FACILE" "$WORK/app/bin/facile"
(cd "$ROOT/site" && tar -cf - --exclude=./tests .) | tar -xf - -C "$WORK/app"
tar -czf "$WORK/slug.tgz" -C "$WORK" ./app
echo "-----> Slug: $(du -h "$WORK/slug.tgz" | cut -f1)"

commit="$(git -C "$ROOT" rev-parse --short HEAD 2> /dev/null || echo local)"
slug="$(heroku POST "/apps/$APP/slugs" "{\"process_types\":{\"web\":\"bin/facile serve .\"},\"commit\":\"$commit\",\"stack\":\"heroku-24\"}")"
slug_id="$(echo "$slug" | field "['id']")"
url="$(echo "$slug" | field "['blob']['url']")"
curl -fsS -X PUT -H "Content-Type:" --data-binary @"$WORK/slug.tgz" "$url"

# 4. The release.
release="$(heroku POST "/apps/$APP/releases" "{\"slug\":\"$slug_id\",\"description\":\"VYRON $commit\"}")"
echo "-----> Version v$(echo "$release" | field "['version']") released"
echo "       $web_url"
