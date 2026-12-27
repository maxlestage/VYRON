//! How long the search by meaning takes: the pieces of a project made, then,
//! with the address of a model, two questions, its vectors kept in a file.
//!
//! `cargo run --release -p vyron-agent --example meaning_times <folder> [address file]`

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use vyron_agent::semantic::{Semantic, gather};
use vyron_filesystem::Exclude;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(root) = args.first() else {
        eprintln!("meaning_times <folder> [address file]");
        return;
    };
    let exclude = Exclude::new(&["target", "node_modules", ".git"]);
    let go = AtomicBool::new(false);
    let known = vyron_agent::private_values(Path::new(root));
    for _ in 0..3 {
        let start = Instant::now();
        let got = gather(Path::new(root), &exclude, "", &HashMap::new(), &known, &go);
        let bytes: usize = got.pieces.iter().map(|p| p.text.len()).sum();
        println!(
            "{} pieces, {} MB, left out: {}, {:?}",
            got.pieces.len(),
            bytes >> 20,
            got.left_out,
            start.elapsed()
        );
    }
    let [_, address, file] = &args[..] else {
        return;
    };
    let mut provider = vyron_ai::Provider::new(vyron_ai::find("custom"));
    provider.endpoint.clone_from(address);
    provider.model = "trial".into();
    let got = gather(Path::new(root), &exclude, "", &HashMap::new(), &known, &go);
    for _ in 0..2 {
        // As when the window was just opened: the file is read.
        let mut search = Semantic::new(provider.clone(), Some(file.into()));
        for _ in 0..2 {
            let (start, sent) = (Instant::now(), search.sent);
            let found = search.nearest("price", &got.pieces, 20, &go, &mut |_, _| {});
            println!(
                "{:?} found, {} sent, {:?}",
                found.map(|f| f.len()),
                search.sent - sent,
                start.elapsed()
            );
        }
    }
}
