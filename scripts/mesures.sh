#!/usr/bin/env bash
# The measures of docs/feuille-de-route-2.0.md, again, from one command:
# makes the test files, then opens each in VYRON (release build), types in
# it, and prints a Markdown table of the processor, the memory and the
# frames (with `layout.frame_times`, written in the log).
#
#   cargo build --release -p vyron-app
#   scripts/mesures.sh [path/to/vyron] [scenario...]
#
# Scenarios: vide petit f5 f50 minifie ligne50 depot (all by default).
# Linux only: needs xdotool, and an X display (DISPLAY, or Xvfb, which is
# then started on :97 and stopped at the end). The test files and the
# pictures of each scenario go to target/mesures (MESURES_DIR to change
# it); they are made once and kept. Each launch of VYRON gets fresh
# settings and data folders. Language servers found on the PATH are used:
# say so with the figures.
#
# The processor time is that of the VYRON process, drawing included (with
# Xvfb, a software rasterizer in the process): compare a before and an
# after on the same machine, not with other machines.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
bin=${1:-$root/target/release/vyron}
[ $# -gt 0 ] && shift
scenarios=("$@")
[ ${#scenarios[@]} -eq 0 ] && scenarios=(vide petit f5 f50 minifie ligne50 depot)
dir=${MESURES_DIR:-$root/target/mesures}
files=$dir/fichiers

[ -x "$bin" ] || { echo "no VYRON at $bin: cargo build --release -p vyron-app" >&2; exit 2; }
command -v xdotool >/dev/null || { echo "xdotool is needed" >&2; exit 2; }
mkdir -p "$files"

xvfb=
if [ -z "${DISPLAY:-}" ]; then
  command -v Xvfb >/dev/null || { echo "no DISPLAY, and no Xvfb to make one" >&2; exit 2; }
  Xvfb :97 -screen 0 1280x820x24 >/dev/null 2>&1 &
  xvfb=$!
  export DISPLAY=:97
  sleep 1
fi
cleanup() { [ -n "$xvfb" ] && kill "$xvfb" 2>/dev/null; true; }
trap cleanup EXIT

# ── The test files ─────────────────────────────────────────────────────

# Rust of about $2 bytes: one `main` and its lines of `let`.
rust() {
  [ -s "$1" ] && return
  awk -v target="$2" 'BEGIN {
    n = split("fn let mut ref use self pub impl match crate some none option result value struct", w, " ")
    print "fn main() {"; size = 12
    for (i = 0; size < target; i++) {
      a = w[i % n + 1]; b = w[(i * 7) % n + 1]; c = w[(i * 5) % n + 1]
      line = sprintf("    let v%d = %s(%d, \"%s%s%s\"); // %s", i, a, i, b, b, b, c)
      print line; size += length(line) + 1
    }
    print "}"
  }' > "$1"
}

# A minified script: one line of 2.7 million characters.
minified() {
  [ -s "$1" ] && return
  awk 'BEGIN { printf "var a=["; for (i = 0; i < 400000; i++) printf "%d,", i; print "];" }' > "$1"
}

# JSON on one line of 58 million characters.
one_line_json() {
  [ -s "$1" ] && return
  awk 'BEGIN {
    printf "["
    for (i = 0; i < 1900000; i++) printf "%s{\"id\":%d,\"name\":\"Nora Petit\"}", (i ? "," : ""), i
    print "]"
  }' > "$1"
}

# A folder of 50 000 files: 500 folders of 100.
big_folder() {
  [ -d "$1/d499" ] && return
  mkdir -p "$1"
  awk -v root="$1" 'BEGIN {
    for (d = 0; d < 500; d++) {
      system("mkdir -p " root "/d" d)
      for (f = 0; f < 100; f++) {
        p = root "/d" d "/f" f ".rs"
        print "pub fn f" f "() -> u32 { " d " }" > p; close(p)
      }
    }
  }'
}

# ── One scenario ──────────────────────────────────────────────────────

tick=$(getconf CLK_TCK)
# a / b, with one decimal.
div() { awk -v a="$1" -v b="$2" 'BEGIN { printf "%.1f", a / b }'; }
text="abcdefghij abcdefghij abcdefghij abcdefghij abcdefghij abcdefghij abcdefghij abcdefghij abcdefghij abcdefghi"

# run <name> <keys before typing, or - for no typing> [arguments of VYRON]
run() {
  local name=$1 keys=$2; shift 2
  local home; home=$(mktemp -d)
  mkdir -p "$home/config/vyron" "$home/data"
  printf '[layout]\nframe_times = true\n' > "$home/config/vyron/config.toml"
  local log=$home/data/vyron/logs/vyron.log
  local t0 t1 pid w
  t0=$(date +%s%N)
  XDG_CONFIG_HOME=$home/config XDG_DATA_HOME=$home/data "$bin" "$@" >/dev/null 2>&1 &
  pid=$!
  w=$(timeout 30 xdotool search --sync --onlyvisible --name VYRON 2>/dev/null | head -1 || true)
  t1=$(date +%s%N)
  cpu() { awk '{ print $14 + $15 }' "/proc/$pid/stat" 2>/dev/null || echo 0; }
  rss() { awk '/VmRSS/ { print int($2 / 1024) }' "/proc/$pid/status" 2>/dev/null || echo 0; }
  sleep 15
  local c15 r15 c20; c15=$(cpu); r15=$(rss)
  sleep 5
  c20=$(cpu)
  local per_key=- after=- frames=- p50=- p95=- c0 c1 c2 from
  if [ "$keys" != "-" ] && [ -n "$w" ]; then
    xdotool windowfocus "$w"; sleep 0.5
    # shellcheck disable=SC2086
    xdotool key $keys; sleep 2
    from=$(wc -l < "$log" 2>/dev/null || echo 0)
    c0=$(cpu)
    xdotool type --delay 30 "$text"
    sleep 3; c1=$(cpu)
    sleep 5; c2=$(cpu)
    # A frame after the rest writes down the last second of typing.
    xdotool mousemove --window "$w" 400 400; sleep 0.5; xdotool mousemove --window "$w" 410 410; sleep 1
    per_key=$(div $(((c1 - c0) * 1000)) $((tick * ${#text})))
    after=$(div $(((c2 - c1) * 100)) $((tick * 5)))
    # The seconds of frames from the typing on: their frames summed, the
    # middle of their p50, the worst of their p95.
    read -r frames p50 p95 < <(tail -n +"$((from + 1))" "$log" | grep 'vyron::frames: frames' |
      awk '{ for (i = 1; i <= NF; i++) { if ($i == "frames") n += $(i + 1); if ($i == "p50") m[k++] = $(i + 1); if ($i == "p95" && $(i + 1) > w) w = $(i + 1) } }
           END { if (k == 0) { print "0 - -"; exit }
                 for (i = 0; i < k; i++) for (j = i + 1; j < k; j++) if (m[j] < m[i]) { t = m[i]; m[i] = m[j]; m[j] = t }
                 print n, m[int((k - 1) / 2)], w }')
  fi
  [ -n "$w" ] && timeout 10 import -window "$w" "$dir/$name.png" 2>/dev/null || true
  local alive=oui
  kill -0 "$pid" 2>/dev/null || alive=NON
  local r_after; r_after=$(rss)
  kill "$pid" 2>/dev/null || true; sleep 1; kill -9 "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  rm -rf "$home"
  printf '| %s | %s | %s | %s | %s | %s | %s | %s | %s | %s | %s | %s |\n' \
    "$name" "$(((t1 - t0) / 1000000))" "$(div "$c15" "$tick")" "$r15" \
    "$(div $(((c20 - c15) * 100)) $((tick * 5)))" "$per_key" "$frames" "$p50" "$p95" \
    "$after" "$r_after" "$alive"
}

echo "| Scénario | Fenêtre (ms) | Processeur, 15 premières s (s) | Mémoire à 15 s (Mo) | Repos (%) | Par touche (ms) | Images pendant la frappe | p50 (ms) | p95 (ms) | 5 s après la frappe (%) | Mémoire après (Mo) | Vivant |"
echo "|---|---|---|---|---|---|---|---|---|---|---|---|"
for s in "${scenarios[@]}"; do
  case $s in
    vide) run vide - ;;
    petit) rust "$files/petit.rs" 2000; run petit ctrl+End "$files/petit.rs" ;;
    f5) rust "$files/f5.rs" 5242880; run f5 ctrl+End "$files/f5.rs" ;;
    f50) rust "$files/f50.rs" 52428800; run f50 ctrl+End "$files/f50.rs" ;;
    minifie) minified "$files/minifie.min.js"; run minifie End "$files/minifie.min.js" ;;
    ligne50) one_line_json "$files/ligne50.json"; run ligne50 "ctrl+Home End" "$files/ligne50.json" ;;
    depot) big_folder "$files/depot"; run depot - "$files/depot" ;;
    *) echo "unknown scenario: $s" >&2; exit 2 ;;
  esac
done
