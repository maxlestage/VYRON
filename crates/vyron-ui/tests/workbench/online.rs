//! The online projects, against a repository in a folder and a server on
//! this computer: opened, changed, saved and published as a person would,
//! and what is refused in them.

use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use host::{Folder, Host, Mood, Server, can_serve, told};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::CommandId;
use vyron_git::online::{Access, Address, Copy};
use vyron_settings::{MemoryVault, Paths};
use vyron_ui::{Options, Workbench};

#[path = "../../../vyron-git/tests/online/host.rs"]
#[allow(dead_code)]
mod host;

type Window = Harness<'static, Workbench>;

/// A host, and where VYRON keeps its things.
struct Bench {
    host: Host,
    place: Folder,
    vault: Arc<MemoryVault>,
}

impl Bench {
    fn new(name: &str) -> Bench {
        Bench {
            host: Host::new(name, &[("src/lib.rs", b"pub fn one() {}\n")]),
            place: Folder::new(name),
            vault: Arc::new(MemoryVault::default()),
        }
    }

    fn paths(&self) -> Paths {
        Paths::under(&self.place.0.join("config"), &self.place.0.join("data"))
    }

    /// A window of VYRON, as the app opens it.
    fn window(&self) -> Window {
        let mut h = harness(
            Options {
                paths: Some(self.paths()),
                vault: Some(self.vault.clone()),
                trust_folders: true,
                ..Options::default()
            },
            Vec::new(),
        );
        settle(&mut h);
        h
    }

    /// A window with the project open on `main`.
    fn opened(&self) -> Window {
        let mut h = self.window();
        let address = Address::for_tests(&self.host.bare());
        h.state_mut().open_online(address, "main", Access::Own);
        settle(&mut h);
        assert!(h.state().is_online(), "{:?}", h.state().message());
        self.known_to_git();
        h
    }

    /// Another window, later, with the same project.
    fn again(&self) -> Window {
        let mut h = self.window();
        h.state_mut().open_folder(self.folder());
        settle(&mut h);
        assert!(h.state().is_online());
        h
    }

    /// The folder of the only copy.
    fn folder(&self) -> PathBuf {
        let list = Copy::list(&self.paths().online);
        assert_eq!(list.len(), 1);
        list[0].folder.clone()
    }

    /// Whatever this computer says, Git knows Nora in the copy.
    fn known_to_git(&self) {
        let folder = self.folder();
        let config = |key, value| told(&self.host.home.0, &folder, &["config", key, value]);
        config("user.name", "Nora Petit");
        config("user.email", "nora@example.com");
    }

    /// Writes in the open project, and saves it.
    fn change(&self, h: &mut Window, text: &str) {
        let path = self.folder().join("src/lib.rs");
        h.state_mut().open_path(path);
        settle(h);
        let doc = h.state_mut().active_document_mut().unwrap();
        doc.buffer.insert(text);
        h.state_mut().run(CommandId::Save);
        settle(h);
    }
}

fn click(h: &mut Window, label: &str) {
    h.get(by().role(egui::Role::Button).label_contains(label))
        .click();
    h.run_steps(2);
    settle(h);
}

fn write(h: &mut Window, field: &str, text: &str) {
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
    settle(h);
}

/// Closes the window in front.
fn close(h: &mut Window) {
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    settle(h);
}

fn sees(h: &Window, text: &str) -> bool {
    h.query_all_by_label_contains(text).count() > 0
}

/// The text drawn, that of the differences too.
fn drawn(h: &Window) -> String {
    fn read(shape: &egui::Shape, found: &mut String) {
        match shape {
            egui::Shape::Text(text) => {
                found.push_str(text.galley.text());
                found.push('\n');
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| read(s, found)),
            _ => {}
        }
    }
    let mut found = String::new();
    for shape in &h.output().shapes {
        read(&shape.shape, &mut found);
    }
    found
}

fn message(h: &Window) -> String {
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
    // The message is still there, and a new branch is chosen.
    click(&mut h, "Check before publishing");
    click(&mut h, "Publish 1 file to app, branch mine");
    assert!(sees(&h, "Published on the branch mine."));
    assert!(bench.host.has("mine"));
    assert_eq!(bench.host.says(&["rev-parse", "main"]), theirs);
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
            (CommandId::GitPull, "cannot bring the latest changes"),
            (CommandId::GitFetch, "cannot bring the latest changes"),
            (CommandId::GitSwitchBranch, "stays on its branch"),
            (CommandId::GitCreateBranch, "stays on its branch"),
            (CommandId::ShowGitHistory, "without its history"),
            (CommandId::ShowHotspots, "without its history"),
            (CommandId::ShowKnowledgeMap, "without its history"),
            (CommandId::ShowChangelogWriter, "without its history"),
            (CommandId::ShowWorkspaces, "a single workspace"),
        ] {
            h.state_mut().run(command);
            h.run();
            assert!(message(&h).contains(says), "{command:?}: {}", message(&h));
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
fn written(place: &Path, but: &Path) -> Vec<(PathBuf, Vec<u8>)> {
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

fn holds(bytes: &[u8], text: &str) -> bool {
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

/// Opens the window that publishes.
fn publish(h: &mut Window) {
    h.state_mut().run(CommandId::PublishOnline);
    h.run();
    settle(h);
}

/// Opens the project of a server with a token, on `main`.
fn with_token(bench: &Bench, server: &Server, token: &str) -> Window {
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

fn made_up_token() -> String {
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
    let forget = |bench: &Bench| {
        let mut h = bench.window();
        h.state_mut().run(CommandId::OpenOnlineProject);
        h.run();
        write(&mut h, "Address of the project", &server.url("app.git"));
        click(&mut h, "Forget it");
        (message(&h), h.state().remembered().git_tokens.len())
    };
    let keys = bench.vault.keys.lock().unwrap().clone();
    assert_eq!(keys.len(), 1);
    bench.vault = Arc::new(MemoryVault {
        keys: std::sync::Mutex::new(keys.clone()),
        refuses: true,
        ..MemoryVault::default()
    });
    let (says, known) = forget(&bench);
    assert!(says.contains("it still holds this token"), "{says}");
    assert_eq!(known, 1, "it can be asked again");
    bench.vault = Arc::new(MemoryVault {
        keys: std::sync::Mutex::new(keys),
        ..MemoryVault::default()
    });
    let (says, known) = forget(&bench);
    assert!(says.contains("Token forgotten."), "{says}");
    assert_eq!(known, 0);
    assert!(bench.vault.keys.lock().unwrap().is_empty());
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
