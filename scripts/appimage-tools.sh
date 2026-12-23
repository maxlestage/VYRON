#!/usr/bin/env bash
# Downloads what makes an AppImage (scripts/installers.sh), for the
# architecture of this computer:
#
#   scripts/appimage-tools.sh DIR   DIR/appimagetool and DIR/appimage-runtime
#
# The runtime is what appimagetool puts at the head of the AppImage. Each is
# of a version given and checked by its SHA-256: what makes the AppImage,
# which is then signed, is never whatever the network gives that day.
set -euo pipefail
[ $# = 1 ] || { sed -n '2,9p' "$0" >&2; exit 2; }
arch=$(uname -m)
case $arch in
    x86_64)
        tool_sum=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
        runtime_sum=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
    aarch64)
        tool_sum=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
        runtime_sum=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
    *) echo "unknown architecture: $arch" >&2; exit 2 ;;
esac
mkdir -p "$1"
curl -fsSL -o "$1/appimagetool" \
    "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage"
curl -fsSL -o "$1/appimage-runtime" \
    "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch"
echo "$tool_sum  $1/appimagetool" | sha256sum -c -
echo "$runtime_sum  $1/appimage-runtime" | sha256sum -c -
chmod +x "$1/appimagetool"
