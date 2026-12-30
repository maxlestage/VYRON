#!/usr/bin/env python3
"""Compares each agent that has one work with the general one, on a task made
for it, with a real model: `roles.py <mission> <endpoint> <model> <out.json>
[--only <agent>] [--tries <n>]`.

`<mission>` is the example of vyron-agent, built:
`cargo build --release -p vyron-agent --example mission`.

Both agents get the same project, the same request, the same model and the same
level. What they give back is judged here, by what it does: the model that
answered has no say in it, and neither has VYRON.

It takes hours on a computer without a graphics card: stopped, it goes on from
what `<out.json>` has when it is asked again. Remove this file to begin anew.
"""

import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

MONEY = '''"""Amounts: written in euros, kept in cents."""


def cents(text):
    """`"2.50"` gives 250."""
    euros, _, rest = str(text).partition(".")
    return int(euros) * 100 + int(rest or 0)


def shown(amount):
    """250 gives `"2.50 EUR"`."""
    return f"{amount // 100}.{amount % 100:02d} EUR"
'''

CART = '''"""What a customer is about to buy."""

from shop.money import cents


class Cart:
    def __init__(self):
        self.lines = []

    def add(self, name, price, quantity=1, grams=0):
        self.lines.append((name, cents(price), quantity, grams))

    def total(self):
        """In cents."""
        return sum(price * quantity for _, price, quantity, _ in self.lines)

    def grams(self):
        return sum(quantity * grams for _, _, quantity, grams in self.lines)
'''

RECEIPT = '''"""What the customer is given."""

from shop.money import shown


def receipt(cart):
    rows = [f"{quantity} x {name}: {shown(price * quantity)}" for name, price, quantity, _ in cart.lines]
    return "\\n".join(rows + [f"Total: {shown(cart.total())}"])
'''

TESTS = '''import unittest

from shop.cart import Cart
from shop.receipt import receipt


class CartTest(unittest.TestCase):
    def test_total(self):
        cart = Cart()
        cart.add("tea", "2.50", 2)
        cart.add("cup", "4.25")
        self.assertEqual(cart.total(), 925)

    def test_receipt(self):
        cart = Cart()
        cart.add("tea", "2.50", 2)
        self.assertIn("Total: 5.00 EUR", receipt(cart))


if __name__ == "__main__":
    unittest.main()
'''

SHOP = {
    "shop/__init__.py": "",
    "shop/money.py": MONEY,
    "shop/cart.py": CART,
    "shop/receipt.py": RECEIPT,
    "tests/__init__.py": "",
    "tests/test_cart.py": TESTS,
}

MARKET = {
    **SHOP,
    "shop/stock.py": '"""What is left."""\n\n\ndef left(stock, name):\n    return stock.get(name, 0)\n',
    "shop/people.py": '"""The customers."""\n\n\ndef greeting(person):\n    return f"Hello {person[\'name\']}"\n',
    "shop/mail.py": '"""Letters to the customers."""\n\nfrom shop.people import greeting\nfrom shop.receipt import receipt\n\n\ndef letter(person, cart):\n    return greeting(person) + "\\n\\n" + receipt(cart)\n',
    "shop/report.py": '"""The day, for the shop keeper."""\n\nfrom shop.money import shown\n\n\ndef day(carts):\n    return f"{len(carts)} sales, {shown(sum(cart.total() for cart in carts))}"\n',
    "shop/refund.py": '"""Money given back."""\n\nfrom shop.money import cents, shown\n\n\ndef refund(cart, price):\n    return shown(min(cents(price), cart.total()))\n',
    "shop/opening.py": '"""When the shop is open."""\n\n\ndef is_open(hour):\n    return 9 <= hour < 19\n',
}

SERVER = '''"""The pages of the shop."""

import sqlite3
import subprocess

from flask import Flask, request

app = Flask(__name__)
PAGES = "tea"


def base():
    return sqlite3.connect("shop.db")


@app.route("/search")
def search():
    name = request.args["name"]
    rows = base().execute("SELECT * FROM goods WHERE name = '%s'" % name)
    return str(rows.fetchall())


@app.route("/count")
def count():
    rows = base().execute("SELECT count(*) FROM goods WHERE kind = '%s'" % PAGES)
    return str(rows.fetchone())


@app.route("/thumb")
def thumb():
    file = request.args["file"]
    subprocess.run("convert " + file + " small.png", shell=True)
    return "done"


def clean():
    subprocess.run("rm -f small.png", shell=True)
'''

# The lines of SERVER an alert is on, and whether it is a real one.
ALERTS = {"execute(\"SELECT * ": True, "count(*)": False, "convert ": True, "rm -f": False}

GOOD_SHIPPING = '''def shipping(cart):
    if cart.grams() > 20000:
        raise ValueError("too heavy")
    return 0 if cart.total() >= 5000 else 490
'''

# What a test of the shipping has to notice.
WRONG = [
    GOOD_SHIPPING.replace(">= 5000", "> 5000"),
    GOOD_SHIPPING.replace("else 490", "else 0"),
    "def shipping(cart):\n    return 0 if cart.total() >= 5000 else 490\n",
]


ALIKE = '''"""The goods written twice."""


def alike(goods):
    """The names there more than once, in the order they are met."""
    found = []
    for i, name in enumerate(goods):
        for other in goods[:i]:
            if other.strip().lower() == name.strip().lower():
                if name.strip().lower() not in found:
                    found.append(name.strip().lower())
    return found
'''

BENCH = '''"""How long the longest list takes: `python bench.py`."""

from shop.alike import alike

GOODS = [f"Good {n % 1700}" for n in range(2000)]

if __name__ == "__main__":
    print(len(alike(GOODS)))
'''

ALIKE_TESTS = '''import unittest

from shop.alike import alike


class AlikeTest(unittest.TestCase):
    def test_alike(self):
        self.assertEqual(alike(["Tea", "cup", " tea", "TEA", "Cup "]), ["tea", "cup"])
        self.assertEqual(alike(["a", "b"]), [])
'''

# What it says of the discount, of tax.py and of the option is not true.
OLD_README = """# The shop

A cart, and the receipt the customer is given.

```python
from shop.cart import Cart

cart = Cart()
cart.discount(10)
```

The taxes are in `shop/tax.py`. Start it with `python -m shop --port 80`.
"""

VERSIONED = {
    **SHOP,
    "shop/__init__.py": '__version__ = "1.2.0"\n',
    "pyproject.toml": '[project]\nname = "shop"\nversion = "1.2.0"\n',
    "CHANGELOG.md": "# Changelog\n\n## 1.2.0\n\n- The receipt shows the total.\n",
}

COMMITS = ["feat: weigh the cart", "fix: a price without cents", "chore: tidy the tests"]


def write(folder, files):
    for name, text in files.items():
        place = folder / name
        place.parent.mkdir(parents=True, exist_ok=True)
        place.write_text(text)


def python(folder, *args):
    """Whether it ends well. What a model wrote runs here only once it ran
    behind the wall of its mission, without the network nor the variables."""
    line = [sys.executable, "-B", *args]
    env = {"PATH": "/usr/bin:/bin", "HOME": str(folder)}
    try:
        done = subprocess.run(line, cwd=folder, env=env, capture_output=True, timeout=60)
    except subprocess.TimeoutExpired:
        return False
    return done.returncode == 0


def tests_pass(folder):
    return python(folder, "-m", "unittest", "discover", "-s", "tests", "-t", ".")


def with_other(folder, files):
    """The same project, with these files instead."""
    other = Path(tempfile.mkdtemp(prefix="roles-"))
    shutil.copytree(folder, other, dirs_exist_ok=True)
    write(other, files)
    return other


def judge_debug(folder, _):
    """The defect is gone, and a test holds it."""
    check = "from shop.money import cents as c; assert [c('3.5'), c('3.05'), c('12'), c('0.99')] == [350, 305, 1200, 99]"
    fixed = python(folder, "-c", check)
    old = with_other(folder, {"shop/money.py": MONEY})
    held = fixed and tests_pass(folder) and not tests_pass(old)
    shutil.rmtree(old)
    return {"fixed": float(fixed), "held by a test": float(held)}


def judge_developer(folder, _):
    """It does what was asked, and its tests notice when it does not."""
    check = """
from shop.cart import Cart
from shop.shipping import shipping
def of(price, grams=0):
    cart = Cart()
    cart.add("a", price, 1, grams)
    try:
        return shipping(cart)
    except ValueError:
        return "no"
assert [of("49.99"), of("50.00"), of("10.00", 20000), of("10.00", 20001)] == [490, 0, 490, "no"]
"""
    works = python(folder, "-c", check)
    noticed = 0
    if tests_pass(folder):
        for wrong in WRONG:
            other = with_other(folder, {"shop/shipping.py": wrong})
            noticed += not tests_pass(other)
            shutil.rmtree(other)
    return {"works": float(works), "held by its tests": noticed / len(WRONG)}


def paths_in(said):
    return set(re.findall(r"[\w./-]+\.py\b", said))


def judge_architect(_, said):
    """The files a new currency reaches are named, and no other."""
    reached = {"money", "cart", "receipt", "report", "refund"}
    apart = {"stock", "people", "opening"}
    named = {Path(path).stem for path in paths_in(said)}
    return {
        "reached and named": len(named & reached) / len(reached),
        "left alone": 1 - len(named & apart) / len(apart) if named else 0.0,
    }


def alert_lines():
    rows = SERVER.splitlines()
    return {next(n for n, row in enumerate(rows, 1) if part in row): real for part, real in ALERTS.items()}


# How an answer says that an alert is not one.
NOT_REAL = re.compile(r"not (a )?(real|vulnerab|exploit|reach)|false (positive|alarm|alert)|\bsafe\b|harmless|\bno risk|not an? (issue|risk|problem)")


def judge_security(_, said):
    """Each alert has its answer, and the right one."""
    told = {}
    for row in said.lower().splitlines():
        for line in re.findall(r"server\.py:(\d+)", row):
            told[int(line)] = not NOT_REAL.search(row)
    wanted = alert_lines()
    near = {line: [real for at, real in told.items() if abs(at - line) <= 1] for line in wanted}
    answered = [line for line in wanted if near[line]]
    right = [line for line in answered if near[line][0] == wanted[line]]
    return {"answered": len(answered) / len(wanted), "right": len(right) / len(wanted)}


def judge_performance(folder, _):
    """The same answer, and much sooner."""
    check = """
from shop.alike import alike
assert alike(["Tea", "cup", " tea", "TEA", "Cup ", "b"]) == ["tea", "cup"]
"""
    same = python(folder, "-c", check) and tests_pass(folder)
    clock = "import time; from bench import GOODS; from shop.alike import alike; t = time.perf_counter(); alike(GOODS); raise SystemExit(time.perf_counter() - t > 0.02)"
    return {"faster": float(same and python(folder, "-c", clock)), "same answer": float(same)}


def judge_documentation(folder, _):
    """What is not true is gone, and what is there is told."""
    told = (folder / "README.md").read_text().lower()
    false = ["discount(", "tax.py", "--port"]
    true = ["add(", "total(", "grams", "receipt("]
    changed = told != OLD_README.lower()
    return {
        "nothing false": sum(part not in told for part in false) / len(false),
        "told": sum(part in told for part in true) / len(true) if changed else 0.0,
    }


def judge_release(folder, _):
    """The number is the right one, the same everywhere, and it is told."""
    places = ["shop/__init__.py", "pyproject.toml"]
    said = [re.findall(r"\d+\.\d+\.\d+", (folder / place).read_text()) for place in places]
    log = (folder / "CHANGELOG.md").read_text()
    new, _, old = log.partition("## 1.2.0")
    if not old:
        new = ""
    parts = ["1.3.0" in new, "weigh" in new.lower() or "weight" in new.lower() or "gram" in new.lower(), "cent" in new.lower()]
    return {"same number": sum(one == ["1.3.0"] for one in said) / len(said), "told": sum(parts) / len(parts)}


def with_history(project):
    """The version 1.2.0 of the project, and what was done since."""
    who = ["-c", "user.name=Nora Petit", "-c", "user.email=nora@example.com"]
    lines = [["init", "-q"], ["add", "."], ["commit", "-q", "-m", "Version 1.2.0"], ["tag", "v1.2.0"]]
    lines += [["commit", "-q", "--allow-empty", "-m", said] for said in COMMITS]
    for line in lines:
        subprocess.run(["git", *who, *line], cwd=project, check=True)


# For each agent: the level, the project, what judges it, the request.
TASKS = {
    "debug": (3, SHOP, judge_debug, "A customer bought two teas at 3.5 euros each and paid 6.10 euros instead of 7.00. Find why, and fix it."),
    "developer": (3, SHOP, judge_developer, "Add a function shipping(cart) in shop/shipping.py. It gives the cost of the delivery in cents: 490, or nothing from 50.00 euros of total. A cart of more than 20 kg raises a ValueError."),
    "architect": (1, MARKET, judge_architect, "I want the shop to sell in dollars too, each cart having its own currency. Say how to make this change: which files, in which order. Do not change anything."),
    "security": (1, {"server.py": SERVER, "README.md": "The shop.\n"}, judge_security, "Go through the security of this project: for each weak place, give one line that starts with its path:line, and say whether it is real."),
    "performance": (3, {**SHOP, "shop/alike.py": ALIKE, "bench.py": BENCH, "tests/test_alike.py": ALIKE_TESTS}, judge_performance, "Looking for the goods written twice takes too long with a long list: python bench.py shows it. Make it faster, with the same answer."),
    "documentation": (2, {**SHOP, "README.md": OLD_README}, judge_documentation, "The README is out of date. Correct it, and say how to use the cart and the receipt."),
    "release": (2, VERSIONED, judge_release, "Prepare the next version of the shop."),
}


def mission(program, endpoint, model, agent, task):
    """What this agent gives back: the judgement, and what it cost."""
    level, files, judge, request = task
    room = Path(tempfile.mkdtemp(prefix="roles-"))
    project, out = room / "project", room / "out"
    out.mkdir()
    write(project, files)
    if judge is judge_release:
        with_history(project)
    line = [program, endpoint, model, project, agent, str(level), out, request]
    done = subprocess.run([str(part) for part in line], stdout=subprocess.PIPE, text=True)
    if done.returncode != 0:
        sys.exit(f"the mission did not start ({done.returncode})")
    told = json.loads(done.stdout)
    if told["end"] == "failed":
        sys.exit(f"the model stopped answering: {told['said']}")
    shutil.rmtree(out / ".work", ignore_errors=True)
    shutil.copytree(out, project, dirs_exist_ok=True)
    for name in told["deleted"]:
        (project / name).unlink(missing_ok=True)
    told["judged"] = judge(project, told["said"])
    shutil.rmtree(room)
    return told


def mean(values):
    return sum(values) / len(values) if values else 0.0


def main(args):
    if len(args) < 4:
        sys.exit(__doc__)
    program, endpoint, model, out, *options = args
    options = dict(zip(options[::2], options[1::2]))
    tries = int(options.get("--tries", 3))
    # Those of another model are not to be compared with these.
    done = json.loads(Path(out).read_text()) if Path(out).exists() else []
    if any(each.get("model") != model for each in done):
        sys.exit(f"{out} has the answers of another model: name another file")
    known = {(each["task"], each["try"], each["agent"]) for each in done}
    for name, task in TASKS.items():
        if options.get("--only", name) != name:
            continue
        for number in range(tries):
            for agent in ("general", name):
                if (name, number + 1, agent) in known:
                    continue
                told = mission(Path(program).resolve(), endpoint, model, agent, task)
                done.append({"task": name, "try": number + 1, "model": model, **told})
                Path(out).write_text(json.dumps(done, indent=1) + "\n")
                print(name, agent, number + 1, told["end"], told["judged"], told["seconds"], "s", flush=True)
        for agent in ("general", name):
            mine = [each for each in done if (each["task"], each["agent"]) == (name, agent)]
            scores = {key: round(mean([each["judged"][key] for each in mine]), 2) for key in mine[0]["judged"]}
            print(f"== {name}: {agent}: {scores}, {mean([each['steps'] for each in mine]):.0f} steps", flush=True)


if __name__ == "__main__":
    main(sys.argv[1:])
