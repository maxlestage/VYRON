//! A folder of another computer, in the whole window, against the real `sshd`
//! of this computer (see `scripts/ssh-server.sh`): opening it, the questions
//! of `ssh`, saving, a connection that falls, a file that changed there.
//!
//! `ssh` starts this very program to ask its questions: it runs without the
//! test harness, and answers before anything else.

macro_rules! tests {
    ($($name:ident),* $(,)?) => { [$((stringify!($name), $name as fn(&Path))),*] };
}

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vyron_core::i18n::EN;
use vyron_core::{CommandId, Locale};
use vyron_settings::{AutoSave, Paths};
use vyron_ssh::Ssh;
use vyron_ui::{Options, Workbench};

type Window = Harness<'static, Workbench>;
type Test = fn(&Path);

const PHRASE: &str = "a phrase of the tests";

fn main() -> ExitCode {
    if let Some(code) = vyron_ssh::ask::instead(std::env::args_os().skip(1)) {
        return code;
    }
    let server = std::env::var("VYRON_TEST_SSH").unwrap_or_default();
    if server.trim().is_empty() {
        assert!(
            std::env::var("VYRON_TEST_SERVERS").as_deref() != Ok("required"),
            "VYRON_TEST_SSH is not set, and the servers are required"
        );
        eprintln!("VYRON_TEST_SSH is not set: skipped");
        return ExitCode::SUCCESS;
    }
    let tests: &[(&str, Test)] = &tests![
        a_folder_opens_and_what_is_saved_goes_there,
        nothing_runs_here_in_the_copy,
        what_is_saved_without_a_connection_leaves_once_it_is_back,
        a_file_that_changed_there_waits_for_the_person,
        an_unknown_computer_shows_its_fingerprint,
        a_changed_key_opens_nothing_and_offers_no_way_around,
        a_phrase_is_asked_once_and_never_written,
        a_strange_prompt_gets_no_kept_password,
        the_window_tells_what_stays_here_before_it_closes,
        a_copy_opens_without_a_connection,
        a_name_changes_there_and_the_tabs_follow,
        what_is_deleted_there_is_asked_and_goes_from_here,
        what_changes_there_is_seen_here,
        what_is_saved_by_itself_goes_there_too,
        what_went_there_meanwhile_goes_from_here,
        a_copy_is_forgotten_and_nothing_else,
        a_text_is_found_there_once_the_person_says_yes,
        the_search_there_stays_offered_while_files_change,
        another_search_while_the_first_connects_is_done,
        the_commands_ask_for_nothing_twice_and_can_be_forbidden,
        a_terminal_opens_there_once_the_person_says_yes,
        a_terminal_says_when_its_connection_ends,
        a_line_never_goes_to_the_other_project,
        git_there_is_asked_about_then_does_what_is_asked,
        git_there_changes_the_files_and_they_come_again,
        a_branch_is_merged_and_deleted_there,
        git_there_waits_for_what_was_saved,
        the_history_and_the_differences_are_read_there,
        git_there_comes_back_with_the_connection,
        what_is_put_aside_there_comes_back,
        a_merge_that_stops_there_is_given_up,
    ];
    let only = std::env::args().nth(1).filter(|a| !a.starts_with('-'));
    for (name, test) in tests {
        if only.as_ref().is_some_and(|only| !name.contains(only)) {
            continue;
        }
        test(Path::new(&server));
        println!("test {name} ... ok");
    }
    ExitCode::SUCCESS
}

/// A way to the server that can be cut.
struct Relay {
    port: u16,
    up: Arc<AtomicBool>,
    open: Arc<Mutex<Vec<TcpStream>>>,
}

impl Relay {
    fn new(to: u16) -> Relay {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = Relay {
            port: door.local_addr().unwrap().port(),
            up: Arc::new(AtomicBool::new(true)),
            open: Arc::default(),
        };
        let (up, open) = (relay.up.clone(), relay.open.clone());
        std::thread::spawn(move || {
            for from in door.incoming().flatten() {
                if !up.load(Ordering::SeqCst) {
                    continue;
                }
                let Ok(there) = TcpStream::connect(("127.0.0.1", to)) else {
                    continue;
                };
                let pairs = [(&from, &there), (&there, &from)];
                for (a, b) in pairs {
                    let (mut a, mut b) = (a.try_clone().unwrap(), b.try_clone().unwrap());
                    std::thread::spawn(move || carry(&mut a, &mut b));
                }
                open.lock().unwrap().extend([from, there]);
            }
        });
        relay
    }

    fn cut(&self) {
        self.up.store(false, Ordering::SeqCst);
        for stream in self.open.lock().unwrap().drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    fn back(&self) {
        self.up.store(true, Ordering::SeqCst);
    }
}

fn carry(from: &mut TcpStream, to: &mut TcpStream) {
    let mut some = [0; 16 * 1024];
    while let Ok(n @ 1..) = from.read(&mut some) {
        if to.write_all(&some[..n]).is_err() {
            break;
        }
    }
    let _ = to.shutdown(Shutdown::Write);
}

/// A folder there, the folders of VYRON here, removed at the end.
struct Bench {
    dir: PathBuf,
    there: PathBuf,
    relay: Relay,
    config: PathBuf,
}

impl Bench {
    fn new(server: &Path) -> Bench {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("vyron-ui-ssh-{}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("there/shop/src")).unwrap();
        let dir = std::fs::canonicalize(&dir).unwrap();
        let settings = std::fs::read_to_string(server.join("config")).unwrap();
        let port = settings
            .lines()
            .find_map(|l| l.trim().strip_prefix("Port "));
        let port = port.unwrap().parse().unwrap();
        let bench = Bench {
            there: dir.join("there/shop"),
            relay: Relay::new(port),
            config: dir.join("ssh_config"),
            dir,
        };
        std::fs::write(bench.dir.join("no_hosts"), "").unwrap();
        // The same names as those of the server, by the way that can be cut.
        let mut text = String::new();
        for (name, key, hosts) in [
            ("workshop", "known_key", server.join("known_hosts")),
            ("newcomer", "known_key", bench.dir.join("no_hosts")),
            ("changed", "known_key", server.join("wrong_hosts")),
            ("locked", "phrase_key", server.join("known_hosts")),
        ] {
            text.push_str(&format!(
                "Host {name}\n  Port {}\n  HostKeyAlias [127.0.0.1]:{port}\n  \
                 IdentityFile \"{}\"\n  UserKnownHostsFile \"{}\"\n",
                bench.relay.port,
                server.join(key).display(),
                hosts.display(),
            ));
        }
        text.push_str("Host *\n");
        let common = settings.split_once("Host *\n").unwrap().1;
        text.push_str(common);
        std::fs::write(&bench.config, text).unwrap();
        bench.put("notes.md", "# Notes\n");
        bench.put("src/cart.py", "TOTAL = 0\n");
        bench
    }

    fn put(&self, file: &str, text: &str) {
        std::fs::write(self.there.join(file), text).unwrap();
    }

    fn text(&self, file: &str) -> String {
        std::fs::read_to_string(self.there.join(file)).unwrap_or_default()
    }

    fn paths(&self) -> Paths {
        Paths::under(&self.dir.join("config"), &self.dir.join("data"))
    }

    fn address(&self, computer: &str) -> String {
        format!("{computer}:{}", self.there.display())
    }

    fn window(&self) -> Window {
        let mut wb = Workbench::new(Options {
            paths: Some(self.paths()),
            trust_folders: true,
            ..Options::default()
        });
        let ssh = Ssh::found().unwrap().with_settings(self.config.clone());
        wb.ssh.connect_with(ssh);
        wb.change_settings(|s| {
            s.appearance.locale = Some(Locale::En);
            s.editor.cursor_blink = false;
        });
        let mut h = Harness::builder()
            .with_size(vec2(1500.0, 1000.0))
            .with_step_dt(1.0 / 10.0)
            .with_max_steps(32)
            .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
        settle(&mut h, 50);
        h
    }

    /// Asks for the folder on `computer`, by the window.
    fn ask(&self, h: &mut Window, computer: &str) {
        h.state_mut().run(CommandId::OpenSshFolder);
        settle(h, 50);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(Event::Text(self.address(computer)));
        h.step();
        h.key_press(Key::Enter);
        h.step();
    }

    /// A window with the folder open.
    fn opened(&self) -> Window {
        let mut h = self.window();
        self.ask(&mut h, "workshop");
        until(&mut h, "the folder", |h| shows(h, "notes.md"));
        until(&mut h, "the window that opens to close", |h| {
            !shows(h, EN.ss_address)
        });
        h
    }

    /// The copy of the folder here.
    fn copy(&self) -> PathBuf {
        let shelf = self.paths().remote.canonicalize().unwrap();
        vyron_ssh::mirror::copies(&shelf)[0].folder.clone()
    }

    fn open_file(&self, h: &mut Window, file: &str) {
        let path = self.copy().join(file);
        h.state_mut().open_path(path.clone());
        until(h, "the file", |h| {
            h.state().documents().iter().any(|d| d.is_file(&path))
        });
        settle(h, 50);
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.relay.cut();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn until(h: &mut Window, what: &str, done: impl Fn(&Window) -> bool) {
    let start = Instant::now();
    while !done(h) {
        if start.elapsed() > Duration::from_secs(30) {
            panic!("waited too long: {what}\n{}", texts(h).join("\n"));
        }
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn settle(h: &mut Window, millis: u64) {
    let start = Instant::now();
    let mut frames = 0;
    while start.elapsed() < Duration::from_millis(millis) || frames < millis / 10 {
        h.step();
        frames += 1;
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn texts(h: &Window) -> Vec<String> {
    let all = h.query_all(by().predicate(|_| true));
    let said = all.filter_map(|n| {
        let node = n.accesskit_node();
        node.label().or(node.value())
    });
    said.filter(|text| !text.trim().is_empty()).collect()
}

fn shows(h: &Window, text: &str) -> bool {
    texts(h).iter().any(|said| said.contains(text))
}

#[track_caller]
fn click(h: &mut Window, name: &str) {
    settle(h, 100);
    let is_button = |n: &egui_kittest::Node<'_>| n.accesskit_node().role() == Role::Button;
    // A slow computer may still search, or read, before it draws it.
    let start = Instant::now();
    let shown = |h: &Window| {
        h.query_all(by().label_contains(name))
            .any(|n| is_button(&n))
    };
    while !shown(h) && start.elapsed() < Duration::from_secs(30) {
        settle(h, 50);
    }
    let button = h
        .query_all(by().label_contains(name))
        .rfind(is_button)
        .unwrap_or_else(|| panic!("no button {name:?}\n{}", texts(h).join("\n")));
    button.click();
    settle(h, 50);
}

fn typed(h: &mut Window, text: &str) {
    h.event(Event::Text(text.into()));
    h.step();
}

fn save(h: &mut Window) {
    h.state_mut().run(CommandId::Save);
    h.step();
}

/// What `EN` says, with these in place of its `{}`.
fn told(text: &str, with: &[&str]) -> String {
    let with: Vec<&dyn std::fmt::Display> = with.iter().map(|w| w as _).collect();
    vyron_core::i18n::fill(text, &with)
}

fn a_folder_opens_and_what_is_saved_goes_there(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.opened();
    assert!(shows(&h, "SSH: workshop"), "{:?}", texts(&h));
    // The names are there, not the files.
    let copy = bench.copy();
    assert!(!copy.join("notes.md").exists());
    bench.open_file(&mut h, "notes.md");
    assert!(copy.join("notes.md").exists());
    typed(&mut h, "Hello. ");
    save(&mut h);
    let saved = told(EN.ss_there, &["workshop", "notes.md"]);
    until(&mut h, "the file there", |h| shows(h, &saved));
    assert_eq!(bench.text("notes.md"), "Hello. # Notes\n");

    // One that is only there is not made here in its place.
    let cart = copy.join("src/cart.py");
    assert!(!cart.exists());
    bench.open_file(&mut h, "src/cart.py");
    assert_eq!(std::fs::read_to_string(&cart).unwrap(), "TOTAL = 0\n");
}

fn nothing_runs_here_in_the_copy(server: &Path) {
    let bench = Bench::new(server);
    // A project whose settings start programs.
    std::fs::create_dir(bench.there.join(".vyron")).unwrap();
    let ran = bench.dir.join("ran");
    let command = format!("touch '{}'", ran.display());
    bench.put(
        ".vyron/tasks.toml",
        &format!("[[task]]\nname = \"mine\"\ncommand = \"{command}\"\n"),
    );
    bench.put("Makefile", &format!("all:\n\t{command}\n"));
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        git.args(["-c", "init.defaultBranch=main"]);
        let done = git.args(args).current_dir(&bench.there).output().unwrap();
        assert!(done.status.success(), "{done:?}");
    };
    git(&["init", "-q"]);
    git(&["config", "core.fsmonitor", &command]);
    let mut h = bench.opened();
    bench.open_file(&mut h, "Makefile");
    bench.open_file(&mut h, "src/cart.py");
    // Even for who would trust it.
    h.state_mut().trust_folder();
    settle(&mut h, 50);
    let why = told(EN.ss_no_run, &["workshop"]);
    assert!(shows(&h, &why), "{:?}", texts(&h));
    assert!(h.state().is_restricted());
    assert!(!shows(&h, EN.command(CommandId::TrustFolder)));
    for command in [
        CommandId::RunTask,
        CommandId::ShowGit,
        CommandId::GitRefresh,
        CommandId::StartDebugging,
        CommandId::FormatDocument,
    ] {
        h.state_mut().run(command);
        settle(&mut h, 100);
        h.key_press(Key::Enter);
        settle(&mut h, 100);
        h.key_press(Key::Escape);
        h.step();
    }
    assert!(!ran.exists());
    assert!(!bench.copy().join(".git").exists());

    // Nor once another folder is open, its files still in their tabs.
    let copy = bench.copy();
    let other = bench.dir.join("other");
    std::fs::create_dir(&other).unwrap();
    h.state_mut().open_folder(other);
    settle(&mut h, 50);
    h.state_mut().trust_folder();
    assert!(!h.state().is_restricted());
    h.state_mut().open_path(copy.join("Makefile"));
    for command in [CommandId::GitRefresh, CommandId::ShowTimeline] {
        h.state_mut().run(command);
        settle(&mut h, 200);
    }
    assert!(!ran.exists());
}

fn what_is_saved_without_a_connection_leaves_once_it_is_back(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.opened();
    bench.open_file(&mut h, "notes.md");
    bench.relay.cut();
    let lost = told(EN.ss_lost, &["workshop"]);
    until(&mut h, "that it fell", |h| shows(h, &lost));
    typed(&mut h, "Away. ");
    save(&mut h);
    let kept = told(EN.ss_saved_here, &["notes.md", "workshop"]);
    until(&mut h, "that it is kept", |h| shows(h, &kept));
    let bar = format!("{} · {}", EN.ss_s_lost, EN.ss_left_one);
    until(&mut h, "the bar", |h| shows(h, &bar));
    assert_eq!(bench.text("notes.md"), "# Notes\n");
    // One that is not here says so, and opens by itself later.
    let cart = bench.copy().join("src/cart.py");
    h.state_mut().open_path(cart.clone());
    settle(&mut h, 50);
    let later = told(EN.ss_not_now, &["src/cart.py", "workshop"]);
    assert!(shows(&h, &later), "{:?}", texts(&h));

    bench.relay.back();
    until(&mut h, "the file there", |_| {
        bench.text("notes.md") == "Away. # Notes\n"
    });
    until(&mut h, "the other file", |h| {
        h.state().documents().iter().any(|d| d.is_file(&cart))
    });
    until(&mut h, "the bar", |h| !shows(h, EN.ss_left_one));
}

fn a_file_that_changed_there_waits_for_the_person(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.opened();
    bench.open_file(&mut h, "notes.md");
    bench.put("notes.md", "# Changed there\n");
    typed(&mut h, "Mine. ");
    save(&mut h);
    let moved = told(EN.ss_moved, &["notes.md", "workshop"]);
    let mine = format!("{} · notes.md", EN.ss_mine);
    until(&mut h, "the question", |h| shows(h, &mine));
    assert!(shows(&h, &moved));
    assert_eq!(bench.text("notes.md"), "# Changed there\n");
    // Both, side by side.
    click(&mut h, &format!("{} · notes.md", EN.ss_compare));
    let name = told(EN.ss_name_there, &["notes.md", "workshop"]);
    until(&mut h, "the comparison", |h| shows(h, &name));
    h.key_press(Key::Escape);
    settle(&mut h, 50);
    click(&mut h, &mine);
    until(&mut h, "mine there", |_| {
        bench.text("notes.md") == "Mine. # Notes\n"
    });
    h.key_press(Key::Escape);
    settle(&mut h, 50);

    // The other way: the one there comes, and the editor follows.
    bench.put("notes.md", "# Theirs\n");
    typed(&mut h, "Again. ");
    save(&mut h);
    let theirs = told(EN.ss_theirs, &["workshop"]);
    until(&mut h, "the question", |h| shows(h, &theirs));
    click(&mut h, &theirs);
    until(&mut h, "theirs in the editor", |h| {
        let doc = h.state().documents().first();
        doc.is_some_and(|d| d.buffer.text() == "# Theirs\n")
    });
    assert_eq!(bench.text("notes.md"), "# Theirs\n");
    until(&mut h, "nothing to send", |h| !shows(h, EN.ss_left_one));
}

fn an_unknown_computer_shows_its_fingerprint(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.window();
    let key = std::process::Command::new("ssh-keygen")
        .arg("-lf")
        .arg(server.join("host.pub"))
        .output()
        .unwrap();
    let key = String::from_utf8(key.stdout).unwrap();
    let print = key.split_whitespace().nth(1).unwrap();
    let hosts = bench.dir.join("no_hosts");
    let read = || std::fs::read_to_string(&hosts).unwrap();

    // « Cancel » is chosen: Enter does not trust it.
    bench.ask(&mut h, "newcomer");
    until(&mut h, "the fingerprint", |h| shows(h, print));
    settle(&mut h, 50);
    h.key_press(Key::Enter);
    let not = told(EN.ss_not_known, &["newcomer"]);
    until(&mut h, "that it did not connect", |h| {
        shows(h, &not) || !shows(h, print)
    });
    assert_eq!(read(), "");
    assert!(!shows(&h, "notes.md"));

    settle(&mut h, 200);
    click(&mut h, EN.ss_open);
    until(&mut h, "the fingerprint", |h| shows(h, print));
    click(&mut h, EN.ss_right_one);
    until(&mut h, "the folder", |h| shows(h, "notes.md"));
    assert_ne!(read(), "");
}

fn a_changed_key_opens_nothing_and_offers_no_way_around(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.window();
    bench.ask(&mut h, "changed");
    let why = told(EN.ss_another_key, &["changed"]);
    until(&mut h, "why", |h| shows(h, &why));
    assert!(!shows(&h, EN.ss_right_one));
    assert!(!shows(&h, "notes.md"));
}

fn a_phrase_is_asked_once_and_never_written(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.window();
    bench.ask(&mut h, "locked");
    until(&mut h, "the question", |h| shows(h, EN.ss_kept_until));
    settle(&mut h, 50);
    typed(&mut h, "not this one");
    h.key_press(Key::Enter);
    settle(&mut h, 300);
    until(&mut h, "it again", |h| shows(h, EN.ss_kept_until));
    settle(&mut h, 50);
    typed(&mut h, PHRASE);
    assert!(!shows(&h, PHRASE), "the field shows it");
    h.key_press(Key::Enter);
    until(&mut h, "the folder", |h| shows(h, "notes.md"));

    // The connection falls: it comes back alone.
    bench.relay.cut();
    until(&mut h, "that it fell", |h| shows(h, EN.ss_s_lost));
    bench.relay.back();
    let back = told(EN.ss_back, &["locked"]);
    until(&mut h, "that it is back", |h| shows(h, &back));
    drop(h);

    // Asked again for the copy that is open: the window about it opens for
    // the question alone, and closes once it is answered.
    let mut h = bench.window();
    bench.ask(&mut h, "locked");
    until(&mut h, "the folder", |h| shows(h, "notes.md"));
    until(&mut h, "the question", |h| shows(h, EN.ss_kept_until));
    settle(&mut h, 50);
    typed(&mut h, PHRASE);
    h.key_press(Key::Enter);
    until(&mut h, "the connection", |h| {
        shows(h, &told(EN.ss_connected, &["locked"]))
    });
    settle(&mut h, 50);
    assert!(!shows(&h, &told(EN.ss_all_there, &["locked"])));
    drop(h);
    // Nowhere in the files of VYRON.
    let mut folders = vec![bench.dir.join("data"), bench.dir.join("config")];
    let mut read = 0;
    while let Some(dir) = folders.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if entry.path().is_dir() {
                folders.push(entry.path());
                continue;
            }
            let bytes = std::fs::read(entry.path()).unwrap();
            let held = bytes.windows(PHRASE.len()).any(|w| w == PHRASE.as_bytes());
            assert!(!held, "{:?}", entry.path());
            read += 1;
        }
    }
    assert!(read > 1, "{read} files read");
}

fn a_strange_prompt_gets_no_kept_password(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.window();
    bench.ask(&mut h, "locked");
    until(&mut h, "the question", |h| shows(h, EN.ss_kept_until));
    settle(&mut h, 50);
    typed(&mut h, PHRASE);
    h.key_press(Key::Enter);
    until(&mut h, "the folder", |h| shows(h, "notes.md"));

    // Once it is back, it asks with other words, even for the same key.
    bench.relay.cut();
    until(&mut h, "that it fell", |h| shows(h, EN.ss_s_lost));
    let other = bench.dir.join("strange_key");
    std::fs::copy(server.join("phrase_key"), &other).unwrap();
    let text = std::fs::read_to_string(&bench.config).unwrap();
    let key = server.join("phrase_key").display().to_string();
    let text = text.replace(&key, &other.display().to_string());
    std::fs::write(&bench.config, text).unwrap();
    bench.relay.back();
    let asks = told(EN.ss_asks, &["locked"]);
    until(&mut h, "that it asks", |h| shows(h, &asks));
    // The person sees the words of `ssh`, and nothing is typed for them.
    h.state_mut().run(CommandId::ShowSshFolder);
    settle(&mut h, 50);
    click(&mut h, EN.ss_retry);
    until(&mut h, "the question", |h| shows(h, "strange_key"));
    settle(&mut h, 300);
    assert!(shows(&h, EN.ss_kept_until), "{:?}", texts(&h));
    typed(&mut h, PHRASE);
    h.key_press(Key::Enter);
    until(&mut h, "the connection", |h| {
        shows(h, &told(EN.ss_connected, &["locked"]))
    });
}

fn the_window_tells_what_stays_here_before_it_closes(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.opened();
    bench.open_file(&mut h, "notes.md");
    // Connected: it waits for the file, then goes.
    typed(&mut h, "Last. ");
    save(&mut h);
    until(&mut h, "it is written here", |h| {
        !h.state().documents()[0].is_dirty()
    });
    h.state_mut().run(CommandId::Quit);
    until(&mut h, "the window to go", |h| h.state().is_closing());
    assert_eq!(bench.text("notes.md"), "Last. # Notes\n");
    drop(h);

    let mut h = bench.opened();
    bench.open_file(&mut h, "notes.md");
    bench.relay.cut();
    until(&mut h, "that it fell", |h| shows(h, EN.ss_s_lost));
    typed(&mut h, "Later. ");
    save(&mut h);
    until(&mut h, "the bar", |h| shows(h, EN.ss_left_one));
    h.state_mut().run(CommandId::Quit);
    settle(&mut h, 100);
    assert!(!h.state().is_closing());
    let kept = told(EN.ss_kept_one, &["workshop"]);
    assert!(shows(&h, &kept), "{:?}", texts(&h));
    assert!(shows(&h, EN.ss_close_help));
    click(&mut h, EN.ss_close);
    until(&mut h, "the window to go", |h| h.state().is_closing());
    drop(h);

    // It leaves the next time.
    bench.relay.back();
    let mut h = bench.opened();
    until(&mut h, "the file there", |_| {
        bench.text("notes.md") == "Last. Later. # Notes\n"
    });
}

fn a_copy_opens_without_a_connection(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.opened();
    bench.open_file(&mut h, "notes.md");
    h.state_mut().run(CommandId::Quit);
    until(&mut h, "the window to go", |h| h.state().is_closing());
    settle(&mut h, 50);
    drop(h);
    bench.relay.cut();
    let mut h = bench.window();
    // The last folder comes back by itself, with its files.
    until(&mut h, "the folder", |h| {
        shows(h, "cart.py") || shows(h, "src")
    });
    until(&mut h, "that there is no connection", |h| {
        shows(h, EN.ss_s_lost)
    });
    assert!(shows(&h, "SSH: workshop"));
    // It says that it is there, and is not made anew.
    let cart = bench.copy().join("src/cart.py");
    h.state_mut().open_path(cart.clone());
    settle(&mut h, 50);
    assert!(!cart.exists());
}

/// Chooses `item` in the menu of the row of the explorer that has this name.
#[track_caller]
fn menu(h: &mut Window, row: &str, item: &str) {
    settle(h, 100);
    // One that is only there says so after its name.
    let is_row = |n: &egui_kittest::kittest::AccessKitNode<'_>| {
        let label = n.label().unwrap_or_default();
        label == row || label.starts_with(&format!("{row} · "))
    };
    let of_explorer = |n: &egui_kittest::Node<'_>| n.rect().center().x < 330.0;
    let found = h.query_all(by().predicate(is_row)).find(of_explorer);
    let found = found.unwrap_or_else(|| panic!("no row {row:?}\n{}", texts(h).join("\n")));
    found.click_secondary();
    settle(h, 100);
    click(h, item);
}

/// The person writes this name, in place of the one that is there.
fn names(h: &mut Window, name: &str) {
    settle(h, 100);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    typed(h, name);
    h.key_press(Key::Enter);
    h.step();
}

fn a_name_changes_there_and_the_tabs_follow(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.opened();
    let copy = bench.copy();
    bench.open_file(&mut h, "src/cart.py");
    typed(&mut h, "# Mine: ");
    menu(&mut h, "cart.py", EN.ex_rename);
    names(&mut h, "basket.py");
    let done = told(EN.ss_renamed, &["src/cart.py", "src/basket.py", "workshop"]);
    until(&mut h, "the new name", |h| shows(h, &done));
    assert_eq!(bench.text("src/basket.py"), "TOTAL = 0\n");
    assert!(!bench.there.join("src/cart.py").exists() && !copy.join("src/cart.py").exists());
    // What is typed is still there, and is saved under that name.
    assert!(h.state().documents()[0].is_file(&copy.join("src/basket.py")));
    save(&mut h);
    until(&mut h, "the file there", |_| {
        bench.text("src/basket.py") == "# Mine: TOTAL = 0\n"
    });
    assert!(!bench.there.join("src/cart.py").exists());

    // One that is not here, moved without coming.
    menu(&mut h, "notes.md", EN.ex_rename);
    names(&mut h, "read me.md");
    until(&mut h, "it there", |_| {
        bench.text("read me.md") == "# Notes\n"
    });
    assert!(!copy.join("read me.md").exists());

    // A new file goes there too, and is one of the list.
    menu(&mut h, "▾ src", EN.ex_new_file);
    names(&mut h, "tax.py");
    until(&mut h, "the new file", |_| {
        bench.there.join("src/tax.py").exists()
    });
    settle(&mut h, 200);

    // Without a connection, nothing is renamed only here.
    bench.relay.cut();
    until(&mut h, "that it fell", |h| shows(h, EN.ss_s_lost));
    settle(&mut h, 100);
    // It is tried again after a second, then two more: the files do not move
    // under the pointer meanwhile.
    let place = |h: &Window| {
        let rows = h.query_all(by().label("tax.py"));
        let of_tree = |n: &egui_kittest::Node<'_>| n.rect().center().x < 330.0;
        rows.map(|n| (of_tree(&n), n.rect().top()))
            .find(|row| row.0)
    };
    let (before, start) = (place(&h), Instant::now());
    assert!(before.is_some());
    while start.elapsed() < Duration::from_secs(4) {
        h.step();
        assert_eq!(place(&h), before, "{:?}", start.elapsed());
        std::thread::sleep(Duration::from_millis(2));
    }
    menu(&mut h, "tax.py", EN.ex_rename);
    let why = told(EN.ss_needs_line, &["workshop"]);
    assert!(shows(&h, &why), "{:?}", texts(&h));
    assert!(copy.join("src/tax.py").exists());
}

fn what_is_deleted_there_is_asked_and_goes_from_here(server: &Path) {
    let bench = Bench::new(server);
    bench.put("src/tax.py", "RATE = 20\n");
    let mut h = bench.opened();
    let copy = bench.copy();
    bench.open_file(&mut h, "src/cart.py");
    bench.open_file(&mut h, "notes.md");
    menu(&mut h, "▾ src", EN.ss_delete_menu);
    let asked = told(EN.ss_delete_ask, &["src", "workshop"]);
    assert!(shows(&h, &asked), "{:?}", texts(&h));
    assert!(shows(&h, &told(EN.ss_delete_folder, &["2"])));
    // It cannot be taken back: Enter does not do it.
    h.key_press(Key::Enter);
    settle(&mut h, 300);
    assert!(!shows(&h, &asked));
    assert!(bench.there.join("src/cart.py").exists());

    menu(&mut h, "▾ src", EN.ss_delete_menu);
    click(&mut h, EN.ss_delete);
    let gone = told(EN.ss_deleted, &["src", "workshop"]);
    until(&mut h, "that it went", |h| shows(h, &gone));
    assert!(!bench.there.join("src").exists() && !copy.join("src").exists());
    let open: Vec<_> = h.state().documents().iter().map(|d| d.title()).collect();
    assert_eq!(open, ["notes.md"]);
    until(&mut h, "its row to go", |h| !shows(h, "tax.py"));

    // Somebody works on this one there: it stays.
    menu(&mut h, "notes.md", EN.ss_delete_menu);
    bench.put("notes.md", "# Somebody was here\n");
    click(&mut h, EN.ss_delete);
    let why = told(EN.ss_n_changed, &["notes.md", "workshop"]);
    until(&mut h, "why it stays", |h| shows(h, &why));
    assert!(bench.there.join("notes.md").exists());
}

fn what_is_saved_by_itself_goes_there_too(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.opened();
    h.state_mut().change_settings(|s| {
        s.files.auto_save = AutoSave::AfterDelay;
        s.files.auto_save_delay_ms = 100;
    });
    // One that was only there.
    bench.open_file(&mut h, "src/cart.py");
    typed(&mut h, "# Mine: ");
    until(&mut h, "it there", |_| {
        bench.text("src/cart.py").starts_with("# Mine: ")
    });
}

fn what_changes_there_is_seen_here(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.opened();
    let copy = bench.copy();
    bench.open_file(&mut h, "src/cart.py");
    bench.open_file(&mut h, "notes.md");
    bench.put("notes.md", "# Somebody was here\n");
    bench.put("src/tax.py", "RATE = 20\n");
    std::fs::remove_file(bench.there.join("src/cart.py")).unwrap();
    until(&mut h, "the new file", |h| shows(h, "tax.py"));
    until(&mut h, "the new text", |h| {
        let notes = h
            .state()
            .documents()
            .iter()
            .find(|d| d.title() == "notes.md");
        notes.is_some_and(|d| d.buffer.text() == "# Somebody was here\n")
    });
    until(&mut h, "the file that went", |_| {
        !copy.join("src/cart.py").exists()
    });

    // What the person typed is not lost for it.
    typed(&mut h, "Mine. ");
    bench.put("notes.md", "# And again, there\n");
    let on_disk = || std::fs::read_to_string(copy.join("notes.md")).unwrap();
    until(&mut h, "it on the disk", |_| {
        on_disk() == "# And again, there\n"
    });
    settle(&mut h, 300);
    let notes = |h: &Window| {
        let notes = h
            .state()
            .documents()
            .iter()
            .find(|d| d.title() == "notes.md");
        notes.unwrap().buffer.text()
    };
    assert_eq!(notes(&h), "Mine. # Somebody was here\n");
}

/// While nobody looked: after a cut, then in another project.
fn what_went_there_meanwhile_goes_from_here(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.opened();
    let copy = bench.copy();
    let (notes, cart) = (copy.join("notes.md"), copy.join("src/cart.py"));
    bench.open_file(&mut h, "notes.md");
    bench.open_file(&mut h, "src/cart.py");
    bench.relay.cut();
    until(&mut h, "that it fell", |h| shows(h, EN.ss_s_lost));
    std::fs::remove_file(bench.there.join("notes.md")).unwrap();
    bench.relay.back();
    until(&mut h, "that it went", |_| !notes.exists());
    assert!(cart.exists());

    let elsewhere = bench.dir.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    h.state_mut().open_folder(elsewhere);
    until(&mut h, "the other project", |h| !shows(h, "SSH: workshop"));
    std::fs::remove_file(bench.there.join("src/cart.py")).unwrap();
    bench.put("src/tax.py", "RATE = 20\n");
    bench.ask(&mut h, "workshop");
    until(&mut h, "that it went", |_| !cart.exists());
}

fn a_copy_is_forgotten_and_nothing_else(server: &Path) {
    let bench = Bench::new(server);
    let mut h = bench.opened();
    let copy = bench.copy();
    bench.open_file(&mut h, "notes.md");
    let address = bench.address("workshop");
    let ask = told(EN.ss_forget_ask, &[&address]);
    h.state_mut().run(CommandId::OpenSshFolder);
    settle(&mut h, 50);
    click(&mut h, &ask);
    click(&mut h, EN.ss_forget_yes);
    until(&mut h, "that it is open", |h| shows(h, EN.ss_forget_open));
    click(&mut h, EN.cancel);
    h.key_press(Key::Escape);
    settle(&mut h, 50);

    // With something that is not there.
    bench.relay.cut();
    until(&mut h, "that it fell", |h| shows(h, EN.ss_s_lost));
    typed(&mut h, "Mine. ");
    save(&mut h);
    until(&mut h, "the bar", |h| shows(h, EN.ss_left_one));
    let other = bench.dir.join("other");
    std::fs::create_dir(&other).unwrap();
    h.state_mut().open_folder(other);
    settle(&mut h, 100);
    h.state_mut().run(CommandId::OpenSshFolder);
    settle(&mut h, 50);
    click(&mut h, &ask);
    let lost = told(EN.ss_forget_waits_one, &["workshop"]);
    assert!(shows(&h, &lost), "{:?}", texts(&h));
    h.key_press(Key::Enter);
    settle(&mut h, 300);
    assert!(copy.join("notes.md").exists());
    click(&mut h, &ask);
    click(&mut h, EN.ss_forget_anyway);
    let gone = told(EN.ss_forgotten, &[&address]);
    until(&mut h, "that it went", |h| shows(h, &gone));
    // Nor are its tabs left, that would make a file nowhere.
    assert!(h.state().documents().iter().all(|d| d.path.is_none()));
    assert!(!copy.exists());
    assert!(!shows(&h, &ask));
    assert_eq!(bench.text("notes.md"), "# Notes\n");
    drop(h);
    let state = std::fs::read_to_string(&bench.paths().state).unwrap();
    assert!(!state.contains(&*copy.to_string_lossy()), "{state}");
}

/// Searches this in the project, as the person types it.
fn search(h: &mut Window, text: &str) {
    h.state_mut().run(CommandId::FindInProject);
    settle(h, 100);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    typed(h, text);
    settle(h, 200);
}

fn searched(h: &mut Window) {
    let done = told(EN.ss_searched, &["workshop"]);
    until(h, "the search there", |h| shows(h, &done));
    until(h, "the search here", |h| !shows(h, EN.search_running));
}

fn a_text_is_found_there_once_the_person_says_yes(server: &Path) {
    let b = Bench::new(server);
    b.put("src/it's $(touch oops).py", "TOTAL = 1\n");
    b.put("src/other.py", "nothing\n");
    std::fs::create_dir_all(b.there.join("target")).unwrap();
    b.put("target/built.py", "TOTAL\n");
    let mut h = b.opened();
    b.open_file(&mut h, "notes.md");
    search(&mut h, "total");
    until(&mut h, "the search here", |h| shows(h, EN.no_matches));

    // Nothing runs there before the yes, and a no asks again later.
    click(&mut h, &told(EN.ss_search_there, &["workshop"]));
    let question = told(EN.ss_run_ask, &["workshop"]);
    assert!(shows(&h, &question));
    let place = b.there.display().to_string();
    assert!(shows(&h, &told(EN.ss_run_what, &[&place])));
    settle(&mut h, 500);
    assert!(!b.copy().join("src/cart.py").exists());
    click(&mut h, EN.cancel);
    assert!(!shows(&h, &question));
    assert!(h.state().remembered().commands_there.is_empty());
    click(&mut h, &told(EN.ss_search_there, &["workshop"]));
    click(&mut h, EN.ss_allow);
    searched(&mut h);
    assert!(shows(&h, &told(EN.search_results, &["2", "2"])));
    let copy = b.copy();
    assert!(copy.join("src/cart.py").exists());
    assert!(copy.join("src/it's $(touch oops).py").exists());
    // Only what may hold it came, and nothing of a name ran.
    assert!(!copy.join("src/other.py").exists());
    assert!(!copy.join("target/built.py").exists());
    assert!(!b.there.join("oops").exists() && !b.there.join("src/oops").exists());
    let there = h.state().remembered().commands_there.clone();
    assert_eq!(there.len(), 1, "{there:?}");
    assert!(there.iter().all(|t| t.ends_with(&place)), "{there:?}");

    // What changed there since is found as it is there, what is new too.
    b.put("src/cart.py", "nothing any more, and longer\n");
    std::fs::create_dir_all(b.there.join("lib/deep")).unwrap();
    b.put("lib/deep/new.py", "a = 'delivery'\n");
    b.put("src/cart.py", "delivery = 1, and longer\n");
    search(&mut h, "Delivery");
    click(&mut h, &told(EN.ss_search_there, &["workshop"]));
    until(&mut h, "both files", |h| {
        shows(h, &told(EN.search_results, &["2", "2"]))
    });
    assert!(copy.join("lib/deep/new.py").exists());

    // Enter asks for it too; a pattern as well.
    b.put("src/other.py", "amount_12 = 0\n");
    search(&mut h, r"amount_\d+");
    click(&mut h, EN.use_regex);
    search(&mut h, r"amount_\d+");
    h.key_press(Key::Enter);
    h.step();
    searched(&mut h);
    until(&mut h, "the pattern", |h| shows(h, EN.search_results_one));
}

/// What changes there makes the search here start again: its button does not
/// go away under the hand of the person.
fn the_search_there_stays_offered_while_files_change(server: &Path) {
    let b = Bench::new(server);
    let mut h = b.opened();
    b.open_file(&mut h, "notes.md");
    search(&mut h, "total");
    let offer = told(EN.ss_search_there, &["workshop"]);
    until(&mut h, "the offer", |h| shows(h, &offer));
    for name in ["one.py", "two.py", "three.py"] {
        let before = unread_there(&h);
        b.put(name, "nothing\n");
        until(&mut h, "the new file", |h| {
            assert!(shows(h, &offer), "it went away");
            unread_there(h) != before
        });
    }
}

/// The person changes their mind while the connection of the first search is
/// being made: the second one is not lost with it.
fn another_search_while_the_first_connects_is_done(server: &Path) {
    let b = Bench::new(server);
    let mut h = b.opened();
    search(&mut h, "total");
    click(&mut h, &told(EN.ss_search_there, &["workshop"]));
    let allow = h.query_all(by().label_contains(EN.ss_allow)).last();
    allow.expect("the question").click();
    h.step();
    h.step();
    // At once: it still connects.
    h.state_mut().run(CommandId::FindInProject);
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    typed(&mut h, "delivery");
    h.key_press(Key::Enter);
    h.step();
    searched(&mut h);
}

/// The line about the files that are only there.
fn unread_there(h: &Window) -> Option<String> {
    let mut all = texts(h).into_iter();
    all.find(|text| text.contains("not on this computer"))
}

fn the_commands_ask_for_nothing_twice_and_can_be_forbidden(server: &Path) {
    let b = Bench::new(server);
    let mut h = b.window();
    b.ask(&mut h, "locked");
    until(&mut h, "the phrase", |h| shows(h, EN.ss_answer));
    typed(&mut h, PHRASE);
    h.key_press(Key::Enter);
    until(&mut h, "the folder", |h| shows(h, "notes.md"));
    search(&mut h, "total");
    h.key_press(Key::Enter);
    h.step();
    settle(&mut h, 100);
    click(&mut h, EN.ss_allow);
    let done = told(EN.ss_searched, &["locked"]);
    until(&mut h, "the search there", |h| {
        assert!(!shows(h, EN.ss_answer), "the phrase was asked again");
        shows(h, &done)
    });
    until(&mut h, "what it found", |h| shows(h, EN.search_results_one));

    // Taken back: the next search asks again.
    h.state_mut().run(CommandId::ShowSshFolder);
    settle(&mut h, 100);
    assert!(shows(&h, &told(EN.ss_may_run, &["locked"])));
    click(&mut h, EN.ss_forbid);
    assert!(h.state().remembered().commands_there.is_empty());
    assert!(!shows(&h, &told(EN.ss_may_run, &["locked"])));
    h.key_press(Key::Escape);
    settle(&mut h, 100);
    b.put("src/more.py", "more\n");
    settle(&mut h, 3000);
    search(&mut h, "more");
    click(&mut h, &told(EN.ss_search_there, &["locked"]));
    assert!(shows(&h, &told(EN.ss_run_ask, &["locked"])));
}

/// Types a line in the terminal, that has the keyboard, and runs it.
fn line(h: &mut Window, text: &str) {
    typed(h, text);
    h.key_press(Key::Enter);
    h.step();
}

/// Waits for what a command writes in this file, whole once it ends a line.
fn written(h: &mut Window, file: &Path) -> String {
    let read = || std::fs::read_to_string(file).unwrap_or_default();
    until(h, "what the command writes", |_| read().ends_with("end\n"));
    read()
}

/// The computer and the folder of a shell, in a file of it.
const WHERE: &str =
    "echo \"over ssh: ${SSH_CONNECTION:+yes}\" > where; pwd >> where; echo end >> where";

fn a_terminal_opens_there_once_the_person_says_yes(server: &Path) {
    let b = Bench::new(server);
    b.put("line.txt", &format!("{WHERE}\n"));
    let mut h = b.window();
    b.ask(&mut h, "locked");
    until(&mut h, "the phrase", |h| shows(h, EN.ss_answer));
    typed(&mut h, PHRASE);
    h.key_press(Key::Enter);
    until(&mut h, "the folder", |h| shows(h, "notes.md"));

    // Asked first, and nothing starts.
    let asks = told(EN.ss_run_ask, &["locked"]);
    let connects = told(EN.ss_connecting, &["locked"]);
    h.state_mut().run(CommandId::NewTerminal);
    settle(&mut h, 300);
    let place = b.there.display().to_string();
    assert!(shows(&h, &asks) && shows(&h, &told(EN.ss_term_what, &[&place])));
    click(&mut h, EN.cancel);
    assert!(!shows(&h, &asks) && shows(&h, EN.term_none));

    // A line sent before the yes is written, and the person runs it.
    b.open_file(&mut h, "line.txt");
    h.state_mut().run(CommandId::RunSelectionInTerminal);
    settle(&mut h, 200);
    click(&mut h, EN.ss_allow);
    until(&mut h, "the shell there", |h| {
        assert!(!shows(h, EN.ss_answer), "the phrase was asked again");
        !shows(h, &asks) && !shows(h, &connects)
    });
    settle(&mut h, 1500);
    let there = b.there.join("where");
    assert!(!there.exists(), "it ran by itself");
    h.key_press(Key::Enter);
    h.step();
    let expected = format!("over ssh: yes\n{place}\nend\n");
    assert_eq!(written(&mut h, &there), expected);

    // After it, one sent from a file runs.
    std::fs::remove_file(&there).unwrap();
    h.state_mut().run(CommandId::RunSelectionInTerminal);
    assert_eq!(written(&mut h, &there), expected);

    // The other half of a split is there too.
    std::fs::remove_file(&there).unwrap();
    h.state_mut().run(CommandId::SplitTerminal);
    settle(&mut h, 100);
    until(&mut h, "the second shell", |h| !shows(h, &connects));
    line(&mut h, WHERE);
    assert_eq!(written(&mut h, &there), expected);

    // Taken back: they close, and the next one asks.
    h.state_mut().run(CommandId::ShowSshFolder);
    settle(&mut h, 100);
    click(&mut h, EN.ss_forbid);
    h.key_press(Key::Escape);
    settle(&mut h, 100);
    assert!(shows(&h, EN.term_none));
    h.state_mut().run(CommandId::NewTerminal);
    settle(&mut h, 200);
    assert!(shows(&h, &asks));
}

fn a_terminal_says_when_its_connection_ends(server: &Path) {
    let b = Bench::new(server);
    let mut h = b.opened();
    h.state_mut().run(CommandId::NewTerminal);
    settle(&mut h, 200);
    click(&mut h, EN.ss_allow);
    let connects = told(EN.ss_connecting, &["workshop"]);
    until(&mut h, "the shell there", |h| !shows(h, &connects));
    line(&mut h, WHERE);
    written(&mut h, &b.there.join("where"));
    b.relay.cut();
    let lost = told(EN.ss_term_lost, &["workshop"]);
    until(&mut h, "that it ended", |h| shows(h, &lost));
    // Another one, once the computer is back.
    b.relay.back();
    std::fs::remove_file(b.there.join("where")).unwrap();
    h.key_press(Key::Enter);
    h.step();
    until(&mut h, "the new shell", |h| {
        !shows(h, &lost) && !shows(h, &connects)
    });
    line(&mut h, WHERE);
    assert!(written(&mut h, &b.there.join("where")).starts_with("over ssh: yes"));
}

fn a_line_never_goes_to_the_other_project(server: &Path) {
    let b = Bench::new(server);
    let mut h = b.opened();
    h.state_mut().run(CommandId::NewTerminal);
    settle(&mut h, 200);
    click(&mut h, EN.ss_allow);
    let connects = told(EN.ss_connecting, &["workshop"]);
    until(&mut h, "the shell there", |h| !shows(h, &connects));

    // A project of this computer: its lines run here, whatever the terminal
    // that is shown.
    let here = b.dir.join("here");
    std::fs::create_dir(&here).unwrap();
    std::fs::write(here.join("line.txt"), format!("{WHERE}\n")).unwrap();
    h.state_mut().open_folder(here.clone());
    h.state_mut().trust_folder();
    settle(&mut h, 100);
    h.state_mut().open_path(here.join("line.txt"));
    settle(&mut h, 100);
    h.state_mut().run(CommandId::RunSelectionInTerminal);
    let expected = format!("over ssh: \n{}\nend\n", here.display());
    assert_eq!(written(&mut h, &here.join("where")), expected);
    assert!(!b.there.join("where").exists());

    // The one there goes on; once it ends, it does not start again without
    // its folder.
    h.state_mut().run(CommandId::KillTerminal);
    settle(&mut h, 100);
    line(&mut h, &format!("{WHERE}; exit"));
    assert!(written(&mut h, &b.there.join("where")).starts_with("over ssh: yes"));
    until(&mut h, "its end", |h| shows(h, EN.term_restart_hint));
    h.key_press(Key::Enter);
    until(&mut h, "why not", |h| shows(h, EN.ss_term_closed));
}

/// Runs git there, as the person would in a terminal of theirs.
fn git(b: &Bench, words: &[&str]) -> String {
    let mut c = std::process::Command::new("git");
    vyron_core::process::no_window(&mut c);
    let out = c.current_dir(&b.there).args(words).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{words:?}: {said}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// A repository there, with a commit.
fn repository(b: &Bench) {
    git(b, &["init", "-q", "-b", "main"]);
    for (name, value) in [
        ("user.name", "Nora Petit"),
        ("user.email", "nora@example.com"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(b, &["config", name, value]);
    }
    git(b, &["add", "-A"]);
    git(b, &["commit", "-q", "-m", "The shop"]);
}

/// A window with the folder open and Git allowed, in its view.
fn with_git(b: &Bench) -> Window {
    let mut h = b.opened();
    h.state_mut().run(CommandId::ShowGit);
    settle(&mut h, 200);
    click(&mut h, EN.ss_allow);
    until(&mut h, "the state of the repository", |h| {
        shows(h, EN.git_amend)
    });
    h
}

/// Types the message of the next commit, in the view at the left.
fn message(h: &mut Window, text: &str) {
    for field in h.query_all(by().role(Role::MultilineTextInput)) {
        if field.rect().left() < 200.0 {
            field.focus();
        }
    }
    h.step();
    typed(h, text);
}

fn git_there_is_asked_about_then_does_what_is_asked(server: &Path) {
    let b = Bench::new(server);
    repository(&b);
    b.put("src/cart.py", "TOTAL = 1\n");
    b.put("it's new.txt", "new\n");
    let mut h = b.opened();
    // Nothing is asked of Git before the yes, and it is said why.
    h.state_mut().run(CommandId::ShowGit);
    settle(&mut h, 300);
    let place = b.there.display().to_string();
    assert!(shows(&h, &told(EN.ss_run_ask, &["workshop"])));
    assert!(shows(&h, &told(EN.ss_git_what, &[&place])));
    assert!(!shows(&h, EN.git_not_repo) && !shows(&h, EN.git_amend));
    click(&mut h, EN.ss_allow);
    until(&mut h, "what changed", |h| shows(h, "it's new.txt"));
    assert!(shows(&h, "cart.py") && shows(&h, "main"));
    // It is there that Git runs: the copy has no repository.
    assert!(!b.copy().join(".git").exists());

    h.state_mut().run(CommandId::GitStageAll);
    until(&mut h, "what is staged", |h| {
        shows(h, &format!("{}  2", EN.git_staged.to_uppercase()))
    });
    message(&mut h, "It's « the cart »");
    h.state_mut().run(CommandId::GitCommit);
    until(&mut h, "the commit", |h| shows(h, EN.git_clean));
    assert_eq!(
        git(&b, &["log", "-1", "--format=%s %an"]),
        "It's « the cart » Nora Petit"
    );
    assert_eq!(git(&b, &["status", "--porcelain"]), "");

    // What is added on this computer is only read there.
    b.open_file(&mut h, "notes.md");
    typed(&mut h, "Mine. ");
    save(&mut h);
    until(&mut h, "the change of the person", |h| {
        shows(h, &format!("{}  1", EN.git_changes.to_uppercase()))
    });

    // Taken back: its view asks again, and nothing answers.
    h.state_mut().run(CommandId::ShowSshFolder);
    settle(&mut h, 100);
    click(&mut h, EN.ss_forbid);
    h.key_press(Key::Escape);
    settle(&mut h, 200);
    assert!(shows(&h, &told(EN.ss_run_ask, &["workshop"])));
    assert!(!shows(&h, "main"));
    h.state_mut().run(CommandId::GitCommit);
    settle(&mut h, 500);
    assert_eq!(git(&b, &["log", "-1", "--format=%s"]), "It's « the cart »");
}

/// Chooses a branch: what is typed goes in the list before it came.
fn switch(h: &mut Window, branch: &str) {
    pick(h, CommandId::GitSwitchBranch, branch);
}

fn pick(h: &mut Window, command: CommandId, branch: &str) {
    h.state_mut().run(command);
    h.step();
    typed(h, branch);
    until(h, "the branches", |h| !shows(h, EN.git_reading));
    settle(h, 100);
    h.key_press(Key::Enter);
    h.step();
}

fn git_there_changes_the_files_and_they_come_again(server: &Path) {
    let b = Bench::new(server);
    repository(&b);
    git(&b, &["switch", "-q", "-c", "price"]);
    b.put("src/cart.py", "TOTAL = 42\n");
    b.put("src/price.py", "PRICE = 42\n");
    git(&b, &["add", "-A"]);
    git(&b, &["commit", "-q", "-m", "The price"]);
    git(&b, &["switch", "-q", "main"]);
    let mut h = with_git(&b);
    b.open_file(&mut h, "src/cart.py");
    let text = |h: &Window| h.state().documents()[0].buffer.text();
    assert_eq!(text(&h), "TOTAL = 0\n");
    switch(&mut h, "price");
    until(&mut h, "the file of the other branch", |h| {
        text(h) == "TOTAL = 42\n"
    });
    assert_eq!(git(&b, &["branch", "--show-current"]), "price");
    assert!(!h.state().documents()[0].is_dirty());
    let here = std::fs::read_to_string(b.copy().join("src/cart.py")).unwrap();
    assert_eq!(here, "TOTAL = 42\n");
    // The new file is known, and opens.
    let price = b.copy().join("src/price.py");
    let start = Instant::now();
    while !h.state().documents().iter().any(|d| d.is_file(&price)) {
        assert!(start.elapsed() < Duration::from_secs(30), "the new file");
        h.state_mut().open_path(price.clone());
        settle(&mut h, 200);
    }
    // Back: it is not there any more, nor here.
    switch(&mut h, "main");
    until(&mut h, "the file that is only on the other branch", |_| {
        !price.exists()
    });
    until(&mut h, "the file of before", |h| text(h) == "TOTAL = 0\n");
}

fn a_branch_is_merged_and_deleted_there(server: &Path) {
    let b = Bench::new(server);
    repository(&b);
    git(&b, &["switch", "-q", "-c", "price"]);
    b.put("src/cart.py", "TOTAL = 42\n");
    git(&b, &["commit", "-q", "-a", "-m", "The price"]);
    git(&b, &["switch", "-q", "main"]);
    let mut h = with_git(&b);
    b.open_file(&mut h, "src/cart.py");
    let text = |h: &Window| h.state().documents()[0].buffer.text();
    assert_eq!(text(&h), "TOTAL = 0\n");
    pick(&mut h, CommandId::GitMergeBranch, "price");
    until(&mut h, "what the branch brought", |h| {
        text(h) == "TOTAL = 42\n"
    });
    assert_eq!(git(&b, &["log", "-1", "--format=%s"]), "The price");
    pick(&mut h, CommandId::GitDeleteBranch, "price");
    until(&mut h, "the question", |h| shows(h, EN.br_delete_safe));
    click(&mut h, EN.br_delete_yes);
    until(&mut h, "one branch left", |_| {
        git(&b, &["branch", "--format=%(refname:short)"]) == "main"
    });
}

fn git_there_waits_for_what_was_saved(server: &Path) {
    let b = Bench::new(server);
    repository(&b);
    let mut h = with_git(&b);
    b.open_file(&mut h, "src/cart.py");
    typed(&mut h, "PRICE = 3\u{20}#");
    // Saved, and committed at once: what goes in it is what the person sees.
    save(&mut h);
    message(&mut h, "The price");
    h.state_mut().run(CommandId::GitRefresh);
    until(&mut h, "the change", |h| {
        shows(h, &format!("{}  1", EN.git_changes.to_uppercase()))
    });
    typed(&mut h, "!");
    b.open_file(&mut h, "src/cart.py");
    typed(&mut h, "NOW ");
    save(&mut h);
    h.state_mut().run(CommandId::GitCommit);
    until(&mut h, "the commit", |_| {
        git(&b, &["log", "-1", "--format=%s"]).starts_with("The price")
    });
    let seen = h.state().documents()[0].buffer.text();
    assert!(seen.contains("NOW"));
    assert_eq!(git(&b, &["show", "HEAD:src/cart.py"]), seen.trim());

    // One that is not there, because the one there changed too, stops it.
    b.relay.cut();
    typed(&mut h, "MINE ");
    save(&mut h);
    let lost = told(EN.ss_offline, &["workshop"]);
    until(&mut h, "the connection that fell", |h| shows(h, &lost));
    h.state_mut().run(CommandId::GitStageAll);
    settle(&mut h, 200);
    b.put("src/cart.py", "THEIRS\n");
    b.relay.back();
    until(&mut h, "the state again", |h| shows(h, EN.git_amend));
    until(&mut h, "the file that waits for the person", |h| {
        shows(h, EN.ss_mine)
    });
    h.key_press(Key::Escape);
    settle(&mut h, 200);
    h.state_mut().run(CommandId::GitStageAll);
    let stuck = told(EN.ss_git_stuck, &["src/cart.py", "workshop"]);
    until(&mut h, "why it is not staged", |h| shows(h, &stuck));
    assert_eq!(git(&b, &["diff", "--cached", "--name-only"]), "");
}

fn the_history_and_the_differences_are_read_there(server: &Path) {
    let b = Bench::new(server);
    repository(&b);
    b.put("src/cart.py", "TOTAL = 1\n");
    git(&b, &["commit", "-q", "-a", "-m", "One more"]);
    b.put("src/cart.py", "TOTAL = 2\n");
    let mut h = with_git(&b);
    until(&mut h, "what changed", |h| shows(h, "cart.py"));
    // Its differences bring the file, that is only there.
    let file = b.copy().join("src/cart.py");
    assert!(!file.exists());
    click_on(&mut h, "cart.py");
    until(&mut h, "the lines that changed", |h| shows(h, EN.diff_help));
    assert!(file.exists() && shows(&h, "+1") && shows(&h, "−1"));
    h.key_press(Key::Escape);
    settle(&mut h, 100);

    h.state_mut().run(CommandId::ShowGitHistory);
    until(&mut h, "the commits", |h| {
        h.state().git.history.commits.len() == 2
    });
    settle(&mut h, 100);
    click_on(&mut h, "One more");
    until(&mut h, "the commit chosen", |h| {
        let detail = h.state().git.history.detail.as_ref();
        detail.is_some_and(|d| d.message.trim() == "One more" && d.files.len() == 1)
    });
    click_on(&mut h, "src/cart.py");
    until(&mut h, "its change", |h| {
        let detail = h.state().git.history.detail.as_ref();
        let diff = detail.and_then(|d| d.diff.as_ref());
        diff.is_some_and(|d| d.old[0] == "TOTAL = 0" && d.new[0] == "TOTAL = 1")
    });
}

fn what_is_put_aside_there_comes_back(server: &Path) {
    let b = Bench::new(server);
    repository(&b);
    b.put("src/cart.py", "TOTAL = 5\n");
    b.put("new.txt", "new\n");
    let mut h = with_git(&b);
    b.open_file(&mut h, "src/cart.py");
    let text = |h: &Window| h.state().documents()[0].buffer.text();
    assert_eq!(text(&h), "TOTAL = 5\n");
    h.state_mut().run(CommandId::GitStash);
    settle(&mut h, 100);
    typed(&mut h, "later");
    settle(&mut h, 100);
    h.key_press(Key::Enter);
    h.step();
    until(&mut h, "the file of the last commit", |h| {
        text(h) == "TOTAL = 0\n"
    });
    assert!(!b.there.join("new.txt").exists());

    // Changed here too since: it stays aside, and it is said.
    b.put("src/cart.py", "TOTAL = 6\n");
    h.state_mut().run(CommandId::GitStashes);
    // The palette shows in its second frame, and the panel of Git shows
    // « later » too: the list is not taken for there before it is drawn.
    settle(&mut h, 40);
    until(&mut h, "what is aside", |h| {
        shows(h, "later") && !shows(h, EN.git_reading)
    });
    settle(&mut h, 100);
    h.key_press(Key::Enter);
    let busy = told(EN.git_stash_busy, &["src/cart.py"]);
    until(&mut h, "why it stays aside", |h| shows(h, &busy));
    assert!(git(&b, &["stash", "list"]).contains("later"));

    git(&b, &["restore", "src/cart.py"]);
    h.state_mut().run(CommandId::GitStashes);
    settle(&mut h, 1000);
    until(&mut h, "what is aside", |h| !shows(h, EN.git_reading));
    h.key_press(Key::Enter);
    until(&mut h, "what was put aside", |h| text(h) == "TOTAL = 5\n");
    assert_eq!(git(&b, &["stash", "list"]), "");
    assert!(b.there.join("new.txt").exists());
}

fn a_merge_that_stops_there_is_given_up(server: &Path) {
    let b = Bench::new(server);
    repository(&b);
    git(&b, &["switch", "-q", "-c", "price"]);
    b.put("src/cart.py", "TOTAL = 42\n");
    git(&b, &["commit", "-q", "-a", "-m", "The price"]);
    git(&b, &["switch", "-q", "main"]);
    b.put("src/cart.py", "TOTAL = 7\n");
    git(&b, &["commit", "-q", "-a", "-m", "Seven"]);
    let mut c = std::process::Command::new("git");
    vyron_core::process::no_window(&mut c);
    let out = c.current_dir(&b.there).args(["merge", "-q", "price"]);
    assert!(!out.output().unwrap().status.success());

    let mut h = with_git(&b);
    until(&mut h, "the ways out", |h| shows(h, EN.op_abort));
    click(&mut h, EN.op_abort);
    settle(&mut h, 100);
    if shows(&h, EN.op_abort_confirm) {
        click(&mut h, EN.op_abort_confirm);
    }
    until(&mut h, "the end of the merge", |h| shows(h, EN.git_clean));
    let now = std::fs::read_to_string(b.there.join("src/cart.py")).unwrap();
    assert_eq!(now, "TOTAL = 7\n");
    assert_eq!(git(&b, &["log", "-1", "--format=%s"]), "Seven");
}

fn git_there_comes_back_with_the_connection(server: &Path) {
    let b = Bench::new(server);
    repository(&b);
    let mut h = with_git(&b);
    b.relay.cut();
    let lost = told(EN.ss_offline, &["workshop"]);
    until(&mut h, "the connection that fell", |h| shows(h, &lost));
    // Nothing is done later in the back of the person.
    b.put("late.txt", "late\n");
    h.state_mut().run(CommandId::GitStageAll);
    settle(&mut h, 300);
    b.relay.back();
    until(&mut h, "the repository again", |h| shows(h, "late.txt"));
    settle(&mut h, 500);
    assert_eq!(git(&b, &["diff", "--cached", "--name-only"]), "");
    h.state_mut().run(CommandId::GitStageAll);
    until(&mut h, "what is staged", |h| {
        shows(h, &format!("{}  1", EN.git_staged.to_uppercase()))
    });
}

/// Clicks on what bears this name, a button or not: the last one, over the
/// others.
#[track_caller]
fn click_on(h: &mut Window, name: &str) {
    settle(h, 100);
    let named = h.query_all(by().label_contains(name)).next_back();
    let Some(node) = named else {
        panic!("nothing named {name:?}\n{}", texts(h).join("\n"));
    };
    node.click();
    settle(h, 50);
}
