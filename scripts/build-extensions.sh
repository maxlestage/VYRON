#!/usr/bin/env bash
# Builds the extensions that come with VYRON to WebAssembly, each as
# `extension.wasm` beside its `extension.toml`; and what runs those written
# in Rythme, which have nothing to build: `rythme/rythme.wasm.gz`.
#
#   scripts/build-extensions.sh          # builds them
#   scripts/build-extensions.sh --check  # fails if one differs from its build
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
target="${CARGO_TARGET_DIR:-$root/extensions/target}"
check=false
[[ "${1:-}" == "--check" ]] && check=true

# What Rythme says in Spanish, of the commit it is taken at. In a file kept
# here, so that this module builds without this script.
spanish="$root/extensions/rythme/es.txt"
sources="$(cd "$root/extensions" && cargo metadata --format-version 1 --locked |
  python3 -c 'import json, sys
packages = json.load(sys.stdin)["packages"]
print(next(p["manifest_path"] for p in packages if p["name"] == "rythme"))')"
sources="$(dirname "$sources")"
if $check; then
  if ! python3 -B "$root/scripts/rythme-spanish.py" "$sources" | cmp -s - "$spanish"; then
    echo "extensions/rythme/es.txt is not what Rythme says: run scripts/build-extensions.sh" >&2
    exit 1
  fi
else
  python3 -B "$root/scripts/rythme-spanish.py" "$sources" >"$spanish"
fi

rustup target add wasm32-unknown-unknown >/dev/null 2>&1 || true
# The paths of this machine are left out, so that the build is the same
# everywhere and can be checked.
# The sources of the standard library, when they are installed, are named
# as where they are not.
sysroot="$(rustc --print sysroot)"
commit="$(rustc -vV | sed -n 's/^commit-hash: //p')"
RUSTFLAGS="--remap-path-prefix=$root=/vyron --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$sysroot/lib/rustlib/src/rust=/rustc/$commit" \
  CARGO_TARGET_DIR="$target" cargo build --quiet --release --locked \
  --manifest-path "$root/extensions/Cargo.toml" --target wasm32-unknown-unknown

status=0
for dir in "$root"/extensions/*/; do
  # A program in Rythme is run as it is written.
  [[ -f "$dir/extension.toml" && -f "$dir/Cargo.toml" ]] || continue
  name="$(basename "$dir")"
  built="$target/wasm32-unknown-unknown/release/vyron_ext_${name//-/_}.wasm"
  if $check; then
    if ! cmp -s "$built" "$dir/extension.wasm"; then
      echo "extensions/$name/extension.wasm is not its build: run scripts/build-extensions.sh" >&2
      echo "  committed: $(wc -c <"$dir/extension.wasm") bytes, built: $(wc -c <"$built") bytes" >&2
      cmp "$built" "$dir/extension.wasm" >&2 || true
      status=1
    fi
  else
    cp "$built" "$dir/extension.wasm"
    echo "extensions/$name/extension.wasm: $(wc -c <"$dir/extension.wasm") bytes"
  fi
done

# It is in VYRON, so it is kept small. What is compared is what is in it: not
# every gzip writes the same bytes.
built="$target/wasm32-unknown-unknown/release/vyron_rythme.wasm"
kept="$root/extensions/rythme/rythme.wasm.gz"
if $check; then
  if ! gzip -dc "$kept" | cmp -s "$built" -; then
    echo "extensions/rythme/rythme.wasm.gz is not its build: run scripts/build-extensions.sh" >&2
    status=1
  fi
else
  gzip -9nc "$built" >"$kept"
  echo "extensions/rythme/rythme.wasm.gz: $(wc -c <"$kept") bytes, $(wc -c <"$built") once open"
fi
exit $status
