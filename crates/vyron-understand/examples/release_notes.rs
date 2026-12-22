//! The notes of a release of VYRON, written from the commits since the
//! version before it. Run from the repository:
//!
//! ```text
//! cargo run -q -p vyron-understand --example release_notes -- v0.2.0
//! cargo run -q -p vyron-understand --example release_notes -- v0.2.0 --changelog CHANGELOG.md
//! ```
//!
//! The first prints the notes (the CI puts them on the GitHub release);
//! the second puts them on top of the changelog (`scripts/release.sh`).
//! `--date YYYY-MM-DD` gives the date, today's (UTC) otherwise.

use std::process::ExitCode;
use vyron_understand::changelog::Web;
use vyron_understand::release;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut tag = None;
    let mut date = None;
    let mut changelog = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--date" => date = args.next(),
            "--changelog" => changelog = args.next(),
            _ if tag.is_none() && !a.starts_with('-') => tag = Some(a),
            _ => return usage(),
        }
    }
    let Some(tag) = tag else {
        return usage();
    };
    if release::Number::parse(&tag).is_none() {
        eprintln!("{tag}: not a version (vX.Y.Z or vX.Y.Z-preview)");
        return ExitCode::FAILURE;
    }
    let date = date.unwrap_or_else(|| jiff::Timestamp::now().strftime("%Y-%m-%d").to_string());
    let here = match std::env::current_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let Some(repo) = vyron_git::Repo::discover(&here) else {
        eprintln!("not in a Git repository");
        return ExitCode::FAILURE;
    };
    let since = release::previous(&repo.tags(), &tag);
    let commits = repo.log_since(since.as_deref(), 100_000);
    let web = repo.remote_url("origin").as_deref().and_then(Web::of);
    let text = release::notes(&tag, &date, since.as_deref(), &commits, web.as_ref());
    match changelog {
        None => print!("{text}"),
        Some(path) => {
            let old = std::fs::read_to_string(&path).unwrap_or_default();
            let new = vyron_understand::changelog::insert(&old, &text);
            if let Err(e) = std::fs::write(&path, new) {
                eprintln!("{path}: {e}");
                return ExitCode::FAILURE;
            }
            eprintln!(
                "{path}: VYRON {} added, {} commits since {}",
                tag.trim_start_matches('v'),
                commits.len(),
                since.as_deref().unwrap_or("the first one")
            );
        }
    }
    ExitCode::SUCCESS
}

fn usage() -> ExitCode {
    eprintln!("usage: release_notes vX.Y.Z [--date YYYY-MM-DD] [--changelog FILE]");
    ExitCode::from(2)
}
