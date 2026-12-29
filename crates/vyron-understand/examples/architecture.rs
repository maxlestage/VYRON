//! `cargo run --example architecture -- <folder>`: the parts of a project,
//! what they are worth, and what would make them simpler.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use vyron_filesystem::Exclude;
use vyron_understand::architecture::{Architecture, Change};
use vyron_understand::graph;

fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    let start = std::time::Instant::now();
    let read = graph::build(
        Path::new(&root),
        &Exclude::default(),
        &AtomicBool::new(false),
    );
    let one = Architecture::of(&read);
    let took = start.elapsed();
    println!("{:?} in {took:?}", one.measures());
    let part = |n: usize| one.parts[n].display();
    let file = |n: usize| one.files[n].path.display();
    let changes = one.changes();
    for change in &changes {
        match change {
            Change::Cut {
                from, to, links, ..
            } => {
                println!("cut {} -> {}", part(*from), part(*to));
                for (a, b) in links {
                    println!("    {} -> {}", file(*a), file(*b));
                }
            }
            Change::Move { files, to, .. } => {
                println!("move to {}", part(*to));
                for n in files {
                    println!("    {}", file(*n));
                }
            }
        }
    }
    println!("{:?}", one.with(&changes).measures());
}
