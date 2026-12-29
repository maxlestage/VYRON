use super::*;
use crate::test_radar::{Outcome, Stats};
use std::sync::atomic::AtomicUsize;

/// The code of a project made of these files.
fn read(files: &[(&str, &str)]) -> Code {
    read_with_its_graph(files).0
}

fn read_with_its_graph(files: &[(&str, &str)]) -> (Code, Graph) {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("vyron-code-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let exclude = Exclude::new(&["target"]);
    let graph = crate::graph::build(&root, &exclude, &AtomicBool::new(false));
    let code = of_graph(&root, &graph, &exclude, &AtomicBool::new(false));
    std::fs::remove_dir_all(&root).unwrap();
    (code, graph)
}

/// What a definition uses, by its full name: a doubtful one ends with `?`.
fn used(code: &Code, name: &str) -> Vec<String> {
    let from = place(code, name);
    let one = |l: &Link| {
        let mark = if l.sure { "" } else { "?" };
        format!("{}{mark}", code.items[l.to].full_name())
    };
    let mut names: Vec<String> = code.uses(from).iter().map(one).collect();
    names.sort();
    names
}

fn place(code: &Code, name: &str) -> usize {
    let found = code.items.iter().position(|i| i.full_name() == name);
    found.unwrap_or_else(|| panic!("{name}: {:#?}", code.items))
}

/// The tests that try a definition, the nearest first.
fn tried(code: &Code, name: &str) -> Vec<String> {
    let tests = code.tests_of(place(code, name)).into_iter();
    tests
        .map(|t| format!("{} {}", code.items[t.item].name, t.steps))
        .collect()
}

#[test]
fn rust_functions_and_their_tests() {
    let code = read(&[
        (
            "Cargo.toml",
            "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n",
        ),
        (
            "src/lib.rs",
            "mod cart;\npub mod price;\npub use cart::Cart;\n",
        ),
        (
            "src/cart.rs",
            "use crate::price::{self, taxed};
use std::fs;

pub struct Cart {
    lines: Vec<u64>,
}

impl Cart {
    pub fn new() -> Self {
        Cart { lines: Vec::new() }
    }

    /// Not `taxed` twice.
    pub fn total(&self) -> u64 {
        // rounded(…) is not called here.
        let sum = self.sum();
        println!(\"rounded {sum}\");
        taxed(sum)
    }

    fn sum(&self) -> u64 {
        self.lines.iter().sum()
    }

    pub fn save(&self) {
        fs::write(\"cart\", price::rounded(self.total()).to_string()).ok();
    }
}

pub fn write() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cart_has_a_total() {
        let cart = Cart::new();
        assert_eq!(cart.total(), 0);
    }
}
",
        ),
        (
            "src/price.rs",
            "pub fn taxed(price: u64) -> u64 {
    rounded(price * 120 / 100)
}

pub fn rounded(price: u64) -> u64 {
    price
}
",
        ),
        (
            "tests/shop.rs",
            "use shop::Cart;

#[test]
fn a_cart_is_saved() {
    let cart = Cart::new();
    cart.save();
}
",
        ),
    ]);
    assert_eq!(used(&code, "Cart.total"), ["Cart.sum", "taxed"]);
    // `fs::write` is of the library, whatever the file has.
    assert_eq!(used(&code, "Cart.save"), ["Cart.total", "rounded"]);
    assert_eq!(used(&code, "taxed"), ["rounded"]);
    assert_eq!(
        used(&code, "a_cart_has_a_total"),
        ["Cart", "Cart.new", "Cart.total"]
    );
    assert_eq!(
        used(&code, "a_cart_is_saved"),
        ["Cart", "Cart.new", "Cart.save"]
    );
    assert_eq!(
        tried(&code, "rounded"),
        ["a_cart_is_saved 2", "a_cart_has_a_total 3"]
    );
    assert!(tried(&code, "write").is_empty());
    let test = &code.items[place(&code, "a_cart_has_a_total")];
    assert!(test.test);
    assert_eq!((test.line, test.end), (37, 40));
    assert_eq!(code.at(Path::new("src/cart.rs"), 17), {
        Some(place(&code, "Cart.total"))
    });
    assert_eq!(code.at(Path::new("src/cart.rs"), 2), None);
}

#[test]
fn a_name_that_two_types_have_is_doubtful() {
    let code = read(&[(
        "src/main.rs",
        "struct Cart;
struct Shelf;

impl Cart {
    fn weigh(&self) {}
}

impl Shelf {
    fn weigh(&self) {}
    fn len(&self) {}
}

fn known(cart: &Cart) {
    cart.weigh();
}

fn unknown(all: Vec<Box<dyn Any>>) {
    for one in all {
        one.weigh();
        one.len();
    }
}
",
    )]);
    assert_eq!(used(&code, "known"), ["Cart", "Cart.weigh"]);
    // `len` is so common that it says nothing.
    assert_eq!(used(&code, "unknown"), ["Cart.weigh?", "Shelf.weigh?"]);
}

#[test]
fn python_functions_and_their_tests() {
    let code = read(&[
        ("shop/__init__.py", "from .cart import Cart\n"),
        (
            "shop/cart.py",
            "import os
from .price import taxed as with_tax


class Cart:
    def __init__(self, lines):
        self.lines = lines

    @property
    def count(self):
        return len(self.lines)

    def total(self):
        # remove() is not called here.
        return with_tax(sum(self.lines)) if self.count else 0


def remove(cart: Cart):
    os.remove(\"cart\")
    print(f\"{cart.total()} remove\")
",
        ),
        (
            "shop/price.py",
            "RATE = 1.2


def taxed(price):
    return price * RATE
",
        ),
        (
            "tests/test_cart.py",
            "from shop.cart import Cart


def test_a_cart_has_a_total():
    cart = Cart([1])
    assert cart.total() == 1.2
",
        ),
    ]);
    assert_eq!(used(&code, "Cart.total"), ["Cart.count", "taxed"]);
    assert_eq!(used(&code, "remove"), ["Cart", "Cart.total"]);
    assert_eq!(used(&code, "taxed"), ["RATE"]);
    assert_eq!(tried(&code, "taxed"), ["test_a_cart_has_a_total 2"]);
}

#[test]
fn go_functions_and_their_tests() {
    let code = read(&[
        ("go.mod", "module example.com/shop\n"),
        (
            "main.go",
            "package main

import (
\t\"os\"

\t\"example.com/shop/cart\"
)

func main() {
\tc := cart.New()
\tc.Add(1)
\tos.Exit(c.Total())
}

func Exit() {}
",
        ),
        (
            "cart/cart.go",
            "package cart

type Cart struct {
\ttaxed int
\tlines []int
}

func New() *Cart {
\treturn &Cart{}
}

func (c *Cart) Add(price int) {
\tc.lines = append(c.lines, taxed(price))
}

func (c *Cart) Total() int { return sum(c.lines) }
",
        ),
        (
            "cart/price.go",
            "package cart

func taxed(price int) int {
\treturn price * 2
}

func sum(all []int) (total int) {
\tfor _, one := range all {
\t\ttotal += one
\t}
\treturn total
}
",
        ),
        (
            "cart/cart_test.go",
            "package cart

import \"testing\"

func TestAdd(t *testing.T) {
\tc := New()
\tc.Add(2)
}
",
        ),
    ]);
    assert_eq!(used(&code, "main"), ["Cart.Add", "Cart.Total", "New"]);
    // The field `taxed` is not the function.
    assert_eq!(used(&code, "Cart"), [""; 0]);
    assert_eq!(used(&code, "Cart.Add"), ["Cart", "taxed"]);
    assert_eq!(used(&code, "Cart.Total"), ["Cart", "sum"]);
    assert_eq!(tried(&code, "taxed"), ["TestAdd 2"]);
}

#[test]
fn typescript_functions_and_their_tests() {
    let code = read(&[
        (
            "src/price.ts",
            "export function taxed(price: number): number {
  return price * 1.2;
}
",
        ),
        (
            "src/cart.ts",
            "import { taxed } from './price';
import { remove } from 'library';

export class Cart {
  total(lines: number[]): number {
    // taxed(…)
    const text = `taxed ${lines.length}`;
    return this.sum(lines);
  }

  sum(lines: number[]): number {
    return lines.map((one) => taxed(one)).length;
  }
}

export const empty = () => new Cart();
export const gone = () => remove(empty());
",
        ),
        ("src/other.ts", "export function remove() {}\n"),
        (
            "test/cart.test.ts",
            "import { Cart } from '../src/cart';

describe('the cart', () => {
  it('has a total', () => {
    const cart = new Cart();
    expect(cart.total([1])).toBe(1.2);
  });
});
",
        ),
    ]);
    assert_eq!(used(&code, "Cart.total"), ["Cart.sum"]);
    assert_eq!(used(&code, "Cart.sum"), ["taxed"]);
    // `remove` is of the library it is imported from.
    assert_eq!(used(&code, "gone"), ["empty"]);
    assert_eq!(tried(&code, "taxed"), ["has a total 3"]);
}

#[test]
fn rythme_functions_and_their_tests() {
    let code = read(&[
        (
            "prix.ry",
            "taux = 2

## The price with the tax.
fn taxe(prix) = prix * taux
",
        ),
        (
            "panier.ry",
            "use prix

fn _somme(lignes) = do
  total = 0
  total + lignes.len()

fn total(lignes) = prix.taxe(_somme(lignes))
",
        ),
        (
            "tests/panier_test.ry",
            "use panier

test \"un panier a un total\" = do
  assert panier.total([1]) == 2
",
        ),
    ]);
    assert_eq!(used(&code, "total"), ["_somme", "taxe"]);
    assert_eq!(used(&code, "taxe"), ["taux"]);
    assert_eq!(tried(&code, "taxe"), ["un panier a un total 2"]);
}

#[test]
fn shell_functions() {
    let code = read(&[
        (
            "lib.sh",
            "say() {
  echo \"$1\"
}
",
        ),
        (
            "build.sh",
            "#!/bin/sh
. ./lib.sh

build() {
  # clean is not called here.
  say \"clean first\"
}

clean() { rm -rf out; }

clean
build
",
        ),
    ]);
    assert_eq!(used(&code, "build"), ["say?"]);
    // What is outside of the functions is of the file.
    assert_eq!(used(&code, "build.sh"), ["build", "clean"]);
}

#[test]
fn a_model_is_told_what_uses_a_function_and_what_tries_it() {
    let code = read(&[
        (
            "shop/cart.py",
            "def taxed(price):\n    return price * 2\n\n\ndef total(prices):\n    return sum(taxed(p) for p in prices)\n",
        ),
        (
            "shop/bag.py",
            "def weigh(bag):\n    return bag.settle_up()\n",
        ),
        (
            "shop/bill.py",
            "class Bill:\n    def settle_up(self):\n        return 1\n",
        ),
        ("old/cart.py", "def taxed(price):\n    return price\n"),
        (
            "tests/test_cart.py",
            "from shop.cart import total\n\n\ndef test_total():\n    assert total([1]) == 2\n",
        ),
    ]);
    let shop = |p: &str| p.starts_with("shop/");
    assert_eq!(
        told(&code, "taxed", shop).unwrap(),
        "shop/cart.py:1: def taxed\n\
         Used by (1):\n- shop/cart.py:6: def total\n\
         Tests that try it (1):\n- tests/test_cart.py:4: test test_total, in 2 steps\n\
         Uses nothing of the project."
    );
    // Both, without a folder; the class before a name chooses.
    let both = told(&code, "taxed", |_| true).unwrap();
    assert!(both.contains("old/cart.py:1") && both.contains("shop/cart.py:1"));
    let bill = told(&code, "Bill::settle_up", |_| true).unwrap();
    assert!(bill.contains("- shop/bag.py:2: def weigh (?)"), "{bill}");
    assert!(
        bill.ends_with("read the line before relying on it."),
        "{bill}"
    );
    assert_eq!(told(&code, "nothing", |_| true), None);
}

/// In Go a type written without a capital is only for its package: its value
/// still says which method is called.
#[test]
fn a_type_of_the_package_is_known_by_its_value() {
    let code = read(&[
        ("go.mod", "module example.com/tree\n"),
        (
            "tree.go",
            "package tree

type node struct{}

func (n *node) insert() {}

type leaf struct{}

func (l *leaf) insert() {}
",
        ),
        (
            "tree_test.go",
            "package tree

func TestInsert(t *testing.T) {
\troot := &node{}
\troot.insert()
}
",
        ),
    ]);
    assert_eq!(used(&code, "TestInsert"), ["node", "node.insert"]);
}

#[test]
fn what_a_change_may_break_is_known_before_it() {
    let code = read(&[
        ("src/lib.rs", "mod cart;\nmod shop;\n"),
        (
            "src/cart.rs",
            "pub fn taxed(price: u32) -> u32 {
    price * 2
}

pub fn total(prices: &[u32]) -> u32 {
    prices.iter().map(|p| taxed(*p)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taxes() {
        assert_eq!(taxed(2), 4);
    }

    #[test]
    fn adds() {
        assert_eq!(total(&[1, 2]), 6);
    }
}
",
        ),
        (
            "src/shop.rs",
            "use crate::cart::total;

pub fn pay(prices: &[u32]) -> u32 {
    total(prices)
}

pub fn lonely() {}
",
        ),
    ]);
    let known = |name: &str, last: Outcome, flaky: bool| Stats {
        suite: "shop".into(),
        name: name.into(),
        outcomes: vec![Some(last)],
        last,
        flips: 0,
        flaky,
        broke: false,
        failures: 0,
        runs: 1,
        median_ms: None,
        message: String::new(),
        shots: Vec::new(),
    };
    let seen = [
        known("cart::tests::adds", Outcome::Failed, false),
        known("cart::tests::taxes", Outcome::Passed, true),
    ];
    let names = |all: &[usize]| -> Vec<String> {
        all.iter().map(|n| code.items[*n].name.clone()).collect()
    };
    let breaks = code.breaks(place(&code, "taxed"), &seen);
    // `total`, then `pay` through it.
    assert_eq!((breaks.depend, breaks.files, breaks.may_depend), (2, 2, 0));
    assert_eq!(breaks.watch(), Watch::Tested);
    assert_eq!(names(&breaks.failing), ["adds"]);
    assert_eq!(names(&breaks.unstable), ["taxes"]);
    // Used, or not, and nothing would say it.
    let total = code.breaks(place(&code, "total"), &[]);
    assert_eq!((total.depend, total.tests.len()), (1, 1));
    assert_eq!(
        code.breaks(place(&code, "lonely"), &[]).watch(),
        Watch::Alone
    );
}

/// The caret is in a text that may not be saved: the function is found again
/// by its name.
#[test]
fn the_function_being_written_is_found_in_the_project() {
    let saved = "struct Cart;\n\nimpl Cart {\n    fn total(&self) -> u32 {\n        2\n    }\n}\n";
    let code = read(&[("src/lib.rs", saved)]);
    let written = format!("// One\n// Two\n\n{saved}\nfn new() {{}}\n");
    let lib = Path::new("src/lib.rs");
    let at = |line| written_at(lib, &written, line);
    assert_eq!(at(1), None);
    assert_eq!(at(8), Some(("Cart.total".into(), 7)));
    let found = code.named_in(lib, "Cart.total", 7).unwrap();
    assert_eq!(code.items[found].line, 4);
    // Not saved yet: the project does not have it.
    assert_eq!(at(12), Some(("new".into(), 12)));
    assert_eq!(code.named_in(lib, "new", 12), None);
}

/// Two things in a file: `first` and `second` say how their functions are
/// written, each of 60 lines.
fn two_things(more: &str) -> Code {
    let long = |name: &str, uses: &str| {
        let lines = "    x += 1\n".repeat(58);
        format!("def {name}(x):\n{lines}    return {uses}\n\n\n")
    };
    let mut file = long("total", "taxed(x)") + &long("taxed", "x");
    file += &long("greeting", "bold(x)");
    file += &long("bold", "x");
    file += more;
    read(&[
        ("shop.py", &file),
        (
            "till.py",
            "from shop import total\n\n\ndef pay(x):\n    return total(x)\n",
        ),
        (
            "mail.py",
            "from shop import greeting\n\n\ndef send(x):\n    return greeting(x)\n",
        ),
        ("tests/test_shop.py", &file),
    ])
}

#[test]
fn a_file_that_does_several_things_is_told() {
    let code = two_things("");
    let all = code.apart();
    let [one] = &all[..] else {
        panic!("one file: {all:?}");
    };
    assert_eq!(code.files[one.file], Path::new("shop.py"));
    let named = |group: &Group| -> Vec<&str> {
        let names = group.items.iter().map(|&n| code.items[n].name.as_str());
        names.collect()
    };
    let named: Vec<_> = one.groups.iter().map(named).collect();
    assert_eq!(named, [["total", "taxed"], ["greeting", "bold"]]);
    for group in &one.groups {
        assert_eq!((group.lines, group.users), (120, 1));
    }
    // One function that uses both makes one thing of them.
    let joined = "def both(x):\n    return total(x) + greeting(x)\n";
    assert!(two_things(joined).apart().is_empty());
}

#[test]
fn a_type_and_what_it_does_are_one_thing_and_a_test_is_none() {
    let method = |name: &str| {
        let lines = "        let _ = 1;\n".repeat(60);
        format!("impl Cart {{\n    pub fn {name}(&self) {{\n{lines}    }}\n}}\n")
    };
    let lines = "        let _ = 2;\n".repeat(120);
    let tests =
        format!("#[cfg(test)]\nmod tests {{\n    #[test]\n    fn adds() {{\n{lines}    }}\n}}\n");
    let file = format!(
        "pub struct Cart;\n{}{}{tests}",
        method("add"),
        method("sum")
    );
    let code = read(&[
        (
            "Cargo.toml",
            "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n",
        ),
        ("src/lib.rs", &file),
    ]);
    assert!(code.items.iter().any(|one| one.owner == "Cart"));
    assert_eq!(code.apart(), []);
}

/// What goes from one part to another: the type and its part, who gives it,
/// who receives it.
fn flows(files: &[(&str, &str)]) -> Vec<[String; 3]> {
    let (code, graph) = read_with_its_graph(files);
    let parts = crate::architecture::Architecture::of(&graph);
    let side = |side: &Side| {
        let names = side.items.iter().map(|&n| code.items[n].full_name());
        let part = side.part.to_string_lossy().replace('\\', "/");
        format!("{part}: {}", names.collect::<Vec<_>>().join(", "))
    };
    let sides = |all: &[Side]| all.iter().map(side).collect::<Vec<_>>().join("; ");
    let told = |flow: &Flow| {
        let home = flow.home.to_string_lossy().replace('\\', "/");
        let name = &code.items[flow.item].name;
        [
            format!("{name} of {home}"),
            sides(&flow.given),
            sides(&flow.taken),
        ]
    };
    code.flows(&parts).iter().map(told).collect()
}

#[test]
fn the_types_that_go_from_one_crate_to_another() {
    let cart = "pub struct Cart;\npub struct Alone;\nimpl Cart {\n    pub fn new() -> Self {\n        Cart\n    }\n}\npub fn lost(_: Alone) {}\n";
    let shop = "use cart::Cart;\npub fn opened() -> Option<Cart> {\n    Some(Cart::new())\n}\n#[cfg(test)]\nmod tests {\n    use super::*;\n    fn made() -> Cart {\n        Cart::new()\n    }\n}\n";
    let till =
        "use cart::Cart;\npub fn paid(cart: &Cart) -> bool {\n    let _ = cart;\n    true\n}\n";
    let manifest = |name: &str| format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
    let (a, b, c) = (manifest("cart"), manifest("shop"), manifest("till"));
    let all = flows(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"cart\", \"shop\", \"till\"]\n",
        ),
        ("cart/Cargo.toml", &a),
        ("cart/src/lib.rs", cart),
        ("shop/Cargo.toml", &b),
        ("shop/src/lib.rs", shop),
        ("till/Cargo.toml", &c),
        ("till/src/lib.rs", till),
    ]);
    // `Alone` never leaves its part, and what a test does is not told.
    let wanted = ["Cart of cart", "cart: Cart.new; shop: opened", "till: paid"];
    assert_eq!(all, [wanted.map(str::to_owned)]);
}

#[test]
fn the_types_that_go_from_one_folder_to_another() {
    let all = flows(&[
        (
            "cart/cart.ts",
            "export interface Cart {\n  total: number;\n}\nexport function opened(): Cart {\n  return { total: 0 };\n}\n",
        ),
        (
            "till/pay.ts",
            "import { Cart } from \"../cart/cart\";\nexport function pay(cart: Cart): number {\n  return cart.total;\n}\n",
        ),
    ]);
    let wanted = ["Cart of cart", "cart: opened", "till: pay"];
    assert_eq!(all, [wanted.map(str::to_owned)]);
}
