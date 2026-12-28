#!/usr/bin/env python3
"""How long VYRON makes a person wait, measured from outside:

    scripts/delais.py path/to/vyron OUT.json [--only NAME…]
    scripts/delais.py --against KEPT.json path/to/vyron OUT.json

For each thing done (a key typed, the palette, going to a file, the graph
of a project, the card of a function in it, opening a small project, taking a session back), the time
from the key or the launch to the picture on the screen, many times: half
of them took less than `p50`, 95 in 100 less than `p95`. The projects are
made here, the same at each run: docs/quality/performance-targets.md says
which, and what VYRON aims at.

`--against` compares the times of OUT.json with those kept (the CI:
packaging/delais.json). What takes twice as long is measured again, and is
an alert when it still does: the machine may have been busy once.

Linux only: needs Xvfb, xdotool (its libXtst sends the keys) and Mesa. The
keys go to the screen like those of a keyboard, and the picture is read
from the memory of Xvfb (scripts/mesures-site.py). No graphics card: the
drawing by the processor counts, and a real computer is faster.
"""

import argparse
import ctypes
import importlib.util
import json
import math
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
from collections import Counter
from pathlib import Path

_spec = importlib.util.spec_from_file_location("mesures_site", Path(__file__).with_name("mesures-site.py"))
screens = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(screens)

# What is done, how many times, and the milliseconds aimed at.
DONE = {
    "frappe": (100, 50),
    "palette": (40, 100),
    "fichier": (40, 250),
    "graphe": (60, 100),
    "fiche": (40, 100),
    "projet": (20, 2000),
    "reprise": (20, 3000),
}
# A time is an alert past so many times the one kept, and by more than a
# few pictures: the machines of GitHub are not all as fast.
SLOWER, AT_LEAST = 2.0, 30.0
# How long the picture has to stay the same to be the last one, in seconds.
STILL = 0.6


class Keys:
    """A keyboard and a wheel, as the screen sees them."""

    def __init__(self, display):
        self.x = ctypes.CDLL("libX11.so.6")
        self.test = ctypes.CDLL("libXtst.so.6")
        self.x.XOpenDisplay.restype = ctypes.c_void_p
        self.x.XStringToKeysym.restype = ctypes.c_ulong
        self.at = ctypes.c_void_p(self.x.XOpenDisplay(display.encode()))
        if not self.at:
            raise SystemExit(f"no screen {display}")

    def _key(self, name, down):
        code = self.x.XKeysymToKeycode(self.at, ctypes.c_ulong(self.x.XStringToKeysym(name.encode())))
        self.test.XTestFakeKeyEvent(self.at, code, down, ctypes.c_ulong(0))

    def press(self, *names):
        """The keys together; the time the last one went down."""
        for name in names[:-1]:
            self._key(name, 1)
        self.x.XFlush(self.at)
        start = time.monotonic()
        self._key(names[-1], 1)
        self.x.XFlush(self.at)
        for name in reversed(names):
            self._key(name, 0)
        self.x.XFlush(self.at)
        return start

    def wheel(self, button):
        start = time.monotonic()
        for down in (1, 0):
            self.test.XTestFakeButtonEvent(self.at, button, down, ctypes.c_ulong(0))
        self.x.XFlush(self.at)
        return start


    def click(self, x, y):
        """A click there on the screen; when it was made."""
        self.test.XTestFakeMotionEvent(self.at, -1, x, y, ctypes.c_ulong(0))
        self.x.XFlush(self.at)
        time.sleep(0.05)
        return self.wheel(1)


def pictures(screen, start, longest, still=STILL):
    """The pictures from `start` until one stays, with their times."""
    found = [(0.0, screen.look())]
    while (at := time.monotonic() - start) < longest:
        picture = screen.look()
        if picture != found[-1][1]:
            found.append((at, picture))
        elif len(found) > 1 and at - found[-1][0] > still:
            break
        time.sleep(0.001)
    return found


def alike(a, b):
    """The same picture, but for the cursor that blinks in a field."""
    return a == b or sum(x != y for x, y in zip(screens.pixels(a), screens.pixels(b), strict=True)) < 40


def settled(screen, longest=20.0, still=1.0):
    """Waits until nothing moves."""
    start = changed = time.monotonic()
    last = screen.look()
    while (now := time.monotonic()) - start < longest:
        picture = screen.look()
        if not alike(picture, last):
            last, changed = picture, now
        elif now - changed > still:
            return
        time.sleep(0.01)
    raise SystemExit("the picture never stays still")


def first(found):
    """The first change: a key typed is seen in it."""
    return found[1][0] if len(found) > 1 else None


def whole(found, least=1):
    """When (nearly) all that was to change had: a list, a window. Its
    ground does not count, it comes first and fills most of it. None when
    fewer points than `least` changed: a cursor that blinks, a line lit under
    the pointer are not what was waited for."""
    if len(found) < 2:
        return None
    before, last = screens.pixels(found[0][1]), screens.pixels(found[-1][1])
    moved = [i for i, p in enumerate(last) if p != before[i]]
    if len(moved) < least:
        return None
    ground = Counter(last[i] for i in moved).most_common(1)[0][0]
    moved = [i for i in moved if last[i] != ground] or moved
    for at, picture in found[1:]:
        now = screens.pixels(picture)
        if sum(now[i] == last[i] for i in moved) >= screens.DRAWN * len(moved):
            return at
    return found[-1][0]


def rank(times, part):
    """The smallest time with at least this part of them at or below it."""
    times = sorted(times)
    return times[max(math.ceil(part * len(times)) - 1, 0)]


def project(folder, modules):
    """A Rust project of so many modules, each using some of the others."""
    source = folder / "src"
    if (folder / "Cargo.toml").exists():
        return folder
    dice = random.Random(modules)
    groups = max(modules // 25, 1)
    for group in range(groups):
        (source / f"part{group}").mkdir(parents=True)
    names = [f"part{n % groups}::module{n}" for n in range(modules)]
    for n, name in enumerate(names):
        used = sorted(dice.sample(range(n), min(n, 3)))
        lines = [f"use crate::{names[u]}::value{u};" for u in used] + [""]
        for i in range(20):
            lines += [f"/// The value {i} of the module {n}.", f"pub fn value{n if i == 0 else f'{n}_{i}'}(x: u32) -> u32 {{", f"    x + {i}", "}", ""]
        (source / (name.replace("::", "/") + ".rs")).write_text("\n".join(lines))
    for group in range(groups):
        inside = [f"pub mod module{n};" for n in range(modules) if n % groups == group]
        (source / f"part{group}" / "mod.rs").write_text("\n".join(inside) + "\n")
    (source / "main.rs").write_text("".join(f"mod part{g};\n" for g in range(groups)) + "\nfn main() {}\n")
    (folder / "README.md").write_text("# A project to measure\n")
    (folder / "Cargo.toml").write_text('[package]\nname = "measured"\nversion = "0.1.0"\nedition = "2024"\n')
    return folder


def history(folder):
    """The project, in a Git of thirty commits."""
    if (folder / ".git").exists():
        return folder

    def git(*words):
        who = ["-c", "user.name=Nora Petit", "-c", "user.email=nora@example.com", "-c", "commit.gpgsign=false"]
        subprocess.run(["git", "-C", str(folder), *who, *words], check=True, stdout=subprocess.DEVNULL)

    git("init", "-q")
    git("add", "-A")
    git("commit", "-qm", "Start the project")
    source = folder / "src"
    for i in range(29):
        for path in sorted(source.glob(f"part{i % 20}/module*.rs")):
            path.write_text(path.read_text().replace("    x + ", f"    {i} + x + ", 1 + i % 5))
        git("commit", "-qam", f"Count otherwise, {i}")
    return folder


class Vyron:
    """VYRON, with a home of its own, kept from a launch to the next."""

    def __init__(self, program, screen, home, trusted, files=()):
        self.program, self.screen, self.home = program, screen, Path(home)
        (self.home / "config/vyron").mkdir(parents=True)
        (self.home / "data/vyron").mkdir(parents=True)
        (self.home / "config/vyron/config.toml").write_text("[editor]\ncursor_blink = false\n")
        quoted = json.dumps(str(trusted))
        state = f"version = 1\nreopen = {quoted}\nrecent_folders = [{quoted}]\ntrusted_folders = [{quoted}]\n"
        if files:
            state += f"\n[[session]]\nfolder = {quoted}\nactive = {len(files) - 1}\n"
            for file in files:
                state += f"\n[[session.file]]\npath = {json.dumps(str(file))}\nline = 3\ncolumn = 0\n"
        (self.home / "data/vyron/state.toml").write_text(state)
        self.process = None

    def start(self, *paths):
        env = {
            "HOME": str(self.home),
            "PATH": "/usr/bin:/bin",
            "DISPLAY": self.screen.display,
            "XDG_CONFIG_HOME": str(self.home / "config"),
            "XDG_DATA_HOME": str(self.home / "data"),
            "XDG_RUNTIME_DIR": str(self.home),
            "LANG": "C.UTF-8",
        }
        start = time.monotonic()
        self.process = subprocess.Popen(
            [self.program, *map(str, paths)], env=env, cwd=self.home, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
        )
        self.env = env
        return start

    def ready(self, *paths):
        """Started, still, and listening to the keyboard."""
        self.start(*paths)
        window = subprocess.check_output(
            ["timeout", "30", "xdotool", "search", "--sync", "--onlyvisible", "--name", "VYRON"], env=self.env, text=True
        ).split()[0]
        settled(self.screen)
        subprocess.run(["xdotool", "windowfocus", "--sync", window], env=self.env, check=True)
        subprocess.run(["xdotool", "mousemove", "--window", window, "640", "420"], env=self.env, check=True)
        settled(self.screen)

    def stop(self):
        if self.process.poll() is not None:
            raise SystemExit("VYRON stopped by itself")
        self.process.terminate()
        self.process.wait()
        # The next one starts on an empty screen.
        settled(self.screen, still=0.3)


def typed(vyron, keys, times, folder):
    vyron.ready(folder, folder / "src/long.rs")
    found = []
    for i in range(times):
        found.append(first(pictures(vyron.screen, keys.press("abcdefghij"[i % 10]), 2.0, 0.15)))
        time.sleep(random.Random(i).uniform(0.0, 0.03))
    return found


def palette(vyron, keys, times, folder):
    vyron.ready(folder)
    found = []
    for _ in range(times):
        found.append(whole(pictures(vyron.screen, keys.press("Control_L", "Shift_L", "p"), 1.5)))
        keys.press("Escape")
        settled(vyron.screen, still=0.3)
    return found


def to_file(vyron, keys, times, folder):
    vyron.ready(folder)
    keys.press("Control_L", "p")
    settled(vyron.screen)
    found = []
    for i in range(times):
        # A letter more, a letter less: the list is another each time.
        key = "m" if i % 2 == 0 else "BackSpace"
        found.append(whole(pictures(vyron.screen, keys.press(key), 1.5)))
    return found


def graph(vyron, keys, times, folder):
    to_graph(vyron, keys, folder)
    found = []
    for i in range(times):
        found.append(first(pictures(vyron.screen, turned(keys, i), 3.0, 0.3)))
        settled(vyron.screen, still=0.2)
    return found


def to_graph(vyron, keys, folder):
    vyron.ready(folder)
    keys.press("Control_L", "Shift_L", "p")
    settled(vyron.screen, still=0.3)
    subprocess.run(["xdotool", "type", "--delay", "40", "project graph"], env=vyron.env, check=True)
    settled(vyron.screen, still=0.5)
    keys.press("Return")
    settled(vyron.screen, longest=60.0, still=2.0)


# The points a card changes, at the least.
CARD = 5000


def card(vyron, keys, times, folder):
    """A function found, clicked: its code, its past, its tests, its links."""
    to_graph(vyron, keys, folder)
    keys.click(1080, 145)
    settled(vyron.screen, still=0.3)
    subprocess.run(["xdotool", "type", "--delay", "40", "value49"], env=vyron.env, check=True)
    settled(vyron.screen, still=0.5)
    found = []
    for i in range(times):
        found.append(whole(pictures(vyron.screen, keys.click(960, 238 + 21 * (i % 7)), 3.0), CARD))
        # Back to what was found.
        keys.click(1060, 256)
        settled(vyron.screen, still=0.3)
    return found


def turned(keys, i):
    """Closer ten times, then further ten times."""
    return keys.wheel(4 if i // 10 % 2 == 0 else 5)


def launched(vyron, times, *paths):
    found = []
    # The first one reads the disk and writes the index: not counted.
    for i in range(times + 1):
        start = vyron.start(*paths)
        time = whole(pictures(vyron.screen, start, 15.0, 1.5))
        if i > 0:
            found.append(time)
        vyron.stop()
    return found


def measured(program, folder, names):
    small, middle, wide = (project(folder / f"projet-{n}", n) for n in (50, 500, 5000))
    long = project(folder / "projet-long", 50)
    kept = history(project(folder / "projet-commits", 500)) if "fiche" in names else None
    screens.write_file(long / "src/long.rs", 10_000)
    measures = []
    for name in names:
        times, aim = DONE[name]
        with tempfile.TemporaryDirectory() as home, tempfile.TemporaryDirectory() as frame:
            screen = screens.Screen(frame)
            try:
                keys = Keys(screen.display)
                on = {"fichier": wide, "graphe": middle, "fiche": kept, "frappe": long}.get(name, small)
                files = [small / f"src/part{n % 2}/module{n}.rs" for n in range(10)] if name == "reprise" else []
                vyron = Vyron(program, screen, home, on, files)
                if name == "projet":
                    found = launched(vyron, times, on)
                elif name == "reprise":
                    found = launched(vyron, times)
                else:
                    found = {"frappe": typed, "palette": palette, "fichier": to_file, "graphe": graph, "fiche": card}[name](
                        vyron, keys, times, on
                    )
                    if where := os.environ.get("DELAIS_IMAGES"):
                        subprocess.run(["import", "-display", screen.display, "-window", "root", f"{where}/{name}.png"])
                    vyron.stop()
            finally:
                screen.close()
        if any(time is None for time in found):
            raise SystemExit(f"{name}: nothing changed on the screen {sum(t is None for t in found)} times in {times}")
        found = [time * 1000 for time in found]
        one = {"nom": name, "fois": times, "p50": round(rank(found, 0.5), 1), "p95": round(rank(found, 0.95), 1), "objectif": aim}
        print(f"{name}: {one['p50']} ms, 95 in 100 under {one['p95']} ms, the longest {max(found):.1f} ms", file=sys.stderr)
        measures.append(one)
    return measures


def slower(kept, now):
    """What takes far longer than the times kept."""
    before = {one["nom"]: one["p95"] for one in kept}
    said = []
    for one in now:
        was = before.get(one["nom"])
        if was is None:
            said.append(f"{one['nom']}: no time kept")
        elif one["p95"] > max(was * SLOWER, was + AT_LEAST):
            said.append(f"{one['nom']}: 95 in 100 under {one['p95']} ms, {was} ms kept")
    said += [f"{name}: not measured" for name in before if name not in {one["nom"] for one in now}]
    return said


def main():
    parser = argparse.ArgumentParser(description="How long VYRON makes a person wait.")
    parser.add_argument("program")
    parser.add_argument("out")
    parser.add_argument("--only", nargs="+", choices=list(DONE), default=list(DONE))
    parser.add_argument("--against", metavar="KEPT.json", help="compare the times of `out` with those kept")
    asked = parser.parse_args()
    for tool in ["Xvfb", "xdotool"]:
        if not shutil.which(tool):
            parser.error(f"{tool} is needed")
    folder = Path(os.environ.get("MESURES_DIR", screens.ROOT / "target/mesures")).resolve() / "delais"
    folder.mkdir(parents=True, exist_ok=True)
    program = str(Path(asked.program).resolve())
    if asked.against:
        kept, now = (json.loads(Path(p).read_text()) for p in (asked.against, asked.out))
        if late := [one["nom"] for one in now if slower([k for k in kept if k["nom"] == one["nom"]], [one])]:
            print(f"slow, measured again: {', '.join(late)}", file=sys.stderr)
            again = {one["nom"]: one for one in measured(program, folder, late)}
            now = [again.get(one["nom"], one) for one in now]
        said = slower(kept, now)
        print("\n".join(f"::error::{what}" for what in said) or "as fast as before")
        sys.exit(1 if said else 0)
    measures = measured(program, folder, asked.only)
    Path(asked.out).write_text(json.dumps(measures, indent=2) + "\n")


if __name__ == "__main__":
    main()
