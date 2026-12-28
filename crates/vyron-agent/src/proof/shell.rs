//! The proof of a change in a script of a shell. The script itself never
//! runs for it: what it does to the computer is for the person to ask. Its
//! shell reads it without running anything (`bash -n`), the tests of the
//! project run when it has some for bats, then ShellCheck reads it: each when
//! it is installed.

use super::{folder_of_tests, quote, slashed};
use std::path::{Path, PathBuf};
use vyron_core::process::is_for_windows;
use vyron_core::{Language, script};
use vyron_understand::bats;
use vyron_understand::test_radar::{self, Kind, Outcome, Run, TestResult};

/// Only what may be a mistake, one on each line: `deploy.sh:3:6: warning: …`.
const SHELLCHECK: &str = "shellcheck -S warning -f gcc";

/// The name of what is said of bats itself, among the results of its tests.
const BATS: &str = "bats";

/// Between two commands when the second one runs whatever the first one did:
/// for `sh`, then for the `cmd` of Windows.
const THEN: [&str; 2] = ["; ", " & "];

/// The shell a script is written for, by its first line, else by its name;
/// `bats` for tests. None when the file is no script of a shell.
fn shell_of(root: &Path, rel: &Path) -> Option<String> {
    use std::io::Read;
    let full = root.join(rel);
    if !full.is_file() {
        return None;
    }
    let mut head = Vec::new();
    let file = std::fs::File::open(&full).ok()?;
    file.take(300).read_to_end(&mut head).ok()?;
    let head = String::from_utf8_lossy(&head);
    if Language::of_file(rel, &head) != Language::Shell {
        return None;
    }
    let ending = rel.extension().and_then(|e| e.to_str()).unwrap_or_default();
    if ending == "bats" {
        return Some(ending.to_owned());
    }
    if let Some(runner) = script::runner(&head) {
        // A first line that names another program: not ours to read.
        return (runner.language() == Some(Language::Shell)).then(|| runner.name.to_owned());
    }
    let name = rel.file_name()?.to_str()?;
    Some(match ending {
        "zsh" | "ksh" | "fish" => ending.to_owned(),
        _ if name.starts_with(".z") => "zsh".to_owned(),
        _ if name == ".kshrc" => "ksh".to_owned(),
        _ if name == ".profile" => "sh".to_owned(),
        _ => "bash".to_owned(),
    })
}

/// Whether `rel` is a script of a shell: no other tool proves it.
pub(super) fn is_script(root: &Path, rel: &Path) -> bool {
    shell_of(root, rel).is_some()
}

/// The command that proves a change in the script `rel`; `place` says where a
/// program is. None when it is no script of a shell, or when nothing that
/// reads it is on the computer.
pub(super) fn command(
    root: &Path,
    rel: &Path,
    place: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<String> {
    let shell = shell_of(root, rel)?;
    // From the folder of its own project, as the tests of the others.
    let folder = folder_of_tests(root, rel, Kind::Bats);
    let top = root.join(folder.unwrap_or(Path::new("")));
    let inside = rel.strip_prefix(folder.unwrap_or(Path::new(""))).ok()?;
    let name = slashed(inside);
    // Else it would be read as an option.
    let word = match name.starts_with('-') {
        true => quote(&format!("./{name}")),
        false => quote(&name),
    };
    let mut parts = Vec::new();
    // bats writes its tests in a way the shell alone does not read.
    if shell != "bats"
        && let Some(found) = place(&shell)
    {
        // On Windows, that of Git is not where a command looks.
        let program = match is_for_windows() {
            true => quote(&found.to_string_lossy()),
            false => shell.clone(),
        };
        parts.push(format!("{program} -n {word}"));
    }
    let mut rest = Vec::new();
    // Tests that cannot run must not take the checks away: see `untested`.
    if folder.is_some() && bats::is_there(&top, place) {
        let own = match shell == "bats" {
            true => Some(name),
            false => (inside.file_stem().and_then(|s| s.to_str()))
                .and_then(|stem| bats::of_script(&top, stem)),
        };
        rest.extend(match own {
            Some(own) => bats::alone(&top, &quote(&own)),
            None => (test_radar::suggest(&top).into_iter())
                .find(|s| s.kind == Kind::Bats)
                .map(|s| s.command),
        });
    }
    let reads = matches!(&*shell, "sh" | "bash" | "dash" | "ksh" | "bats");
    if reads && place("shellcheck").is_some() {
        rest.push(format!("{SHELLCHECK} {word}"));
    }
    // A test that fails, maybe for long, does not hide what ShellCheck says.
    parts.extend(match rest.len() {
        0 | 1 => rest.pop(),
        _ => Some(format!(
            "({})",
            rest.join(THEN[usize::from(is_for_windows())])
        )),
    });
    if parts.is_empty() {
        return None;
    }
    let line = parts.join(" && ");
    Some(match folder.filter(|f| *f != Path::new("")) {
        Some(folder) => format!("cd {} && {line}", quote(&slashed(folder))),
        None => line,
    })
}

/// What the agent tells when the tests about a script do not run here.
pub(crate) fn untested(
    root: &Path,
    rel: &str,
    place: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<&'static str> {
    let path = Path::new(rel);
    shell_of(root, path)?;
    let folder = folder_of_tests(root, path, Kind::Bats)?;
    (!bats::is_there(&root.join(folder), place)).then_some(
        "This project tests its scripts with bats, which is not on this computer: those tests did not run. Say so to the person.",
    )
}

/// Why a script has no proof here, when nothing on the computer reads it.
pub(crate) fn missing(root: &Path, rel: &str) -> Option<&'static str> {
    let shell = shell_of(root, Path::new(rel))?;
    Some(if shell == "bats" {
        "These tests are run by bats, which is not on this computer. Say so to the person."
    } else if is_for_windows() {
        "This is a script of a shell, and this Windows has no shell to read it: Git for Windows brings bash. Say so to the person; do not run the script to prove it."
    } else {
        "This is a script of a shell that is not on this computer: nothing can read it here. Say so to the person; do not run the script to prove it."
    })
}

/// The parts of a command made by [`command`].
fn parts(command: &str) -> impl Iterator<Item = &str> {
    // One made for a container is for `sh`, on Windows too.
    let then = THEN[usize::from(cfg!(windows) && !command.contains(THEN[0]))];
    command
        .split(" && ")
        .flat_map(move |part| match part.strip_prefix('(') {
            Some(rest) => rest.strip_suffix(')').unwrap_or(rest).split(then),
            None => part.split(then),
        })
}

/// Whether a part of a command only reads a script.
fn is_check(part: &str) -> bool {
    if part.starts_with("shellcheck ") {
        return true;
    }
    let (program, rest) = match part.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"').unwrap_or_default(),
        None => part.split_once(' ').unwrap_or_default(),
    };
    let name = program.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = name.strip_suffix(".exe").unwrap_or(name);
    script::is_shell(name) && rest.trim_start().starts_with("-n ")
}

/// Adds what the checks of a run say to its results: they write nothing when
/// all is well.
pub(super) fn read(run: &mut Run) {
    let Some(exit) = run.exit.filter(|_| !run.stopped) else {
        return;
    };
    let lint = run.tail.contains("[SC") || run.tail.contains("(SC");
    // ShellCheck was run, so bats too, which says how many tests it has, even
    // none: else it is broken, and no other result may hide it.
    let bats = parts(&run.command).any(|part| part.contains("bats --timing "));
    let plan = || run.tail.lines().any(bats::is_plan);
    if bats && (exit == 0 || lint) && run.results.is_empty() && !plan() {
        return;
    }
    let unfinished = run.tail.lines().find(|l| l.ends_with(bats::UNFINISHED));
    let unfinished = unfinished.map(str::to_owned);
    let said = |file: &str| run.tail.contains(file.trim_matches(['"', '\'']));
    let mut found = Vec::new();
    for part in parts(&run.command).filter(|part| is_check(part)) {
        let shellcheck = part.starts_with("shellcheck ");
        let failed = if exit == 0 {
            false
        } else if shellcheck {
            if !lint {
                continue;
            }
            true
        } else if lint || !run.results.is_empty() {
            // What came after it ran.
            false
        } else {
            // Else something else is wrong: the program is not there.
            let file = part.split_once(" -n ").map_or("", |(_, file)| file);
            if !said(file) {
                return;
            }
            true
        };
        found.push(TestResult {
            suite: String::new(),
            name: part.to_owned(),
            outcome: if failed {
                Outcome::Failed
            } else {
                Outcome::Passed
            },
            ms: None,
            message: if failed {
                run.tail.clone()
            } else {
                String::new()
            },
            shots: Vec::new(),
        });
        if failed {
            break;
        }
    }
    // Whatever the exit code, which may be that of what came after. Without
    // any result, the end of the output is told as it is.
    if let Some(unfinished) = unfinished
        && !(found.is_empty() && run.results.is_empty())
    {
        let message = match run.results.is_empty() {
            true => format!("{unfinished}\n{}", run.tail),
            false => unfinished,
        };
        found.push(TestResult {
            suite: String::new(),
            name: BATS.to_owned(),
            outcome: Outcome::Failed,
            ms: None,
            message,
            shots: Vec::new(),
        });
    }
    if !found.is_empty() {
        run.tail.clear();
        run.results.extend(found);
    }
}

/// Whether a run holds such a check.
pub(crate) fn is_checked(run: &Run) -> bool {
    run.results.iter().any(|r| is_check(&r.name))
}

/// Whether ShellCheck could not work, once all the rest did. It runs last:
/// the exit code is its own, 1 for what it found and more for what stopped it.
pub(super) fn is_lint_broken(run: &Run) -> bool {
    let last = parts(&run.command).last().unwrap_or_default();
    last.starts_with("shellcheck ")
        && !run.results.is_empty()
        && run.exit.is_some_and(|exit| exit > 1)
}

/// The run without its checks, for Test Radar; none when nothing is left.
pub(crate) fn tests_of(run: &Run) -> Option<Run> {
    let mut run = run.clone();
    run.results
        .retain(|r| !is_check(&r.name) && !(r.suite.is_empty() && r.name == BATS));
    (!run.results.is_empty()).then_some(run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vyron-proof-sh-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in files {
            let file = dir.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        dir
    }

    /// The same on every system: Windows has the full path of the shell.
    fn plain(command: Option<String>) -> Option<String> {
        command.map(|c| c.replace("/bin/there/", ""))
    }

    #[test]
    fn each_script_is_read_by_its_own_shell() {
        let dir = folder(
            "own",
            &[
                ("a.sh", "echo Nora\n"),
                ("b", "#!/usr/bin/env dash\n"),
                ("c.zsh", "echo Nora\n"),
                (".bashrc", "alias a=b\n"),
                ("-d.sh", ""),
                ("e f.sh", ""),
                ("g.py", "print(1)\n"),
                ("h.sh", "#!/usr/bin/env python3\n"),
            ],
        );
        let of = |file: &str, there: &[&str]| {
            let place = |program: &str| {
                let found = there.contains(&program);
                found.then(|| PathBuf::from(format!("/bin/there/{program}")))
            };
            plain(command(&dir, Path::new(file), &place))
        };
        let is = |file: &str, wanted: &str| {
            let found = of(file, &["bash", "dash", "zsh"]);
            assert_eq!(found.as_deref(), Some(wanted), "{file}");
        };
        is("a.sh", "bash -n a.sh");
        is("b", "dash -n b");
        is("c.zsh", "zsh -n c.zsh");
        is(".bashrc", "bash -n .bashrc");
        is("-d.sh", "bash -n ./-d.sh");
        is("e f.sh", "bash -n \"e f.sh\"");
        let all = &["bash", "zsh", "shellcheck"];
        let lint = "bash -n a.sh && shellcheck -S warning -f gcc a.sh";
        assert_eq!(of("a.sh", all).as_deref(), Some(lint));
        assert_eq!(
            of("c.zsh", all).as_deref(),
            Some("zsh -n c.zsh"),
            "it does not read zsh"
        );
        for other in ["g.py", "h.sh", "none.sh"] {
            assert_eq!(of(other, all), None, "{other}");
        }
        // Nothing reads it: said, not replaced by another proof.
        assert_eq!(of("a.sh", &[]), None);
        assert!(missing(&dir, "a.sh").is_some());
        assert!(missing(&dir, "g.py").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_tests_of_bats_come_with_the_check() {
        let test = "@test \"total\" { true; }\n";
        let dir = folder(
            "bats",
            &[
                ("shop/cart.sh", ""),
                ("shop/till.sh", ""),
                ("shop/tests/cart.bats", test),
                ("shop/tests/unit/b.bats", test),
                ("shop/Cargo.toml", "[package]\nname = \"shop\"\n"),
                ("lone.sh", ""),
            ],
        );
        let of = |file: &str| {
            let there = ["bash", "bats"];
            let place = |program: &str| {
                let found = there.contains(&program);
                found.then(|| PathBuf::from(format!("/bin/{program}")))
            };
            command(&dir, Path::new(file), &place)
        };
        let is = |file: &str, wanted: &str| assert_eq!(of(file).as_deref(), Some(wanted));
        is(
            "shop/cart.sh",
            "cd shop && bash -n cart.sh && bats --timing -r tests/cart.bats",
        );
        is(
            "shop/till.sh",
            "cd shop && bash -n till.sh && bats --timing -r tests",
        );
        is(
            "shop/tests/unit/b.bats",
            "cd shop && bats --timing -r tests/unit/b.bats",
        );
        is("lone.sh", "bash -n lone.sh");
        std::fs::remove_file(dir.join("shop/Cargo.toml")).unwrap();
        let whole = super::super::command(&dir.join("shop"), Some("tests/unit"));
        assert_eq!(whole.as_deref(), Some("bats --timing -r tests/unit"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The tests of a project may only run elsewhere: a script is read all the
    /// same, and the person learns that its tests did not run.
    #[cfg(unix)]
    #[test]
    fn a_script_is_checked_without_bats() {
        let test = "@test \"total\" { true; }\n";
        let files = [
            ("cart.sh", "echo Nora\n"),
            ("till.sh", ""),
            ("tests/cart.bats", test),
        ];
        let dir = folder("no-bats", &files);
        let of = |file: &str, there: &[&str]| {
            let place = |program: &str| {
                let found = there.contains(&program);
                found.then(|| PathBuf::from(format!("/bin/there/{program}")))
            };
            (
                command(&dir, Path::new(file), &place),
                untested(&dir, file, &place).is_some(),
            )
        };
        let is = |file: &str, there: &[&str], wanted: Option<&str>, says: bool| {
            let (found, said) = of(file, there);
            assert_eq!((found.as_deref(), said), (wanted, says), "{file} {there:?}");
        };
        let both = "bash -n cart.sh && shellcheck -S warning -f gcc cart.sh";
        is("cart.sh", &["bash", "shellcheck"], Some(both), true);
        is("till.sh", &["bash"], Some("bash -n till.sh"), true);
        let lint = "shellcheck -S warning -f gcc tests/cart.bats";
        is("tests/cart.bats", &["shellcheck"], Some(lint), true);
        is("tests/cart.bats", &["bash"], None, true);
        let why = missing(&dir, "tests/cart.bats").unwrap();
        assert!(why.contains("bats"), "{why}");
        // The copy of the project is enough.
        std::fs::create_dir_all(dir.join("tests/bats/bin")).unwrap();
        std::fs::write(dir.join("tests/bats/bin/bats"), "").unwrap();
        let own = "bash -n cart.sh && ./tests/bats/bin/bats --timing -r tests/cart.bats";
        is("cart.sh", &["bash"], Some(own), false);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A test that fails does not hide what ShellCheck says, nor the reverse.
    /// The programs here are small scripts that write what the real ones do.
    #[cfg(unix)]
    #[test]
    fn a_test_that_fails_and_a_remark_are_both_told() {
        use std::os::unix::fs::PermissionsExt;
        let bats = "#!/bin/sh\ncat said\nexit 1\n";
        let lint = "#!/bin/sh\nfor f; do :; done\ncat lint 2>/dev/null && exit 1\nexit 0\n";
        let files = [
            ("cart.sh", "x=1\n"),
            ("tests/cart.bats", "@test \"total\" { false; }\n"),
            ("tests/bats/bin/bats", bats),
            ("bin/shellcheck", lint),
            ("said", "1..1\nnot ok 1 total in 2ms\n# `false' failed\n"),
            ("lint", "cart.sh:1:1: warning: x appears unused. [SC2034]\n"),
        ];
        let dir = folder("both", &files);
        for program in ["tests/bats/bin/bats", "bin/shellcheck"] {
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(dir.join(program), mode).unwrap();
        }
        let place = |program: &str| Some(PathBuf::from(program));
        let command = command(&dir, Path::new("cart.sh"), &place).unwrap();
        let command = command.replace("shellcheck ", "./bin/shellcheck ");
        let command = command.replace("bash -n", "sh -n");
        let run = || {
            let cancel = std::sync::atomic::AtomicBool::new(false);
            let mut run = test_radar::run(&dir, &command, None, &|| true, &cancel, &mut |_| {});
            run.command = command.replace("./bin/shellcheck ", "shellcheck ");
            read(&mut run);
            let of = |r: &TestResult| {
                let name = r.name.split(' ').next().unwrap_or_default();
                (name.to_owned(), r.outcome)
            };
            (run.results.iter().map(of).collect::<Vec<_>>(), run.tail)
        };
        let result = |name: &str, outcome| (name.to_owned(), outcome);
        use Outcome::{Failed, Passed};
        let test = result("total", Failed);
        let shell = result("sh", Passed);
        let (found, _) = run();
        let remark = result("shellcheck", Failed);
        assert_eq!(found, [test.clone(), shell.clone(), remark]);
        std::fs::remove_file(dir.join("lint")).unwrap();
        let clean = result("shellcheck", Passed);
        assert_eq!(run().0, [test, shell.clone(), clean.clone()]);
        // It wrote no test at all: what it says is told, nothing has passed.
        std::fs::write(dir.join("said"), "bats: broken\n").unwrap();
        let (found, tail) = run();
        assert!(found.is_empty(), "{found:?}");
        assert!(tail.contains("bats: broken"), "{tail}");
        // A file without a test.
        std::fs::write(dir.join("said"), "1..0\n").unwrap();
        assert_eq!(run().0, [shell, clean]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// bats died after its first test: those it announced did not run,
    /// whatever ShellCheck, which comes after, says of the script.
    #[cfg(unix)]
    #[test]
    fn tests_of_bats_that_did_not_run_have_not_passed() {
        use std::os::unix::fs::PermissionsExt;
        let bats = "#!/bin/sh\necho 1..3; echo ok 1 total in 2ms; exit 1\n";
        let files = [("cart.sh", "x=1\n"), ("bats", bats), ("shellcheck", "")];
        let dir = folder("died", &files);
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(dir.join("bats"), mode).unwrap();
        let of = |command: &str| {
            let cancel = std::sync::atomic::AtomicBool::new(false);
            let limit = std::time::Duration::from_secs(60);
            let (mut run, _) =
                super::super::run(Default::default(), &dir, command, &|| true, &cancel, limit);
            // As VYRON names it.
            run.command = command.replace("sh shellcheck", "shellcheck");
            run
        };
        for command in [
            "./bats --timing tests",
            "sh -n cart.sh && ./bats --timing tests",
            "sh -n cart.sh && (./bats --timing tests; sh shellcheck cart.sh)",
        ] {
            let run = of(command);
            assert!(!super::super::passed(&run), "{command}: {run:?}");
            let said = super::super::report(&run, None, &[], false);
            assert!(said.contains("2 of the tests"), "{command}: {said}");
            // Test Radar follows the test that ran, and it alone.
            let kept = tests_of(&run).unwrap();
            assert_eq!(kept.results.len(), 1, "{kept:?}");
        }
        // Another runner, after the same check.
        std::fs::write(dir.join("t.sh"), "echo test total ... ok; exit 101\n").unwrap();
        let run = of("sh -n cart.sh && sh t.sh");
        assert_eq!(run.count(Outcome::Failed), 0, "{run:?}");
        assert!(!super::super::passed(&run), "{run:?}");
        let said = super::super::report(&run, None, &[], false);
        assert!(said.contains("ended in error (exit code 101)"), "{said}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_exit_code_and_the_words_say_what_failed() {
        let command = "bash -n a.sh && shellcheck -S warning -f gcc a.sh";
        let of = |command: &str, exit: i32, tail: &str| {
            let mut run = Run {
                command: command.to_owned(),
                exit: Some(exit),
                tail: tail.to_owned(),
                ..Run::default()
            };
            read(&mut run);
            let outcomes = run.results.iter().map(|r| r.outcome).collect::<Vec<_>>();
            (outcomes, run)
        };
        use Outcome::{Failed, Passed};
        assert_eq!(of(command, 0, "").0, [Passed, Passed]);
        let syntax = "a.sh: line 3: syntax error: unexpected end of file";
        let (outcomes, run) = of(command, 2, syntax);
        assert_eq!(outcomes, [Failed]);
        assert_eq!(run.results[0].message, syntax);
        assert!(tests_of(&run).is_none(), "nothing for Test Radar");
        let lint = "a.sh:2:1: warning: x appears unused. [SC2034]";
        assert_eq!(of(command, 1, lint).0, [Passed, Failed]);
        // Not a mistake of the script.
        assert!(of(command, 127, "sh: 1: bash: not found").0.is_empty());
        assert!(of("make -n all", 0, "").0.is_empty());
        let windows = "\"C:\\Program Files\\Git\\bin\\bash.exe\" -n a.sh";
        assert_eq!(of(windows, 0, "").0, [Passed]);
    }
}
