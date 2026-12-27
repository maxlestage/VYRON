//! « If I change this function, what may break? »: the answer is checked by
//! breaking the function. A small project is built and its tests run, once
//! for each of its functions: those that fail are those that were announced.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use vyron_filesystem::Exclude;
use vyron_understand::code;

const CART: &str = "use crate::price::taxed;

#[derive(Default)]
pub struct Cart {
    lines: Vec<u32>,
}

impl Cart {
    pub fn add(&mut self, price: u32) {
        self.lines.push(price);
    }

    pub fn total(&self) -> u32 {
        self.lines.iter().map(|p| taxed(*p)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_added() {
        let mut cart = Cart::default();
        cart.add(3);
        assert_eq!(cart.lines, [3]);
    }

    #[test]
    fn the_total_is_taxed() {
        let mut cart = Cart::default();
        cart.add(3);
        assert_eq!(cart.total(), 6);
    }
}
";

const PRICE: &str = "pub fn taxed(price: u32) -> u32 {
    price * 2
}

pub fn shown(price: u32) -> String {
    format!(\"{price} €\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_shown() {
        assert_eq!(shown(2), \"2 €\");
    }
}
";

/// The tests of the project that fail.
fn failing(root: &Path) -> BTreeSet<String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let done = Command::new(cargo)
        .args(["test", "--offline", "--lib", "--no-fail-fast"])
        .current_dir(root)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .env("RUSTFLAGS", "")
        .env_remove("RUST_TEST_THREADS")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stdout).into_owned();
    let why = String::from_utf8_lossy(&done.stderr);
    assert!(said.contains("test result:"), "it did not run: {why}");
    let failed = said.lines().filter_map(|l| l.strip_suffix(" ... FAILED"));
    let last = |l: &str| l.rsplit("::").next().unwrap_or(l).to_owned();
    failed.map(last).collect()
}

#[test]
fn breaking_a_function_fails_the_tests_that_were_announced() {
    let folder = std::env::temp_dir().join(format!("vyron-breaks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let root = folder.as_path();
    std::fs::create_dir_all(root.join("src")).unwrap();
    let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    // A workspace of its own, wherever the folder of the tests is.
    write(
        "Cargo.toml",
        "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
    );
    write("src/lib.rs", "pub mod cart;\npub mod price;\n");
    write("src/cart.rs", CART);
    write("src/price.rs", PRICE);
    assert_eq!(failing(root), BTreeSet::new());

    let exclude = Exclude::new(&["target"]);
    let code = code::build(root, &exclude, &AtomicBool::new(false));
    for (file, text, name, header) in [
        (
            "src/price.rs",
            PRICE,
            "taxed",
            "fn taxed(price: u32) -> u32 {",
        ),
        (
            "src/price.rs",
            PRICE,
            "shown",
            "fn shown(price: u32) -> String {",
        ),
        (
            "src/cart.rs",
            CART,
            "Cart.add",
            "fn add(&mut self, price: u32) {",
        ),
        (
            "src/cart.rs",
            CART,
            "Cart.total",
            "fn total(&self) -> u32 {",
        ),
    ] {
        let item = code.named_in(Path::new(file), name, 1).unwrap();
        let breaks = code.breaks(item, &[]);
        let said: BTreeSet<String> = breaks
            .tests
            .iter()
            .map(|r| code.items[r.item].name.clone())
            .collect();
        assert!(breaks.tests.iter().all(|r| r.sure), "{name}: {said:?}");
        let broken = format!("{header}\n    if true {{ panic!(\"broken\"); }}");
        assert!(text.contains(header));
        write(file, &text.replace(header, &broken));
        assert_eq!(failing(root), said, "breaking {name}");
        assert!(!said.is_empty());
        write(file, text);
    }
    let _ = std::fs::remove_dir_all(folder);
}
