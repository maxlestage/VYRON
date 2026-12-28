//! The online projects, against a repository in a folder and a server on
//! this computer: opened, changed, saved and published as a person would,
//! and what is refused in them.

pub(super) use crate::common::drawn;
use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use host::{Folder, Host, Mood, Server, can_serve, told};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use vyron_core::CommandId;
use vyron_filesystem::history::Origin;
use vyron_git::online::{Access, Address, Copy, Look, Secret, Sides};
use vyron_settings::{MemoryVault, Paths, Vault};
use vyron_ui::{Options, Workbench};

#[path = "../../../vyron-git/tests/online/host.rs"]
#[allow(dead_code)]
pub(super) mod host;

pub(super) type Window = Harness<'static, Workbench>;

/// A host, and where VYRON keeps its things.
pub(super) struct Bench {
    pub(super) host: Host,
    pub(super) place: Folder,
    pub(super) vault: Arc<MemoryVault>,
    /// The keychain in its place, when a test looks at what is done to it.
    pub(super) watched: Option<Arc<Watched>>,
}

/// A keychain that says what it was asked, and can refuse or wait.
#[derive(Default)]
pub(super) struct Watched {
    keys: Mutex<BTreeMap<String, String>>,
    asked: Mutex<Vec<&'static str>>,
    pub(super) refuses: AtomicBool,
    /// It waits before it writes, as for a person asked for a password.
    waits: Mutex<bool>,
    told: Condvar,
}

impl Watched {
    /// It waits until what this gives goes away: with the test, at the end.
    pub(super) fn hold(self: &Arc<Watched>) -> Waiting {
        *self.waits.lock().unwrap() = true;
        Waiting(self.clone())
    }

    /// How many times it was asked this.
    pub(super) fn times(&self, what: &str) -> usize {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|a| **a == what).count()
    }

    /// What it was asked to write, in order.
    pub(super) fn orders(&self) -> Vec<&'static str> {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|a| **a != "read").copied().collect()
    }

    pub(super) fn holds(&self) -> Vec<String> {
        self.keys.lock().unwrap().values().cloned().collect()
    }
}

pub(super) struct Waiting(Arc<Watched>);

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Ok(mut waits) = self.0.waits.lock() {
            *waits = false;
        }
        self.0.told.notify_all();
    }
}

impl Vault for Watched {
    fn available(&self) -> bool {
        true
    }

    fn get(&self, provider: &str) -> Result<Option<String>, String> {
        self.asked.lock().unwrap().push("read");
        Ok(self.keys.lock().unwrap().get(provider).cloned())
    }

    fn set(&self, provider: &str, key: Option<&str>) -> Result<(), String> {
        let what = if key.is_some() { "keep" } else { "forget" };
        self.asked.lock().unwrap().push(what);
        let waits = self.waits.lock().unwrap();
        let limit = Duration::from_secs(20);
        drop(self.told.wait_timeout_while(waits, limit, |w| *w).unwrap());
        if self.refuses.load(Ordering::SeqCst) {
            return Err("no".into());
        }
        let mut keys = self.keys.lock().unwrap();
        match key {
            Some(key) => keys.insert(provider.to_owned(), key.to_owned()),
            None => keys.remove(provider),
        };
        Ok(())
    }
}

impl Bench {
    pub(super) fn new(name: &str) -> Bench {
        Bench {
            host: Host::new(name, &[("src/lib.rs", b"pub fn one() {}\n")]),
            place: Folder::new(name),
            vault: Arc::new(MemoryVault::default()),
            watched: None,
        }
    }

    /// With a keychain that is looked at.
    pub(super) fn watched(name: &str) -> (Bench, Arc<Watched>) {
        let vault = Arc::new(Watched::default());
        let mut bench = Bench::new(name);
        bench.watched = Some(vault.clone());
        (bench, vault)
    }

    pub(super) fn paths(&self) -> Paths {
        Paths::under(&self.place.0.join("config"), &self.place.0.join("data"))
    }

    /// A window of VYRON, as the app opens it.
    pub(super) fn window(&self) -> Window {
        self.answering(Vec::new())
    }

    /// The same, the folders picked in it being these.
    pub(super) fn answering(&self, folders: Vec<Option<PathBuf>>) -> Window {
        let vault: Arc<dyn Vault> = match &self.watched {
            Some(vault) => vault.clone(),
            None => self.vault.clone(),
        };
        let mut h = harness(
            Options {
                paths: Some(self.paths()),
                vault: Some(vault),
                trust_folders: true,
                ..Options::default()
            },
            folders,
        );
        settle(&mut h);
        h
    }

    /// A window with the project open on `main`.
    pub(super) fn opened(&self) -> Window {
        let mut h = self.window();
        let address = Address::for_tests(&self.host.bare());
        h.state_mut().open_online(address, "main", Access::Own);
        settle(&mut h);
        assert!(h.state().is_online(), "{:?}", h.state().message());
        self.known_to_git();
        h
    }

    /// Another window, later, with the same project.
    pub(super) fn again(&self) -> Window {
        let mut h = self.window();
        h.state_mut().open_folder(self.folder());
        settle(&mut h);
        assert!(h.state().is_online());
        h
    }

    /// The folder of the only copy.
    pub(super) fn folder(&self) -> PathBuf {
        let list = Copy::list(&self.paths().online);
        assert_eq!(list.len(), 1);
        list[0].folder.clone()
    }

    /// Whatever this computer says, Git knows Nora in the copy.
    pub(super) fn known_to_git(&self) {
        let folder = self.folder();
        let config = |key, value| told(&self.host.home.0, &folder, &["config", key, value]);
        config("user.name", "Nora Petit");
        config("user.email", "nora@example.com");
    }

    /// Writes in the open project, and saves it.
    pub(super) fn change(&self, h: &mut Window, text: &str) {
        let path = self.folder().join("src/lib.rs");
        h.state_mut().open_path(path);
        settle(h);
        let doc = h.state_mut().active_document_mut().unwrap();
        doc.buffer.insert(text);
        h.state_mut().run(CommandId::Save);
        settle(h);
    }
}

pub(super) fn click(h: &mut Window, label: &str) {
    press(h, label);
    settle(h);
}

/// Clicks, and waits for nothing: something is held.
pub(super) fn press(h: &mut Window, label: &str) {
    h.get(by().role(egui::Role::Button).label_contains(label))
        .click();
    h.run_steps(2);
}

pub(super) fn write(h: &mut Window, field: &str, text: &str) {
    enter(h, field, text);
    settle(h);
}

/// Writes, and waits for nothing.
pub(super) fn enter(h: &mut Window, field: &str, text: &str) {
    let find = |h: &Window| {
        h.query_all_by_label(field)
            .find(|n| {
                matches!(
                    n.accesskit_node().role(),
                    egui::accesskit::Role::TextInput
                        | egui::accesskit::Role::MultilineTextInput
                        | egui::accesskit::Role::PasswordInput
                )
            })
            .map(|n| {
                n.focus();
            })
            .is_some()
    };
    assert!(find(h), "no field {field}");
    h.run_steps(2);
    h.event(egui::Event::Text(text.to_owned()));
    h.run_steps(2);
}

/// Closes the window in front.
pub(super) fn close(h: &mut Window) {
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    settle(h);
}

pub(super) fn sees(h: &Window, text: &str) -> bool {
    h.query_all_by_label_contains(text).count() > 0
}

/// What the trash of Windows says of each thing in a folder it refused whole,
/// for a failed test to tell what stops it. Nothing on the other systems.
pub(super) fn why_not_trashed(folder: &Path) -> String {
    let mut said = String::new();
    if !cfg!(windows) || !folder.exists() {
        return said;
    }
    let aside = folder.with_extension("aside");
    let moved = std::fs::rename(folder, &aside);
    said.push_str(&format!("\nrenamed: {moved:?}"));
    let _ = std::fs::rename(&aside, folder);
    let mut left = vec![folder.to_path_buf()];
    while let Some(path) = left.pop() {
        let read_only = path
            .symlink_metadata()
            .map(|m| m.permissions().readonly())
            .unwrap_or_default();
        let Err(why) = vyron_filesystem::ops::to_trash(&path) else {
            said.push_str(&format!("\ntaken: {}", path.display()));
            continue;
        };
        said.push_str(&format!("\nrefused, read-only {read_only}: {why}"));
        // Enough to understand, and each refusal takes a second.
        if path.is_dir() && said.lines().count() < 60 {
            let inside = std::fs::read_dir(&path).into_iter().flatten().flatten();
            left.extend(inside.map(|e| e.path()));
        }
    }
    said
}

pub(super) fn message(h: &Window) -> String {
    h.state()
        .message()
        .map(|m| m.text.clone())
        .unwrap_or_default()
}

#[test]
fn a_project_is_opened_changed_and_published_without_a_clone() {
    let bench = Bench::new("whole");
    let mut h = bench.opened();
    assert!(message(&h).contains("app is open"), "{}", message(&h));
    let shown = h.state().title().to_owned();
    assert!(shown.contains("app · main"), "{shown}");
    assert!(!shown.contains("unpublished"), "{shown}");

    bench.change(&mut h, "// Nora\n");
    assert!(message(&h).contains("not published"), "{}", message(&h));
    settle(&mut h);
    let shown = h.state().title().to_owned();
    assert!(shown.contains("app · main · 1 unpublished file"), "{shown}");
    // Nothing left by itself.
    assert_eq!(
        bench.host.says(&["show", "main:src/lib.rs"]),
        "pub fn one() {}"
    );

    h.state_mut().run(CommandId::PublishOnline);
    h.run();
    settle(&mut h);
    // On the first branch of the project, a new branch is offered.
    write(&mut h, "What did you change?", "Say who wrote it");
    click(&mut h, "Check before publishing");
    assert!(sees(&h, "exactly what will be sent"));
    assert!(sees(&h, "Nora Petit"));
    assert!(!bench.host.has("say-who-wrote-it"));
    click(&mut h, "Publish 1 file to app, branch say-who-wrote-it");
    assert!(
        sees(&h, "Published on the branch say-who-wrote-it."),
        "{}",
        message(&h)
    );
    assert!(
        bench
            .host
            .says(&["show", "say-who-wrote-it:src/lib.rs"])
            .contains("// Nora")
    );
    assert_eq!(
        bench
            .host
            .says(&["log", "-1", "--format=%an <%ae> %s", "say-who-wrote-it"]),
        "Nora Petit <nora@example.com> Say who wrote it"
    );
    // The project goes on from there, with nothing left to publish.
    close(&mut h);
    settle(&mut h);
    let shown = h.state().title().to_owned();
    assert!(shown.contains("app · say-who-wrote-it"), "{shown}");
    assert!(!shown.contains("unpublished"), "{shown}");

    // The next one goes to the same branch.
    bench.change(&mut h, "// Again\n");
    h.state_mut().run(CommandId::GitPush);
    h.run();
    settle(&mut h);
    write(&mut h, "What did you change?", "Again");
    click(&mut h, "Check before publishing");
    click(&mut h, "Publish 1 file to app, branch say-who-wrote-it");
    assert!(sees(&h, "Published on the branch"));
    assert_eq!(
        bench
            .host
            .says(&["rev-list", "--count", "main..say-who-wrote-it"]),
        "2"
    );
}

/// The scores of the days before today, as the window shows them.
fn scores(h: &mut Window) -> Vec<u8> {
    h.state_mut().run(CommandId::ShowProjectHealth);
    h.run();
    settle(h);
    let today = vyron_understand::health_days::today();
    let days = &h.state().understand.health.trend.days;
    let days = days.iter().filter(|d| d.day < today).map(|d| d.score);
    let days = days.collect();
    h.state_mut().understand.health.open = false;
    h.run();
    days
}

/// The versions of the file open that were saved here, as Code Timeline shows
/// them.
fn saves(h: &mut Window) -> Vec<String> {
    h.state_mut().run(CommandId::ShowTimeline);
    h.run();
    settle(h);
    let timeline = &mut h.state_mut().understand.timeline;
    let saved = std::mem::take(&mut timeline.versions).into_iter();
    let saved = saved.filter(|v| v.source == vyron_ui::timeline::Source::Kept(Origin::Saved));
    let saved = saved.map(|v| v.text.to_string()).collect();
    timeline.path = None;
    h.run();
    saved
}

/// The health of an online project is that of its branch, wherever its copy
/// is; a new branch goes on from it.
#[test]
fn an_online_project_keeps_its_health_without_its_copy_and_on_a_new_branch() {
    use vyron_understand::health_days::{Day, Days, before, today};
    let bench = Bench::new("identity");
    let h = bench.opened();
    drop(h);
    let state = bench.paths().state;
    let register = std::fs::read_to_string(state.with_file_name("projects.json")).unwrap();
    let register: serde_json::Value = serde_json::from_str(&register).unwrap();
    assert_eq!(register["projects"][0]["online"], true, "{register}");
    let id = register["projects"][0]["id"].as_str().unwrap();
    let kept = state.with_file_name("health");
    let days = Days {
        file: kept.join(format!("{id}.jsonl")),
    };
    let day = Day {
        day: before(today(), 20),
        score: 62,
        steps: Vec::new(),
        spots: Vec::new(),
        worse: Vec::new(),
    };
    days.keep(&day).unwrap();

    // The copy is gone, and made again.
    std::fs::remove_dir_all(bench.paths().online).unwrap();
    let mut h = bench.opened();
    assert_eq!(scores(&mut h), [62]);

    bench.change(&mut h, "// Nora\n");
    let saved = saves(&mut h);
    assert_eq!(saved.len(), 1);
    publish(&mut h);
    write(&mut h, "What did you change?", "Say who wrote it");
    click(&mut h, "Check before publishing");
    click(&mut h, "Publish 1 file to app, branch say-who-wrote-it");
    close(&mut h);
    settle(&mut h);
    assert!(h.state().title().contains("app · say-who-wrote-it"));
    assert_eq!(scores(&mut h), [62]);
    assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 2);
    assert_eq!(saves(&mut h), saved, "its files are the same");
}

#[test]
fn nothing_shows_the_folder_vyron_keeps() {
    let bench = Bench::new("names");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    let inside = bench.paths().online.display().to_string();
    for command in [
        CommandId::ShowExplorer,
        CommandId::ShowGit,
        CommandId::OpenRecent,
    ] {
        h.state_mut().run(command);
        h.run();
        settle(&mut h);
        assert!(!sees(&h, &inside), "{command:?}");
        assert!(sees(&h, "app"), "{command:?}");
    }
    // Nor once it is closed: it is among the recent ones by its name.
    h.state_mut().run(CommandId::OpenRecent);
    h.state_mut().run(CommandId::CloseFolder);
    h.run();
    settle(&mut h);
    h.state_mut().run(CommandId::OpenRecent);
    h.run();
    assert!(sees(&h, "app · main"));
    assert!(!sees(&h, &inside));
}

#[test]
fn a_branch_that_moved_is_not_overwritten() {
    let bench = Bench::new("moved");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    // A colleague was faster.
    std::fs::write(bench.host.work().join("other.txt"), "theirs\n").unwrap();
    bench.host.commit("Theirs");
    bench.host.send("main");
    let theirs = bench.host.says(&["rev-parse", "main"]);

    h.state_mut().run(CommandId::PublishOnline);
    h.run();
    settle(&mut h);
    write(&mut h, "What did you change?", "Mine");
    h.get_by_label("On the branch main").click();
    h.run();
    click(&mut h, "Check before publishing");
    click(&mut h, "Publish 1 file to app, branch main");
    assert!(sees(&h, "Someone changed the branch main"));
    assert_eq!(bench.host.says(&["rev-parse", "main"]), theirs);
    // The message is still there, and a new branch is one click away.
    click(&mut h, "Publish on a new branch");
    click(&mut h, "Check before publishing");
    click(&mut h, "Publish 1 file to app, branch mine");
    assert!(sees(&h, "Published on the branch mine."));
    assert!(bench.host.has("mine"));
    assert_eq!(bench.host.says(&["rev-parse", "main"]), theirs);
}

#[test]
fn a_version_gone_online_is_told_in_plain_words() {
    let bench = Bench::new("restarted");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    // A colleague began the whole history again.
    bench.host.git(&["switch", "-q", "--orphan", "again"]);
    std::fs::write(bench.host.work().join("other.txt"), "theirs\n").unwrap();
    bench.host.commit("Another history");
    bench.host.rewrite("again:main");
    publish(&mut h);
    write(&mut h, "What did you change?", "Mine");
    click(&mut h, "Check before publishing");
    click(&mut h, "branch mine");
    assert!(sees(&h, "no longer has the version you started from"));
    assert!(!drawn(&h).contains("shallow"));
    assert!(!bench.host.has("mine"));
}

#[test]
fn a_name_taken_is_told_and_another_offered() {
    let bench = Bench::new("taken");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    bench.host.git(&["branch", "mine"]);
    bench.host.send("mine");
    let theirs = bench.host.says(&["rev-parse", "mine"]);
    h.state_mut().run(CommandId::PublishOnline);
    h.run();
    settle(&mut h);
    write(&mut h, "What did you change?", "Mine");
    click(&mut h, "Check before publishing");
    click(&mut h, "Publish 1 file to app, branch mine");
    assert!(sees(&h, "There is already a branch mine online."));
    click(&mut h, "Check before publishing");
    click(&mut h, "Publish 1 file to app, branch mine-2");
    assert!(sees(&h, "Published on the branch mine-2."));
    assert_eq!(bench.host.says(&["rev-parse", "mine"]), theirs);
}

#[test]
fn what_would_change_the_history_is_refused_with_what_to_do() {
    let bench = Bench::new("refused");
    let mut h = bench.opened();
    let branch = bench.host.says(&["rev-parse", "main"]);
    // Before the project is trusted, and after.
    for trusted in [false, true] {
        if trusted {
            h.state_mut().run(CommandId::TrustFolder);
            settle(&mut h);
        }
        for (command, says) in [
            (CommandId::GitSwitchBranch, "stays on its branch"),
            (CommandId::GitCreateBranch, "stays on its branch"),
            (CommandId::GitMergeBranch, "stays on its branch"),
            (CommandId::GitDeleteBranch, "stays on its branch"),
            (CommandId::ShowGitHistory, "needs the history"),
            (CommandId::ShowHotspots, "needs the history"),
            (CommandId::ShowKnowledgeMap, "needs the history"),
            (
                CommandId::ShowChangelogWriter,
                "does not bring its versions",
            ),
            (CommandId::ShowWorkspaces, "a single workspace"),
        ] {
            h.state_mut().run(command);
            h.run();
            assert!(message(&h).contains(says), "{command:?}: {}", message(&h));
            // And how to have it.
            if says == "needs the history" {
                settle(&mut h);
                assert!(sees(&h, "Get the whole history"), "{command:?}");
                close(&mut h);
            }
        }
    }
    // The Git view has none of them either, and commits by publishing.
    bench.change(&mut h, "// Nora\n");
    h.state_mut().run(CommandId::ShowGit);
    h.run();
    settle(&mut h);
    assert!(!sees(&h, "Amend"));
    assert!(sees(&h, "1 unpublished file"));
    h.state_mut().run(CommandId::GitCommit);
    h.run();
    settle(&mut h);
    assert!(sees(&h, "Where to publish?"));
    assert_eq!(bench.host.says(&["rev-parse", "main"]), branch);
}

#[test]
fn an_online_project_is_restricted_until_it_is_trusted_by_its_name() {
    let bench = Bench::new("trust");
    let h = bench.opened();
    let folder = std::fs::canonicalize(bench.folder()).unwrap();
    assert!(h.state().is_restricted());
    assert!(sees(&h, "This project comes from a server."));
    assert!(!vyron_git::trust::allowed(&folder));
    // The folder of all of them being trusted changes nothing.
    let all = bench.paths().online;
    drop(h);
    let mut state = vyron_settings::State::load(&bench.paths().state);
    state.trust(&std::fs::canonicalize(&all).unwrap());
    state.save(&bench.paths().state).unwrap();
    let mut h = bench.again();
    assert!(h.state().is_restricted());

    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    assert!(!h.state().is_restricted());
    assert!(vyron_git::trust::allowed(&folder));
    // It stays so, and another project of the same host is not.
    h.state_mut().run(CommandId::CloseFolder);
    settle(&mut h);
    assert!(!h.state().is_online());
    h.state_mut().open_folder(folder);
    settle(&mut h);
    assert!(h.state().is_online() && !h.state().is_restricted());
    let other = Host::new("other", &[]);
    let address = Address::for_tests(&other.bare());
    h.state_mut().open_online(address, "main", Access::Own);
    settle(&mut h);
    assert!(h.state().is_online() && h.state().is_restricted());
}

#[test]
fn the_folder_vyron_keeps_opens_the_project_in_it() {
    let bench = Bench::new("inside");
    let mut h = bench.opened();
    let folder = std::fs::canonicalize(bench.folder()).unwrap();
    h.state_mut().run(CommandId::CloseFolder);
    settle(&mut h);
    let kept = folder.parent().unwrap().to_path_buf();
    h.state_mut().open_folder(kept);
    settle(&mut h);
    assert!(h.state().is_online() && h.state().is_restricted());
    assert!(h.state().title().contains("app · main"));
}

#[test]
fn a_secret_and_a_private_file_are_told_before_they_leave() {
    let bench = Bench::new("secret");
    let mut h = bench.opened();
    // Built here: no file of VYRON holds something that looks like one.
    let secret = format!("gh{}_{}", "p", "Zq8Lw3Xv".repeat(5));
    let secret = &secret[..40];
    bench.change(&mut h, &format!("const KEY: &str = \"{secret}\";\n"));
    std::fs::write(bench.folder().join(".env"), "PLACE=here\n").unwrap();
    h.state_mut().run(CommandId::PublishOnline);
    h.run();
    settle(&mut h);
    // The private file is there, not ticked.
    assert!(sees(&h, "1 / 2"));
    assert!(sees(&h, ".env"));
    write(&mut h, "What did you change?", "A key");
    click(&mut h, "Check before publishing");
    assert!(sees(&h, "src/lib.rs, line 1: this looks like"));
    assert!(!sees(&h, secret), "the whole secret is on the screen");
    // The button waits for the person.
    let button = "Publish 1 file to app, branch a-key";
    click(&mut h, button);
    assert!(!bench.host.has("a-key"));
    h.get_by_label_contains("I have looked").click();
    h.run();
    click(&mut h, button);
    assert!(sees(&h, "Published on the branch a-key."));
    let there = bench.host.says(&["ls-tree", "-r", "--name-only", "a-key"]);
    assert!(
        there.contains("src/lib.rs") && !there.contains(".env"),
        "{there}"
    );
    // It is still here, and said so.
    assert!(sees(&h, "1 unpublished file"));
}

/// Everything VYRON wrote, but the copies of the projects.
pub(super) fn written(place: &Path, but: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut left = vec![place.to_path_buf()];
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path == but {
                continue;
            }
            if path.is_dir() {
                left.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                found.push((path, bytes));
            }
        }
    }
    found
}

pub(super) fn holds(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

#[test]
fn a_token_goes_to_the_keychain_and_nowhere_else() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("token");
    let token = format!("token-of-{}", "nora".repeat(4));
    let server = Server::new(&bench.host, "git", &token);
    let mut h = bench.window();
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    write(&mut h, "Address of the project", &server.url("app.git"));
    h.get_by_label("An access token").click();
    h.run();

    // A wrong one is not kept.
    write(&mut h, "Token", "wrong");
    click(&mut h, "See the branches");
    assert!(sees(&h, "did not accept this sign-in"));
    assert!(bench.vault.keys.lock().unwrap().is_empty());
    assert!(h.state().remembered().git_tokens.is_empty());

    h.get(by().role(egui::Role::PasswordInput)).focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    write(&mut h, "Token", &token);
    assert!(!sees(&h, &token), "the token is on the screen");
    click(&mut h, "See the branches");
    assert!(sees(&h, "branch main"), "{}", message(&h));
    let origin = format!("http://{}", server.address);
    {
        let kept = bench.vault.keys.lock().unwrap();
        assert_eq!(kept.get(&vyron_settings::git_id(&origin)), Some(&token));
        assert_eq!(kept.len(), 1);
    }
    click(&mut h, "Open app, branch main");
    assert!(h.state().is_online(), "{}", message(&h));
    bench.known_to_git();

    // Another day: it is read from the keychain to publish.
    drop(h);
    let mut h = bench.again();
    bench.change(&mut h, "// Nora\n");
    h.state_mut().run(CommandId::PublishOnline);
    h.run();
    settle(&mut h);
    write(&mut h, "What did you change?", "By token");
    click(&mut h, "Sign-in");
    assert!(sees(&h, "is in the keychain of this computer"));
    click(&mut h, "Check before publishing");
    click(&mut h, "branch by-token");
    assert!(sees(&h, "Published on the branch by-token."));

    // It is written nowhere, not even in the copy, nor encoded.
    use base64::Engine;
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("git:{token}"));
    let files = written(&bench.place.0, Path::new(""));
    assert!(files.iter().any(|(p, _)| *p == bench.paths().state));
    for (path, bytes) in files {
        assert!(!holds(&bytes, &token), "{}", path.display());
        assert!(!holds(&bytes, &basic), "{}", path.display());
    }

    // Forgotten, it is not in the keychain any more.
    close(&mut h);
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    write(&mut h, "Address of the project", &server.url("app.git"));
    click(&mut h, "Forget it");
    assert!(bench.vault.keys.lock().unwrap().is_empty());
    assert!(h.state().remembered().git_tokens.is_empty());
}

#[test]
fn a_project_is_cloned_in_a_folder_of_the_person() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("clone");
    let token = format!("token-of-{}", "nora".repeat(4));
    let server = Server::new(&bench.host, "git", &token);
    let mine = bench.place.0.join("mine");
    std::fs::create_dir_all(mine.join("app")).unwrap();
    let pick = Some(mine.clone());
    let mut h = bench.answering(vec![None, pick.clone(), pick.clone(), pick]);
    h.state_mut().run(CommandId::GitClone);
    h.run();
    assert!(sees(&h, "Clone a Git Project"));
    assert!(sees(&h, "A folder of your own"));
    write(&mut h, "Address of the project", &server.url("app.git"));
    h.get_by_label("An access token").click();
    h.run();
    write(&mut h, "Token", &token);
    click(&mut h, "See the branches");
    // No folder picked: nothing happens.
    click(&mut h, "Clone app, branch main…");
    assert!(sees(&h, "Clone app, branch main…"));
    // One of that name is there: it is told, and stays.
    click(&mut h, "Clone app, branch main…");
    assert!(sees(&h, "Nothing was changed."), "{}", message(&h));
    std::fs::remove_dir(mine.join("app")).unwrap();
    click(&mut h, "Clone app, branch main…");
    let said = message(&h);
    assert!(said.contains("app is cloned into"), "{said}");
    assert!(said.contains("the token given to VYRON is not written"));

    // An ordinary folder, that nobody trusted yet.
    assert!(!h.state().is_online());
    let recent = h.state().recent_folders()[0].clone();
    assert_eq!(recent, std::fs::canonicalize(mine.join("app")).unwrap());
    assert!(sees(&h, "Restricted mode"));
    assert!(Copy::list(&bench.paths().online).is_empty());
    for (path, bytes) in written(&mine, Path::new("")) {
        assert!(!holds(&bytes, &token), "{}", path.display());
    }

    // It is beside what opens a project online too.
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    write(&mut h, "Address of the project", &server.url("app.git"));
    click(&mut h, "See the branches");
    h.get(by().role(egui::Role::Button).label("Open app, branch main"));
    h.get(by().role(egui::Role::Button).label("Clone into a Folder…"));
}

#[test]
fn without_a_keychain_the_token_lasts_as_long_as_the_window() {
    if !can_serve() {
        return;
    }
    let mut bench = Bench::new("session");
    bench.vault = Arc::new(MemoryVault {
        missing: true,
        ..MemoryVault::default()
    });
    let token = format!("token-of-{}", "nora".repeat(4));
    let server = Server::new(&bench.host, "git", &token);
    let mut h = bench.window();
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    write(&mut h, "Address of the project", &server.url("app.git"));
    h.get_by_label("An access token").click();
    h.run();
    write(&mut h, "Token", &token);
    click(&mut h, "See the branches");
    assert!(message(&h).contains("no keychain"), "{}", message(&h));
    click(&mut h, "Open app, branch main");
    assert!(h.state().is_online());
    assert!(h.state().remembered().git_tokens.is_empty());
    let keys = std::fs::read(bench.paths().keys).unwrap_or_default();
    assert!(!holds(&keys, &token));
}

#[test]
fn a_publication_without_an_answer_is_settled_when_the_project_opens_again() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("unsure");
    let token = format!("token-of-{}", "nora".repeat(4));
    let server = Server::new(&bench.host, "git", &token);
    let mut h = bench.window();
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    write(&mut h, "Address of the project", &server.url("app.git"));
    h.get_by_label("An access token").click();
    h.run();
    write(&mut h, "Token", &token);
    click(&mut h, "See the branches");
    click(&mut h, "Open app, branch main");
    bench.known_to_git();
    bench.change(&mut h, "// Nora\n");
    h.state_mut().run(CommandId::PublishOnline);
    h.run();
    settle(&mut h);
    write(&mut h, "What did you change?", "Lost");
    click(&mut h, "Check before publishing");
    // The host takes it, and never answers.
    server.set(Mood::Leaves);
    click(&mut h, "branch lost");
    assert!(sees(&h, "does not know whether your changes arrived"));
    assert!(sees(&h, "Ask again"));
    // Closed and asked again, it is still what must be known first.
    close(&mut h);
    h.state_mut().run(CommandId::PublishOnline);
    h.run();
    settle(&mut h);
    assert!(sees(&h, "Ask again"));

    let pushes = |server: &Server| {
        let mine = |line: &str| line.starts_with("POST") && line.contains("receive-pack");
        server.seen().iter().filter(|s| mine(&s.line)).count()
    };
    let before = pushes(&server);
    drop(h);
    server.set(Mood::Good);
    let h = bench.again();
    assert!(
        message(&h).contains("did arrive, on the branch lost"),
        "{}",
        message(&h)
    );
    assert!(h.state().title().contains("app · lost"));
    // Asked, not sent again.
    assert_eq!(pushes(&server), before);
}

#[test]
fn a_project_already_here_is_resumed_or_taken_again() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("again");
    let token = format!("token-of-{}", "nora".repeat(4));
    let server = Server::new(&bench.host, "git", &token);
    let ask = |h: &mut Window| {
        h.state_mut().run(CommandId::OpenOnlineProject);
        h.run();
        write(h, "Address of the project", &server.url("app.git"));
        if !sees(h, "is in the keychain of this computer") {
            h.get_by_label("An access token").click();
            h.run();
            write(h, "Token", &token);
        }
        click(h, "See the branches");
        click(h, "Open app, branch main");
    };
    let mut h = bench.window();
    ask(&mut h);
    bench.known_to_git();
    bench.change(&mut h, "// Nora\n");

    ask(&mut h);
    assert!(
        sees(&h, "app is already on this computer"),
        "{}",
        message(&h)
    );
    // Not while there is work that is only here.
    click(&mut h, "Start again from the online version");
    assert!(sees(&h, "work that is not published"));
    click(&mut h, "Resume my work");
    assert!(h.state().is_online());
    let lib = bench.folder().join("src/lib.rs");
    assert!(std::fs::read_to_string(&lib).unwrap().contains("// Nora"));

    // Put back as it was, the project can be taken again.
    let text = bench.host.says(&["show", "main:src/lib.rs"]);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.select_all();
    doc.buffer.insert(&format!("{text}\n"));
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    std::fs::write(bench.host.work().join("new.txt"), "new\n").unwrap();
    bench.host.commit("New");
    bench.host.send("main");
    ask(&mut h);
    click(&mut h, "Start again from the online version");
    assert!(h.state().is_online(), "{}", message(&h));
    assert!(bench.folder().join("new.txt").is_file());
}

#[test]
fn what_git_ignores_goes_to_the_trash_when_a_project_is_taken_again() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("again-ignored");
    std::fs::write(bench.host.work().join(".gitignore"), "*.log\n").unwrap();
    bench.host.commit("Logs");
    bench.host.send("main");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = with_token(&bench, &server, &token);
    let log = bench.folder().join("debug.log");
    std::fs::write(&log, "log\n").unwrap();
    ask_for(&mut h, &server, &token);
    click(&mut h, "Start again from the online version");
    // Nothing went yet: it is told by its name first.
    assert!(
        sees(&h, "will go to the Trash with them: debug.log"),
        "{}",
        drawn(&h)
    );
    assert!(log.is_file());
    // One that came since is not in what was agreed to.
    let other = bench.folder().join("other.log");
    std::fs::write(&other, "other\n").unwrap();
    click(&mut h, "Move to Trash and start again");
    assert!(
        sees(&h, "Trash with them: debug.log, other.log"),
        "{}",
        drawn(&h)
    );
    assert!(log.is_file() && other.is_file());
    let dir = bench.folder().parent().unwrap().to_path_buf();
    click(&mut h, "Move to Trash and start again");
    let is_back = h.state().is_online();
    assert!(
        is_back,
        "{} {}{}",
        message(&h),
        drawn(&h),
        why_not_trashed(&dir)
    );
    assert!(bench.folder().join("src/lib.rs").is_file());
    assert!(!log.exists() && !other.exists());
}

#[test]
fn a_project_whose_removal_was_cut_comes_back_and_runs_nothing() {
    let bench = Bench::new("comes-back");
    let root = bench.paths().online;
    std::fs::create_dir_all(&root).unwrap();
    let address = Address::for_tests(&bench.host.bare());
    let copy = Copy::open(&root, &address, "main", &Access::Own, &mut |_| true).unwrap();
    let dir = copy.dir().to_path_buf();
    std::fs::write(copy.folder().join("new.txt"), "work\n").unwrap();
    drop(copy);
    let mut leaving = dir.clone().into_os_string();
    leaving.push(".leaving");
    std::fs::rename(&dir, &leaving).unwrap();
    let mut h = bench.window();
    // Nobody said that it can be trusted.
    let start = std::time::Instant::now();
    while vyron_git::trust::allowed(&dir.join("app")) {
        assert!(start.elapsed() < Duration::from_secs(20), "still trusted");
        settle(&mut h);
    }
    assert!(!Path::new(&leaving).exists());
    let text = std::fs::read_to_string(dir.join("app/new.txt")).unwrap();
    assert_eq!(text, "work\n");
}

/// Opens the window that publishes.
pub(super) fn publish(h: &mut Window) {
    h.state_mut().run(CommandId::PublishOnline);
    h.run();
    settle(h);
}

/// Opens the project of a server with a token, on `main`.
pub(super) fn with_token(bench: &Bench, server: &Server, token: &str) -> Window {
    let mut h = bench.window();
    ask_for(&mut h, server, token);
    assert!(h.state().is_online(), "{}", message(&h));
    bench.known_to_git();
    h
}

/// Asks for the project of a server, on `main`.
fn ask_for(h: &mut Window, server: &Server, token: &str) {
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    write(h, "Address of the project", &server.url("app.git"));
    if !sees(h, "The token") {
        h.get_by_label("An access token").click();
        h.run();
        write(h, "Token", token);
    }
    click(h, "See the branches");
    click(h, "Open app, branch main");
}

#[test]
fn enter_alone_opens_a_project() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("enter");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    // Enough branches to be searched.
    for n in 1..=9 {
        let branch = format!("part-{n}");
        told(
            &bench.host.home.0,
            &bench.host.bare(),
            &["branch", &branch, "main"],
        );
    }
    let mut h = bench.window();
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    write(&mut h, "Address of the project", &server.url("app.git"));
    h.get_by_label("An access token").click();
    h.run();
    write(&mut h, "Token", &token);
    click(&mut h, "See the branches");
    assert!(sees(&h, "Open app, branch main"), "{}", message(&h));
    // The first one found is chosen, and nothing opens yet.
    write(&mut h, "Find a branch", "part-7");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    settle(&mut h);
    assert!(sees(&h, "Open app, branch part-7"));
    assert!(!h.state().is_online());
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    settle(&mut h);
    assert!(h.state().title().contains("app · part-7"));
}

pub(super) fn made_up_token() -> String {
    format!("token-of-{}", "nora".repeat(4))
}

#[test]
fn a_document_left_open_keeps_the_copy_once_the_project_is_closed() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("left-open");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = with_token(&bench, &server, &token);
    let lib = bench.folder().join("src/lib.rs");
    h.state_mut().open_path(lib.clone());
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("// Not saved\n");
    h.state_mut().run(CommandId::CloseFolder);
    settle(&mut h);
    ask_for(&mut h, &server, &token);
    click(&mut h, "Start again from the online version");
    assert!(sees(&h, "Save your open files first."));
    assert!(lib.is_file());
    // Saved, it is work that is only here; and it can still be resumed.
    let saved = |h: &mut Window, text: &str| {
        let doc = h.state_mut().active_document_mut().unwrap();
        doc.buffer.select_all();
        doc.buffer.insert(text);
        h.state_mut().run(CommandId::Save);
        settle(h);
    };
    saved(&mut h, "// Saved\n");
    click(&mut h, "Start again from the online version");
    assert!(sees(&h, "work that is not published"));
    assert!(!h.state().is_online());
    click(&mut h, "Resume my work");
    assert!(h.state().is_online());
    assert_eq!(std::fs::read_to_string(&lib).unwrap(), "// Saved\n");
}

#[test]
fn the_branch_not_known_about_is_named_after_a_restart() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("named");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = with_token(&bench, &server, &token);
    bench.change(&mut h, "// Nora\n");
    publish(&mut h);
    write(&mut h, "What did you change?", "Lost");
    click(&mut h, "Check before publishing");
    server.set(Mood::Leaves);
    click(&mut h, "branch lost");
    drop(h);
    // The host is still away.
    let mut h = bench.again();
    publish(&mut h);
    assert!(
        sees(&h, "look at the branch lost on the site"),
        "{}\n{}",
        message(&h),
        drawn(&h)
    );
    // What was wrong the time before is not told any more.
    click(&mut h, "Give another one");
    write(&mut h, "Token", "two words");
    click(&mut h, "Ask again");
    assert!(sees(&h, "This is not a whole token"));
    assert!(sees(&h, "look at the branch lost on the site"));
    h.get_by_label("My own Git sign-in").click();
    h.run();
    click(&mut h, "Ask again");
    assert!(!sees(&h, "This is not a whole token"));
    assert!(sees(&h, "The server cannot be reached."));

    // A commit made by hand meanwhile is told, and stays.
    drop(h);
    let folder = bench.folder();
    let git = |args: &[&str]| told(&bench.host.home.0, &folder, args);
    git(&["commit", "-q", "--allow-empty", "-m", "Meanwhile"]);
    server.set(Mood::Good);
    let h = bench.again();
    assert!(
        message(&h).contains("on the branch main-saved"),
        "{}",
        message(&h)
    );
    assert!(h.state().title().contains("app · lost"));
    assert_eq!(
        git(&["log", "-1", "--format=%s", "main-saved"]),
        "Meanwhile"
    );
}

#[test]
fn a_copy_that_was_held_elsewhere_can_be_published_after() {
    let bench = Bench::new("held");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    drop(h);
    let dir = Copy::list(&bench.paths().online)[0].dir.clone();
    let held = Copy::resume(&dir).unwrap();
    let mut h = bench.again();
    assert!(message(&h).contains("open in another window"));
    publish(&mut h);
    assert!(message(&h).contains("open in another window"));
    assert!(!sees(&h, "What did you change?"));
    drop(held);
    publish(&mut h);
    assert!(sees(&h, "What did you change?"), "{}", message(&h));
    assert!(sees(&h, "1 / 1"));
}

#[test]
fn changes_that_cannot_be_read_are_not_said_to_be_published() {
    let bench = Bench::new("unread");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    // What links the project to its host goes away for a while.
    let dir = Copy::list(&bench.paths().online)[0].dir.clone();
    let git = dir.join("vyron-git");
    let away = dir.join("away");
    std::fs::rename(&git, &away).unwrap();
    publish(&mut h);
    assert!(!sees(&h, "Nothing to publish"));
    assert!(sees(&h, "Try again"));
    std::fs::rename(&away, &git).unwrap();
    click(&mut h, "Try again");
    assert!(sees(&h, "What did you change?"));
    assert!(sees(&h, "1 / 1"));
}

#[test]
fn the_window_closed_at_the_check_opens_again_at_the_choice() {
    let bench = Bench::new("reopened");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    publish(&mut h);
    write(&mut h, "What did you change?", "Mine");
    click(&mut h, "Check before publishing");
    assert!(sees(&h, "exactly what will be sent"));
    close(&mut h);
    publish(&mut h);
    assert!(sees(&h, "Where to publish?"));
    // The differences are there, over the editor that has the line too.
    assert!(drawn(&h).matches("// Nora").count() > 1);
    click(&mut h, "Check before publishing");
    click(&mut h, "branch mine");
    assert!(sees(&h, "Published on the branch mine."));
}

#[test]
fn a_name_another_branch_forbids_is_told_with_that_branch() {
    let bench = Bench::new("near");
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    bench.host.git(&["branch", "fix"]);
    bench.host.send("fix");
    publish(&mut h);
    write(&mut h, "What did you change?", "Mine");
    h.get_by_label("Name of the new branch").focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    write(&mut h, "Name of the new branch", "fix/login");
    click(&mut h, "Check before publishing");
    click(&mut h, "branch fix/login");
    assert!(sees(&h, "The name fix/login is not possible"));
    assert!(sees(&h, "already a branch fix online"));
    click(&mut h, "Check before publishing");
    click(&mut h, "branch fix-login");
    assert!(sees(&h, "Published on the branch fix-login."));
}

#[cfg(unix)]
#[test]
fn a_new_branch_the_project_refuses_is_named() {
    use std::os::unix::fs::PermissionsExt;
    let bench = Bench::new("rules");
    let hook = bench.host.bare().join("hooks/pre-receive");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let says = "#!/bin/sh\necho 'You are not allowed to push to protected branches.' >&2\nexit 1\n";
    std::fs::write(&hook, says).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut h = bench.opened();
    bench.change(&mut h, "// Nora\n");
    publish(&mut h);
    write(&mut h, "What did you change?", "Mine");
    click(&mut h, "Check before publishing");
    click(&mut h, "branch mine");
    assert!(sees(&h, "does not accept the new branch mine"));
    assert!(!sees(&h, "the branch main be changed"));
}

#[test]
fn a_secret_a_later_commit_removes_is_told_too() {
    let bench = Bench::new("passing");
    let mut h = bench.opened();
    let secret = format!("gh{}_{}", "p", "Zq8Lw3Xv".repeat(5));
    let secret = &secret[..40];
    let folder = bench.folder();
    let git = |args: &[&str]| told(&bench.host.home.0, &folder, args);
    let file = folder.join("src/key.rs");
    std::fs::write(&file, format!("const KEY: &str = \"{secret}\";\n")).unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "It comes"]);
    std::fs::remove_file(&file).unwrap();
    git(&["commit", "-q", "-a", "-m", "It goes"]);
    publish(&mut h);
    click(&mut h, "Check before publishing");
    let warning = "src/key.rs, line 1: this looks like";
    assert!(sees(&h, warning));
    assert!(sees(&h, "In the commit “It comes”"));
    h.get_by_label_contains(warning).click();
    h.run_steps(2);
    settle(&mut h);
    assert!(drawn(&h).contains("const KEY"));
    // The button waits.
    click(&mut h, "Publish these commits");
    assert!(!bench.host.has("changes"));
}

#[test]
fn a_token_the_keychain_keeps_is_not_said_to_be_forgotten() {
    if !can_serve() {
        return;
    }
    let mut bench = Bench::new("kept-token");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    drop(with_token(&bench, &server, &token));
    let keys = bench.vault.keys.lock().unwrap().clone();
    assert_eq!(keys.len(), 1);
    bench.vault = Arc::new(MemoryVault {
        keys: std::sync::Mutex::new(keys.clone()),
        refuses: true,
        ..MemoryVault::default()
    });
    let mut h = bench.window();
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    write(&mut h, "Address of the project", &server.url("app.git"));
    click(&mut h, "Forget it");
    let says = message(&h);
    assert!(says.contains("would not erase it"), "{says}");
    assert_eq!(h.state().remembered().git_tokens.len(), 1);
    assert_eq!(h.state().remembered().git_to_forget.len(), 1);
    drop(h);
    bench.vault = Arc::new(MemoryVault {
        keys: std::sync::Mutex::new(keys),
        ..MemoryVault::default()
    });
    // Another day, the window erases it by itself when it opens.
    let mut h = bench.window();
    assert_eq!(bench.vault.keys.lock().unwrap().len(), 1);
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    settle(&mut h);
    assert!(h.state().remembered().git_tokens.is_empty());
    assert!(h.state().remembered().git_to_forget.is_empty());
    assert!(bench.vault.keys.lock().unwrap().is_empty());
}

/// A window opened on the choice of the branch, with the token kept.
fn with_branches(bench: &Bench, server: &Server, token: &str) -> Window {
    let mut h = bench.window();
    start(&mut h, server);
    h.get_by_label("An access token").click();
    h.run_steps(2);
    enter(&mut h, "Token", token);
    press(&mut h, "See the branches");
    until(&mut h, "the branches", |wb| !wb.is_busy() || kept(wb) == 1);
    h.run_steps(2);
    assert!(sees(&h, "Open app, branch main"), "{}", message(&h));
    h
}

/// Unticks the box that keeps the token.
pub(super) fn do_not_keep(h: &mut Window) {
    let label = "Keep it in the keychain of this computer";
    // It can be under the bottom of the window.
    h.get_by_label(label).scroll_to_me();
    h.run_steps(4);
    h.get_by_label(label).click();
    h.run_steps(2);
    assert!(sees(h, "VYRON will forget it when it closes."));
}

/// A window opened on the choice of the branch, with a token that is not
/// kept.
fn for_the_session(bench: &Bench, server: &Server, token: &str) -> Window {
    let mut h = bench.window();
    start(&mut h, server);
    h.get_by_label("An access token").click();
    h.run_steps(2);
    enter(&mut h, "Token", token);
    do_not_keep(&mut h);
    click(&mut h, "See the branches");
    assert!(sees(&h, "Open app, branch main"), "{}", message(&h));
    h
}

/// What was sent to sign in since `before`.
fn sent_since(server: &Server, before: usize) -> Vec<Option<String>> {
    let seen = server.seen();
    let seen = seen[before..].iter();
    seen.map(|s| s.authorization.clone()).collect()
}

/// The window that opens a project, at the address of this server.
fn start(h: &mut Window, server: &Server) {
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run_steps(2);
    enter(h, "Address of the project", &server.url("app.git"));
}

/// How many tokens the keychain has, as the state says.
fn kept(wb: &Workbench) -> usize {
    wb.remembered().git_tokens.len()
}

#[test]
fn an_arrow_takes_the_first_branch_found() {
    if !can_serve() {
        return;
    }
    let (bench, _vault) = Bench::watched("arrow");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    for n in 1..=9 {
        let branch = format!("part-{n}");
        let bare = bench.host.bare();
        told(&bench.host.home.0, &bare, &["branch", &branch, "main"]);
    }
    let mut h = for_the_session(&bench, &server, &token);
    let press = |h: &mut Window, key| {
        h.key_press(key);
        h.run_steps(2);
        settle(h);
    };
    // The one chosen is not among them.
    write(&mut h, "Find a branch", "part");
    press(&mut h, egui::Key::ArrowDown);
    assert!(sees(&h, "Open app, branch part-1"));
    press(&mut h, egui::Key::ArrowDown);
    assert!(sees(&h, "Open app, branch part-2"));
}

/// The person had nothing more to do, and nothing is left.
fn nothing_left(h: &Window, vault: &Watched) {
    assert!(vault.holds().is_empty());
    assert!(h.state().remembered().git_tokens.is_empty());
    assert!(h.state().remembered().git_to_forget.is_empty());
}

/// A publication that waits on the server, with a token just typed in it.
pub(super) fn sending(h: &mut Window, server: &Server, token: &str) {
    publish(h);
    write(h, "What did you change?", "By token");
    click(h, "Sign-in");
    click(h, "Give another one");
    write(h, "Token", token);
    click(h, "Check before publishing");
    server.set(Mood::Holds);
    press(h, "branch by-token");
    let sent = std::time::Instant::now();
    while !server.seen().iter().any(|s| is_push(&s.line)) {
        assert!(sent.elapsed() < Duration::from_secs(10), "nothing leaves");
        h.run_steps(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
}

fn is_push(line: &str) -> bool {
    line.starts_with("POST") && line.contains("receive-pack")
}

#[test]
fn a_token_the_keychain_keeps_is_not_used_any_more() {
    if !can_serve() {
        return;
    }
    let (bench, vault) = Bench::watched("refused-token");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    drop(with_token(&bench, &server, &token));
    let mut h = bench.window();
    start(&mut h, &server);
    vault.refuses.store(true, Ordering::SeqCst);
    click(&mut h, "Forget it");
    assert!(message(&h).contains("it is still there"), "{}", message(&h));
    assert_eq!(vault.holds(), [token.as_str()]);
    // The keychain opens again: the token is there, and is not read.
    vault.refuses.store(false, Ordering::SeqCst);
    let (reads, requests) = (vault.times("read"), server.seen().len());
    assert!(!sees(&h, "Forget it"));
    click(&mut h, "See the branches");
    assert!(!sees(&h, "Open app"));
    assert_eq!(vault.times("read"), reads);
    assert_eq!(server.seen().len(), requests);
    drop(h);
    // The next day, it goes when the window opens.
    let mut h = bench.window();
    assert_eq!(vault.holds().len(), 1);
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    settle(&mut h);
    nothing_left(&h, &vault);
}

#[test]
fn forgetting_does_not_cut_what_is_being_sent() {
    if !can_serve() {
        return;
    }
    let (bench, vault) = Bench::watched("sending");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = with_token(&bench, &server, &token);
    bench.change(&mut h, "// Nora\n");
    sending(&mut h, &server, &token);
    start(&mut h, &server);
    press(&mut h, "Forget it");
    until(&mut h, "the keychain", |_| vault.holds().is_empty());
    until(&mut h, "the state", |wb| kept(wb) == 0);
    assert!(
        message(&h).contains("The publication under way ends"),
        "{}",
        message(&h)
    );
    // It arrives, and brings nothing back.
    server.set(Mood::Good);
    settle(&mut h);
    assert!(bench.host.has("by-token"));
    nothing_left(&h, &vault);
    assert_eq!(vault.orders(), ["keep", "forget"]);
    assert!(!sees(&h, "Forget it"), "it is still in memory");
}

#[test]
fn a_publication_that_ends_after_forgetting_brings_nothing_back() {
    if !can_serve() {
        return;
    }
    let (bench, vault) = Bench::watched("older");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = for_the_session(&bench, &server, &token);
    click(&mut h, "Open app, branch main");
    bench.known_to_git();
    bench.change(&mut h, "// Nora\n");
    // The one of the publication is to be kept, once the server took it.
    sending(&mut h, &server, &token);
    start(&mut h, &server);
    press(&mut h, "Forget it");
    // Nothing was in the keychain: it is said at once.
    until(&mut h, "it is said", |wb| {
        wb.message()
            .is_some_and(|m| m.text.contains("is forgotten"))
    });
    server.set(Mood::Good);
    settle(&mut h);
    assert!(bench.host.has("by-token"));
    assert_eq!(vault.orders(), Vec::<&str>::new());
    nothing_left(&h, &vault);
    assert!(!sees(&h, "Forget it"), "it is still in memory");
}

#[test]
fn a_publication_that_ends_after_another_token_is_given_changes_nothing() {
    if !can_serve() {
        return;
    }
    let (bench, vault) = Bench::watched("newer");
    let token = made_up_token();
    let newer = format!("newer-{token}");
    let server = Server::new(&bench.host, "git", &token);
    server.accepts("git", &newer);
    let mut h = with_token(&bench, &server, &token);
    bench.change(&mut h, "// Nora\n");
    sending(&mut h, &server, &token);
    start(&mut h, &server);
    press(&mut h, "Give another one");
    enter(&mut h, "Token", &newer);
    press(&mut h, "See the branches");
    until(&mut h, "the keychain", |_| {
        vault.holds() == [newer.as_str()]
    });
    server.set(Mood::Good);
    settle(&mut h);
    assert!(bench.host.has("by-token"));
    assert_eq!(vault.holds(), [newer.as_str()]);
    assert_eq!(vault.orders(), ["keep", "keep"]);
    assert_eq!(kept(h.state()), 1);
    // The newer one is what this session uses.
    let before = server.seen().len();
    click(&mut h, "Open app, branch main");
    let seen = server.seen();
    let used = seen[before..]
        .iter()
        .filter_map(|s| s.authorization.clone());
    let used: std::collections::BTreeSet<String> = used.collect();
    use base64::Engine;
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("git:{newer}"));
    assert_eq!(used, [format!("Basic {basic}")].into());
}

#[test]
fn forgetting_waits_for_what_is_being_kept() {
    if !can_serve() {
        return;
    }
    let (bench, vault) = Bench::watched("keeping");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let waiting = vault.hold();
    let mut h = with_branches(&bench, &server, &token);
    press(&mut h, "Change something");
    press(&mut h, "Forget it");
    // It is out of use at once, whatever the keychain does.
    assert!(!sees(&h, "Forget it"));
    assert_eq!(h.state().remembered().git_to_forget.len(), 1);
    drop(waiting);
    settle(&mut h);
    assert_eq!(vault.orders(), ["keep", "forget"]);
    nothing_left(&h, &vault);
    assert!(message(&h).contains("is forgotten"), "{}", message(&h));
}

#[test]
fn connecting_again_while_it_is_being_forgotten() {
    if !can_serve() {
        return;
    }
    let (bench, vault) = Bench::watched("again");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = with_branches(&bench, &server, &token);
    settle(&mut h);
    click(&mut h, "Change something");
    let waiting = vault.hold();
    press(&mut h, "Forget it");
    until(&mut h, "the keychain", |_| vault.times("forget") == 1);
    enter(&mut h, "Token", &token);
    press(&mut h, "See the branches");
    until(&mut h, "the branches", |wb| {
        wb.remembered().git_to_forget.is_empty()
    });
    drop(waiting);
    settle(&mut h);
    assert_eq!(vault.orders(), ["keep", "forget", "keep"]);
    assert_eq!(vault.holds(), [token.as_str()]);
    assert_eq!(kept(h.state()), 1);
    assert!(h.state().remembered().git_to_forget.is_empty());
    // The file says the same: it opens another day.
    drop(h);
    let mut h = bench.window();
    ask_for(&mut h, &server, &token);
    assert!(h.state().is_online(), "{}", message(&h));
}

#[test]
fn a_state_that_cannot_be_written_keeps_nothing() {
    if !can_serve() {
        return;
    }
    let (bench, vault) = Bench::watched("unwritten");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    // Where the state is written before it takes its place.
    let mut beside = bench.paths().state.into_os_string();
    beside.push(".new");
    std::fs::create_dir_all(beside).unwrap();
    let mut h = with_branches(&bench, &server, &token);
    assert!(
        message(&h).contains("could not write in its folder"),
        "{}",
        message(&h)
    );
    assert_eq!(vault.orders(), Vec::<&str>::new());
    nothing_left(&h, &vault);
    // It works until the end.
    click(&mut h, "Open app, branch main");
    assert!(h.state().is_online(), "{}", message(&h));
}

#[test]
fn the_token_is_nowhere_once_forgotten() {
    if !can_serve() {
        return;
    }
    let (bench, vault) = Bench::watched("nowhere");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = with_token(&bench, &server, &token);
    bench.change(&mut h, "// Nora\n");
    // Typed again in the window that publishes, and left there.
    publish(&mut h);
    click(&mut h, "Sign-in");
    click(&mut h, "Give another one");
    write(&mut h, "Token", &token);
    start(&mut h, &server);
    click(&mut h, "See the branches");
    click(&mut h, "Change something");
    // Two windows show it, one over the other: the first is in front.
    h.query_all_by_label("Forget it").last().unwrap().click();
    h.run_steps(2);
    settle(&mut h);
    nothing_left(&h, &vault);
    assert!(!sees(&h, "Forget it"));
    assert!(!sees(&h, "Open app"));
    // The fields are empty, and nothing comes back in them.
    let fields = |h: &Window| -> Vec<String> {
        h.query_all(by().role(egui::Role::PasswordInput))
            .map(|n| n.accesskit_node().value().unwrap_or_default())
            .collect()
    };
    assert_eq!(fields(&h), ["", ""]);
    for n in 0..2 {
        h.query_all(by().role(egui::Role::PasswordInput))
            .nth(n)
            .unwrap()
            .focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(2);
        assert_eq!(fields(&h), ["", ""]);
    }
    for (path, bytes) in written(&bench.place.0, Path::new("")) {
        assert!(!holds(&bytes, &token), "{}", path.display());
    }
    // Nothing more can be asked with it.
    let before = server.seen().len();
    click(&mut h, "See the branches");
    assert_eq!(server.seen().len(), before);
}

#[test]
fn ones_own_sign_in_does_not_lose_the_token() {
    if !can_serve() {
        return;
    }
    let (bench, vault) = Bench::watched("own-first");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    server.open_to_all();
    let mut h = for_the_session(&bench, &server, &token);
    click(&mut h, "Change something");
    h.get_by_label("My own Git sign-in").click();
    h.run();
    click(&mut h, "See the branches");
    click(&mut h, "Open app, branch main");
    assert!(h.state().is_online(), "{}", message(&h));
    // The next one is offered the same way, and the token is still there.
    start(&mut h, &server);
    assert!(!sees(&h, "The token given for"));
    h.get_by_label("An access token").click();
    h.run();
    assert!(sees(&h, "The token given for"));
    let before = server.seen().len();
    click(&mut h, "See the branches");
    assert!(sees(&h, "Open app, branch main"), "{}", message(&h));
    assert!(sent_since(&server, before).iter().any(Option::is_some));
    assert_eq!(vault.orders(), Vec::<&str>::new());
}

#[test]
fn ones_own_sign_in_sends_no_token() {
    if !can_serve() {
        return;
    }
    let (bench, _vault) = Bench::watched("own-only");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    server.open_to_all();
    let mut h = for_the_session(&bench, &server, &token);
    click(&mut h, "Change something");
    h.get_by_label("My own Git sign-in").click();
    h.run();
    let before = server.seen().len();
    click(&mut h, "See the branches");
    click(&mut h, "Open app, branch main");
    assert!(h.state().is_online(), "{}", message(&h));
    let sent = sent_since(&server, before);
    assert!(!sent.is_empty());
    assert!(sent.iter().all(Option::is_none), "a token was sent");
}

#[test]
fn the_window_opened_again_still_opens_the_branch() {
    if !can_serve() {
        return;
    }
    let (bench, _vault) = Bench::watched("reopened");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = for_the_session(&bench, &server, &token);
    close(&mut h);
    assert!(!sees(&h, "Open app, branch main"));
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    click(&mut h, "Open app, branch main");
    assert!(h.state().is_online(), "{}", message(&h));
}

#[test]
fn a_token_replaced_without_being_kept_is_erased() {
    if !can_serve() {
        return;
    }
    let (bench, vault) = Bench::watched("replaced");
    let token = made_up_token();
    let newer = format!("newer-{token}");
    let server = Server::new(&bench.host, "git", &token);
    server.accepts("git", &newer);
    drop(with_token(&bench, &server, &token));
    let mut h = bench.window();
    start(&mut h, &server);
    click(&mut h, "Give another one");
    assert!(sees(&h, "This one will replace it"));
    enter(&mut h, "Token", &newer);
    do_not_keep(&mut h);
    assert_eq!(vault.holds(), [token.as_str()]);
    click(&mut h, "See the branches");
    nothing_left(&h, &vault);
    // The person did not ask to forget: nothing is said of it.
    assert!(!message(&h).contains("forgotten"), "{}", message(&h));
    assert!(sees(&h, "Open app, branch main"), "{}", message(&h));
    drop(h);
    // The next day none is known.
    let mut h = bench.window();
    start(&mut h, &server);
    assert!(!sees(&h, "Forget it"));
}

#[test]
fn the_keychain_is_read_once_in_a_session() {
    if !can_serve() {
        return;
    }
    let (bench, vault) = Bench::watched("once");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    drop(with_token(&bench, &server, &token));
    let before = vault.times("read");
    let mut h = bench.again();
    bench.change(&mut h, "// Nora\n");
    publish(&mut h);
    write(&mut h, "What did you change?", "By token");
    click(&mut h, "Check before publishing");
    click(&mut h, "branch by-token");
    assert!(bench.host.has("by-token"), "{}", message(&h));
    close(&mut h);
    start(&mut h, &server);
    click(&mut h, "See the branches");
    assert!(sees(&h, "Open app, branch main"), "{}", message(&h));
    assert_eq!(vault.times("read"), before + 1);
}

#[test]
fn a_keychain_away_one_day_does_not_lose_the_token() {
    if !can_serve() {
        return;
    }
    let mut bench = Bench::new("away");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    drop(with_token(&bench, &server, &token));
    let vault = bench.vault.clone();
    let away = Arc::new(MemoryVault {
        missing: true,
        ..MemoryVault::default()
    });
    bench.vault = away.clone();
    let mut h = bench.window();
    start(&mut h, &server);
    click(&mut h, "See the branches");
    assert!(sees(&h, "Give the token again"));
    assert_eq!(kept(h.state()), 1);
    drop(h);
    // The next day, it works again.
    bench.vault = vault.clone();
    let mut h = bench.window();
    start(&mut h, &server);
    click(&mut h, "See the branches");
    assert!(sees(&h, "Open app, branch main"));
    drop(h);
    // Forgotten on such a day, it is known to be there still.
    bench.vault = away;
    let mut h = bench.window();
    start(&mut h, &server);
    click(&mut h, "Forget it");
    assert!(
        message(&h).contains("the token may still be in it"),
        "{}",
        message(&h)
    );
    assert_eq!(h.state().remembered().git_to_forget.len(), 1);
    drop(h);
    bench.vault = vault.clone();
    let mut h = bench.window();
    h.state_mut().run(CommandId::OpenOnlineProject);
    h.run();
    settle(&mut h);
    assert!(vault.keys.lock().unwrap().is_empty());
    assert_eq!(kept(h.state()), 0);
    assert!(h.state().remembered().git_to_forget.is_empty());
}

#[cfg(unix)]
#[test]
fn a_file_of_a_project_not_trusted_starts_no_program_once_it_is_closed() {
    use std::os::unix::fs::PermissionsExt;
    let bench = Bench::new("alone");
    let mut h = bench.opened();
    let mark = bench.place.0.join("it-ran");
    let server = bench.place.0.join("server.sh");
    std::fs::write(&server, format!("#!/bin/sh\ntouch '{}'\n", mark.display())).unwrap();
    std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o755)).unwrap();
    h.state_mut()
        .use_language_server(vyron_core::Language::Rust, server.clone());
    h.state_mut().use_debug_adapter(
        server,
        bench.place.0.clone(),
        std::time::Duration::from_secs(5),
    );
    let lib = bench.folder().join("src/lib.rs");
    h.state_mut().open_path(lib.clone());
    settle(&mut h);
    let tries = |h: &mut Window| {
        h.state_mut().run(CommandId::StartDebugging);
        h.run_steps(5);
        std::thread::sleep(std::time::Duration::from_millis(300));
        h.run_steps(5);
        mark.exists()
    };
    assert!(!tries(&mut h));
    // The folder closed, its file stays open.
    h.state_mut().run(CommandId::CloseFolder);
    settle(&mut h);
    assert!(h.state().active_document().is_some());
    assert!(!tries(&mut h));
    assert!(message(&h).contains("not trusted yet"), "{}", message(&h));
    // Another day, the file alone.
    drop(h);
    let mut h = bench.window();
    h.state_mut()
        .use_language_server(vyron_core::Language::Rust, bench.place.0.join("server.sh"));
    h.state_mut().open_path(lib);
    settle(&mut h);
    h.run_steps(5);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!mark.exists());
    // Trusted, it does.
    h.state_mut().open_folder(bench.folder());
    settle(&mut h);
    h.state_mut().run(CommandId::TrustFolder);
    settle(&mut h);
    let start = std::time::Instant::now();
    while !mark.exists() {
        assert!(start.elapsed() < std::time::Duration::from_secs(20));
        h.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[cfg(unix)]
#[test]
fn a_terminal_in_the_project_keeps_it_from_being_taken_again() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("terminal");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = with_token(&bench, &server, &token);
    h.state_mut().run(CommandId::NewTerminal);
    h.run_steps(5);
    settle(&mut h);
    ask_for(&mut h, &server, &token);
    click(&mut h, "Start again from the online version");
    assert!(sees(&h, "A terminal is open in this project."));
    assert!(h.state().is_online());
    h.state_mut().run(CommandId::KillTerminal);
    settle(&mut h);
    click(&mut h, "Start again from the online version");
    assert!(message(&h).contains("app is open"), "{}", message(&h));
}

#[test]
fn what_another_window_has_of_a_project_keeps_it_from_being_taken_again() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("other-window");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = with_token(&bench, &server, &token);
    let lib = bench.folder().join("src/lib.rs");
    let again = |h: &mut Window| {
        click(h, "Start again from the online version");
        assert!(sees(h, "Another window of VYRON uses this project"));
        assert!(lib.is_file());
    };
    // It shows a file of it, without its project.
    let mut other = bench.window();
    other.state_mut().open_path(lib.clone());
    settle(&mut other);
    assert!(!other.state().is_online());
    ask_for(&mut h, &server, &token);
    again(&mut h);
    // Nothing was closed here.
    assert!(h.state().is_online());
    other.state_mut().close(0);
    settle(&mut other);
    #[cfg(unix)]
    {
        // A terminal in it goes on when its project is closed.
        h.state_mut().run(CommandId::CloseFolder);
        settle(&mut h);
        other.state_mut().open_folder(bench.folder());
        settle(&mut other);
        other.state_mut().run(CommandId::NewTerminal);
        other.run_steps(5);
        other.state_mut().run(CommandId::CloseFolder);
        settle(&mut other);
        again(&mut h);
        other.state_mut().run(CommandId::KillTerminal);
        settle(&mut other);
    }
    click(&mut h, "Start again from the online version");
    assert!(message(&h).contains("app is open"), "{}", message(&h));
}

#[test]
fn a_text_kept_for_a_project_keeps_it_from_being_taken_again() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("kept-text");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = with_token(&bench, &server, &token);
    let lib = bench.folder().join("src/lib.rs");
    // Left by a window that was closed since this one was opened.
    let kept = bench.paths().state.with_file_name("unsaved-1-0.json");
    let path = lib.to_string_lossy().replace('\\', "\\\\");
    let text = format!("[{{\"path\": \"{path}\", \"text\": \"typed\"}}]");
    std::fs::write(&kept, &text).unwrap();
    ask_for(&mut h, &server, &token);
    click(&mut h, "Start again from the online version");
    assert!(sees(&h, "keeps text not saved for these files: src/lib.rs"));
    assert!(h.state().is_online() && lib.is_file());
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), text);
    std::fs::remove_file(&kept).unwrap();
    click(&mut h, "Start again from the online version");
    assert!(message(&h).contains("app is open"), "{}", message(&h));
}

#[test]
fn what_neovim_has_not_saved_is_saved_or_stops_the_publication() {
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let bench = Bench::new("neovim");
    let mut h = bench.opened();
    std::fs::write(bench.folder().join("locked.txt"), "kept\n").unwrap();
    h.state_mut()
        .change_settings(|s| s.neovim.args = vec!["--clean".into(), "-n".into()]);
    h.state_mut().run(CommandId::ToggleNeovim);
    // Its plugins run what the project holds: it waits for the trust.
    h.run_steps(5);
    assert!(h.state().neovim_screen().is_none());
    assert!(message(&h).contains("not trusted yet"), "{}", message(&h));
    h.state_mut().run(CommandId::TrustFolder);
    until(&mut h, "Neovim starts", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains('~'))
    });
    let typed = |h: &mut Window, file: &str, keys: &str, seen: &str| {
        h.state_mut().open_path(bench.folder().join(file));
        settle(h);
        h.get_by_role_and_label(egui::Role::MultilineTextInput, "Neovim")
            .click();
        h.step();
        // Two clicks at the same place select a word.
        h.key_press(egui::Key::Escape);
        h.step();
        h.event(egui::Event::Text(keys.to_owned()));
        h.key_press(egui::Key::Escape);
        let seen = seen.to_owned();
        until(h, "the typed text", move |wb| {
            wb.neovim_screen().is_some_and(|s| s.contains(&seen))
        });
    };
    typed(&mut h, "src/lib.rs", "ggOlet nora = 1;", "let nora = 1;");
    let lib = bench.folder().join("src/lib.rs");
    assert!(!std::fs::read_to_string(&lib).unwrap().contains("nora"));
    publish(&mut h);
    assert!(
        std::fs::read_to_string(&lib)
            .unwrap()
            .contains("let nora = 1;")
    );
    assert!(sees(&h, "What did you change?"), "{}", message(&h));
    close(&mut h);
    // A file Neovim refuses to write: what the person sees would not leave.
    h.state_mut().open_path(bench.folder().join("locked.txt"));
    until(&mut h, "the other file", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains("kept"))
    });
    typed(&mut h, "locked.txt", "ggOmore", "more");
    h.event(egui::Event::Text(":set readonly".into()));
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    publish(&mut h);
    assert!(
        message(&h).contains("could not be saved: locked.txt"),
        "{}",
        message(&h)
    );
    assert!(!sees(&h, "What did you change?"));
}

#[test]
fn work_only_kept_aside_keeps_the_copy() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("only-aside");
    let token = made_up_token();
    let server = Server::new(&bench.host, "git", &token);
    let mut h = with_token(&bench, &server, &token);
    let folder = bench.folder();
    h.state_mut().run(CommandId::CloseFolder);
    settle(&mut h);
    std::fs::write(bench.host.work().join("new.txt"), "new\n").unwrap();
    bench.host.commit("New");
    bench.host.send("main");
    {
        let mut copy = Copy::resume(folder.parent().unwrap()).unwrap();
        let address = Address::parse(&server.url("app.git")).unwrap();
        let secret = Secret::new(&token).unwrap();
        let access = Access::token(&address, None, secret).unwrap();
        let on = &mut |_| true;
        let Look::New(new) = copy.look(None, &access, on).unwrap() else {
            panic!("nothing new");
        };
        let sides = Sides {
            mine: "mine".into(),
            before: "before".into(),
            online: "online".into(),
        };
        copy.take(new, &sides, on).unwrap();
        std::fs::write(folder.join("since.txt"), "since\n").unwrap();
        copy.put_back().unwrap();
        assert!(copy.changed().unwrap().is_empty());
    }
    ask_for(&mut h, &server, &token);
    click(&mut h, "Start again from the online version");
    assert!(sees(&h, "keeps aside work"), "{}", message(&h));
    assert!(folder.is_dir());
}

#[test]
fn the_versions_of_the_host_are_not_said_to_be_commits_made_here() {
    let bench = Bench::new("host-versions");
    // A version on a commit of its own, as many projects have.
    let tree = bench.host.says(&["rev-parse", "main^{tree}"]);
    let version = ["commit-tree", "-p", "main", "-m", "Version", &tree];
    let version = bench.host.says(&version);
    bench.host.says(&["tag", "v1.0", &version]);
    let mut h = bench.opened();
    let folder = bench.folder();
    let git = |args: &[&str]| told(&bench.host.home.0, &folder, args);
    git(&["fetch", "-q", "--tags", "origin"]);
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    let by_hand = "Commits made by hand";
    assert!(!sees(&h, by_hand), "{}", drawn(&h));
    // One made here is counted, alone.
    git(&["commit", "-q", "--allow-empty", "-m", "By hand"]);
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    assert!(
        sees(&h, "Commits made by hand, not published: 1"),
        "{}",
        drawn(&h)
    );
}
