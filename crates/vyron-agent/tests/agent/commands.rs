//! Before a command, the files nothing else could give back are copied, and
//! the person says yes knowing what is not.

use super::kept::{clean, kept, names, read};
use super::*;
use vyron_agent::Copying;
use vyron_agent::verdict::Unchecked;
use vyron_filesystem::copies::{Copies, Did, NotKept};
use vyron_git::trust;

const END: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```";

/// A reply that runs a command.
fn runs(command: &str) -> &'static str {
    let call = serde_json::json!({"tool": "run", "command": command});
    Box::leak(format!("```json\n{call}\n```").into_boxed_str())
}

/// The command that deletes these files of the project.
fn deletes(files: &str) -> String {
    let tool = if cfg!(windows) { "del" } else { "rm" };
    format!("{tool} {files}")
}

/// The command that deletes a folder and all it holds.
fn deletes_all(folder: &str) -> String {
    let tool = if cfg!(windows) {
        "rmdir /s /q"
    } else {
        "rm -r"
    };
    format!("{tool} {folder}")
}

/// Runs a task; `answer` is what is said to each question about a command.
fn work(
    task: Task,
    commands: &[&str],
    mut answer: impl FnMut(&str, &Copying) -> Approval,
) -> Vec<Update> {
    let mut task = task;
    let mut replies: Vec<&'static str> = commands.iter().map(|c| runs(c)).collect();
    replies.push(END);
    let (endpoint, server) = model(replies);
    task.provider.endpoint = endpoint;
    let (yes, answers) = mpsc::channel();
    let mut updates = Vec::new();
    run(task, &AtomicBool::new(false), &answers, |u| {
        if let Update::Approve { command, copies } = &u {
            yes.send(answer(command, copies)).unwrap();
        }
        updates.push(u);
    });
    server.join().unwrap();
    updates
}

/// What each question said of the copies.
fn questions(updates: &[Update]) -> Vec<Copying> {
    let one = |u: &Update| match u {
        Update::Approve { copies, .. } => Some(copies.clone()),
        _ => None,
    };
    updates.iter().filter_map(one).collect()
}

fn but(names: &[&str]) -> Copying {
    Copying::First {
        not_kept: names.iter().map(|n| n.to_string()).collect(),
        beyond: 0,
    }
}

pub(super) fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

pub(super) fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=Nora Petit"])
        .args(["-c", "user.email=nora@example.com"])
        .args(["-c", "protocol.file.allow=always"])
        .args(args)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{args:?}: {said}");
}

/// A project with a commit; none without Git.
pub(super) fn repository(name: &str) -> Option<PathBuf> {
    if !vyron_git::available() {
        return None;
    }
    let root = project(name);
    write(
        &root,
        ".gitignore",
        ".env\nconfig/\nnode_modules/\ntarget/\nbuild/\ndata/\n",
    );
    write(&root, "local.yml", "as it was sent");
    git(&root, &["init", "-q"]);
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "first"]);
    Some(root)
}

/// The text of the copy of a file.
fn copy_of(root: &Path, name: &str) -> String {
    let files = kept(root);
    let file = files.iter().find(|f| f.path == name);
    let file = file.unwrap_or_else(|| panic!("{name} is not kept: {files:?}"));
    let bytes = Copies::new(store(root)).content(&file.id).unwrap();
    String::from_utf8(bytes).unwrap()
}

/// A command the person let run shows a private file to the model as
/// `read_file` does: the window is told, and is not when it was refused.
/// A command that fails may miss the version the project asks for: it is told
/// once, and only read.
#[test]
fn the_version_the_project_asks_for_is_told_when_a_command_fails() {
    let root = project("version-asked");
    let manifest = "[package]\nname = \"shop\"\nrust-version = \"99.0\"\n";
    std::fs::write(root.join("Cargo.toml"), manifest).unwrap();
    let commands = [
        "cargo --version",
        "cargo no-such-thing",
        "cargo no-such-thing",
    ];
    let told = work(task("", &root, "Build it"), &commands, |_, _| {
        Approval::Once
    });
    let results = told.iter().filter_map(|u| match u {
        Update::Result(_, said) if said.starts_with("Exit code") => Some(said),
        _ => None,
    });
    let told = |said: &String| said.contains("The project asks for Rust ≥ 99.0 (Cargo.toml).");
    let told: Vec<bool> = results.map(told).collect();
    assert_eq!(told, [false, true, false]);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_private_file_a_command_reads_is_told() {
    const READ: &str = if cfg!(windows) {
        "type .env"
    } else {
        "cat .env"
    };
    const FOUND: &str = if cfg!(windows) {
        "findstr /s CITY *"
    } else {
        "grep -r CITY ."
    };
    let root = project("told");
    write(&root, ".env", "CITY=Lyon\n");
    let told = |updates: &[Update]| {
        let is = |u: &&Update| matches!(u, Update::PrivateRead(p) if p == ".env");
        updates.iter().filter(is).count()
    };
    for command in [READ, FOUND] {
        let updates = work(task("", &root, "Read it"), &[command], |_, _| {
            Approval::Once
        });
        let shown = |u: &Update| matches!(u, Update::Result(true, r) if r.contains("Lyon"));
        assert!(updates.iter().any(shown), "{command}: {updates:?}");
        assert_eq!(told(&updates), 1, "{command}: {updates:?}");
    }
    let updates = work(task("", &root, "Read it"), &[READ], |_, _| {
        Approval::Refused
    });
    assert_eq!(told(&updates), 0, "{updates:?}");
    clean(&root);
}

/// The names of the private files the window is told of.
fn told(updates: &[Update]) -> Vec<&str> {
    let mut names = Vec::new();
    for update in updates {
        if let Update::PrivateRead(path) = update {
            names.push(path.as_str());
        }
    }
    names
}

/// A private file is told also when it was not there before the command:
/// the command makes it, or Git still has it.
#[test]
fn a_private_file_that_was_not_there_is_told() {
    let Some(root) = repository("told-later") else {
        return;
    };
    let reads = if cfg!(windows) { "type" } else { "cat" };
    let made = format!("echo CITY=Lyon> .env.local && {reads} .env.local");
    let taken = format!("{made} && {}", deletes(".env.local"));
    write(&root, "old.key", "CITY=Lyon\n");
    git(&root, &["add", "old.key"]);
    git(&root, &["commit", "-q", "-m", "second"]);
    git(&root, &["rm", "-q", "old.key"]);
    git(&root, &["commit", "-q", "-m", "third"]);
    for (command, name) in [
        (made.as_str(), ".env.local"),
        (&taken, ".env.local"),
        ("git show HEAD~1:old.key", "old.key"),
        ("git log -p -- old.key", "old.key"),
        ("git log -p", "old.key"),
        ("git grep CITY HEAD~1", "old.key"),
    ] {
        std::fs::remove_file(root.join(".env.local")).ok();
        let updates = work(task("", &root, "Read it"), &[command], |_, _| {
            Approval::Once
        });
        let shown = |u: &Update| matches!(u, Update::Result(true, r) if r.contains("Lyon"));
        assert!(updates.iter().any(shown), "{command}: {updates:?}");
        assert_eq!(told(&updates), [name], "{command}: {updates:?}");
    }
    clean(&root);
}

#[test]
fn what_git_cannot_give_back_is_found_again_after_a_command() {
    let Some(root) = repository("command-git") else {
        return;
    };
    write(&root, "notes.txt", "mine");
    write(&root, ".env", "PASSWORD=plain words");
    write(&root, "src/lib.rs", "// my work\n");
    write(&root, "local.yml", "as I have it");
    git(&root, &["update-index", "--skip-worktree", "local.yml"]);
    for folder in ["target", "node_modules", "config", "build"] {
        write(&root, &format!("{folder}/x"), "x");
    }
    let updates = work(
        task("", &root, "Tidy up"),
        &[
            &deletes("notes.txt .env local.yml"),
            "echo x> \"src/lib.rs\"",
        ],
        |_, _| Approval::Once,
    );
    // The data of the person is named before what a build makes again.
    let said = but(&["config/", "build/", "node_modules/", "target/"]);
    assert_eq!(questions(&updates), [said.clone(), said]);
    assert!(!root.join("notes.txt").exists() && !root.join(".env").exists());
    assert_eq!(copy_of(&root, "notes.txt"), "mine");
    assert_eq!(copy_of(&root, ".env"), "PASSWORD=plain words");
    assert_eq!(copy_of(&root, "local.yml"), "as I have it");
    assert_eq!(copy_of(&root, "src/lib.rs"), "// my work\n");
    let files = kept(&root);
    // What no command touched left nothing.
    assert_eq!(files.len(), 4, "{files:?}");
    assert!(files.iter().all(|f| f.done && f.act == Did::Command));
    assert!(files.iter().all(|f| f.private == (f.path == ".env")));
    clean(&root);
}

#[test]
fn the_files_of_a_project_inside_are_found_again_too() {
    let (Some(root), Some(inner)) = (repository("command-outer"), repository("command-inner"))
    else {
        return;
    };
    git(
        &root,
        &["submodule", "add", "-q", &inner.to_string_lossy(), "sub"],
    );
    git(
        &root,
        &["config", "-f", ".gitmodules", "submodule.sub.ignore", "all"],
    );
    git(&root, &["commit", "-q", "-am", "a project inside"]);
    write(&root, "sub/src/lib.rs", "// my work\n");
    write(&root, "sub/new.txt", "mine");
    work(
        task("", &root, "Tidy up"),
        &[&deletes_all("sub")],
        |_, _| Approval::Once,
    );
    assert_eq!(copy_of(&root, "sub/src/lib.rs"), "// my work\n");
    assert_eq!(copy_of(&root, "sub/new.txt"), "mine");
    clean(&root);
    clean(&inner);
}

#[test]
fn a_copy_that_fails_after_the_yes_is_asked_about() {
    for (name, second) in [("no", Approval::Refused), ("yes", Approval::Once)] {
        let root = project(&format!("command-fails-{name}"));
        write(&root, "notes.txt", "mine");
        let asked = task("", &root, "Tidy up");
        let mut count = 0;
        let updates = work(asked, &[&deletes("notes.txt")], |_, _| {
            count += 1;
            if count > 1 {
                return second;
            }
            // A file now stands where the copies should go.
            let place = store(&root);
            std::fs::create_dir_all(place.parent().unwrap()).unwrap();
            std::fs::write(&place, "").unwrap();
            Approval::Always
        });
        let said = questions(&updates);
        assert_eq!(said.len(), 2, "{said:?}");
        let Copying::Failed { files, why } = &said[1] else {
            panic!("{said:?}");
        };
        // The smallest first, then by name.
        assert_eq!(files, &["notes.txt", "src/lib.rs"]);
        assert!(matches!(why, NotKept::Disk(_)), "{why:?}");
        assert_eq!(root.join("notes.txt").exists(), second == Approval::Refused);
        clean(&root);
    }
}

#[test]
fn a_command_always_allowed_does_not_ask_twice_about_the_same_failure() {
    let root = project("command-fails-always");
    write(&root, "notes.txt", "mine");
    let place = store(&root);
    std::fs::create_dir_all(place.parent().unwrap()).unwrap();
    std::fs::write(&place, "").unwrap();
    let mut count = 0;
    let updates = work(
        task("", &root, "Test"),
        &["echo test", "echo test", "echo test", "echo other"],
        |_, _| {
            count += 1;
            // The answer to the first failure; the files are then two.
            if count == 2 {
                write(&root, "late.txt", "mine");
            }
            Approval::Always
        },
    );
    let failed = |said: &Copying| match said {
        Copying::Failed { files, .. } => files.clone(),
        _ => Vec::new(),
    };
    let said: Vec<Vec<String>> = questions(&updates).iter().map(failed).collect();
    let both = ["notes.txt", "src/lib.rs"];
    let all = ["late.txt", "notes.txt", "src/lib.rs"];
    // A file nobody spoke of is told, and another command asks for itself.
    assert_eq!(
        said,
        [&[][..], &both[..], &["late.txt"][..], &[][..], &all[..]]
    );
    // The step says what had no copy all the same.
    let steps = updates
        .iter()
        .filter(|u| **u == Update::NotCopied(but(&all)));
    assert_eq!(steps.count(), 2);
    clean(&root);
}

#[test]
fn what_is_made_during_the_question_is_copied_too() {
    let Some(root) = repository("command-late") else {
        return;
    };
    let mut count = 0;
    let updates = work(
        task("", &root, "Tidy up"),
        &[&deletes("late.txt")],
        |_, _| {
            count += 1;
            match count {
                1 => write(&root, "late.txt", "mine"),
                2 => panic!("asked again for a file that is copied"),
                _ => {}
            }
            Approval::Once
        },
    );
    assert_eq!(questions(&updates), [but(&[])]);
    assert_eq!(copy_of(&root, "late.txt"), "mine");
    // A whole folder that is not copied: it is told before anything runs.
    let mut count = 0;
    let updates = work(
        task("", &root, "Tidy up"),
        &[&deletes_all("data")],
        |_, _| {
            count += 1;
            write(&root, "data/x.csv", "mine");
            if count == 1 {
                Approval::Once
            } else {
                Approval::Refused
            }
        },
    );
    assert_eq!(questions(&updates), [but(&[]), but(&["data/"])]);
    assert!(root.join("data/x.csv").exists());
    clean(&root);
}

#[test]
fn always_holds_until_something_new_would_be_lost() {
    let Some(root) = repository("command-always-data") else {
        return;
    };
    let make = |folder: &str| {
        if cfg!(windows) {
            format!("(if not exist {folder} mkdir {folder}) && echo x> {folder}\\x")
        } else {
            format!("mkdir -p {folder} && echo x> {folder}/x")
        }
    };
    let (target, data) = (make("target"), make("data"));
    let updates = work(
        task("", &root, "Build"),
        &[&target, &target, &data, &target],
        |_, _| Approval::Always,
    );
    let said = questions(&updates);
    // Made by the command itself, `target/` does not make it ask again;
    // the folder of data does.
    assert_eq!(
        said,
        [but(&[]), but(&["target/"]), but(&["data/", "target/"])]
    );
    // The step says what had no copy, without a question.
    assert!(updates.contains(&Update::NotCopied(but(&["target/"]))));
    clean(&root);
}

/// Without a trusted repository, Git is not run: its configuration could make
/// it run a program of the project.
#[test]
fn a_repository_not_trusted_runs_nothing_and_its_files_are_copied() {
    let Some(root) = repository("command-untrusted") else {
        return;
    };
    let mark = root.with_extension("mark");
    let _ = std::fs::remove_file(&mark);
    write(&root, ".gitattributes", "*.rs filter=nora\n");
    let filter = format!("touch '{}'; cat", mark.display());
    git(&root, &["config", "filter.nora.clean", &filter]);
    write(&root, "src/lib.rs", "// my work\n");
    write(&root, "notes.txt", "mine");
    trust::distrust(&root);
    let updates = work(
        task("", &root, "Tidy up"),
        &[&deletes("notes.txt")],
        |_, _| Approval::Once,
    );
    assert!(!mark.exists(), "Git ran in a folder not trusted");
    assert_eq!(questions(&updates), [but(&[])]);
    assert_eq!(names(&root), ["notes.txt"]);
    assert_eq!(copy_of(&root, "notes.txt"), "mine");
    trust::trust(&root);
    clean(&root);
}

#[test]
fn a_folder_the_repository_above_ignores_is_copied_whole() {
    let Some(above) = repository("command-above") else {
        return;
    };
    let root = above.join("data");
    write(&root, "notes.txt", "mine");
    let mut asked = task("", &root, "Tidy up");
    asked.copies = Keeper::new(store(&above), &root, "");
    let updates = work(asked, &[&deletes("notes.txt")], |_, _| Approval::Once);
    assert_eq!(questions(&updates), [but(&[])]);
    assert_eq!(names(&above), ["notes.txt"]);
    clean(&above);
}

#[test]
fn with_nowhere_to_copy_to_the_question_says_so() {
    let root = project("command-nowhere");
    write(&root, "notes.txt", "mine");
    let mut asked = task("", &root, "Tidy up");
    asked.copies = Keeper::nowhere();
    let updates = work(asked, &[&deletes("notes.txt")], |_, _| Approval::Refused);
    assert_eq!(questions(&updates), [Copying::Unknown]);
    assert_eq!(read(&root, "notes.txt").as_deref(), Some("mine"));
    clean(&root);
}

/// A file that changes with another in each of the last commits, and that
/// the mission leaves as it was, is said at the end; not one the person is
/// changing.
#[test]
fn a_file_that_usually_goes_along_is_said_at_the_end() {
    const WRITE: &str =
        "```json\n{\"tool\":\"write_file\",\"path\":\"fr.toml\",\"content\":\"new\"}\n```";
    for (theirs, copied) in [(false, false), (true, false), (false, true)] {
        let Some(root) = repository(&format!("usual-{theirs}-{copied}")) else {
            return; // No git here.
        };
        for n in 0..8 {
            for file in ["fr.toml", "en.toml"] {
                write(&root, file, &format!("word {n}\n"));
            }
            git(&root, &["add", "."]);
            git(&root, &["commit", "-q", "-m", "words"]);
        }
        if theirs {
            write(&root, "en.toml", "theirs\n");
        }
        let (endpoint, server) = model(vec![WRITE, "Done."]);
        let mut task = task(&endpoint, &root, "Add the word");
        if copied {
            task.copy = Some(vyron_agent::aside::Store {
                folder: root.with_extension("work"),
                away: None,
            });
        }
        let (say, answers) = mpsc::channel();
        say.send(Approval::Always).unwrap();
        let mut told = None;
        run(task, &AtomicBool::new(false), &answers, |u| {
            if let Update::Verdict(verdict) = u {
                told = Some(verdict.unchecked);
            }
        });
        drop(server);
        let usual = Unchecked::Usual(vec!["en.toml".into()]);
        let said = told.unwrap().contains(&usual);
        assert_eq!(said, !theirs, "theirs {theirs}, copied {copied}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
