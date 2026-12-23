//! What a program built with the feature `rehearsal` does in place of
//! opening the window: scripts/rehearsal.sh installs a version A with it,
//! then lets it become the version B.
//!
//! It updates itself with the same code as a VYRON for people, but trusts
//! only a key made for the trial and asks only a site on this computer. That
//! is why it is not an editor: who finds one can do nothing with it. No
//! program for people has any of this in it (scripts/for-people.sh).

use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;
use vyron_core::origin;
use vyron_ui::updates::{Updates, clean_after_update};
use vyron_update::{Applied, Channel, Install, UpdateError, apply, download, find, http_get};

/// Said whenever it is started like an editor. The CI looks for the words
/// "built for a rehearsal" in the programs for people: they are never there.
pub const MARK: &str = "This VYRON was built for a rehearsal of a release: \
    it is not an editor, and it is not for people.";

/// The variable with the public key of the trial, the only one trusted.
const KEY: &str = "VYRON_REHEARSAL_KEY";

/// The code of a program that did nothing: refused, or nothing newer.
const REFUSED: u8 = 3;

/// The longest it stays open when nobody closes it.
const LONGEST: Duration = Duration::from_secs(5 * 60);

/// Why an update was not made: a word for the rehearsal, and a sentence.
type Refusal = (&'static str, String);

/// What a rehearsal program does in place of opening the window. Always
/// `Some`: an option, so that the rest of `main` is still compiled.
pub fn instead(args: impl Iterator<Item = OsString>) -> Option<ExitCode> {
    let args: Vec<OsString> = args.collect();
    let words: Vec<Option<&str>> = args.iter().map(|a| a.to_str()).collect();
    Some(match words.as_slice() {
        [Some("--version" | "-V")] => {
            let (name, version) = (vyron_core::NAME, origin::version());
            println!("{name} {version} — rehearsal, not for people");
            ExitCode::SUCCESS
        }
        [Some("--rehearse"), Some("look"), _] => {
            clean_after_update();
            written(&args[2], &look(&Updates::here()), 0)
        }
        [Some("--rehearse"), Some("update"), _] => {
            clean_after_update();
            let (said, done) = update();
            written(&args[2], &said, if done { 0 } else { REFUSED })
        }
        [Some("--rehearse"), Some("stay"), _] => {
            let code = written(&args[2], &look(&Updates::here()), 0);
            until_closed();
            code
        }
        _ => {
            eprintln!("{MARK}");
            ExitCode::from(REFUSED)
        }
    })
}

/// Writes the report, then gives `code`. A file: a program of Windows
/// without a console may have nowhere to print.
fn written(report: &OsString, said: &Value, code: u8) -> ExitCode {
    match std::fs::write(Path::new(report), format!("{said}\n")) {
        Ok(()) => ExitCode::from(code),
        Err(e) => {
            eprintln!("{}: {e}", report.display());
            ExitCode::FAILURE
        }
    }
}

/// Which VYRON this is, and how it is installed.
fn look(here: &Updates) -> Value {
    let program = match &here.install {
        Install::Program(program) | Install::AppImage(program) => program.clone(),
        Install::Installer(_) => std::env::current_exe().unwrap_or_default(),
    };
    json!({
        "program": program.to_string_lossy(),
        "version": here.current,
        "commit": origin::get().map(|o| o.short()),
        "how": here.install.kind(),
        "found": null,
        "notes": null,
        "installer": null,
        "restart": null,
        "error": null,
        "why": null,
    })
}

/// Updates this program as VYRON does on a click: the report, and whether
/// it was done.
fn update() -> (Value, bool) {
    let mut here = Updates::here();
    let mut said = look(&here);
    let done = match renew(&mut here, &mut said) {
        Ok(()) => true,
        Err((error, why)) => {
            said["error"] = error.into();
            said["why"] = why.into();
            false
        }
    };
    (said, done)
}

/// Finds, downloads and applies the update, and says each step in `said`.
fn renew(here: &mut Updates, said: &mut Value) -> Result<(), Refusal> {
    let refused = |e: UpdateError| (named(&e), e.to_string());
    let key = std::env::var(KEY).unwrap_or_default();
    if key.trim().is_empty() {
        return Err(("no-key", format!("{KEY} is empty")));
    }
    // In place of the keys of VYRON, not beside them: it can never become
    // a version for people.
    here.keys = vec![key.trim().to_owned()];
    if !only_here(&here.url) {
        return Err(("not-here", here.url.clone()));
    }
    // A site sends elsewhere if it wants (GitHub does): what it sends is
    // checked all the same.
    let get = |url: &str, most: usize| {
        if only_here(url) {
            http_get(url, most)
        } else {
            Err(format!("{url}: not on this computer"))
        }
    };
    let platform = here.platform.as_deref();
    let platform = platform.ok_or_else(|| refused(UpdateError::NoFile))?;
    let keys: Vec<&str> = here.keys.iter().map(String::as_str).collect();
    // The channel of who never opened the preferences.
    let channel = Channel::default();
    let found = find(&here.current, channel, platform, &here.url, &get, &keys);
    let Some(found) = found.map_err(refused)? else {
        return Err(("none", "nothing newer".to_owned()));
    };
    said["found"] = found.version.to_string().into();
    said["notes"] = found.notes.clone().into();
    let kind = here.install.kind();
    let bytes = download(&found, kind, &get).map_err(refused)?;
    let (file, _) = found
        .files
        .get(&kind)
        .ok_or_else(|| refused(UpdateError::NoFile))?;
    match apply(&here.install, file, &bytes, &here.downloads).map_err(refused)? {
        Applied::Restart(program) => said["restart"] = program.to_string_lossy().into(),
        // Not opened: nobody is there to click in it. The rehearsal installs
        // it itself.
        Applied::Installer(file) => said["installer"] = file.to_string_lossy().into(),
    }
    Ok(())
}

/// The word of the report for an error. Every one is named: a new one has
/// to choose.
fn named(error: &UpdateError) -> &'static str {
    match error {
        UpdateError::Network(_) => "network",
        UpdateError::Unreadable(_) => "unreadable",
        UpdateError::BadSignature(_) => "bad-signature",
        UpdateError::WrongVersion(_) => "wrong-version",
        UpdateError::Format(_) => "format",
        UpdateError::NoFile => "no-file",
        UpdateError::TooBig(_) => "too-big",
        UpdateError::Tampered(_) => "tampered",
        UpdateError::Install(_) => "install",
        UpdateError::Moved { .. } => "moved",
        UpdateError::Expired(_) => "expired",
    }
}

/// Whether an address is `http://127.0.0.1:PORT/…`: a port alone up to the
/// first `/`, since `http://127.0.0.1:80@example.com/` leads to example.com.
fn only_here(url: &str) -> bool {
    url.strip_prefix("http://127.0.0.1:")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(port, _)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

/// Waits until its standard input is closed, but not for ever: a program
/// that is forgotten ends by itself.
fn until_closed() {
    let (open, closed) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        drop(open);
    });
    let _ = closed.recv_timeout(LONGEST);
}

#[cfg(test)]
mod tests {
    use super::only_here;

    #[test]
    fn only_a_site_of_this_computer_is_asked() {
        assert!(only_here("http://127.0.0.1:8080/releases"));
        for url in [
            "",
            "https://127.0.0.1:8080/releases",
            "http://127.0.0.1/releases",
            "http://127.0.0.1:/releases",
            "http://127.0.0.1:8080",
            "http://127.0.0.1:80@example.com/",
            "http://127.0.0.1:80.example.com/",
            "http://127.0.0.1.example.com:80/",
            "http://localhost:8080/releases",
            vyron_update::RELEASES_URL,
        ] {
            assert!(!only_here(url), "{url}");
        }
    }
}
