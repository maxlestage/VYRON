//! Nothing a folder holds runs before the person trusts it. This test reads
//! the sources: whatever starts a program asks the question of trust first,
//! in the same function, or is in the short list below with its reason. A
//! new tool that forgets fails here.
//!
//! It failed on your change? Before what starts the program, ask
//! `host.may_run(&folder)` (a tool, a panel) or `self.may_run_in(&path)`
//! (the window), and stop when the answer is no: the person is told why. A
//! command shown in the terminal has nothing to ask: `terminal_task`,
//! `terminal_run` and `Host::run_in_terminal` do. Only what runs nothing of
//! the project, or is always called by something that asked, goes in
//! [`KNOWN`].

use std::collections::BTreeSet;
use std::path::Path;

/// What starts a program: the ways of Rust, then the functions of the
/// workspace that do, as they are called from the other files.
const STARTS: &[&str] = &[
    "Command::new",
    ".spawn()",
    "tty::new",
    "tty::from_fd",
    // A line a terminal runs, now or once its shell is there: its tab keeps
    // the lines for itself, there is no other way in.
    ".run_when_ready(",
    ".run_line(",
    // A line typed in it by hand: `.write(b"…\r")`.
    ".write(b",
    // What the window starts at a later image, from a field it fills.
    "Run::new(",
    "start_nvim(",
    // The leave given to the agent, which runs commands with it.
    "Permit::new(",
    "Client::start",
    "Session::start",
    "Session::start_for",
    "Neovim::start",
    "Kernel::start",
    "adapters::prepare",
    "adapters::debugpy",
    "adapters::native",
    "adapters::run_build",
    "vyron_lsp::starts",
    "test_radar::run",
    "test_radar::start",
    "observatory::observe",
    "process::shell",
    "process::start",
    "playground::execute",
    "proof::run",
    "ruff::format(",
    "ruff::through(",
    "shfmt::format(",
    "external::run",
    "external::check",
    // The same two, by the name the panels give that module.
    "engine::run",
    "engine::check",
    "vyron_update::open_with_system",
];

/// The question, in its forms.
const QUESTIONS: &[&str] = &[
    ".may_run(",
    ".may_run_in(",
    ".is_held(",
    // Neovim: the folder, and the files not saved.
    ".nvim_wait(",
    // An external agent: its folder is the one open, and is not held.
    ".still_here(",
    // The agent, from the answer the window gave it.
    ".may_start(",
];

/// The functions that start a program without asking, and why they may.
struct Known {
    file: &'static str,
    functions: &'static [&'static str],
    /// Whether its callers have nothing to ask either; else what leads to
    /// it is in STARTS.
    settled: bool,
    why: &'static str,
}

const KNOWN: &[Known] = &[
    // The engines: they know no window, and cannot ask. All that calls them
    // is in STARTS, and asks.
    Known {
        file: "vyron-acp/src/lib.rs",
        functions: &["start", "command"],
        settled: false,
        why: "starts an external agent: `external::run` asks, `external::check` is below",
    },
    Known {
        file: "vyron-agent/src/external/check.rs",
        functions: &["check_within"],
        settled: false,
        why: "starts an external agent in an empty folder VYRON made, with nothing of \
              the project: the person clicks for it in the settings",
    },
    Known {
        file: "vyron-dap/src/lib.rs",
        functions: &["begin"],
        settled: false,
        why: "starts a debugger: `start_debugging_file` asks",
    },
    Known {
        file: "vyron-dap/src/adapters.rs",
        functions: &[
            "gdb_speaks",
            "ask_for",
            "run_build",
            "cargo_build",
            "compile",
        ],
        settled: false,
        why: "chooses the debugger and builds what is debugged: `start_debugging_file` asks",
    },
    Known {
        file: "vyron-dap/src/go.rs",
        functions: &["ask_version", "build"],
        settled: false,
        why: "builds what is debugged: `start_debugging_file` asks",
    },
    Known {
        file: "vyron-dap/src/call.rs",
        functions: &["is_of"],
        settled: true,
        why: "a tool of Windows, that tells who called: nothing of the folder",
    },
    Known {
        file: "vyron-lsp/src/lib.rs",
        functions: &["start", "starts"],
        settled: false,
        why: "starts a language server: `lsp_server_for` and `lsp_install` ask",
    },
    Known {
        file: "vyron-nvim/src/lib.rs",
        functions: &["login_path", "spawn"],
        settled: false,
        why: "starts Neovim, with the PATH of the person: `nvim_wait` asks",
    },
    Known {
        file: "vyron-panels/src/ipynb.rs",
        functions: &["start"],
        settled: false,
        why: "starts the Python of a notebook: its window asks at each run",
    },
    Known {
        file: "vyron-panels/src/notebook.rs",
        functions: &["run"],
        settled: false,
        why: "called by the window of the notebook, which asks at each run",
    },
    Known {
        file: "vyron-terminal/src/lib.rs",
        functions: &["open", "start"],
        settled: false,
        why: "opens a shell: what runs in it without the person asked",
    },
    Known {
        file: "vyron-panels/src/terminal.rs",
        functions: &["send_waiting"],
        settled: true,
        why: "the lines a shell waited for: `run_when_ready` is in STARTS",
    },
    Known {
        file: "vyron-tools/src/playground.rs",
        functions: &["run_command", "execute_in"],
        settled: false,
        why: "runs a snippet: `run_playground` asks",
    },
    Known {
        file: "vyron-understand/src/observatory.rs",
        functions: &["observe"],
        settled: false,
        why: "runs a command under watch: the tools that call it ask",
    },
    Known {
        file: "vyron-understand/src/test_radar.rs",
        functions: &["run"],
        settled: false,
        why: "runs the tests: the tools and the agent that call it ask",
    },
    Known {
        file: "vyron-agent/src/proof.rs",
        functions: &["run"],
        settled: false,
        why: "runs the tests of the agent: `run_tests` asks its permit",
    },
    // Git: it asks `vyron_git::trust` itself, for every folder.
    Known {
        file: "vyron-git/src/lib.rs",
        functions: &["git", "feed", "available"],
        settled: true,
        why: "each command asks `trust::allowed`; `available` runs in no folder",
    },
    Known {
        file: "vyron-git/src/change.rs",
        functions: &["ask"],
        settled: true,
        why: "a command made by `command`, refused in a folder not trusted",
    },
    Known {
        file: "vyron-git/src/losable.rs",
        functions: &["ask"],
        settled: true,
        why: "a command made by `git`, that `trusted` refuses in a folder not trusted",
    },
    Known {
        file: "vyron-git/src/online/access.rs",
        functions: &["long_until", "kill"],
        settled: true,
        why: "a command in a copy that VYRON made or in no repository, that can start the \
              SSH and the sign-in of the person's own Git, and the end of one",
    },
    Known {
        file: "vyron-git/src/online/parts.rs",
        functions: &["missing"],
        settled: true,
        why: "`git cat-file` lists what Git keeps in a copy that VYRON made: no filter, no hook",
    },
    Known {
        file: "vyron-git/src/online/take.rs",
        functions: &["bring_out"],
        settled: true,
        why: "`git cat-file` reads what Git keeps, as it is: no filter, no hook",
    },
    Known {
        file: "vyron-git/src/online/take/clash.rs",
        functions: &["marked"],
        settled: true,
        why: "`git cat-file` too, to look for the marks of a conflict",
    },
    Known {
        file: "vyron-security/src/secret_history.rs",
        functions: &["scan"],
        settled: true,
        why: "a command of `vyron_git::command`, none in a folder not trusted",
    },
    // Programs of the system, on nothing of the project.
    Known {
        file: "vyron-core/src/process.rs",
        functions: &["kill_group"],
        settled: true,
        why: "ends a program",
    },
    Known {
        file: "vyron-core/src/process/closing.rs",
        functions: &["stop", "parents"],
        settled: true,
        why: "ends the programs left as VYRON closes, found in the list of the computer",
    },
    Known {
        file: "vyron-core/src/process/closing.rs",
        functions: &["start"],
        settled: false,
        why: "starts a command it is given, and ties it to VYRON: those that call it ask",
    },
    Known {
        file: "vyron-core/src/ruff.rs",
        functions: &["format", "through"],
        settled: false,
        why: "formats the text it is given: `ruff_format` asks",
    },
    Known {
        file: "vyron-core/src/shfmt.rs",
        functions: &["format"],
        settled: false,
        why: "formats the text it is given: `ruff_format` asks",
    },
    Known {
        file: "vyron-core/src/process/shell.rs",
        functions: &["shell"],
        settled: false,
        why: "makes the command of a shell: those that start it ask",
    },
    Known {
        file: "vyron-tools/src/ports.rs",
        functions: &["sockets", "stop"],
        settled: true,
        why: "lists the ports of the computer, ends a program",
    },
    Known {
        file: "vyron-update/src/lib.rs",
        functions: &["open_with_system"],
        settled: false,
        why: "installs an update of VYRON, its signature checked",
    },
    Known {
        file: "vyron-ui/src/updates.rs",
        functions: &["updates_poll"],
        settled: true,
        why: "installs an update of VYRON the person accepted",
    },
    Known {
        file: "vyron-ui/src/workbench.rs",
        functions: &["ui"],
        settled: true,
        why: "starts VYRON again after an update",
    },
    // The window, after the question or without need of it.
    Known {
        file: "vyron-ui/src/terminal.rs",
        functions: &["show", "other_side"],
        settled: true,
        why: "the shell of the person; the lines it waits to run asked before",
    },
    Known {
        file: "vyron-ui/src/debug.rs",
        functions: &["debug_poll", "debug_poll_build"],
        settled: true,
        why: "goes on with what `start_debugging_file` asked about",
    },
    Known {
        file: "vyron-ui/src/lsp/running.rs",
        functions: &["lsp_server_down"],
        settled: true,
        why: "starts again a server that `lsp_server_for` allowed",
    },
    Known {
        file: "vyron-ui/src/lsp/install.rs",
        functions: &["lsp_watch_install"],
        settled: true,
        why: "tries the server that `lsp_install` asked about",
    },
    Known {
        file: "vyron-ui/src/external/agents.rs",
        functions: &["try_agent"],
        settled: true,
        why: "the person clicked Check; a file of the project is refused by `check` itself",
    },
];

/// The crates that would start programs in ways this test does not see.
const STARTERS: &[&str] = &[
    "async-process",
    "command-group",
    "duct",
    "open",
    "opener",
    "portable-pty",
    "process-wrap",
    "subprocess",
    "xshell",
];

/// The code of a file, without its comments, the text of its strings and
/// its tests; the lines stay where they are.
fn bare(source: &str) -> String {
    let c: Vec<char> = source.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(c.len());
    let blank = |out: &mut Vec<char>, part: &[char]| {
        out.extend(part.iter().map(|&x| if x == '\n' { '\n' } else { ' ' }));
    };
    let mut i = 0;
    while i < c.len() {
        let next = c.get(i + 1).copied();
        let end = match c[i] {
            '/' if next == Some('/') => (i..c.len()).find(|&j| c[j] == '\n'),
            '/' if next == Some('*') => {
                let (mut depth, mut j) = (1, i + 2);
                while j < c.len() && depth > 0 {
                    match (c[j], c.get(j + 1)) {
                        ('/', Some('*')) => (depth, j) = (depth + 1, j + 2),
                        ('*', Some('/')) => (depth, j) = (depth - 1, j + 2),
                        _ => j += 1,
                    }
                }
                Some(j)
            }
            '"' => {
                // A raw string has its `r` and its `#` just before.
                let hashes = c[..i].iter().rev().take_while(|&&x| x == '#').count();
                let raw = i > hashes && c[i - hashes - 1] == 'r';
                let mut j = i + 1;
                while j < c.len() {
                    if raw {
                        let close = c[j + 1..].iter().take_while(|&&x| x == '#').count();
                        if c[j] == '"' && close >= hashes {
                            break;
                        }
                    } else if c[j] == '\\' {
                        j += 1;
                    } else if c[j] == '"' {
                        break;
                    }
                    j += 1;
                }
                Some(j + 1)
            }
            // A character, and not the name of a lifetime.
            '\'' if next == Some('\\') => (i + 3..c.len()).find(|&j| c[j] == '\'').map(|j| j + 1),
            '\'' if c.get(i + 2) == Some(&'\'') => Some(i + 3),
            _ => {
                out.push(c[i]);
                i += 1;
                continue;
            }
        };
        let end = end.unwrap_or(c.len()).min(c.len());
        blank(&mut out, &c[i..end]);
        i = end;
    }
    // The tests: what follows `#[cfg(test)]`, to the end of its block.
    let mut from = 0;
    while let Some(at) = find(&out, "#[cfg(", from) {
        from = at + 1;
        let attribute: String = out[at..].iter().take_while(|&&x| x != ']').collect();
        if !is_for_tests(&attribute) {
            continue;
        }
        let open = (at..out.len()).find(|&j| matches!(out[j], '{' | ';'));
        let Some(open) = open else { break };
        let end = if out[open] == '{' {
            close(&out, open)
        } else {
            open + 1
        };
        for x in &mut out[at..end] {
            if *x != '\n' {
                *x = ' ';
            }
        }
        from = end;
    }
    out.into_iter().collect()
}

/// Whether an attribute keeps what follows for the tests: `#[cfg(test)]`,
/// or `#[cfg(all(test, unix))]`.
fn is_for_tests(attribute: &str) -> bool {
    attribute.starts_with("#[cfg(test)") || attribute.starts_with("#[cfg(all(test,")
}

fn find(text: &[char], wanted: &str, from: usize) -> Option<usize> {
    let wanted: Vec<char> = wanted.chars().collect();
    let last = text.len().checked_sub(wanted.len())?;
    (from..=last).find(|&i| text[i..].starts_with(&wanted))
}

/// Just after the `}` that closes the block opened at `open`.
fn close(text: &[char], open: usize) -> usize {
    let mut depth = 0;
    for (i, &x) in text.iter().enumerate().skip(open) {
        match x {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return i + 1;
        }
    }
    text.len()
}

/// A function: its name, whether another file can call it, where its body
/// is in the bare text.
#[derive(Debug)]
struct Function {
    name: String,
    public: bool,
    body: std::ops::Range<usize>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn functions(text: &[char]) -> Vec<Function> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = find(text, "fn ", from) {
        from = at + 3;
        if at > 0 && is_word(text[at - 1]) {
            continue;
        }
        let name: String = text[from..].iter().take_while(|&&c| is_word(c)).collect();
        if name.is_empty() {
            continue; // The type of a function.
        }
        // To its body, past `[u8; 4]` in its arguments.
        let mut depth = 0;
        let mut end = from;
        while let Some(&x) = text.get(end) {
            match x {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                '{' | ';' if depth == 0 => break,
                _ => {}
            }
            end += 1;
        }
        if text.get(end) != Some(&'{') {
            continue;
        }
        let before: String = {
            let start = text[..at]
                .iter()
                .rposition(|&c| matches!(c, ';' | '{' | '}' | ']'));
            text[start.map_or(0, |s| s + 1)..at].iter().collect()
        };
        found.push(Function {
            name,
            // `pub(crate)` too: another file of the engine must ask as well.
            public: before.trim_start().starts_with("pub"),
            body: end..close(text, end),
        });
    }
    found
}

/// Where `wanted` is called or named in the text, as whole words.
fn places(text: &[char], wanted: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = find(text, wanted, from) {
        from = at + 1;
        let end = at + wanted.chars().count();
        let starts = !wanted.starts_with(is_word) || at == 0 || !is_word(text[at - 1]);
        let ends = !wanted.ends_with(is_word) || text.get(end).is_none_or(|&c| !is_word(c));
        if starts && ends {
            found.push(at);
        }
    }
    found
}

/// What is wrong in a file: what starts a program without asking, in no
/// function of `known`; the functions of `known` seen are added to `seen`.
fn faults(file: &str, source: &str, known: &[&Known], seen: &mut BTreeSet<String>) -> Vec<String> {
    let bare: Vec<char> = bare(source).chars().collect();
    let all = functions(&bare);
    let mut wrong = Vec::new();
    let in_list = |name: &str| known.iter().find(|k| k.functions.contains(&name));
    let line = |at: usize| bare[..at].iter().filter(|&&c| c == '\n').count() + 1;
    // The functions that start something, asking or not.
    let mut starting: BTreeSet<&str> = BTreeSet::new();
    for start in STARTS {
        for at in places(&bare, start) {
            // Where it is written, not where it is called.
            if bare[..at].ends_with(&['f', 'n', ' ']) {
                continue;
            }
            if in_import(&bare, at) {
                wrong.push(format!(
                    "{file}:{}: `{start}` is imported: call it by its module, to be seen here",
                    line(at)
                ));
                continue;
            }
            // The innermost function that holds it.
            let inner = all.iter().filter(|f| f.body.contains(&at));
            let Some(f) = inner.min_by_key(|f| f.body.len()) else {
                wrong.push(format!("{file}:{}: `{start}` out of a function", line(at)));
                continue;
            };
            let asks = QUESTIONS
                .iter()
                .any(|q| find(&bare[..at], q, f.body.start).is_some());
            if asks {
                continue;
            }
            if let Some(k) = in_list(&f.name) {
                seen.insert(f.name.clone());
                if !k.settled {
                    starting.insert(&f.name);
                }
                continue;
            }
            wrong.push(format!(
                "{file}:{}: `{}` starts a program (`{start}`) and does not ask whether the \
                 folder is trusted: see the top of this test",
                line(at),
                f.name
            ));
        }
    }
    // What another crate can call to reach them is a start too: by the name
    // of the file or of its type.
    loop {
        let before = starting.len();
        for f in &all {
            let body = &bare[f.body.clone()];
            let calls = |name: &&str| {
                let call = format!("{name}(");
                // Not a method of something else, nor of another module.
                places(body, &call).into_iter().any(|at| {
                    let head: String = body[at.saturating_sub(6)..at].iter().collect();
                    head.ends_with("self.")
                        || head.ends_with("Self::")
                        || !head.ends_with(['.', ':'])
                })
            };
            let asks = QUESTIONS.iter().any(|q| find(body, q, 0).is_some());
            if !asks && starting.iter().any(calls) {
                starting.insert(&f.name);
            }
        }
        if starting.len() == before {
            break;
        }
    }
    for f in all.iter().filter(|f| f.public) {
        let named = |s: &&str| {
            let call = s.trim_end_matches('(');
            call.rsplit([':', '.']).next() == Some(f.name.as_str()) && call != f.name
        };
        if starting.contains(f.name.as_str()) && !STARTS.iter().any(named) {
            wrong.push(format!(
                "{file}:{}: `{name}` is public and leads to a program: add it to STARTS as it \
                 is called (`module::{name}`), so that its callers ask",
                line(f.body.start),
                name = f.name,
            ));
        }
    }
    // Another name would hide it.
    for (at, _) in source.match_indices("Command as ") {
        let line = source[..at].matches('\n').count() + 1;
        wrong.push(format!("{file}:{line}: `Command` under another name"));
    }
    for at in places(&bare, "process::Command;") {
        let start = bare[..at]
            .iter()
            .rposition(|&c| matches!(c, ';' | '{' | '}'));
        let whole: String = bare[start.map_or(0, |s| s + 1)..at].iter().collect();
        if whole.trim_start().starts_with("type ") || whole.contains(" type ") {
            wrong.push(format!("{file}:{}: `Command` under another name", line(at)));
        }
    }
    wrong
}

/// Whether a place is in a `use`.
fn in_import(text: &[char], at: usize) -> bool {
    let start = text[..at].iter().rposition(|&c| matches!(c, ';' | '}'));
    let head: String = text[start.map_or(0, |s| s + 1)..at].iter().collect();
    let head = head.trim_start();
    ["use ", "pub use ", "pub(crate) use ", "pub(super) use "]
        .iter()
        .any(|u| head.starts_with(u))
}

/// Every source of the application, by its path from `crates/`; the files
/// that are only tests are left out.
fn sources() -> Vec<(String, String)> {
    fn read(dir: &Path, top: &Path, files: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                read(&path, top, files);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let name = path.strip_prefix(top).unwrap().to_string_lossy();
                let name = name.replace('\\', "/");
                files.push((name, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).unwrap().flatten() {
        let src = entry.path().join("src");
        if src.is_dir() {
            read(&src, &crates, &mut files);
        }
    }
    // `#[cfg(test)] mod tests;`: the file of the module, and its folder.
    let mut tests: Vec<String> = Vec::new();
    for (name, text) in &files {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        for pair in lines.windows(2) {
            let module = pair[1].strip_suffix(';').and_then(|l| {
                let l = l.strip_prefix("pub(crate) ").unwrap_or(l);
                l.strip_prefix("mod ")
            });
            if let (true, Some(module)) = (is_for_tests(pair[0]), module) {
                let (dir, file) = name.rsplit_once('/').unwrap();
                let stem = file.trim_end_matches(".rs");
                let dir = if matches!(stem, "lib" | "main" | "mod") {
                    dir.to_owned()
                } else {
                    format!("{dir}/{stem}")
                };
                tests.push(format!("{dir}/{module}"));
            }
        }
    }
    files.retain(|(name, _)| {
        !tests.iter().any(|t| {
            name.strip_prefix(t.as_str())
                .is_some_and(|rest| rest == ".rs" || rest.starts_with('/'))
        })
    });
    files.sort();
    files
}

#[test]
fn whatever_starts_a_program_asks_first() {
    let files = sources();
    assert!(files.len() > 300, "the sources are read: {}", files.len());
    let mut wrong = Vec::new();
    for (file, source) in &files {
        let known = KNOWN.iter().filter(|k| k.file == file);
        let known: Vec<&Known> = known.collect();
        let mut seen = BTreeSet::new();
        wrong.extend(faults(file, source, &known, &mut seen));
        // The list stays short: what is not needed any more leaves it.
        let names = known.iter().flat_map(|k| k.functions);
        for name in names.filter(|name| !seen.contains(**name)) {
            wrong.push(format!(
                "{file}: `{name}` starts nothing without asking: take it out of KNOWN"
            ));
        }
    }
    for k in KNOWN {
        if !files.iter().any(|(file, _)| file == k.file) {
            wrong.push(format!("{}: no such file ({})", k.file, k.why));
        }
    }
    assert!(wrong.is_empty(), "\n{}\n", wrong.join("\n"));
}

#[test]
fn no_crate_starts_programs_in_another_way() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut manifests = vec![crates.join("../Cargo.toml")];
    for entry in std::fs::read_dir(crates).unwrap().flatten() {
        manifests.push(entry.path().join("Cargo.toml"));
    }
    for manifest in manifests {
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        for line in text.lines() {
            let name = line.split(['=', '.', ' ']).next().unwrap_or_default();
            assert!(
                !STARTERS.contains(&name),
                "{}: {name} starts programs where this test does not look",
                manifest.display()
            );
        }
    }
}

/// What this test says of a file, for a tool that is not in the lists.
fn said(source: &str) -> Vec<String> {
    faults("tool.rs", source, &[], &mut BTreeSet::new())
}

#[test]
fn a_tool_that_forgets_is_caught() {
    for source in [
        "fn build(root: &Path) { Command::new(\"make\").current_dir(root).status(); }",
        "fn build() { std::process::Command::new(\"make\"); }",
        "fn build(c: &mut Command) { let child = c.spawn(); }",
        "impl Tool { fn go(&mut self) { let run = observatory::observe(&line, &root); } }",
        "fn go() { let events = vyron_understand::test_radar::start(root, line, stop); }",
        "fn go() { vyron_core::process::shell(line, root)?.output(); }",
        "use vyron_core::process::shell;",
        "fn go(tab: &mut Tab) { tab.run_when_ready(line); }",
        "fn go(s: &Session) { s.paste(cmd); s.write(b\"\\r\".to_vec()); }",
        "fn go(s: &Session) { s.run_line(cmd); }",
        "fn go(&mut self) { self.running.debug.run = Some(Run::new(file)); }",
        "impl Workbench { fn go(&mut self) { self.start_nvim(); } }",
        "fn go() { let permit = Permit::new(true); agent(permit); }",
        "fn go() { let found = vyron_agent::external::check(&check, &stop, &leash); }",
        "fn go() { let found = engine::check(&check, &stop, &leash); }",
        "fn go(ws: &mut Workspace) { ws.run(\"make\", &Permit::new(true), limit, stop); }",
        // Asked too late, in a comment, in words, or by another function.
        "fn go(h: &mut Host) { Command::new(\"make\"); if !h.may_run(&root) { return; } }",
        "fn go() { /* host.may_run(&root) */ Command::new(\"make\"); }",
        "fn go() { say(\"host.may_run(&root)\"); Command::new(\"make\"); }",
        "fn ask(h: &mut Host) { h.may_run(&root); } fn go() { Command::new(\"make\"); }",
        "fn go(h: &mut Host) { h.may_run(&r); fn inner() { Command::new(\"make\"); } }",
        // Hidden under another name.
        "use std::process::Command as Program;",
        "type Program = std::process::Command;",
        "use vyron_understand::test_radar::start;",
        "static MAKE: fn() = || { Command::new(\"make\"); };",
    ] {
        assert_eq!(said(source).len(), 1, "{source}\n{:?}", said(source));
    }
}

#[test]
fn a_tool_that_asks_or_starts_nothing_is_left_alone() {
    for source in [
        "fn go(h: &mut Host) { if !h.may_run(&root) { return; } Command::new(\"make\"); }",
        "fn go(&mut self) { if self.is_held(&p) { return None; } Client::start(&p); }",
        "// Command::new(\"make\")\nfn go() { let c = '\"'; let l = \"Command::new\"; }",
        "fn go() { let r = r#\"a \"Command::new\" b\"#; let l: &'static str = \"\"; }",
        "fn go() { Command::new(\"make\"); }",
        "use std::process::Command;",
        "fn go() { if !vyron_core::process::shell_starts_in(root) { return; } }",
        "fn go() { std::thread::Builder::new().spawn(|| {}); MyCommand::new(1); }",
    ]
    .iter()
    .enumerate()
    .map(|(i, s)| match i {
        // In the tests, a program can start.
        4 => format!("#[cfg(test)]\nmod tests {{ {s} }}\nfn after() {{}}"),
        _ => (*s).to_owned(),
    }) {
        assert_eq!(said(&source), [""; 0], "{source}");
    }
}

#[test]
fn an_engine_shows_its_doors() {
    let engine = "fn start() { Command::new(\"make\"); }\n\
                  impl Run { fn go(&self) { start(); } pub fn twice(&self) { self.go(); } }\n\
                  pub fn other(run: &Bell) { run.start(); }";
    let mut seen = BTreeSet::new();
    let mut known = Known {
        file: "engine.rs",
        functions: &["start"],
        settled: false,
        why: "a test",
    };
    let wrong = faults("engine.rs", engine, &[&known], &mut seen);
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    assert!(wrong[0].contains("`twice` is public"), "{wrong:?}");
    assert!(seen.contains("start"));
    // For the other files of the engine too.
    let inner = engine.replace("pub fn twice", "pub(crate) fn twice");
    let wrong = faults("engine.rs", &inner, &[&known], &mut seen);
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    known.settled = true;
    assert_eq!(faults("engine.rs", engine, &[&known], &mut seen), [""; 0]);
}
