//! The program itself, as its owner runs it.

mod up;

use std::path::Path;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    let program = env!("CARGO_BIN_EXE_vyron-server");
    Command::new(program).args(args).output().unwrap()
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

#[test]
fn a_server_is_made_and_its_people_are_seen_and_taken_out() {
    let folder = up::folder().join("ours");
    let place = folder.to_str().unwrap();
    let made = run(&["init", place, "The shop"]);
    assert!(made.status.success(), "{}", said(&made));
    let text = said(&made);
    let invitation = text.lines().map(str::trim).find(|line| line.len() == 43);
    let invitation = invitation.expect("the first invitation").to_owned();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = folder.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "only its owner reads it");
    }
    // Never over another.
    assert!(!run(&["init", place, "Another"]).status.success());

    let up = up::Up::on(folder.clone());
    let nora = up.join(&invitation, "Nora Petit").unwrap();
    // While it runs.
    let people = said(&run(&["people", place]));
    let id = nora.joined.person.to_string();
    let wanted = format!("{id}  Nora Petit, 1 computer(s), runs the server");
    assert_eq!(people.trim(), wanted);
    let copy = folder.with_file_name("copy.db");
    let done = run(&["copy", place, copy.to_str().unwrap()]);
    assert!(done.status.success() && copy.is_file(), "{}", said(&done));
    assert!(!run(&["remove", place, "nobody"]).status.success());
    assert!(run(&["remove", place, &id]).status.success());
    use vyron_collaboration::wire::{Me, Refusal};
    assert_eq!(nora.get::<Me>("/v1/me"), Err(Refusal::Session));
    assert_eq!(said(&run(&["people", place])), "");
    drop(up);
    let _ = std::fs::remove_dir_all(folder.parent().unwrap_or(Path::new("/nowhere")));
}

#[test]
fn what_it_does_not_know_is_told() {
    for args in [&[][..], &["dance"], &["init"], &["serve"]] {
        let done = run(args);
        assert_eq!(done.status.code(), Some(2), "{args:?}");
        assert!(said(&done).contains("Usage:"));
    }
    let done = run(&["serve", "/nowhere/at/all"]);
    assert!(!done.status.success());
    assert!(said(&done).contains("init makes it"), "{}", said(&done));
    assert!(run(&["--version"]).status.success());
}
