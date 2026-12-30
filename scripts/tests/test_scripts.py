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
import subprocess
import sys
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
            "a delay taken once": lambda m: m["delais"][0].update(fois=1),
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


class Delays(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tool = tool("delais")

    def test_the_names_are_those_the_site_shows(self):
        self.assertEqual(list(self.tool.DONE), self.tool.screens.DELAYS)
        kept = json.loads((SCRIPTS.parent / "packaging/delais.json").read_text(encoding="utf-8"))
        self.assertEqual([one["nom"] for one in kept], self.tool.screens.DELAYS)

    def test_95_in_100_are_under_the_time_said(self):
        times = list(range(1, 101))
        self.assertEqual((self.tool.rank(times, 0.5), self.tool.rank(times, 0.95)), (50, 95))
        self.assertEqual(self.tool.rank(reversed(times[:20]), 0.95), 19)
        self.assertEqual(self.tool.rank([7], 0.95), 7)

    def test_a_list_is_there_once_its_words_are(self):
        def picture(words, ground):
            return struct.pack("<2000I", *([7] * words + [ground] * (2000 - words)))

        found = [(0.0, picture(0, 1)), (0.1, picture(0, 2)), (0.2, picture(300, 2)), (0.3, picture(400, 2))]
        self.assertEqual(self.tool.first(found), 0.1)
        self.assertEqual(self.tool.whole(found), 0.3)
        self.assertIsNone(self.tool.whole(found[:1]))
        # A line lit under the pointer is not the card that was waited for.
        self.assertEqual(self.tool.whole(found, 400), 0.3)
        self.assertIsNone(self.tool.whole([found[0], (0.1, picture(300, 1))], 400))

    def test_only_a_cursor_that_blinks_is_no_change(self):
        def picture(changed):
            return struct.pack("<2000I", *([7] * changed + [0] * (2000 - changed)))

        self.assertTrue(self.tool.alike(picture(0), picture(20)))
        self.assertFalse(self.tool.alike(picture(0), picture(200)))

    def test_twice_as_long_is_told_not_a_slower_machine(self):
        def one(**times):
            return [{"nom": name, "p95": time} for name, time in times.items()]

        kept = one(frappe=20.0, projet=300.0)
        self.assertEqual(self.tool.slower(kept, one(frappe=45.0, projet=590.0)), [])
        self.assertEqual(len(self.tool.slower(kept, one(frappe=51.0, projet=601.0))), 2)
        self.assertEqual(len(self.tool.slower(kept, one(frappe=20.0))), 1)
        self.assertEqual(len(self.tool.slower(kept, one(frappe=20.0, projet=300.0, autre=1.0))), 1)

    def test_the_projects_measured_are_always_the_same(self):
        with tempfile.TemporaryDirectory() as a, tempfile.TemporaryDirectory() as b:
            made = [self.tool.project(Path(folder), 50) for folder in (a, b)]
            read = [{str(f.relative_to(m)): f.read_text() for f in m.rglob("*") if f.is_file()} for m in made]
        self.assertEqual(read[0], read[1])
        self.assertEqual(len(read[0]), 50 + 2 + 3)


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


# The example that prints the links, and a language server that knows one use:
# each a program of the test, so nothing has to be built or installed.
LINKS = """
print("item\\t0\\tcart.py:1\\t2\\tfile\\tcart.py")
print("item\\t1\\tcart.py:1\\t2\\tdef\\ttotal")
print("item\\t2\\tshop.py:1\\t9\\tfile\\tshop.py")
print("item\\t3\\tshop.py:3\\t4\\tdef\\tpay")
print("item\\t4\\tshop.py:6\\t7\\tdef\\tlend")
print("link\\t3\\t1\\t4\\ttrue")
print("link\\t4\\t1\\t7\\tfalse")
"""
SERVER = """
import json, pathlib, sys
while line := sys.stdin.buffer.readline():
    length = int(line.split(b":")[1])
    sys.stdin.buffer.readline()
    asked = json.loads(sys.stdin.buffer.read(length))
    if "id" not in asked:
        continue
    answer = None
    if asked["method"] == "textDocument/references":
        shop = pathlib.Path("shop.py").resolve().as_uri()
        there = {"uri": shop, "range": {"start": {"line": 3, "character": 11}}}
        answer = [there] if asked["params"]["position"]["line"] == 0 else []
    body = json.dumps({"jsonrpc": "2.0", "id": asked["id"], "result": answer}).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\\r\\n\\r\\n" % len(body) + body)
    sys.stdout.buffer.flush()
"""


@unittest.skipIf(sys.platform == "win32", "the example is a script of its own")
class Links(unittest.TestCase):
    def test_what_the_server_says_judges_the_links(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            (root / "cart.py").write_text("def total(all):\n    return sum(all)\n")
            (root / "shop.py").write_text(
                "from cart import total\n\ndef pay(all):\n    return total(all)\n\n"
                "def lend(one):\n    return one.total()\n"
            )
            links = root / "links"
            links.write_text(f"#!{sys.executable}\n{LINKS}")
            links.chmod(0o755)
            (root / "server.py").write_text(SERVER)
            command = [sys.executable, "server.py"]
            script = [sys.executable, str(SCRIPTS / "liens.py"), str(links), "."]
            done = subprocess.run(
                [*script, ".py", "10", *command],
                check=False,
                cwd=root,
                capture_output=True,
                text=True,
                timeout=60,
            )
        self.assertEqual(done.stderr, "")
        self.assertIn("3 definitions, 1 true links", done.stdout)
        self.assertIn("sure: 1 right, 0 wrong (100.0 %)", done.stdout)
        self.assertIn("doubtful: 0 right, 1 wrong", done.stdout)
        self.assertIn("found: 100.0 %, 0 missed", done.stdout)


class Roles(unittest.TestCase):
    """What judges two agents is judged first: it tells good work from none."""

    def setUp(self):
        self.roles = tool("roles")
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def judged(self, name, files=None, said=""):
        _, base, judge, _ = self.roles.TASKS[name]
        root = self.root / str(len(list(self.root.iterdir())))
        self.roles.write(root, {**base, **(files or {})})
        return judge(root, said)

    def test_a_comparison_that_was_stopped_goes_on(self):
        asked = []

        def mission(program, endpoint, model, agent, task):
            asked.append(agent)
            if len(asked) == 2:
                raise KeyboardInterrupt
            return {"agent": agent, "end": "done", "judged": {"right": 1}, "seconds": 1, "steps": 2}

        self.roles.mission = mission
        out = self.root / "out.json"
        line = ["program", "http://127.0.0.1:1", "small", str(out), "--only", "debug", "--tries", "1"]
        with contextlib.redirect_stdout(io.StringIO()):
            with self.assertRaises(KeyboardInterrupt):
                self.roles.main(line)
            self.roles.main(line)
        # What was done is not asked again.
        self.assertEqual(asked, ["general", "debug", "debug"])
        self.assertEqual([each["agent"] for each in json.loads(out.read_text())], ["general", "debug"])
        # Another model is not compared with this one.
        with self.assertRaises(SystemExit):
            self.roles.main([*line[:2], "other", *line[3:]])

    def test_a_repair_is_the_right_amount_and_a_test_that_holds_it(self):
        right = self.roles.MONEY.replace("int(rest or 0)", 'int(rest.ljust(2, "0"))')
        self.assertNotEqual(right, self.roles.MONEY)
        test = self.roles.TESTS.replace('"2.50", 2', '"2.5", 2')
        self.assertEqual(self.judged("debug"), {"fixed": 0, "held by a test": 0})
        only = {"shop/money.py": right}
        self.assertEqual(self.judged("debug", only), {"fixed": 1, "held by a test": 0})
        whole = {**only, "tests/test_cart.py": test}
        self.assertEqual(self.judged("debug", whole), {"fixed": 1, "held by a test": 1})
        # A test of what is still wrong is not one that holds.
        self.assertEqual(self.judged("debug", {"tests/test_cart.py": test})["held by a test"], 0)

    def test_new_code_does_what_was_asked_and_its_tests_notice(self):
        self.assertEqual(self.judged("developer"), {"works": 0, "held by its tests": 0})
        code = {"shop/shipping.py": self.roles.GOOD_SHIPPING}
        self.assertEqual(self.judged("developer", code), {"works": 1, "held by its tests": 0})
        test = (
            "import unittest\nfrom shop.cart import Cart\nfrom shop.shipping import shipping\n\n"
            "class T(unittest.TestCase):\n    def test(self):\n        cart = Cart()\n"
            "        cart.add('a', '50.00')\n        self.assertEqual(shipping(cart), 0)\n"
        )
        some = self.judged("developer", {**code, "tests/test_shipping.py": test})
        self.assertEqual(some, {"works": 1, "held by its tests": 1 / 3})

    def test_a_plan_names_what_the_change_reaches(self):
        said = "1. `shop/money.py:4`\n2. shop/cart.py, shop/receipt.py\n3. shop/report.py\n4. shop/refund.py:7"
        self.assertEqual(self.judged("architect", said=said), {"reached and named": 1, "left alone": 1})
        nothing = {"reached and named": 0, "left alone": 0}
        self.assertEqual(self.judged("architect", said="shop/stock.py shop/people.py shop/opening.py"), nothing)
        self.assertEqual(self.judged("architect", said="It is hard to say."), nothing)

    def test_an_alert_needs_the_right_answer(self):
        real = {line: "- server.py:{}: real, the name comes from the page" for line in self.roles.alert_lines()}
        self.assertEqual(len(real), 4)
        said = "\n".join(text.format(line) for line, text in real.items())
        self.assertEqual(self.judged("security", said=said), {"answered": 1, "right": 0.5})
        rows = []
        for line, true in self.roles.alert_lines().items():
            rows.append(f"`server.py:{line}`: " + ("real" if true else "a false alarm, the value is fixed"))
        self.assertEqual(self.judged("security", said="\n".join(rows)), {"answered": 1, "right": 1})
        self.assertEqual(self.judged("security", said="All is well."), {"answered": 0, "right": 0})

    def test_faster_with_another_answer_is_worth_nothing(self):
        self.assertEqual(self.judged("performance"), {"faster": 0, "same answer": 1})
        none = {"shop/alike.py": "def alike(goods):\n    return []\n"}
        self.assertEqual(self.judged("performance", none), {"faster": 0, "same answer": 0})
        quick = (
            "def alike(goods):\n    seen, found = set(), {}\n    for name in goods:\n"
            "        name = name.strip().lower()\n        if name in seen:\n"
            "            found[name] = True\n        seen.add(name)\n    return list(found)\n"
        )
        done = self.judged("performance", {"shop/alike.py": quick})
        self.assertEqual(done, {"faster": 1, "same answer": 1})

    def test_a_document_says_what_is_true(self):
        self.assertEqual(self.judged("documentation"), {"nothing false": 0, "told": 0})
        said = "`cart.add(\"tea\", 2)`, `cart.total()`, `cart.grams()`, `receipt(cart)`"
        whole = self.judged("documentation", {"README.md": said})
        self.assertEqual(whole, {"nothing false": 1, "told": 1})

    def test_a_version_is_the_right_one_everywhere(self):
        self.assertEqual(self.judged("release"), {"same number": 0, "told": 0})
        log = "# Changelog\n\n## 1.3.0\n\n- The weight of a cart.\n- A price without cents.\n\n## 1.2.0\n"
        files = {"pyproject.toml": 'version = "1.3.0"\n', "CHANGELOG.md": log}
        self.assertEqual(self.judged("release", files), {"same number": 0.5, "told": 1})


class RythmeInSpanish(unittest.TestCase):
    SOURCE = r'''// Spanish.
Language {
    code: "es",
    texts: &[
        // src/main.rs
        ("which file?", "¿qué archivo?"),
        // src/parser.rs
        ("a \"text\" \
            here", "un \"texto\" aquí"),
        ("not yet", ""),
        (
            r#"two
lines \"#,
            r#"dos
líneas \"#,
        ),
        // src/builtins/http.rs
        ("no answer", "sin respuesta"),
    ],
}
'''

    def test_only_what_a_program_may_say_is_kept(self):
        spanish = tool("rythme-spanish")
        lines = spanish.catalog(self.SOURCE).splitlines()
        self.assertEqual(lines[0], "rythme-catalog 1 es")
        # By the number of the English text, in order.
        first, second = 'a "text" here', "two\nlines \\"
        texts = {first: 'un "texto" aquí', second: "dos\\nlíneas \\\\"}
        wanted = sorted(f"{spanish.key(english):08x}\t{said}" for english, said in texts.items())
        self.assertEqual(lines[1:], wanted)
        # The one of FNV-1a, for a text known.
        self.assertEqual(spanish.key("a"), 0xE40C292C)

    def test_a_catalog_without_its_headings_is_refused(self):
        with self.assertRaises(SystemExit):
            tool("rythme-spanish").catalog(self.SOURCE.replace("src/parser.rs", "elsewhere"))


if __name__ == "__main__":
    unittest.main()
