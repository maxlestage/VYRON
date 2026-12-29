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

mod reading;

use reading::{bare, find, functions, in_import, places, sources};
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
    "tab.run_task(",
    // A line typed in it by hand: `.write(b"…\r")`.
    ".write(b",
    // What the window starts at a later image, from a field it fills.
    "Run::new(",
    "start_nvim(",
    // The leave given to the agent, which runs commands with it.
    "Permit::new(",
    "Client::start",
    "Tools::open",
    "Servers::open",
    "servers::try_it",
    "Session::start",
    "Session::start_for",
    "Neovim::start",
    // The container a project describes, with what it runs.
    "docker.start(",
    "Kernel::start",
    // The key of the person, on what a release gives.
    "signing::sign(",
    // The tools of the project, which make its packages ready.
    "make_ready(",
    // The programs that know the keys the person accepted.
    "of_whom(",
    "process::run_on(",
    "adapters::prepare",
    "adapters::prepare_there",
    "adapters::debugpy",
    "adapters::native",
    "adapters::run_build",
    "attach::prepare",
    "attach::running_there",
    "go::delve",
    "go::prepare",
    "node::prepare",
    "there.ask_for",
    "there.cargo",
    "there.compile",
    "there.first_of",
    "there.gdb",
    "there.go",
    "there.go_build",
    "there.is_of_go",
    "there.open_inspector",
    "there.node",
    "there.rythme",
    "there.version_of_node",
    "reach::reach",
    "vyron_lsp::starts",
    "vyron_lsp::starts_there",
    "Client::start_there",
    "match start_in_place(",
    "builds::build",
    "test_radar::run",
    "test_radar::run_within",
    "test_radar::run_measured",
    "observatory::observe",
    "costs::record",
    ".functions.record(",
    "toolchain::look(",
    "toolchain::answer(",
    "origin::origin(",
    // What looks at the versions, from the window.
    "question.look(",
    "measured::measure(",
    "measured::watched(",
    "vyron_workflow::run(",
    "vyron_workflow::go_on(",
    "vyron_workflow::again(",
    "= go(workflow",
    "ssh.commands(",
    "Connecting::for_commands(",
    "ssh.terminal(",
    "Connecting::for_terminal(",
    "process::shell",
    "process::start",
    "process::run(",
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
    ".may_run_there(",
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
        file: "vyron-acp/src/tools.rs",
        functions: &["open"],
        settled: false,
        why: "starts a server of tools: `vyron-agent/src/servers.rs` is below",
    },
    Known {
        file: "vyron-agent/src/tools.rs",
        functions: &["place"],
        settled: true,
        why: "asks the container of the project where a program is, once the mission \
              has its permit to run commands",
    },
    Known {
        file: "vyron-agent/src/public.rs",
        functions: &["run"],
        settled: true,
        why: "unpacks, or asks npm, for an agent the person said yes to: in a folder of \
              VYRON, and nothing of a project is read",
    },
    Known {
        file: "vyron-agent/src/servers.rs",
        functions: &["open"],
        settled: false,
        why: "starts a server of tools of the person: a mission asks before \
              `Servers::open`",
    },
    Known {
        file: "vyron-agent/src/servers.rs",
        functions: &["try_it"],
        settled: false,
        why: "starts a server of tools in an empty folder VYRON made, with nothing of \
              the project: the person clicks for it in the settings",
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
        functions: &["begin", "command"],
        settled: false,
        why: "starts a debugger: `start_debugging_file` asks",
    },
    Known {
        file: "vyron-dap/src/there.rs",
        functions: &["run"],
        settled: false,
        why: "asks for the debugger in the container, and builds there: \
              `start_debugging_file` asks",
    },
    Known {
        file: "vyron-core/src/process/sides.rs",
        functions: &["command"],
        settled: true,
        why: "puts together what starts a command in a container, and starts nothing",
    },
    Known {
        file: "vyron-dap/src/adapters.rs",
        functions: &[
            "gdb_speaks",
            "ask_for",
            "run_build",
            "cargo_build",
            "compile",
            "python_tests",
            "ready",
        ],
        settled: false,
        why: "chooses the debugger and builds what is debugged: `start_debugging_file` asks",
    },
    Known {
        file: "vyron-app/src/author.rs",
        functions: &["compile"],
        settled: true,
        why: "a person typed `vyron --build-extension` for this folder, in a terminal",
    },
    Known {
        file: "vyron-filesystem/src/toolchain/here.rs",
        functions: &["answer"],
        settled: false,
        why: "asks a language its version in the folder of the project: `kits_look` asks",
    },
    Known {
        file: "vyron-ui/src/kits.rs",
        functions: &["look"],
        settled: false,
        why: "the thread of the look: `kits_look`, that starts it, asks",
    },
    Known {
        file: "vyron-dap/src/go.rs",
        functions: &["ask_version", "build", "prepare"],
        settled: false,
        why: "builds what is debugged: `start_debugging_file` asks",
    },
    Known {
        file: "vyron-ui/src/attach.rs",
        functions: &["prepare", "is_over"],
        settled: false,
        why: "looks whether a program that runs still does, then reaches it: `debug_running` asks",
    },
    Known {
        file: "vyron-dap/src/attach.rs",
        functions: &["prepare", "prepare_there", "python"],
        settled: false,
        why: "chooses the debugger of a program that runs: `debug_running` asks",
    },
    Known {
        file: "vyron-dap/src/node/reach.rs",
        functions: &["open"],
        settled: false,
        why: "asks the Node of a program that runs to be debugged: `debug_running` asks",
    },
    Known {
        file: "vyron-dap/src/node.rs",
        functions: &["relay", "start"],
        settled: false,
        why: "starts the program debugged: `start_debugging_file` asks",
    },
    Known {
        file: "vyron-dap/src/node/ready.rs",
        functions: &["ask_version", "nearest", "prepare"],
        settled: false,
        why: "asks Node its version, and what the container has: \
              `start_debugging_file` asks",
    },
    Known {
        file: "vyron-dap/src/call.rs",
        functions: &["is_of"],
        settled: true,
        why: "a tool of Windows, that tells who called: nothing of the folder",
    },
    Known {
        file: "vyron-lsp/src/lib.rs",
        functions: &["command", "ends_well", "run"],
        settled: false,
        why: "starts a language server: `lsp_server_for` and `lsp_install` ask",
    },
    Known {
        file: "vyron-ssh/src/link.rs",
        functions: &["start"],
        settled: true,
        why: "starts the `ssh` of the system, to a computer the person names: nothing \
              of the project chooses it, and nothing runs there but by `commands`, in \
              STARTS",
    },
    Known {
        file: "vyron-ui/src/domains/ssh/line.rs",
        functions: &["for_commands", "for_terminal"],
        settled: false,
        why: "opens the `sh`, or a terminal, of another computer: `ssh_programs_poll`, \
              `ssh_git_poll` and `ssh_terminal` ask",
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
        functions: &["send_waiting", "run_task"],
        settled: true,
        why: "the lines a shell waited for, or that it starts with: both are in STARTS",
    },
    Known {
        file: "vyron-tools/src/playground.rs",
        functions: &["run_command", "execute_in"],
        settled: false,
        why: "runs a snippet: `run_playground` asks",
    },
    Known {
        file: "vyron-tools/src/measured.rs",
        functions: &["watched"],
        settled: false,
        why: "measures a command for two windows, in the background: they ask just before",
    },
    Known {
        file: "vyron-tools/src/workflows.rs",
        functions: &["go"],
        settled: false,
        why: "runs the steps in the background: `start` asks just before",
    },
    Known {
        file: "vyron-app/src/notice/macos.rs",
        functions: &["tell"],
        settled: true,
        why: "a program of the system, that says a notification",
    },
    Known {
        file: "vyron-worker/src/job.rs",
        functions: &["git", "run"],
        settled: true,
        why: "another program, without a window: it takes and runs only the projects its \
              owner wrote in worker.toml, which `vyron_worker::one` looks at first",
    },
    Known {
        file: "vyron-workflow/src/origin.rs",
        functions: &["tools"],
        settled: false,
        why: "asks their versions to the programs a step just ran: who runs it asks",
    },
    Known {
        file: "vyron-workflow/src/run.rs",
        functions: &["once", "go_on"],
        settled: false,
        why: "a step, and the versions of its tools once it ran: who calls \
              `vyron_workflow::run` asks",
    },
    Known {
        file: "vyron-tools/src/observatory/by_function.rs",
        functions: &["recorded"],
        settled: false,
        why: "records a command in the background: the window asks just before",
    },
    Known {
        file: "vyron-understand/src/costs.rs",
        functions: &["run"],
        settled: false,
        why: "records a command: the tool that calls `costs::record` asks",
    },
    Known {
        file: "vyron-understand/src/costs/time.rs",
        functions: &["lines"],
        settled: false,
        why: "what recorded it, asked for the lines: the same tool asked",
    },
    Known {
        file: "vyron-understand/src/publishing.rs",
        functions: &["ran"],
        settled: false,
        why: "the tools that make the packages ready: whoever calls `make_ready` asked",
    },
    Known {
        file: "vyron-understand/src/signing.rs",
        functions: &["ran"],
        settled: false,
        why: "the programs of the person's keys: `sign` is given the answer, `of_whom` runs nothing of a project",
    },
    Known {
        file: "vyron-security-toolkit/src/download.rs",
        functions: &["signed"],
        settled: true,
        why: "the gpg and the ssh-keygen of the computer, on the file the person chose: no project is asked anything",
    },
    Known {
        file: "vyron-tools/src/changelog_writer/page/files.rs",
        functions: &["lists"],
        settled: true,
        why: "in its thread: `Page::make` asked before it gave the key",
    },
    Known {
        file: "vyron-understand/src/observatory.rs",
        functions: &["observe"],
        settled: false,
        why: "runs a command under watch: the tools that call it ask",
    },
    Known {
        file: "vyron-understand/src/observatory/elsewhere.rs",
        functions: &["run"],
        settled: false,
        why: "the same in the container of the project, and what looks at it there",
    },
    Known {
        file: "vyron-understand/src/builds.rs",
        functions: &["build"],
        settled: false,
        why: "builds the project: the tool that calls it asks",
    },
    Known {
        file: "vyron-understand/src/test_radar.rs",
        functions: &["run_asked"],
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
        file: "vyron-core/src/process/run.rs",
        functions: &["begin", "started_by", "alone"],
        settled: false,
        why: "starts the command of a run, and follows it to its end: those that call it ask",
    },
    Known {
        file: "vyron-container/src/engine.rs",
        functions: &["follow", "stop_behind"],
        settled: true,
        why: "asks Docker about its containers, by its own words; only `docker.start`, in \
              STARTS, runs what a project says",
    },
    Known {
        file: "vyron-container/src/engine/twin.rs",
        functions: &["twin_of"],
        settled: true,
        why: "starts a container that only waits, for the copy of a mission: `run` of the \
              agent makes it once it may run commands, and each of those is asked about",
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
        file: "vyron-sandbox/src/linux.rs",
        functions: &["become_it"],
        settled: true,
        why: "becomes the command already allowed, once the wall is around it",
    },
    Known {
        file: "vyron-sandbox/src/macos.rs",
        functions: &["become_it"],
        settled: true,
        why: "the same, by the program of the system that puts up the wall",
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
        functions: &["close_window"],
        settled: true,
        why: "starts VYRON again after an update",
    },
    // The window, after the question or without need of it.
    Known {
        file: "vyron-ui/src/terminal.rs",
        functions: &["start_tab"],
        settled: true,
        why: "the shell of the person; the lines it waits to run, and the command of a task it starts with, asked before",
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
        file: "vyron-ui/src/lsp/there.rs",
        functions: &["start_in_place"],
        settled: true,
        why: "starts a language server, here or in the container: it is in STARTS",
    },
    Known {
        file: "vyron-ui/src/lsp/install.rs",
        functions: &["lsp_watch_install"],
        settled: true,
        why: "tries the server that `lsp_install` asked about",
    },
    Known {
        file: "vyron-ui/src/external/agents.rs",
        functions: &["try_agent", "try_server"],
        settled: true,
        why: "the person clicked Check; a file of the project is refused by `check` and \
              `try_it` themselves",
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

/// A step of a workflow that asks waits for the person, not for whatever
/// can call a function: the answer is given in one place, where the window
/// has seen a click.
#[test]
fn only_the_click_of_the_person_agrees_for_a_step() {
    let mut said = Vec::new();
    for (file, source) in sources() {
        for (n, line) in bare(&source).lines().enumerate() {
            if line.contains("person_says(") {
                said.push(format!("{file}:{} {}", n + 1, line.trim()));
            }
        }
    }
    let of = |file: &str| said.iter().filter(|s| s.starts_with(file)).count();
    let engine = "vyron-workflow/src/run.rs:";
    let window = "vyron-tools/src/workflows.rs:";
    assert_eq!((of(engine), of(window), said.len()), (1, 1, 2), "{said:#?}");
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
        "impl Tool { fn go(&mut self) { let run = measured::measure(&line, &root, &wake); } }",
        "fn go() { let events = vyron_understand::test_radar::run(root, line, stop); }",
        "fn go() { vyron_core::process::shell(line, root)?.output(); }",
        "fn go() { let done = process::run(order, &stop, &mut say); }",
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
        "use vyron_understand::test_radar::run;",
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
