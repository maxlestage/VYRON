# Install VYRON

**English** · [Français](../fr/install.md) · [Español](../es/install.md) · [All guides](../../../README.md#guides)

VYRON runs on Linux (x86_64 and ARM), Windows and macOS (Apple silicon and Intel).

## Get it

Releases are on the [releases page](https://github.com/maxlestage/VYRON/releases), with their notes and a `SHA256SUMS` file. Between releases, each run of the `CI` workflow on GitHub carries the same files, under Artifacts.

| System | File | How |
| --- | --- | --- |
| Debian, Ubuntu | `vyron_<version>_amd64.deb`, `_arm64.deb` | `sudo apt install ./vyron_….deb` |
| Fedora, openSUSE | `vyron-<version>-1.x86_64.rpm`, `.aarch64.rpm` | `sudo dnf install ./vyron-….rpm` |
| Any Linux | `VYRON-<version>-x86_64.AppImage`, `-aarch64.AppImage` | `chmod +x`, then open it |
| macOS | `VYRON-<version>-arm64.dmg`, `-x86_64.dmg` | open it, drag VYRON into Applications |
| Windows | `VYRON-<version>-x86_64.msi` | open it; VYRON goes in the Start menu |

The program alone is there too (`.tar.gz`, or `.zip` for Windows). Linux needs glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40 and later).

## The first opening

The installers are not signed yet:

- **macOS** asks to confirm: *System Settings › Privacy & Security › Open Anyway*, or `xattr -cr /Applications/VYRON.app`.
- **Windows** may show SmartScreen: *More info*, then *Run anyway*.

## Update and remove

A newer package replaces the older one: install it the same way. `vyron --version` says which one you have. To remove it: `sudo apt remove vyron`, `sudo dnf remove vyron`, Settings › Apps on Windows, or the bin on macOS.

Your settings stay in your settings folder (`~/.config/vyron` on Linux, `~/Library/Application Support/dev.vyron.VYRON` on macOS).

## Versions

VYRON is numbered `0.x` until 1.0. A version with a `-` (`0.3.0-beta.1`) is a preview; the stable version that follows replaces it.
