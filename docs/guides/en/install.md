# Install VYRON

**English** · [Français](../fr/install.md) · [Español](../es/install.md) · [All guides](../../../README.md#guides)

VYRON runs on Linux (x86_64 and ARM), Windows and macOS (Apple silicon and Intel).

## Get it

Releases will be on the [releases page](https://github.com/maxlestage/VYRON/releases), with their notes and a `SHA256SUMS` file; the first one is not out yet. Meanwhile, each run of the `CI` workflow on GitHub carries the same files, under Artifacts. The names of these trial packages also hold their commit, the exact state of the code: `vyron_0.1.0-abc1234_amd64.deb`.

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

- **macOS** first refuses to open VYRON: *System Settings › Privacy & Security › Open Anyway*, or `xattr -cr /Applications/VYRON.app`.
- **Windows** may show SmartScreen: *More info*, then *Run anyway*.

## Update and remove

VYRON looks for a new version by itself when it starts, then once a day (Preferences › Updates to stop it or to get previews too), and offers it in the status bar; Help › Check for Updates… does it at once. Nothing is downloaded or installed without your consent.

The list of files of a version is signed with the key of VYRON and each file is checked (SHA-256) before it is installed: a version signed with another key is not offered. The program of an archive or an AppImage is replaced, then VYRON starts again; for a `.dmg`, an `.msi`, a `.deb` or an `.rpm`, the new installer is downloaded to Downloads and opens. Close VYRON before you finish installing.

This list expires a year after it is signed: a version whose list expired is not offered; download VYRON from its website then.

A newer package can also be installed by hand, the same way as the first. *Help › About VYRON*, or `vyron --version`, says which one you have: the version, the commit and its date. To remove it: `sudo apt remove vyron`, `sudo dnf remove vyron`, Settings › Apps on Windows, or the bin on macOS.

Your settings stay in your settings folder (`~/.config/vyron` on Linux, `~/Library/Application Support/dev.vyron.VYRON` on macOS).

## Versions

VYRON is numbered `0.x` until 1.0. A version with a `-` (`0.3.0-beta.1`) is a preview; the stable version that follows replaces it. A preview is offered the next ones of the same number, then the stable version.
