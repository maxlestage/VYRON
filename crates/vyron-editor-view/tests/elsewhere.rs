//! The line that runs a file, in the container of its project.
#![cfg(unix)]

#[path = "../../vyron-core/tests/elsewhere/mod.rs"]
mod elsewhere;

use std::path::Path;
use std::sync::Arc;
use vyron_core::Language;
use vyron_core::process::{Room, written_for};
use vyron_editor_view::runnable::{Runnable, line};

#[test]
fn a_file_runs_with_the_programs_and_the_names_of_its_container() {
    let top = std::env::temp_dir().join(format!("vyron-line-there-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&top);
    let top = {
        std::fs::create_dir_all(top.join("shop/tills")).unwrap();
        top.canonicalize().unwrap()
    };
    let root = top.join("shop");
    let room: Arc<dyn Room> = Arc::new(elsewhere::Elsewhere::of(&root, &top));
    let home = root.join(".venv");
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(home.join("pyvenv.cfg"), "version = 3.14\n").unwrap();
    let named = room.there(&home).unwrap();
    let says = format!("VIRTUAL_ENV='{named}'\n");
    std::fs::write(home.join("bin/activate"), says).unwrap();
    std::fs::write(root.join("tills/pyproject.toml"), "[project]\n").unwrap();
    std::fs::write(root.join("tills/test_till.py"), "").unwrap();

    let runs = |file: &str, language, text, what: Runnable, open: Option<&Path>| {
        let hidden = vyron_core::script::hidden;
        let write = || line(&what, language, &root.join(file), text, &root, open, hidden);
        written_for(Some(room.clone()), write).unwrap().1
    };
    let python = |file: &str, what, open| runs(file, Language::Python, "", what, open);
    let program = || Runnable::Program;
    // The terminal starts in the project, or goes there by its name.
    assert_eq!(
        python("main.py", program(), Some(&root)),
        ".venv/bin/python main.py"
    );
    let from = python("main.py", program(), Some(&top));
    let there = room.there(&root).unwrap();
    assert_eq!(from, format!("cd {there}; .venv/bin/python main.py"));
    // The environment of the whole project, from a folder of it.
    let test = Runnable::Test("test_total".into());
    let from = python("tills/test_till.py", test, Some(&root));
    assert!(
        !from.contains(&*root.to_string_lossy()) && from.contains(".venv/bin/python -m"),
        "{from}"
    );
    // A shell the computer may not have.
    let text = "#!/usr/bin/env ksh\n";
    let ksh = runs("a.ksh", Language::Shell, text, program(), Some(&root));
    assert_eq!(ksh, "ksh a.ksh");
    std::fs::remove_dir_all(&top).unwrap();
}
