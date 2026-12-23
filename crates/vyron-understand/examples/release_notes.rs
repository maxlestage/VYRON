//! The notes of a release of VYRON: the ones written by hand under
//! `## Unreleased` in CHANGELOG.md, else the commits since the version
//! before it. Run from the repository:
//!
//! ```text
//! cargo run -q -p vyron-understand --example release_notes -- v0.2.0
//! cargo run -q -p vyron-understand --example release_notes -- v0.2.0 --changelog CHANGELOG.md
//! cargo run -q -p vyron-understand --example release_notes -- v0.2.0 --from CHANGELOG.md
//! cargo run -q -p vyron-understand --example release_notes -- v0.2.0 --above 0.1.0
//! ```
//!
//! The first prints the notes made from the commits. The second gives the
//! version and its date to the notes written by hand, or puts those made
//! from the commits on top of the changelog (`scripts/release.sh`). The
//! third prints what the changelog says of the version (the CI puts it on
//! the GitHub release), and fails when it says nothing. The last fails when
//! the version is not above the one given. `--date YYYY-MM-DD` gives the
//! date, today's (UTC) otherwise.

use std::process::ExitCode;
use vyron_understand::changelog::{self, Web};
use vyron_understand::release;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut tag = None;
    let mut date = None;
    let mut changelog = None;
    let mut from = None;
    let mut above = None;
    while let Some(a) = args.next() {
        let value = match a.as_str() {
            "--date" => &mut date,
            "--changelog" => &mut changelog,
            "--from" => &mut from,
            "--above" => &mut above,
            _ if tag.is_none() && !a.starts_with('-') => {
                tag = Some(a);
                continue;
            }
            _ => return usage(),
        };
        // An option without its value is not one that was not given.
        let Some(given) = args.next() else {
            return usage();
        };
        *value = Some(given);
    }
    let Some(tag) = tag else {
        return usage();
    };
    let done = match (from, above, changelog) {
        (Some(file), None, None) => print_from(&tag, &file),
        (None, Some(current), None) => is_above(&tag, &current),
        (None, None, file) => write_notes(&tag, date, file.as_deref()),
        _ => return usage(),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn number(tag: &str) -> Result<release::Number, String> {
    release::Number::parse(tag)
        .ok_or_else(|| format!("{tag}: not a version (vX.Y.Z or vX.Y.Z-preview)"))
}

/// Prints the part of the version in the changelog.
fn print_from(tag: &str, file: &str) -> Result<(), String> {
    number(tag)?;
    let version = tag.trim_start_matches('v');
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let part = changelog::section(&text, version)
        .ok_or_else(|| format!("{file}: no notes for VYRON {version} (scripts/release.sh)"))?;
    print!("{part}");
    Ok(())
}

/// A VYRON is only offered what is newer than itself.
fn is_above(tag: &str, current: &str) -> Result<(), String> {
    if number(tag)? > number(current)? {
        return Ok(());
    }
    Err(format!(
        "{} is not above {current}: the programs already given out would not be offered it.",
        tag.trim_start_matches('v')
    ))
}

/// Writes the notes on top of the changelog, or prints those made from the
/// commits when there is none.
fn write_notes(tag: &str, date: Option<String>, file: Option<&str>) -> Result<(), String> {
    number(tag)?;
    let date = date.unwrap_or_else(|| jiff::Timestamp::now().strftime("%Y-%m-%d").to_string());
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let repo = vyron_git::Repo::discover(&here).ok_or("not in a Git repository")?;
    let since = release::previous(&repo.tags(), tag);
    let since = since.as_deref();
    let web = repo.remote_url("origin").as_deref().and_then(Web::of);
    let from_commits = || {
        let commits = repo.log_since(since, 100_000);
        release::notes(tag, &date, since, &commits, web.as_ref())
    };
    let Some(file) = file else {
        print!("{}", from_commits());
        return Ok(());
    };
    let old = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        // One that is there and cannot be read is not written over.
        Err(e) => return Err(format!("{file}: {e}")),
    };
    let (rest, notes, origin) = match changelog::unreleased(&old) {
        Some(text) => (
            changelog::without_unreleased(&old),
            release::written(tag, &date, &text, since, web.as_ref()),
            "as written under Unreleased",
        ),
        None => (
            old,
            from_commits(),
            "nothing under Unreleased: from the commits",
        ),
    };
    std::fs::write(file, changelog::insert(&rest, &notes)).map_err(|e| format!("{file}: {e}"))?;
    eprintln!(
        "{file}: VYRON {} added, {origin}",
        tag.trim_start_matches('v')
    );
    Ok(())
}

fn usage() -> ExitCode {
    eprintln!(
        "usage: release_notes vX.Y.Z [--date YYYY-MM-DD] [--changelog FILE | --from FILE | --above X.Y.Z]"
    );
    ExitCode::from(2)
}
