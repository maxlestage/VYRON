#!/bin/sh
# Exports the website (site/) to static files for GitHub Pages: every page in
# French, English and Spanish, the islands (facile.js, facile.wasm and the
# components written in Rythme), the PWA (manifest, service worker, icons),
# robots.txt, sitemap.xml and the 404 page.
#
#   scripts/export-pages.sh [OUT]        (dist/ by default)
#
# Needs `facile` (rythme install facile), wget, curl and perl.
# BASE is put before every path, as Pages serves the site under
# https://OWNER.github.io/REPOSITORY; SITE_URL is the address of the site, for
# its canonical links, Open Graph and the sitemap.
set -eu
cd "$(dirname "$0")/.."
ROOT=$(pwd)
OUT=${1:-dist}
BASE=${BASE:-/VYRON}
SITE_URL=${SITE_URL:-https://maxlestage.github.io$BASE}
PORT=${PORT:-3999}

SITE_URL=$SITE_URL PORT=$PORT facile serve site > /dev/null 2>&1 &
server=$!
trap 'kill $server 2> /dev/null || true' EXIT
for _ in $(seq 1 60); do
  curl -fs -o /dev/null "http://localhost:$PORT/health" && break
  sleep 1
done
# An empty site would be exported, and then published.
curl -fs -o /dev/null "http://localhost:$PORT/health" || {
  echo "the site did not start on port $PORT" >&2
  exit 1
}

rm -rf "$OUT"
mkdir -p "$OUT"
cd "$OUT"
host="http://localhost:$PORT"
# The pages, by following their links, with what they need.
wget -q --mirror --adjust-extension --page-requisites --no-host-directories -e robots=off \
  "$host/" "$host/en/" "$host/es/" "$host/offline" "$host/en/offline" "$host/es/offline" || {
  echo "a page of the site, or what it needs, could not be read" >&2
  exit 1
}
# What the pages and the service worker ask for from their scripts.
extra="/sw.js /manifest.webmanifest /robots.txt /sitemap.xml /_facile/facile.css /_facile/facile.js /_facile/facile.wasm"
extra="$extra $(curl -fs "$host/sw.js" | sed -n 's/^const PRECACHE = \[\(.*\)\];$/\1/p' | tr ',' '\n' | tr -d '"' | grep '^/[^ ]' | grep -v '/$' | grep '[.]' || true)"
for f in $(cd "$ROOT/site/public" && find . -type f | sed 's|^\./||'); do
  extra="$extra /static/$f"
done
missing=0
for path in $extra; do
  mkdir -p ".$(dirname "$path")"
  curl -fs -o ".$path" "$host$path" || {
    echo "$path could not be read" >&2
    missing=1
  }
done
[ "$missing" = 0 ] || exit 1
# A page that is not there.
curl -s -o 404.html "$host/404"
# The same page in English and in Spanish: the French one sends there.
mkdir -p en es
curl -s -o en/404.html "$host/en/404"
curl -s -o es/404.html "$host/es/404"

# Every path of the site starts with BASE.
find . -type f \( -name '*.html' -o -name '*.js' -o -name '*.css' -o -name '*.webmanifest' \) -print0 |
  xargs -0 perl -pi -e '
    s{\b(href|src|data-src|action|poster)="/(?!/)}{$1="'"$BASE"'/}g;
    s{(["'\''`])/(_facile|static|en|es|legal|privacy|offline|features|languages|tools|ai|extensions|exclusives|architecture|performance|security|download|roadmap|faq|about|news|manifest\.webmanifest|sw\.js|sitemap\.xml|robots\.txt)(?=[/"'\''`?#.])}{$1'"$BASE"'/$2}g;
    s{(["'\''`])/(["'\''`])}{$1'"$BASE"'/$2}g;
    s{&quot;/(_facile|static|en|es|legal|privacy|offline|features|languages|tools|ai|extensions|exclusives|architecture|performance|security|download|roadmap|faq|about|news)(?=[/&?#.])}{&quot;'"$BASE"'/$1}g;
    s{&quot;/&quot;}{&quot;'"$BASE"'/&quot;}g;
    s{(, )/static/}{$1'"$BASE"'/static/}g;
    s{url\((["'\'']?)/(?!/)}{url($1'"$BASE"'/}g;
  '
touch .nojekyll
echo "$(find . -type f | wc -l) files in $OUT, for $SITE_URL"
