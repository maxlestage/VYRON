#!/usr/bin/env bash
# Builds the extensions that come with VYRON to WebAssembly, each as
# `extension.wasm` beside its `extension.toml`.
#
#   scripts/build-extensions.sh          # builds them
#   scripts/build-extensions.sh --check  # fails if one differs from its build
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
target="${CARGO_TARGET_DIR:-$root/extensions/target}"
check=false
[[ "${1:-}" == "--check" ]] && check=true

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
  [[ -f "$dir/extension.toml" ]] || continue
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
exit $status
