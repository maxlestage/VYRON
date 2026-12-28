#!/usr/bin/env python3
"""The messages of Rythme in Spanish, for the extensions written in it.

    scripts/rythme-spanish.py SOURCES > extensions/rythme/es.txt

Rythme has every text of its own in Spanish, in src/i18n/es.rs: more than an
extension can meet, with its lessons and its windows. The interpreter kept in
VYRON has only what a program that is read and run may say. SOURCES is the
folder of the sources of Rythme; scripts/build-extensions.sh knows where they
are, and does this each time.
"""

import re
import sys
from pathlib import Path

# What is told of a program, by the headings of es.rs.
HEADINGS = [
    "src/bigint.rs",
    "src/builtins",
    "src/check",
    "src/diagnostic.rs",
    "src/driver.rs",
    "src/fix.rs, src/suggest.rs",
    "src/interp.rs",
    "src/lexer.rs",
    "src/parser.rs",
    "src/removed.rs",
    "src/suggest.rs",
    "src/value.rs",
    "Rythme 2.0",
    "Types with parameters",
]
# But for what reaches the network or the machine: an extension never does.
NOT = ["src/builtins/http.rs", "src/builtins/web.rs", "src/builtins/system.rs"]

TOKEN = re.compile(
    r'//([^\n]*)|r(#+)"(.*?)"\2|"((?:[^"\\]|\\.)*)"|([()])', re.DOTALL
)
ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", '"': '"', "\\": "\\", "'": "'"}


def text(written: str) -> str:
    """A string of Rust, as it is once read."""
    written = re.sub(r"\\\n\s*", "", written)
    written = re.sub(
        r"\\u\{([0-9a-fA-F]+)\}", lambda m: chr(int(m[1], 16)), written
    )
    return re.sub(r"\\(.)", lambda m: ESCAPES[m[1]], written)


def key(english: str) -> int:
    """How Rythme finds a text: FNV-1a, on 32 bits."""
    found = 0x811C9DC5
    for byte in english.encode():
        found = ((found ^ byte) * 0x01000193) & 0xFFFFFFFF
    return found


def kept(heading: str) -> bool:
    return heading.startswith(tuple(HEADINGS)) and not heading.startswith(tuple(NOT))


def catalog(source: str) -> str:
    """The file rythme::lang::register reads, from the text of es.rs."""
    texts: dict[int, str] = {}
    heading, pair = "", []
    for found in TOKEN.finditer(source, source.index("texts: &[")):
        comment, _, raw, quoted, mark = found.groups()
        if comment is not None:
            heading = comment.strip()
        elif mark == "(":
            pair = []
        elif mark == ")":
            if len(pair) == 2 and pair[1] and kept(heading):
                texts[key(pair[0])] = pair[1]
            pair = []
        else:
            pair.append(raw if raw is not None else text(quoted))
    if not texts:
        raise SystemExit("no text of a program in it: did its headings change?")
    lines = ["rythme-catalog 1 es"]
    for one, said in sorted(texts.items()):
        said = said.replace("\\", "\\\\").replace("\n", "\\n").replace("\r", "\\r")
        lines.append(f"{one:08x}\t{said}")
    return "\n".join(lines) + "\n"


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    source = Path(sys.argv[1]) / "src/i18n/es.rs"
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    sys.stdout.write(catalog(source.read_text(encoding="utf-8")))


if __name__ == "__main__":
    main()
