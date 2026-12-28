//! Commands written for a container, and for this computer.
#![cfg(unix)]

mod elsewhere;

use std::path::Path;
use std::sync::Arc;
use vyron_core::process::{Room, is_for_elsewhere, named, written_for};
use vyron_core::{python, script};

#[test]
fn a_command_is_written_for_the_place_it_runs_in() {
    let top = std::env::temp_dir().join(format!("vyron-aim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    let root = top.join("shop");
    std::fs::create_dir_all(&root).unwrap();
    let room: Arc<dyn Room> = Arc::new(elsewhere::Elsewhere::of(&root, &top));
    let its = |of: &str| {
        let home = root.join(".venv");
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(home.join("pyvenv.cfg"), "version = 3.14\n").unwrap();
        let line = format!("VIRTUAL_ENV=\"{of}\"\nexport VIRTUAL_ENV\n");
        std::fs::write(home.join("bin/activate"), line).unwrap();
    };
    let python = || python::command_in(&root, &root);
    let there = || written_for(Some(room.clone()), python);

    // One made here does not start there, even when it works here.
    its(&root.join(".venv").to_string_lossy());
    std::fs::write(root.join(".venv/bin/python"), "").unwrap();
    assert_eq!(python(), ".venv/bin/python");
    assert_eq!(there(), "python3");
    // One made there leads nowhere here.
    its(&room.there(&root.join(".venv")).unwrap());
    std::fs::remove_file(root.join(".venv/bin/python")).unwrap();
    std::os::unix::fs::symlink("/nowhere/python3", root.join(".venv/bin/python")).unwrap();
    assert_ne!(python(), ".venv/bin/python");
    assert_eq!(there(), ".venv/bin/python");

    // Its programs are not looked for among those of here.
    let bash = || (script::place("no-such-shell"), named(&root.join("a.sh")));
    assert_eq!(bash().0, None);
    let (place, name) = written_for(Some(room.clone()), bash);
    assert_eq!(place.as_deref(), Some(Path::new("no-such-shell")));
    assert_eq!(Some(name), room.there(&root.join("a.sh")));
    assert!(!is_for_elsewhere(), "only as long as it is written");
    std::fs::remove_dir_all(&top).unwrap();
}

#[test]
fn what_goes_wrong_does_not_change_the_next_command() {
    let top = std::env::temp_dir().join(format!("vyron-aim-no-{}", std::process::id()));
    std::fs::create_dir_all(top.join("shop")).unwrap();
    let room: Arc<dyn Room> = Arc::new(elsewhere::Elsewhere::of(&top.join("shop"), &top));
    let write = || written_for(Some(room), || panic!("as a file that is odd would"));
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(write));
    assert!(failed.is_err() && !is_for_elsewhere());
    std::fs::remove_dir_all(&top).unwrap();
}
