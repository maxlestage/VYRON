"""The tools of the repository written in Python, checked without a package:

    python3 -B -W error -m unittest discover -s scripts/tests

What system-state.py says of a real run is tried by
crates/vyron-core/tests/ci.rs; here, what each part decides.
"""

import contextlib
import copy
import importlib.util
import io
import json
import struct
import tempfile
import unittest
import warnings
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent


def tool(name):
    """A script, as a module: its name has a dash, `import` refuses it."""
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), SCRIPTS / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class EveryScript(unittest.TestCase):
    def test_compiles_without_a_warning(self):
        # Every one of the repository, those written later too.
        folders = [SCRIPTS, SCRIPTS / "tests"]
        files = [file for folder in folders for file in sorted(folder.glob("*.py"))]
        self.assertGreaterEqual(len(files), 3)
        for file in files:
            with self.subTest(file=file.name), warnings.catch_warnings():
                warnings.simplefilter("error")
                compile(file.read_text(encoding="utf-8"), str(file), "exec")


class Measures(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tool = tool("mesures-site")
        text = (SCRIPTS.parent / "site/mesures.json").read_text(encoding="utf-8")
        cls.real = json.loads(text)

    def problems(self, change):
        measures = copy.deepcopy(self.real)
        change(measures)
        return self.tool.problems(measures)

    def test_those_of_the_site_can_be_shown(self):
        self.assertEqual(self.tool.problems(self.real), [])

    def test_what_is_not_a_measure_is_refused(self):
        wrong = {
            "a page in a word": lambda m: m.update(commit="<script>"),
            "a day that is not": lambda m: m.update(date="2026-13-01"),
            "true is not a number": lambda m: m["ouvertures"][0].update(ms=True),
            "an endless time": lambda m: m["ouvertures"][0].update(ms=float("inf")),
            "a row less": lambda m: m["scenarios"].pop(),
            "a key more": lambda m: m.update(more=1),
            "a typing without its time": lambda m: m["scenarios"][1].pop("touche"),
        }
        for why, change in wrong.items():
            with self.subTest(why):
                self.assertNotEqual(self.problems(change), [])
        for other in [None, [], 3, {}]:
            self.assertNotEqual(self.tool.problems(other), [])

    def test_a_file_that_cannot_be_read_is_told(self):
        with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stderr(io.StringIO()) as said:
            file = Path(folder) / "m.json"
            file.write_text("{", encoding="utf-8")
            self.assertFalse(self.tool.check(file))
            self.assertFalse(self.tool.check(Path(folder) / "none.json"))
        self.assertEqual(len(said.getvalue().splitlines()), 2)

    def test_the_picture_is_there_when_nearly_all_of_it_is(self):
        def picture(ink):
            return struct.pack("<2000I", *([7] * ink + [0] * (2000 - ink)))

        pictures = [(0.0, picture(0)), (0.1, picture(500)), (0.2, picture(780)), (0.3, picture(800))]
        self.assertEqual(self.tool.drawn_at(pictures), 0.2)
        with self.assertRaises(SystemExit):
            self.tool.drawn_at([(0.0, picture(0))])

    def test_a_file_to_open_has_its_lines(self):
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder) / "a.rs"
            self.tool.write_file(file, 50)
            lines = file.read_text(encoding="utf-8").splitlines()
        self.assertEqual((len(lines), lines[0], lines[-1]), (50, "fn main() {", "}"))


class Systems(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tool = tool("system-state")

    def test_a_job_says_what_happened(self):
        def said(conclusion, machine="a machine"):
            jobs = [{"name": "Build", "conclusion": conclusion, "runner_name": machine}]
            return self.tool.said(jobs, "Build")

        self.assertEqual(said("success"), "checked")
        self.assertEqual(said("failure"), "failed")
        self.assertEqual(said("timed_out"), "failed")
        self.assertEqual(said("cancelled"), "not-reached")
        self.assertEqual(said("cancelled", ""), "no-machine")
        self.assertEqual(said("skipped"), "not-reached")
        self.assertEqual(said(None), "not-reached")
        self.assertEqual(self.tool.said([], "Build"), "not-reached")

    def test_the_first_job_that_did_not_pass_speaks_for_its_group(self):
        jobs = [
            {"name": "Build", "conclusion": "cancelled", "runner_name": ""},
            {"name": "Install", "conclusion": "failure", "runner_name": "a machine"},
        ]
        self.assertEqual(self.tool.said_by(jobs, ["Build", "Install"]), "no-machine")
        self.assertEqual(self.tool.said_by(jobs, ["Install", "Build"]), "failed")

    def test_a_wrong_way_to_ask_is_refused(self):
        for asked in [[], ["a", "--other"], ["a", "--merged", "b"]]:
            with self.subTest(asked), contextlib.redirect_stdout(io.TextIOWrapper(io.BytesIO())):
                with self.assertRaises(SystemExit) as stop:
                    self.tool.main(asked)
                self.assertIn("LIST", str(stop.exception))


if __name__ == "__main__":
    unittest.main()
