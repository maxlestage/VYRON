//! How long the index of a project takes: made, looked at again, and asked.
//!
//! `cargo run --release -p vyron-agent --example index_times <folder> [file]`

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use vyron_agent::index::Index;
use vyron_filesystem::Exclude;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(root) = args.first() else {
        eprintln!("index_times <folder> [file]");
        return;
    };
    let exclude = Exclude::new(&["target", "node_modules", ".git"]);
    let go = AtomicBool::new(false);
    let kept = args.get(1).map(|f| Path::new(f).to_owned());
    for what in ["made", "from the disk"] {
        let kept = kept.clone();
        let index = Index::new(Path::new(root)).kept(move || kept);
        for what in [what, "again", "again"] {
            let start = Instant::now();
            index.refresh(&exclude, &go);
            println!("{what}: {:?}", start.elapsed());
        }
    }
}
