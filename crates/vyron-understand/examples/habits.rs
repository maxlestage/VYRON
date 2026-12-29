//! How well the habits of a project name a file forgotten: each file of
//! each commit is hidden in turn, and asked back from the commits before.
//!
//! `cargo run -p vyron-understand --example habits -- <folder> [<commits>]`

use std::collections::HashSet;
use std::path::PathBuf;
use vyron_understand::habits::{MOST, missing};

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = PathBuf::from(args.next().expect("a folder"));
    let last: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(300);
    let repo = vyron_git::Repo::discover(&folder).expect("a repository");
    let commits = repo.contributions(20_000).expect("its history");
    let (mut whole, mut named, mut told) = (0, 0, 0);
    let (mut hidden, mut found, mut given) = (0, 0, 0);
    for (i, c) in commits.iter().enumerate().take(last) {
        let files: HashSet<PathBuf> = c.files.iter().map(|(p, ..)| p.clone()).collect();
        if files.is_empty() || files.len() > MOST {
            continue;
        }
        let before = &commits[i + 1..];
        let ask = |files: &HashSet<PathBuf>| missing(before.iter(), files, &|_| true);
        let all = ask(&files);
        whole += 1;
        named += all.len();
        told += usize::from(!all.is_empty());
        for file in files.iter().filter(|_| files.len() > 1) {
            // One never seen before cannot be asked back.
            if !before
                .iter()
                .any(|b| b.files.iter().any(|(p, ..)| p == file))
            {
                continue;
            }
            let mut rest = files.clone();
            rest.remove(file);
            let back = ask(&rest);
            hidden += 1;
            given += back.len();
            found += usize::from(back.iter().any(|u| u.file == *file));
        }
    }
    let share = |a: usize, b: usize| 100.0 * a as f64 / b.max(1) as f64;
    println!("{whole} commits asked as they are: {told} had a file named, {named} in all");
    println!(
        "{hidden} files hidden: {found} named ({:.0} %); {given} names given, {:.0} % right",
        share(found, hidden),
        share(found, given)
    );
}
