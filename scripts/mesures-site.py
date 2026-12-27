#!/usr/bin/env python3
"""The measures the website shows (site/mesures.json), made from a program:

    scripts/mesures-site.py path/to/vyron OUT.json --delays DELAYS.json [--commit SHA] [--launches 5]
    scripts/mesures-site.py --check FILE.json

Opens VYRON on nothing, then on files of more and more lines, five times
each, and times it from the launch to the moment the picture is on screen.
Then has scripts/mesures.sh type in it. The times a person waits are those
scripts/delais.py wrote in DELAYS.json just before. `--check` says whether a file is
one the website can show: pages.yml asks before it uses one.

Linux only: needs Xvfb, xdotool and Mesa. The picture is read from the
memory of Xvfb, every few milliseconds: nothing is added to VYRON, and
looking at the screen does not slow it down. The time is that of the first
picture with (nearly) all the last one shows. Language servers are kept
out: they are not VYRON, and not the same on each machine.
"""

import argparse
import datetime
import json
import mmap
import os
import platform
import re
import shutil
import statistics
import struct
import subprocess
import sys
import tempfile
import time
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WIDTH, HEIGHT = 1280, 820
MIB = 1 << 20
# The files opened, by their lines, and those VYRON refuses: past its limit.
SIZES = {"l10k": 10_000, "l100k": 100_000, "l1m": 1_000_000, "l3m": 3_000_000}
REFUSED = {"l3m"}
# How long each launch is watched, in seconds, and how often.
WATCHED, EVERY = 8.0, 0.005
# The part of what the last picture draws that has to be there.
DRAWN = 0.95
# What scripts/mesures.sh types in, and the columns of its table kept here.
SCENARIOS = ["vide", "petit", "f5", "f50", "minifie", "ligne50", "depot"]
COLUMNS = {3: "memoire", 4: "repos", 5: "touche", 7: "p50", 8: "p95"}
TYPED = {"petit", "f5", "f50", "minifie", "ligne50"}
# What scripts/delais.py times.
DELAYS = ["frappe", "palette", "fichier", "graphe", "fiche", "projet", "reprise"]


class Screen:
    """The screen of an Xvfb of its own, read from its memory."""

    def __init__(self, folder):
        read, write = os.pipe()
        self.server = subprocess.Popen(
            ["Xvfb", "-displayfd", str(write), "-screen", "0", f"{WIDTH}x{HEIGHT}x24", "-fbdir", folder],
            pass_fds=[write],
            stderr=subprocess.DEVNULL,
        )
        os.close(write)
        with os.fdopen(read) as said:
            number = said.readline().strip()
        if not number:
            raise SystemExit("Xvfb did not start")
        self.display = f":{number}"
        with open(Path(folder) / "Xvfb_screen0", "rb") as f:
            self.memory = mmap.mmap(f.fileno(), 0, prot=mmap.PROT_READ)
        # The file is an XWD: its header, its colours, then its pixels.
        header = struct.unpack(">25I", self.memory[:100])
        self.pixels = header[0] + header[19] * 12
        self.line = header[12]
        if header[11] != 32:
            raise SystemExit(f"{header[11]} bits a pixel, not 32")

    def look(self):
        """One line of pixels out of ten: all that is needed to compare."""
        start, line = self.pixels, self.line
        return b"".join(
            self.memory[start + y * line : start + y * line + WIDTH * 4] for y in range(5, HEIGHT, 10)
        )

    def close(self):
        self.memory.close()
        self.server.terminate()
        self.server.wait()


def pixels(picture):
    return struct.unpack(f"<{len(picture) // 4}I", picture)


def drawn_at(pictures):
    """When what the last picture draws was there, of `(time, picture)`."""
    last = pixels(pictures[-1][1])
    ground = Counter(last).most_common(1)[0][0]
    ink = [i for i, p in enumerate(last) if p != ground]
    if len(ink) < 500:
        raise SystemExit("nothing was drawn")
    for at, picture in pictures:
        now = pixels(picture)
        if sum(now[i] == last[i] for i in ink) >= DRAWN * len(ink):
            return at
    raise AssertionError("the last picture is like itself")


def launch(program, screen, files):
    """Opens VYRON once: the milliseconds to its picture, its mebibytes."""
    with tempfile.TemporaryDirectory() as home:
        config = Path(home) / "config" / "vyron"
        config.mkdir(parents=True)
        (config / "config.toml").write_text("[editor]\ncursor_blink = false\n")
        env = {
            "HOME": home,
            "PATH": "/usr/bin:/bin",
            "DISPLAY": screen.display,
            "XDG_CONFIG_HOME": f"{home}/config",
            "XDG_DATA_HOME": f"{home}/data",
            "XDG_RUNTIME_DIR": home,
            "LANG": "C.UTF-8",
        }
        pictures = [(0.0, screen.look())]
        start = time.monotonic()
        vyron = subprocess.Popen(
            [program, *files], env=env, cwd=home, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
        )
        try:
            while (at := time.monotonic() - start) < WATCHED:
                picture = screen.look()
                if picture != pictures[-1][1]:
                    pictures.append((at, picture))
                time.sleep(EVERY)
            if vyron.poll() is not None:
                raise SystemExit(f"VYRON stopped by itself on {files or 'nothing'}")
            status = Path(f"/proc/{vyron.pid}/status").read_text()
            memory = int(re.search(r"VmRSS:\s+(\d+)", status)[1]) / 1024
        finally:
            vyron.terminate()
            vyron.wait()
    time.sleep(0.3)
    return drawn_at(pictures) * 1000, memory


def write_file(path, lines):
    """Rust of so many lines, the same at each run."""
    if path.exists():
        return
    words = "fn let mut ref use self pub impl match crate some none option result value struct".split()
    n = len(words)
    with open(path, "w") as f:
        f.write("fn main() {\n")
        for i in range(lines - 2):
            a, b, c = words[i % n], words[i * 7 % n], words[i * 5 % n]
            f.write(f'    let v{i} = {a}({i}, "{b}{b}{b}"); // {c}\n')
        f.write("}\n")


def openings(program, folder, launches):
    files = folder / "ouvertures"
    files.mkdir(parents=True, exist_ok=True)
    found = []
    with tempfile.TemporaryDirectory() as frame:
        screen = Screen(frame)
        try:
            launch(program, screen, [])  # Read from the disk once, not counted.
            for name in ["vide", *SIZES]:
                path = files / f"{name}.rs"
                if name != "vide":
                    write_file(path, SIZES[name])
                runs = [launch(program, screen, [] if name == "vide" else [str(path)]) for _ in range(launches)]
                one = {
                    "nom": name,
                    "ms": round(statistics.median(ms for ms, _ in runs)),
                    "memoire": round(statistics.median(memory for _, memory in runs)),
                }
                if name != "vide":
                    one["octets"] = path.stat().st_size
                print(f"{name}: {one['ms']} ms ({', '.join(f'{ms:.0f}' for ms, _ in runs)}), {one['memoire']} MiB", file=sys.stderr)
                found.append(one)
        finally:
            screen.close()
    return found


def scenarios(program, folder):
    """The table of scripts/mesures.sh, as numbers."""
    with tempfile.TemporaryDirectory() as home:
        # A home of its own: VYRON also looks for language servers in the
        # usual folders of the real one (~/.cargo/bin).
        env = {**os.environ, "HOME": home, "PATH": "/usr/bin:/bin", "MESURES_DIR": str(folder)}
        env.pop("DISPLAY", None)
        table = subprocess.run(
            [str(ROOT / "scripts/mesures.sh"), program, *SCENARIOS], env=env, check=True, stdout=subprocess.PIPE, text=True
        ).stdout
    print(table, file=sys.stderr)
    found = []
    for line in table.splitlines()[2:]:
        cells = [c.strip() for c in line.strip("|").split("|")]
        if cells[-1] != "oui":
            raise SystemExit(f"VYRON stopped by itself: {cells[0]}")
        one = {"nom": cells[0]}
        one.update({name: float(cells[i]) for i, name in COLUMNS.items() if cells[i] != "-"})
        found.append(one)
    return found


def machine():
    model = re.search(r"model name\s*:\s*(.+)", Path("/proc/cpuinfo").read_text())
    name = re.sub(r"\((R|TM)\)|@.*|\bCPU\b|\bProcessor\b|\b\d+-Core\b", "", model[1] if model else "")
    return {
        "systeme": f"Linux {platform.machine()}",
        "processeur": " ".join(re.sub(r"[^\w .+-]", "", name).split()),
        "coeurs": os.cpu_count(),
        "github": os.environ.get("GITHUB_ACTIONS") == "true",
    }


def problems(m):
    """What keeps the website from showing these measures."""
    found = []

    def number(where, name, low, high):
        value = where.get(name) if isinstance(where, dict) else None
        if isinstance(value, bool) or not isinstance(value, (int, float)) or not low <= value <= high:
            found.append(f"{name}: {value!r}")

    def words(where, name, pattern):
        value = where.get(name) if isinstance(where, dict) else None
        if not isinstance(value, str) or not re.fullmatch(pattern, value, re.ASCII):
            found.append(f"{name}: {value!r}")

    def keys(where, known):
        if not isinstance(where, dict) or set(where) - set(known):
            found.append(f"not only {known}")

    keys(m, ["version", "commit", "date", "lancements", "machine", "programme", "ouvertures", "scenarios", "delais"])
    if not isinstance(m, dict):
        return found
    words(m, "version", r"\d{1,4}\.\d{1,4}\.\d{1,4}(-[a-z0-9.]{1,20})?")
    words(m, "commit", r"[0-9a-f]{7}")
    words(m, "date", r"20\d\d-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])")
    number(m, "lancements", 1, 99)
    number(m, "programme", MIB, 1024 * MIB)
    box = m.get("machine")
    keys(box, ["systeme", "processeur", "coeurs", "github"])
    words(box, "systeme", r"Linux [a-z0-9_]{1,16}")
    words(box, "processeur", r"[\w .+-]{0,60}")
    number(box, "coeurs", 1, 1024)
    if not isinstance(box, dict) or not isinstance(box.get("github"), bool):
        found.append("github")

    def named(part, names):
        rows = m.get(part)
        if not isinstance(rows, list) or [r.get("nom") if isinstance(r, dict) else None for r in rows] != names:
            found.append(f"{part}: not {names}")
            return []
        return rows

    for row in named("ouvertures", ["vide", *SIZES]):
        keys(row, ["nom", "ms", "memoire", "octets"])
        number(row, "ms", 1, 60_000)
        number(row, "memoire", 1, 64 * 1024)
        if row["nom"] != "vide":
            number(row, "octets", 1, 1 << 40)
    for row in named("scenarios", SCENARIOS):
        keys(row, ["nom", *COLUMNS.values()])
        number(row, "memoire", 1, 64 * 1024)
        number(row, "repos", 0, 100_000)
        for name in ["touche", "p50", "p95"] if row["nom"] in TYPED else []:
            number(row, name, 0, 60_000)
    for row in named("delais", DELAYS):
        keys(row, ["nom", "fois", "p50", "p95", "objectif"])
        number(row, "fois", 20, 10_000)
        for name in ["p50", "p95", "objectif"]:
            number(row, name, 0, 60_000)
    return found


def check(path):
    try:
        found = problems(json.loads(Path(path).read_text()))
    except (OSError, ValueError, RecursionError) as e:
        found = [str(e)]
    for problem in found:
        print(f"{path}: {problem}", file=sys.stderr)
    return not found


def main():
    parser = argparse.ArgumentParser(description="The measures the website shows.")
    parser.add_argument("program", nargs="?")
    parser.add_argument("out", nargs="?")
    parser.add_argument("--commit", help="the commit the program was built from")
    parser.add_argument("--delays", metavar="FILE", help="what scripts/delais.py wrote for this program")
    parser.add_argument("--launches", type=int, default=5)
    parser.add_argument("--check", metavar="FILE", help="only check a file")
    asked = parser.parse_args()
    if asked.check:
        sys.exit(0 if check(asked.check) else 1)
    if not asked.program or not asked.out or not asked.delays:
        parser.error("a program, a file and its delays are needed")
    delays = json.loads(Path(asked.delays).read_text())
    for tool in ["Xvfb", "xdotool"]:
        if not shutil.which(tool):
            parser.error(f"{tool} is needed")
    program = str(Path(asked.program).resolve())
    commit = asked.commit or subprocess.check_output(["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True).strip()
    version = subprocess.check_output([program, "--version"], text=True).split()[1]
    folder = Path(os.environ.get("MESURES_DIR", ROOT / "target/mesures")).resolve()
    measures = {
        "version": version,
        "commit": commit[:7],
        "date": datetime.datetime.now(datetime.timezone.utc).date().isoformat(),
        "lancements": asked.launches,
        "machine": machine(),
        "programme": os.path.getsize(program),
        "ouvertures": openings(program, folder, asked.launches),
        "scenarios": scenarios(program, folder),
        "delais": delays,
    }
    Path(asked.out).write_text(json.dumps(measures, indent=2, ensure_ascii=False) + "\n")
    sys.exit(0 if check(asked.out) else 1)


if __name__ == "__main__":
    main()
