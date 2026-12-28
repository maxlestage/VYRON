#!/usr/bin/env bash
# Builds the installers of VYRON from a program already compiled.
#
#   scripts/installers.sh linux   BIN ARCH OUT   a .deb, a .rpm and an AppImage
#   scripts/installers.sh macos   BIN ARCH OUT   VYRON.app, in a .dmg
#   scripts/installers.sh windows EXE OUT        a .msi
#
# ARCH is x86_64 or aarch64. The installers are written in OUT, named after
# the version (scripts/package-version.sh: a trial one has its commit) and
# the architecture.
#
# Needs, for Linux: dpkg-deb, rpmbuild and appimagetool (APPIMAGETOOL, its
# path, or in the PATH); for macOS: codesign and hdiutil; for Windows: wixl
# (msitools), which runs on Linux.
set -euo pipefail
HERE=$(pwd)
cd "$(dirname "$0")/.."

VERSION=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
# A .app and a .msi take numbers alone, without the word of a preview
# (0.3.0-beta.1).
NUM_VERSION=${VERSION%%-*}
# What the names of the files say, and what Debian and RPM compare.
LABEL=$(scripts/package-version.sh)
PKG_VERSION=$(scripts/package-version.sh system)
SUMMARY="A code editor that helps you write, run and understand code"
DOCS=(README.md LICENSE crates/vyron-ui/fonts/SymbolsNerdFont-LICENSE
      crates/vyron-ui/fonts/Inter-LICENSE.txt crates/vyron-ui/fonts/JetBrainsMono-LICENSE.txt)

usage() { sed -n '2,16p' scripts/installers.sh >&2; exit 2; }
# Copies a file with its mode, making the folders on the way (install -D,
# which macOS does not have).
put() { mkdir -p "$(dirname "$3")"; cp "$2" "$3"; chmod "$1" "$3"; }
# A path given from where the script was started.
absolute() { case $1 in /*) echo "$1" ;; *) echo "$HERE/$1" ;; esac; }
# A program of a rehearsal of a release goes in no package, but those of the
# rehearsal: they are 0.0.x, below every version given to people.
packable() { case $VERSION in 0.0.*) ;; *) scripts/for-people.sh "$1" ;; esac; }

# The tree the Linux packages install: the program, its entry in the menus,
# its icons and its documents.
linux_tree() {
    local bin=$1 dir=$2
    put 755 "$bin" "$dir/usr/bin/vyron"
    put 644 packaging/linux/vyron.desktop "$dir/usr/share/applications/vyron.desktop"
    for size in 16 32 48 64 128 256 512; do
        put 644 "assets/icons/vyron-$size.png" \
            "$dir/usr/share/icons/hicolor/${size}x${size}/apps/vyron.png"
    done
    for doc in "${DOCS[@]}"; do
        put 644 "$doc" "$dir/usr/share/doc/vyron/$(basename "$doc")"
    done
}

linux() {
    local bin arch out work deb_arch
    bin=$(absolute "$1"); arch=$2; out=$(absolute "$3"); mkdir -p "$out"
    packable "$bin"
    case $arch in
        x86_64|amd64) arch=x86_64; deb_arch=amd64 ;;
        aarch64|arm64) arch=aarch64; deb_arch=arm64 ;;
        *) echo "unknown architecture: $arch" >&2; exit 2 ;;
    esac
    work=$(mktemp -d); trap 'rm -rf "$work"' RETURN

    # .deb: the libraries winit and wgpu open when the program starts are
    # named, since the program does not link them.
    local root=$work/deb
    linux_tree "$bin" "$root"
    cp LICENSE "$root/usr/share/doc/vyron/copyright"
    mkdir -p "$root/DEBIAN"
    cat > "$root/DEBIAN/control" <<EOF
Package: vyron
Version: $PKG_VERSION
Architecture: $deb_arch
Maintainer: Maxime Nathan Lestage <maxlestage@icloud.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6 (>= 2.39), libgcc-s1, libxkbcommon0, libvulkan1 | libegl1
Recommends: libxkbcommon-x11-0, libwayland-client0, libx11-6, libxcursor1, libxrandr2, libxi6, git
Section: devel
Priority: optional
Homepage: https://github.com/maxlestage/VYRON
Description: $SUMMARY
 VYRON is a code editor with an assistant, a terminal, Git, a debugger,
 language servers and tools that read the project: what changes most,
 who knows which code, which tests fail.
EOF
    dpkg-deb --root-owner-group -Zxz --build "$root" "$out/vyron_${LABEL}_${deb_arch}.deb" >/dev/null

    # .rpm: the same tree; rpm finds the libraries of the C library itself.
    local tree=$work/rpm-tree top=$work/rpm
    linux_tree "$bin" "$tree"
    mkdir -p "$top/SPECS"
    cat > "$top/SPECS/vyron.spec" <<EOF
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
Name: vyron
Version: $PKG_VERSION
Release: 1
Summary: $SUMMARY
License: LicenseRef-Proprietary
URL: https://github.com/maxlestage/VYRON
Requires: libxkbcommon
Recommends: libxkbcommon-x11, libwayland-client, (vulkan-loader or mesa-libEGL), git

%description
VYRON is a code editor with an assistant, a terminal, Git, a debugger,
language servers and tools that read the project: what changes most,
who knows which code, which tests fail.

%install
cp -a $tree/. %{buildroot}/

%files
/usr/bin/vyron
/usr/share/applications/vyron.desktop
/usr/share/icons/hicolor/*/apps/vyron.png
%doc /usr/share/doc/vyron
EOF
    rpmbuild -bb --quiet --target "$arch" --define "_topdir $top" \
        --define "_tmppath $work" "$top/SPECS/vyron.spec" >/dev/null
    cp "$top"/RPMS/*/vyron-*.rpm "$out/vyron-${LABEL}-1.${arch}.rpm"

    # AppImage: one file that runs without installing.
    local app=$work/VYRON.AppDir
    linux_tree "$bin" "$app"
    cp packaging/linux/vyron.desktop "$app/vyron.desktop"
    cp assets/icons/vyron-256.png "$app/vyron.png"
    ln -s vyron.png "$app/.DirIcon"
    ln -s usr/bin/vyron "$app/AppRun"
    local tool=${APPIMAGETOOL:-appimagetool}
    # The runtime put at the head of the AppImage: the one given
    # (APPIMAGE_RUNTIME, checked by whoever gives it), else appimagetool
    # downloads its own.
    local runtime=()
    if [ -n "${APPIMAGE_RUNTIME:-}" ]; then runtime=(--runtime-file "$APPIMAGE_RUNTIME"); fi
    ARCH=$arch APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream "${runtime[@]}" "$app" \
        "$out/VYRON-${LABEL}-${arch}.AppImage" >/dev/null 2>"$work/appimagetool.log" \
        || { cat "$work/appimagetool.log" >&2; exit 1; }
}

macos() {
    local bin arch out work
    bin=$(absolute "$1"); arch=$2; out=$(absolute "$3"); mkdir -p "$out"
    packable "$bin"
    case $arch in
        x86_64|amd64) arch=x86_64 ;;
        aarch64|arm64) arch=arm64 ;;
        *) echo "unknown architecture: $arch" >&2; exit 2 ;;
    esac
    work=$(mktemp -d); trap 'rm -rf "$work"' RETURN

    local app=$work/dmg/VYRON.app
    put 755 "$bin" "$app/Contents/MacOS/vyron"
    sed "s/@VERSION@/$NUM_VERSION/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
    put 644 assets/icons/vyron.icns "$app/Contents/Resources/vyron.icns"
    for doc in "${DOCS[@]}"; do
        put 644 "$doc" "$app/Contents/Resources/$(basename "$doc")"
    done
    # Sealed without an identity (ad hoc): a Mac on Apple silicon runs no
    # program that is not sealed at all.
    codesign --force --deep --sign - "$app"
    ln -s /Applications "$work/dmg/Applications"
    local dmg=$out/VYRON-${LABEL}-${arch}.dmg
    # Told how big the disk is: the size hdiutil guesses is sometimes too small
    # for what it holds ("No space left on device"). What stays empty takes
    # nothing once compressed. It is tried again, bigger, as it also finds the
    # system busy at times. Never `makehybrid`: its files no longer match their
    # seal.
    local attempt size
    size=$(du -sm "$work/dmg" | cut -f1)
    for attempt in 1 2 3 4; do
        hdiutil create -volname VYRON -srcfolder "$work/dmg" -fs HFS+ \
            -size "$((size * (attempt + 1) + 32))m" -ov -format UDZO "$dmg" && return
        echo "hdiutil could not make $dmg (attempt $attempt)" >&2
        sleep 5
    done
    df -h "$work" >&2
    return 1
}

windows() {
    local exe out work
    exe=$(absolute "$1"); out=$(absolute "$2"); mkdir -p "$out"
    packable "$exe"
    work=$(mktemp -d); trap 'rm -rf "$work"' RETURN
    cp "$exe" "$work/vyron.exe"
    cp assets/icons/vyron.ico "$work/vyron.ico"
    for doc in "${DOCS[@]}"; do cp "$doc" "$work/"; done
    wixl -a x64 -D Version="$NUM_VERSION" -D Label="$LABEL" -D Source="$work" \
        -o "$out/VYRON-${LABEL}-x86_64.msi" packaging/windows/vyron.wxs
}

case ${1:-} in
    linux) [ $# = 4 ] || usage; linux "$2" "$3" "$4" ;;
    macos) [ $# = 4 ] || usage; macos "$2" "$3" "$4" ;;
    windows) [ $# = 3 ] || usage; windows "$2" "$3" ;;
    *) usage ;;
esac
