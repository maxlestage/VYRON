#!/usr/bin/env python3
"""Compare the links VYRON finds between functions with a language server.

    cargo build --release -p vyron-understand --example links
    python3 scripts/liens.py LINKS PROJECT .go 200 gopls

LINKS is the example built above; then the project, the end of the names of
the files looked at, how many definitions are drawn (always the same ones),
and the server with its arguments. For each of them the server is asked where
it is used, and the answers are compared with the links.
"""

import collections
import json
import os
import random
import subprocess
import sys
import threading
import time
from pathlib import Path


class Server:
    """A language server, asked one question at a time."""

    def __init__(self, command, root):
        self.program = subprocess.Popen(
            command,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
        self.number = 0
        self.answers = {}
        self.arrived = threading.Condition()
        threading.Thread(target=self.listen, daemon=True).start()
        uri = root.as_uri()
        folders = [{"uri": uri, "name": root.name}]
        self.ask(
            "initialize",
            {
                "processId": os.getpid(),
                "rootUri": uri,
                "workspaceFolders": folders,
                "initializationOptions": {"cargo": {"features": "all"}},
                "capabilities": {
                    "workspace": {"configuration": True, "workspaceFolders": True}
                },
            },
        )
        self.tell("initialized", {})

    def send(self, message):
        body = json.dumps({"jsonrpc": "2.0", **message}).encode()
        self.program.stdin.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
        self.program.stdin.flush()

    def tell(self, method, params):
        self.send({"method": method, "params": params})

    def listen(self):
        out = self.program.stdout
        while line := out.readline():
            length = 0
            while line.strip():
                name, _, value = line.decode().partition(":")
                if name.lower() == "content-length":
                    length = int(value)
                line = out.readline()
            message = json.loads(out.read(length))
            if "method" in message and "id" in message:
                items = (message.get("params") or {}).get("items")
                self.send(
                    {
                        "id": message["id"],
                        "result": [None] * len(items) if items else None,
                    }
                )
            elif "id" in message:
                with self.arrived:
                    self.answers[message["id"]] = message
                    self.arrived.notify_all()

    def ask(self, method, params, wait=600):
        self.number += 1
        number = self.number
        self.send({"id": number, "method": method, "params": params})
        with self.arrived:
            if not self.arrived.wait_for(lambda: number in self.answers, wait):
                raise TimeoutError(method)
            return self.answers.pop(number)


def read(links, project):
    """The definitions and the links, as the example gives them."""
    text = subprocess.run(
        [links, project, "--all"], check=True, capture_output=True, text=True
    )
    items, found = [], []
    for line in text.stdout.splitlines():
        what, *rest = line.split("\t")
        if what == "item":
            file, line = rest[1].rsplit(":", 1)
            items.append((file, int(line), int(rest[2]), rest[3], rest[4]))
        else:
            found.append((int(rest[0]), int(rest[1]), int(rest[2]), rest[3] == "true"))
    return items, found


def main():
    links, project, end, count, *command = sys.argv[1:]
    project = Path(project).resolve()
    items, found = read(links, str(project))
    by_file = {}
    for number, (file, first, last, kind, _) in enumerate(items):
        by_file.setdefault(file, []).append((first, last, number, kind))
    users = {}
    for start, to, line, sure in found:
        users.setdefault(to, {})[start] = (sure, line)
    # A name with many definitions, `close`, tells nothing without its type.
    count_of = collections.Counter(
        name.rsplit(".", 1)[-1]
        for *_, kind, name in items
        if kind not in ("file", "test")
    )
    # Written once for each system: a server sees one of them only.
    twins = collections.Counter((file, name) for file, *_, name in items)
    comments = ("//", "#", "*")
    brought = (
        ("use ", "pub use")
        if end == ".rs"
        else ("import", "export {", "export *", "from ")
    )
    drawn = [
        n
        for n, (file, _, _, kind, _) in enumerate(items)
        if file.endswith(end)
        and kind not in ("file", "test", "mod")
        and twins[(file, items[n][4])] == 1
        and count_of[items[n][4].rsplit(".", 1)[-1]] <= 3
    ]
    random.Random(7).shuffle(drawn)
    drawn = drawn[: int(count)]

    server = Server(command, project)
    texts = {}

    def lines(file):
        if file not in texts:
            texts[file] = (project / file).read_text(errors="replace").splitlines()
        return texts[file]

    opened = set()

    def references(file, line, name):
        uri = (project / file).as_uri()
        if file not in opened:
            opened.add(file)
            language = {".go": "go", ".py": "python", ".rs": "rust"}.get(
                end, "typescript"
            )
            server.tell(
                "textDocument/didOpen",
                {
                    "textDocument": {
                        "uri": uri,
                        "languageId": language,
                        "version": 1,
                        "text": (project / file).read_text(errors="replace"),
                    }
                },
            )
        at = lines(file)[line - 1].index(name)
        for _ in range(300):
            answer = server.ask(
                "textDocument/references",
                {
                    "textDocument": {"uri": uri},
                    "position": {"line": line - 1, "character": at},
                    "context": {"includeDeclaration": False},
                },
            )
            if answer.get("error", {}).get("code") not in (-32801, -32802):
                return answer.get("result")
            time.sleep(1)
        return None

    # The server is ready once it knows a use that is certain.
    known = next(
        to
        for start, to, _, sure in found
        if sure and to in set(drawn) and items[start][0] != items[to][0]
    )
    file, line, _, _, name = items[known]
    for _ in range(300):
        there = references(file, line, name.rsplit(".", 1)[-1]) or []
        if any(not one["uri"].endswith(file) for one in there):
            break
        time.sleep(1)

    def holder(file, line):
        inner = [
            (f, n, k) for f, last, n, k in by_file.get(file, []) if f <= line <= last
        ]
        return max(inner, default=(0, None, "file"))[1:]

    right = wrong = doubted_right = doubted_wrong = missed = asked = 0
    faults = []
    for n in drawn:
        file, line, _, _, name = items[n]
        there = references(file, line, name.rsplit(".", 1)[-1])
        if there is None:
            continue
        asked += 1
        truth = {}
        for one in there:
            path = one["uri"].removeprefix(project.as_uri() + "/")
            if path == one["uri"] or path not in by_file:
                continue
            at = one["range"]["start"]["line"]
            if lines(path)[at].lstrip().startswith(comments + brought):
                continue
            if name.rsplit(".", 1)[-1] not in lines(path)[at]:
                continue  # `Self`: the type written in its own methods.
            number, kind = holder(path, at + 1)
            if number is not None and number != n and kind not in ("file", "mod"):
                truth.setdefault(number, lines(path)[at].strip())
        ours = {
            f: how
            for f, how in users.get(n, {}).items()
            if items[f][3] not in ("file", "mod")
        }
        for f, (sure, _) in ours.items():
            good = f in truth
            right += sure and good
            wrong += sure and not good
            doubted_right += not sure and good
            doubted_wrong += not sure and not good
            if not good:
                kind = "wrong" if sure else "doubted"
                faults.append((kind, n, f, lines(items[f][0])[ours[f][1] - 1].strip()))
        for f in truth.keys() - ours.keys():
            missed += 1
            faults.append(("missed", n, f, truth[f]))
    server.program.kill()
    all_true = right + doubted_right + missed
    others = sum(
        1
        for (*_, kind, name) in items
        if kind not in ("file", "test", "mod") and count_of[name.rsplit(".", 1)[-1]] > 3
    )
    print(
        f"{others} definitions of {len(items) - len(by_file)} have a name defined more than 3 times: left out"
    )
    print(f"{asked} definitions, {all_true} true links")
    print(
        f"sure: {right} right, {wrong} wrong ({100 * right / max(1, right + wrong):.1f} %)"
    )
    print(f"doubtful: {doubted_right} right, {doubted_wrong} wrong")
    print(
        f"found: {100 * (right + doubted_right) / max(1, all_true):.1f} %, {missed} missed"
    )
    random.Random(3).shuffle(faults)
    for kind in ("wrong", "missed", "doubted"):
        some = [f for f in faults if f[0] == kind]
        for _, n, f, line in some[: int(os.environ.get("FAULTS", "0"))]:
            a, b = items[n], items[f]
            print(
                f"{kind}: {a[4]} ({a[0]}:{a[1]}) by {b[4]} ({b[0]}:{b[1]}): {line[:110]}"
            )


if __name__ == "__main__":
    main()
