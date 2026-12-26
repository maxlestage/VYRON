#!/usr/bin/env python3
"""Says on which systems a commit was checked, from the jobs of its run.

    system-state.py LIST < JOBS         what the run says
    system-state.py LIST --merged < JOBS    the same, for the merge it made
    system-state.py --not-yet           before the run has said anything

JOBS is the answer of GitHub (/actions/runs/ID/jobs, all its pages,
`--slurp`); LIST is crates/vyron-core/tests/set_aside.toml: a system where
crates still wait is checked in part. Writes one line for each system, with
tabs: its name, the answer (a key of WORDS), the state of a commit status and
its words. scripts/say-systems.sh posts them.
"""
import json
import sys
import tomllib

# The name of each system in the list, and the jobs that speak for it. In one
# group each job needs the one before it. A test (crates/vyron-core/tests/ci.rs)
# checks that ci.yml has them, and that the systems job waits for them.
JOBS = {
    "macOS": ("macos", [["Build macos"]]),
    "Windows": ("windows", [
        ["Tests on Windows"],
        ["The interface on Windows"],
        ["Git on Windows"],
        ["Build windows-x86_64", "Installer for Windows", "The .msi installs on Windows"],
    ]),
}
# From the worst to the best. GitHub shows everyone the same words, 140
# characters at most: the three languages are in each.
WORDS = {
    "failed": ("failure", "échec, voir l'essai · failed, see the run · fallo, mira la ejecución"),
    "no-machine": ("pending", "pas vérifié : aucune machine · not checked: no machine came · sin comprobar: ninguna máquina"),
    "not-reached": ("pending", "pas vérifié : arrêté avant · not checked: stopped before · sin comprobar: detenido antes"),
    "partly": ("success", "vérifié en partie, reste {n} crates · checked in part, {n} crates left · comprobado en parte, faltan {n} crates"),
    "checked": ("success", "vérifié · checked · comprobado"),
}
# A merge that is not the commit tested was not tested itself: said.
MERGED = {
    "partly": ("success", "vérifié en partie avant la fusion · checked in part before the merge · comprobado en parte antes de la fusión"),
    "checked": ("success", "vérifié avant la fusion · checked before the merge · comprobado antes de la fusión"),
}
NOT_YET = ("pending", "pas encore vérifié · not checked yet · aún sin comprobar")


def said(jobs, wanted):
    """What one job says of its system."""
    job = next((j for j in jobs if j["name"] == wanted), None)
    if job is None or job["conclusion"] in (None, "skipped"):
        return "not-reached"
    if job["conclusion"] == "success":
        return "checked"
    if job["conclusion"] == "cancelled":
        # GitHub gives up a job after a while when no machine takes it.
        return "not-reached" if job["runner_name"] else "no-machine"
    return "failed"


def said_by(jobs, group):
    """What a group says: its first job that did not pass. The next ones
    only fail for want of it: no machine is not a defect of the installer."""
    answers = (said(jobs, name) for name in group)
    return next((a for a in answers if a != "checked"), "checked")


def write(system, answer, state, words):
    print(system, answer, state, words, sep="\t")


def main(args):
    # Windows writes its own characters and ends of lines when nothing is said.
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    if args == ["--not-yet"]:
        for system in JOBS:
            write(system, "not-yet", *NOT_YET)
        return
    if len(args) not in (1, 2) or args[1:] not in ([], ["--merged"]):
        sys.exit(__doc__)
    words_of = WORDS | MERGED if args[1:] else WORDS
    with open(args[0], "rb") as file:
        waiting = tomllib.load(file)["waiting"]
    jobs = [job for page in json.load(sys.stdin) for job in page["jobs"]]
    if not jobs:
        sys.exit("the run has no job")
    for system, (key, groups) in JOBS.items():
        # Every group must have done its part: the worst of them is said.
        answer = min((said_by(jobs, group) for group in groups), key=list(WORDS).index)
        left = len(waiting[key])
        if answer == "checked" and left:
            answer = "partly"
        state, words = words_of[answer]
        write(system, answer, state, words.format(n=left))


if __name__ == "__main__":
    main(sys.argv[1:])
