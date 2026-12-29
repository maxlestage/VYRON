//! `cargo run --example architecture -- <folder>`: the parts of a project,
//! what they are worth, and what would make them simpler.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use vyron_filesystem::Exclude;
use vyron_understand::architecture::{Architecture, Change};
use vyron_understand::{code, graph};

fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    let start = std::time::Instant::now();
    let (root, exclude) = (Path::new(&root), Exclude::default());
    let read = graph::build(root, &exclude, &AtomicBool::new(false));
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
    let start = std::time::Instant::now();
    let code = code::of_graph(root, &read, &exclude, &AtomicBool::new(false));
    let took = start.elapsed();
    let start = std::time::Instant::now();
    let apart = code.apart();
    println!("the code in {took:?}, told apart in {:?}", start.elapsed());
    for one in &apart {
        println!("divide {}", code.files[one.file].display());
        for group in &one.groups {
            let names = group.items.iter().map(|&n| code.items[n].full_name());
            let names: Vec<String> = names.take(5).collect();
            let (lines, users) = (group.lines, group.users);
            println!("    {lines} lines, {users} users: {}", names.join(", "));
        }
    }
    let start = std::time::Instant::now();
    let flows = code.flows(&one);
    println!("{} flows in {:?}", flows.len(), start.elapsed());
    for flow in flows.iter().take(12) {
        let sides = |all: &[code::Side]| {
            let all = all.iter().take(4);
            let all = all.map(|side| format!("{} ({})", side.part.display(), side.items.len()));
            all.collect::<Vec<_>>().join(", ")
        };
        println!("{} of {}", code.items[flow.item].name, flow.home.display());
        println!("    given by {}", sides(&flow.given));
        println!("    taken by {}", sides(&flow.taken));
    }
}
