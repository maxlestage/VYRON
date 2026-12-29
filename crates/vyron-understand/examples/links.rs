//! Which function uses which in a project: `links <folder> [name]`. Without
//! a name, how many there are and how long it took; with one, what uses the
//! definitions of that name, and the tests that try them. With `--all`, each
//! link on a line: what `scripts/liens.py` compares with a language server.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use vyron_filesystem::Exclude;
use vyron_understand::{code, graph};

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().expect("the folder of the project");
    let name = args.next();
    let start = Instant::now();
    let exclude = Exclude::new(&[".git", "target", "node_modules"]);
    let (root, go_on) = (Path::new(&root), AtomicBool::new(false));
    let graph = graph::build(root, &exclude, &go_on);
    let files = start.elapsed();
    let code = code::of_graph(root, &graph, &exclude, &go_on);
    let took = start.elapsed();
    let place = |n: usize| {
        let i = &code.items[n];
        format!("{}:{}", code.files[i.file].display(), i.line)
    };
    match name.as_deref() {
        None => {
            let sure = code.links.iter().filter(|l| l.sure).count();
            let tests = code.items.iter().filter(|i| i.test).count();
            let folders = graph.by_folder().0;
            println!(
                "{} files with {} links, in {} folders with {}",
                graph.nodes.len(),
                graph.edges.len(),
                folders.nodes.len(),
                folders.edges.len()
            );
            println!(
                "{} files, {} definitions, {tests} tests, {} links ({sure} sure), {took:?}, the files alone {files:?}",
                code.files.len(),
                code.items.len() - code.files.len(),
                code.links.len()
            );
        }
        Some("--all") => {
            for (n, i) in code.items.iter().enumerate() {
                let kind = if i.test { "test" } else { &i.kind };
                println!(
                    "item\t{n}\t{}\t{}\t{kind}\t{}",
                    place(n),
                    i.end,
                    i.full_name()
                );
            }
            for l in &code.links {
                println!("link\t{}\t{}\t{}\t{}", l.from, l.to, l.line, l.sure);
            }
        }
        Some(name) => {
            let of = |i: &code::Item| i.name == name || i.full_name() == name;
            for (n, i) in code.items.iter().enumerate().filter(|(_, i)| of(i)) {
                println!("{} {} ({})", i.kind, i.full_name(), place(n));
                for l in code.users(n) {
                    let mark = if l.sure { "" } else { " ?" };
                    println!(
                        "  used by {} ({}){mark}",
                        code.items[l.from].full_name(),
                        place(l.from)
                    );
                }
                for t in code.tests_of(n) {
                    let mark = if t.sure { "" } else { " ?" };
                    println!(
                        "  tried by {} ({}, {} steps){mark}",
                        code.items[t.item].full_name(),
                        place(t.item),
                        t.steps
                    );
                }
            }
        }
    }
}
