#!/usr/bin/env python3
"""A made-up language server, the one of the container in the tests.

Each file has one problem, which says where the server runs and the file it
was given; a definition is in the library that the file `library` beside this
program names.
"""

import json
import os
import pathlib
import sys

LIBRARY = pathlib.Path(__file__).with_name("library")
START = {"line": 0, "character": 0}
END = {"line": 0, "character": 5}


def read():
    """The next message, or nothing at the end."""
    length = 0
    while line := sys.stdin.buffer.readline().strip():
        name, _, value = line.partition(b":")
        if name.lower() == b"content-length":
            length = int(value)
    return json.loads(sys.stdin.buffer.read(length)) if length else None


def write(**message):
    """Sends a message."""
    body = json.dumps({"jsonrpc": "2.0", **message}).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    sys.stdout.buffer.flush()


def main():
    """Answers until the end."""
    can = {"definitionProvider": True, "textDocumentSync": 1}
    while message := read():
        method = message.get("method")
        if method == "textDocument/didOpen":
            uri = message["params"]["textDocument"]["uri"]
            place = os.environ.get("IN_THE_CONTAINER", "")
            said = f"container {place}, {uri.removeprefix('file://')}"
            problem = {"range": {"start": START, "end": END}, "message": said}
            given = {"uri": uri, "diagnostics": [problem]}
            write(method="textDocument/publishDiagnostics", params=given)
        elif method == "exit":
            return
        elif "id" in message and method:
            answers = {
                "initialize": {"capabilities": can},
                "textDocument/definition": {
                    "uri": "file://" + LIBRARY.read_text(encoding="utf-8"),
                    "range": {"start": START, "end": END},
                },
            }
            write(id=message["id"], result=answers.get(method))


main()
