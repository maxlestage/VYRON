//! Which function costs, with the real recorders: in a program made for this,
//! the slow function is named, and the one that holds too much memory too.
//!
//! `cargo test -p vyron-understand --test real_costs -- --ignored` runs those
//! whose recorder is on this computer; `VYRON_TEST_RECORDERS=required` wants
//! them all.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use vyron_core::process;
use vyron_understand::costs::{self, Costs, Problem, What};

const MAIN: &str = r#"mod panier;

fn main() {
    let tickets = panier::garder(4000);
    let mut total = 0u64;
    for client in 0..100 {
        total = total.wrapping_add(panier::remises(client));
        total = total.wrapping_add(panier::ligne(client));
    }
    println!("{total} {}", tickets.len());
}

#[test]
fn le_total() {
    for client in 0..40 {
        assert_ne!(panier::remises(client) + panier::ligne(client), 0);
    }
}
"#;

/// Line 6 is the slow one, line 21 the one that keeps.
const PANIER: &str = r#"/// Compares each article with all the others.
pub fn remises(client: u64) -> u64 {
    let articles: Vec<u64> = (0..6000).map(|n| (n * 7919 + client) % 5003).collect();
    let mut communs = 0;
    for a in &articles {
        communs += articles.iter().filter(|b| a.wrapping_mul(31) ^ *b == client).count() as u64;
    }
    communs + 1
}

/// Quick.
pub fn ligne(client: u64) -> u64 {
    (0..20_000).fold(client, |a, b| a.rotate_left(3) ^ b)
}

/// Keeps a whole text for each ticket.
pub fn garder(combien: usize) -> Vec<String> {
    let mut gardes = Vec::new();
    for n in 0..combien {
        let texte = format!("{n:>10000}");
        gardes.push(texte.clone());
    }
    gardes
}
"#;

const C: &str = "#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n
static char *gardes[4000];\n
static void garder(void) {\n    for (int n = 0; n < 4000; n++) {\n        gardes[n] = malloc(10000);
        memset(gardes[n], n, 10000);\n    }\n}\n
static unsigned lente(unsigned c) {\n    for (unsigned n = 0; n < 200000000; n++)
        c = c * 31 + (n ^ c >> 3);\n    return c;\n}\n
int main(void) {\n    garder();\n    printf(\"%u %d\\n\", lente(3), gardes[7][3]);\n}\n";

/// A folder of its own, gone at the end.
struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Project {
        let name = format!("vyron-real-costs-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Project(dir)
    }

    fn of_cargo(name: &str) -> Project {
        let cargo = "[package]\nname = \"caisse\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n";
        let files = [
            ("Cargo.toml", cargo),
            ("src/main.rs", MAIN),
            ("src/panier.rs", PANIER),
        ];
        Project::new(name, &files)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn here(what: What) -> bool {
    if process::which(what.recorder()).is_some() {
        return true;
    }
    let wanted = std::env::var("VYRON_TEST_RECORDERS").is_ok_and(|v| v == "required");
    assert!(!wanted, "{} is not on this computer", what.recorder());
    println!("{} is not on this computer: not tried", what.recorder());
    false
}

fn recorded(root: &Path, command: &str, what: What) -> Result<Costs, Problem> {
    let start = Instant::now();
    let within = root.join("recordings");
    let stop = AtomicBool::new(false);
    let mut said = |s| println!("  {s:?}");
    let costs = costs::record(command, what, (root, &within), &|| true, &stop, &mut said);
    println!("{command}: {costs:#?} in {:?}", start.elapsed());
    let left = std::fs::read_dir(&within).unwrap().count();
    assert_eq!(left, 0, "the recording is still there");
    costs
}

/// The function of a program that costs the most, and its worst line.
fn try_one(root: &Path, command: &str, what: What, name: &str, line: usize) {
    if !here(what) {
        return;
    }
    // What VYRON says then is to measure again.
    let mut tries = (0..4).map(|_| recorded(root, command, what));
    let costs = tries.find(|costs| *costs != Err(Problem::NotCaught));
    let costs = costs.expect("never caught as it starts").unwrap();
    let worst = &costs.functions[0];
    assert_eq!((worst.name.as_str(), worst.worst_line()), (name, line));
    assert!(worst.own * 100 > costs.total * 60, "{worst:?}");
}

#[test]
#[ignore = "needs samply"]
fn the_function_that_takes_the_time_is_named() {
    let project = Project::of_cargo("time");
    for command in ["cargo run --release", "cargo test"] {
        try_one(&project.0, command, What::Time, "remises", 6);
    }
}

#[test]
#[ignore = "needs heaptrack"]
fn the_function_that_holds_the_memory_is_named() {
    let project = Project::of_cargo("memory");
    try_one(&project.0, "cargo run", What::Memory, "garder", 21);
}

#[test]
#[ignore = "needs samply and a compiler of C"]
fn the_time_of_a_program_of_c_is_told_the_same_way() {
    try_c(What::Time, "lente", 16);
}

#[test]
#[ignore = "needs heaptrack and a compiler of C"]
fn the_memory_of_a_program_of_c_is_told_the_same_way() {
    try_c(What::Memory, "garder", 9);
}

fn try_c(what: What, name: &str, line: usize) {
    // Its recorder reads the lines of what another compiler writes.
    if cfg!(windows) {
        return;
    }
    let project = Project::new(&format!("c-{what:?}"), &[("src/caisse.c", C)]);
    let cc = std::process::Command::new("cc")
        .args(["-O1", "-g", "-o", "caisse", "src/caisse.c"])
        .current_dir(&project.0)
        .status();
    assert!(cc.is_ok_and(|done| done.success()));
    try_one(&project.0, "./caisse", what, name, line);
}
