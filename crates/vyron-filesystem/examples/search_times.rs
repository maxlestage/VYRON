//! How long a search in a project takes: `search_times <folder> [rounds]`.
//! For each text, the lines found and the times, the slowest last.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use vyron_core::search::Query;
use vyron_filesystem::{Exclude, project};

/// Rare, common, absent, short, of several words; after a `/`, a regular
/// expression.
const TEXTS: [&str; 10] = [
    "AtomicBool",
    "return",
    "vyron_nowhere_at_all",
    "fn main",
    "unsafe impl Send",
    "é",
    "Connection reset",
    "xyzzy",
    r"/fn \w+_twice",
    r"/nowhere\d+$",
];

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().expect("the folder of the project");
    let rounds: usize = args.next().map_or(3, |n| n.parse().expect("a number"));
    let root = Path::new(&root);
    let no = AtomicBool::new(false);
    let start = Instant::now();
    let (files, _) = project::list_files(root, &Exclude::default(), &no);
    println!("{} files listed in {:?}", files.len(), start.elapsed());
    let mut all: Vec<std::time::Duration> = Vec::new();
    for text in TEXTS {
        let mut query = Query::new(text.trim_start_matches('/'));
        query.regex = text.starts_with('/');
        let mut times = Vec::new();
        let mut lines = 0;
        for _ in 0..rounds {
            let start = Instant::now();
            lines = project::search(root, &files, &query, &Default::default(), &no).lines;
            times.push(start.elapsed());
        }
        all.extend(&times);
        println!("{text}: {lines} lines, {times:?}");
    }
    all.sort();
    println!("p95: {:?}", all[(all.len() * 95).div_ceil(100) - 1]);
}
