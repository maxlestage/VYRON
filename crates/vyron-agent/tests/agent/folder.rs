//! Where the commands of the agent run: in the folder of the project as the
//! disk names it, which on Windows starts with `\\?\`, and nowhere else.

use super::*;

/// What the agent did in `root` with every command allowed, and what the
/// model was sent.
fn done_in(root: &Path, replies: Vec<&'static str>) -> (Vec<Update>, Vec<String>) {
    let (endpoint, server) = model(replies);
    let (answer, answers) = mpsc::channel();
    let mut updates = Vec::new();
    let asked = task(&endpoint, root, "Try it");
    run(asked, &AtomicBool::new(false), &answers, |u| {
        if !matches!(u, Update::Act(_)) {
            // Only a question reads it.
            let _ = answer.send(Approval::Always);
        }
        updates.push(u);
    });
    (updates, server.join().unwrap())
}

#[test]
fn commands_and_tests_run_in_the_folder_of_the_project() {
    let made = project("own-room");
    let root = made.canonicalize().unwrap();
    std::fs::write(root.join("two words.txt"), "Nora Petit\n").unwrap();
    let copied = if cfg!(windows) {
        "```json\n{\"tool\":\"run\",\"command\":\"type \\\"two words.txt\\\" > \\\"its copy.txt\\\"\"}\n```"
    } else {
        "```json\n{\"tool\":\"run\",\"command\":\"cat \\\"two words.txt\\\" > \\\"its copy.txt\\\"\"}\n```"
    };
    let (_, seen) = done_in(
        &root,
        vec![
            copied,
            "```json\n{\"tool\":\"run\",\"command\":\"cd src && echo inside> seen.txt\"}\n```",
            "```json\n{\"tool\":\"run_tests\",\"command\":\"echo ran> tests.txt\"}\n```",
            "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```",
        ],
    );
    assert!(seen[1].contains("Exit code 0 (success)."), "{}", seen[1]);
    let read = |name: &str| {
        let text = std::fs::read_to_string(root.join(name));
        text.unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    assert_eq!(read("its copy.txt").trim(), "Nora Petit");
    assert_eq!(read("src/seen.txt").trim(), "inside");
    assert_eq!(read("tests.txt").trim(), "ran");
    let _ = std::fs::remove_dir_all(root);
}

/// Asks for a command, then for the tests, in `root`: each leaves its file
/// there, or is refused, and the model is told why.
fn both_run(root: &Path, expected: bool) {
    let (_, seen) = done_in(
        root,
        vec![
            "```json\n{\"tool\":\"run\",\"command\":\"echo 1> ran.txt\"}\n```",
            "```json\n{\"tool\":\"run_tests\",\"command\":\"echo 1> tests.txt\"}\n```",
            "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```",
        ],
    );
    // Each one alone: they do not start their shell in the same place.
    for name in ["ran.txt", "tests.txt"] {
        assert_eq!(root.join(name).exists(), expected, "{name}");
    }
    // The model is sent again all that was said before: one refusal after
    // the command, two after the tests.
    for (step, reply) in seen[1..3].iter().enumerate() {
        let refused = reply.matches("cmd cannot run in this folder").count();
        assert_eq!(refused, if expected { 0 } else { step + 1 }, "{reply}");
    }
}

/// `cmd` does not work in a folder so deep: there, nothing runs at all.
#[test]
fn a_folder_the_shell_does_not_take_runs_nothing_elsewhere() {
    let made = project("deep");
    let part = "a".repeat(130);
    let root = made.canonicalize().unwrap().join(&part).join(&part);
    std::fs::create_dir_all(&root).unwrap();
    both_run(&root, !cfg!(windows));
    let _ = std::fs::remove_dir_all(made.canonicalize().unwrap());
}

/// In a share, `cmd` would run the command in the folder of Windows. This
/// computer shares its own disk with whoever administers it.
#[cfg(windows)]
#[test]
fn a_share_runs_nothing_elsewhere() {
    let made = project("share").canonicalize().unwrap();
    let own = vyron_core::process::plain(&made);
    let share = own.to_str().unwrap().replacen(':', "$", 1);
    let share = std::path::PathBuf::from(format!(r"\\localhost\{share}"));
    if share.is_dir() {
        both_run(&share.canonicalize().unwrap(), false);
    } else {
        // Closed to most people, open on the computers of the CI.
        assert!(std::env::var_os("CI").is_none(), "no {}", share.display());
    }
    let _ = std::fs::remove_dir_all(made);
}
