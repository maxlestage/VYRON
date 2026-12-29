#!/usr/bin/python3
"""A made-up Python of the container in the tests, with its debugger.

Asked whether it has a package, it has it. As a debugger, it says where it
runs, then stops the program in the library that the file `library` beside it
names, called by the first line with a breakpoint. The file `ends` says at
last whether its program is to end with it.
"""

import json
import os
import pathlib
import sys

LIBRARY = pathlib.Path(__file__).with_name("library")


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
    body = json.dumps({"seq": 1, **message}).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    sys.stdout.buffer.flush()


def tell(event, **body):
    """Says what happens."""
    write(type="event", event=event, body=body)


def frame(number, name, path, line):
    """A call of the stack."""
    source = {"name": pathlib.Path(path).name, "path": path}
    return {"id": number, "name": name, "source": source, "line": line, "column": 1}


def main():
    """Debugs until the end."""
    stop = ("", 0)
    while message := read():
        command, asked = message["command"], message.get("arguments") or {}
        body = {}
        if command == "setBreakpoints":
            marks = asked["breakpoints"]
            if marks:
                stop = (asked["source"]["path"], marks[0]["line"])
            body = {
                "breakpoints": [{"verified": True, "line": m["line"]} for m in marks]
            }
        elif command == "threads":
            body = {"threads": [{"id": 1, "name": "main"}]}
        elif command == "stackTrace":
            library = LIBRARY.read_text(encoding="utf-8")
            body = {
                "stackFrames": [frame(1, "loads", library, 1), frame(2, "main", *stop)]
            }
        elif command == "scopes":
            body = {"scopes": [{"name": "Locals", "variablesReference": 5}]}
        elif command == "variables":
            value = {"name": "file", "value": repr(stop[0]), "variablesReference": 0}
            body = {"variables": [value]}
        done = {"request_seq": message["seq"], "command": command, "success": True}
        write(type="response", body=body, **done)
        if command in ("launch", "attach"):
            place = os.environ.get("IN_THE_CONTAINER", "")
            what = asked.get("program") or asked["processId"]
            tell("output", output=f"container {place}, {what}\n")
            tell("initialized")
        elif command == "configurationDone":
            tell("stopped", reason="breakpoint", threadId=1)
        elif command == "disconnect":
            ends = json.dumps(asked["terminateDebuggee"])
            LIBRARY.with_name("ends").write_text(ends, encoding="utf-8")
            return


if len(sys.argv) == 3:
    main()
