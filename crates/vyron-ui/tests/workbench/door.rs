//! A file changed: each way to write tells it once, with what it wrote, and
//! all that shows the project follows, without waiting for the window to look
//! at the disk again.

use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::CommandId;
use vyron_core::i18n::{EN, fill};
use vyron_filesystem::history::{self, Origin};
use vyron_filesystem::{Changes, What};
use vyron_panel::task::Writes;
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench};

/// A project of a person, `shop`, and where their VYRON keeps its files.
struct Bench {
    place: PathBuf,
    shop: PathBuf,
    paths: Paths,
}

impl Bench {
    fn new(name: &str) -> Bench {
        let place = temp(&format!("door-{name}")).canonicalize().unwrap();
        let shop = place.join("shop");
        std::fs::create_dir_all(&shop).unwrap();
        let data = place.join("data");
        Bench {
            paths: Paths::under(&data, &data),
            shop,
            place,
        }
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.shop.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    /// The project open in a window whose frames are a thousandth of a second
    /// apart: what it looks at every few seconds, it has no time to look at.
    fn window(&self) -> Harness<'static, Workbench> {
        self.window_that_answers(Vec::new())
    }

    /// The same, with what the person answers to the questions of the system.
    fn window_that_answers(&self, answers: Vec<Option<PathBuf>>) -> Harness<'static, Workbench> {
        let options = Options {
            paths: Some(self.paths.clone()),
            folder: Some(self.shop.clone()),
            ..Options::default()
        };
        let mut h = harness_stepped(options, answers, 0.001);
        settle(&mut h);
        h
    }
}

/// What was told of the files, and up to where it was read.
#[derive(Default)]
struct Told(Option<Arc<Changes>>);

impl Told {
    /// Each announcement since the last time: who wrote, then `+` a file that
    /// came, `~` one written, `-` one gone, `<` where one came from, `*` a
    /// folder where anything may have changed; from the folder `from`.
    #[track_caller]
    fn new_ones(&mut self, wb: &Workbench, from: &Path) -> Vec<String> {
        assert_eq!(wb.files_told_amid(), 0, "told while another event was");
        let all = wb.files_told();
        let before = self.0.replace(all.last().cloned().unwrap_or_else(|| {
            let nothing = Changes::new(vyron_filesystem::By::Person);
            Arc::new(nothing)
        }));
        let read = before.and_then(|last| all.iter().position(|c| Arc::ptr_eq(c, &last)));
        let new = all.iter().skip(read.map_or(0, |i| i + 1));
        new.map(|changes| line(changes, from)).collect()
    }
}

fn line(changes: &Changes, from: &Path) -> String {
    let name = |path: &Path| {
        let path = path.strip_prefix(from).unwrap_or(path);
        path.display().to_string().replace('\\', "/")
    };
    let mut line = format!("{:?}", changes.by);
    for change in &changes.files {
        let path = name(&change.path);
        line += &match &change.what {
            What::Created => format!(" +{path}"),
            What::Written => format!(" ~{path}"),
            What::Deleted => format!(" -{path}"),
            What::Moved { from } => format!(" {path}<{}", name(from)),
        };
    }
    for folder in &changes.under {
        line += &format!(" *{}", name(folder));
    }
    line
}

/// Presses a button, or a row, of this name; the last one, as a menu comes
/// after what is under it.
#[track_caller]
fn press(h: &mut Harness<'static, Workbench>, label: &str) {
    let all = h.get_all_by_label(label);
    all.last().unwrap().click();
    h.run();
}

/// Opens the menu of a row of the explorer, and chooses `item`.
#[track_caller]
fn from_menu(h: &mut Harness<'static, Workbench>, row: &str, item: &str) {
    h.get_by_role_and_label(Role::Button, row).click_secondary();
    h.run();
    press(h, item);
}

/// Types a name in the window that asks for it.
fn named(h: &mut Harness<'static, Workbench>, name: &str) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text(name.into()));
    h.run();
    h.key_press(Key::Enter);
    settle(h);
}

/// The project becomes a repository, with one commit; false without Git here.
fn repository(dir: &Path) -> bool {
    git(dir, &["init", "-q", "-b", "main"])
        && git(dir, &["add", "."])
        && git(dir, &["commit", "-qm", "First"])
}

fn git(dir: &Path, args: &[&str]) -> bool {
    let mut git = std::process::Command::new("git");
    vyron_core::process::no_window(&mut git);
    git.args(["-c", "user.name=Nora Petit"]);
    git.args(["-c", "user.email=nora@example.com"]);
    git.args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"]);
    let done = git.args(args).current_dir(dir).output();
    done.is_ok_and(|out| out.status.success())
}

/// Git changes the project: the explorer and the settings follow it.
#[test]
fn what_a_pull_brings_is_there_at_once() {
    let bench = Bench::new("pull");
    bench.file("a.txt", "one\n");
    if !repository(&bench.shop) {
        return;
    }
    // Another person works on it.
    let other = bench.place.join("other");
    // From where it is: Git does not read a whole path as Windows writes it.
    assert!(git(&bench.place, &["clone", "-q", "shop", "other"]));
    assert!(git(&bench.shop, &["remote", "add", "origin", "../other"]));
    assert!(git(&bench.shop, &["fetch", "-q", "origin"]));
    let follows = ["branch", "-q", "--set-upstream-to=origin/main"];
    assert!(git(&bench.shop, &follows));
    std::fs::write(other.join("brought.txt"), "two\n").unwrap();
    std::fs::create_dir(other.join(".vyron")).unwrap();
    std::fs::write(
        other.join(".vyron/settings.toml"),
        "[editor]\ntab_size = 7\n",
    )
    .unwrap();
    assert!(git(&other, &["add", "."]));
    assert!(git(&other, &["commit", "-qm", "Second"]));

    let mut h = bench.window();
    h.state_mut().run(CommandId::GitRefresh);
    settle(&mut h);
    let mut told = Told::default();
    assert!(h.query_by_label("brought.txt").is_none());
    assert_ne!(h.state().settings().editor.tab_size, 7);
    h.state_mut().run(CommandId::GitPull);
    settle(&mut h);
    assert!(bench.shop.join("brought.txt").is_file());
    h.get_by_label("brought.txt");
    assert_eq!(h.state().settings().editor.tab_size, 7);
    assert_eq!(told.new_ones(h.state(), &bench.place), ["Git *shop"]);
}

#[test]
fn a_save_is_told_whatever_the_document_becomes() {
    let bench = Bench::new("save");
    let a = bench.file("a.txt", "one\n");
    let to = bench.shop.join("copy.txt");
    let mut h = bench.window_that_answers(vec![Some(to.clone())]);
    let mut told = Told::default();
    let types = |h: &mut Harness<'static, Workbench>, text: &str| {
        let doc = h.state_mut().active_document_mut().unwrap();
        doc.buffer.insert(text);
    };
    h.state_mut().open_path(a.clone());
    settle(&mut h);
    types(&mut h, "mine ");
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(told.new_ones(h.state(), &bench.shop), ["Person ~a.txt"]);
    let doc = h.state().active_document().map(|d| d.id);
    assert_eq!(h.state().files_told()[0].document, doc);
    // Elsewhere: the explorer shows the new file.
    h.state_mut().run(CommandId::SaveAs);
    settle(&mut h);
    assert_eq!(told.new_ones(h.state(), &bench.shop), ["Person +copy.txt"]);
    h.get_by_role_and_label(Role::Button, "copy.txt");
    // Closed while it was written: written all the same, and told.
    types(&mut h, "more ");
    h.state_mut().save(0);
    let id = h.state().documents()[0].id;
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.mark_saved();
    h.state_mut().close_many(vec![id]);
    assert!(h.state().documents().is_empty());
    settle(&mut h);
    let start = std::time::Instant::now();
    while h.state().files_told().len() < 3 {
        assert!(start.elapsed().as_secs() < 30, "nothing was told");
        wait(&mut h, 5);
    }
    assert_eq!(told.new_ones(h.state(), &bench.shop), ["Person ~copy.txt"]);
    let text = std::fs::read_to_string(&to).unwrap();
    assert_eq!(text, "mine more one\n");
}

#[test]
fn what_is_done_in_the_explorer_is_told() {
    let bench = Bench::new("explorer");
    bench.file("a.txt", "one\n");
    bench.file("docs/b.txt", "two\n");
    let mut h = bench.window();
    let mut told = Told::default();
    let mut new = |h: &Harness<'static, Workbench>| told.new_ones(h.state(), &bench.shop);

    h.get_by_label("▸ docs").click_secondary();
    h.run();
    press(&mut h, EN.ex_new_file);
    named(&mut h, "deep/notes.txt");
    assert_eq!(new(&h), ["Person +docs/deep/notes.txt"]);
    assert!(
        h.query_by_role_and_label(Role::Button, "notes.txt")
            .is_some()
    );
    h.get_by_label("▾ docs").click_secondary();
    h.run();
    press(&mut h, EN.ex_new_folder);
    named(&mut h, "old");
    assert_eq!(new(&h), ["Person +docs/old"]);
    h.get_by_label("▾ old");

    from_menu(&mut h, "a.txt", EN.ex_rename);
    named(&mut h, "c.txt");
    assert_eq!(new(&h), ["Person c.txt<a.txt"]);
    h.get_by_role_and_label(Role::Button, "c.txt");
    assert!(h.query_by_role_and_label(Role::Button, "a.txt").is_none());

    // A folder is one line, whatever is in it.
    h.get_by_label("▾ docs").click_secondary();
    h.run();
    press(&mut h, EN.ex_duplicate);
    settle(&mut h);
    let said = new(&h);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("Person +docs"), "{said:?}");
    h.key_press(Key::Escape);
    settle(&mut h);
    assert_eq!(new(&h), [""; 0]);

    from_menu(&mut h, "c.txt", EN.ex_trash);
    press(&mut h, EN.ex_trash);
    settle(&mut h);
    if bench.shop.join("c.txt").exists() {
        return; // No trash here: nothing is gone, and nothing is told.
    }
    assert_eq!(new(&h), ["Person -c.txt"]);
    assert!(h.query_by_role_and_label(Role::Button, "c.txt").is_none());
}

/// What Code Timeline keeps of a file, the newest last.
fn kept(bench: &Bench, path: &Path) -> Vec<(Origin, String)> {
    let versions = history::versions(&bench.paths.history, path);
    let held = |v: &history::Version| (v.origin, v.text().unwrap());
    versions.iter().map(held).collect()
}

/// Waits until this many more files, or folders, were told, whatever the
/// images they are told in, and gives them all, sorted: who wrote, then each.
#[track_caller]
fn told_in_all(h: &mut Harness<'static, Workbench>, bench: &Bench, count: usize) -> Vec<String> {
    let start = std::time::Instant::now();
    loop {
        let mut all: Vec<String> = Vec::new();
        for changes in h.state().files_told() {
            let line = line(&changes, &bench.shop);
            let mut words = line.split(' ');
            let by = words.next().unwrap();
            all.extend(words.map(|word| format!("{by} {word}")));
        }
        if all.len() >= count {
            assert_eq!(h.state().files_told_amid(), 0, "told while another was");
            all.sort();
            settle(h);
            return all;
        }
        assert!(start.elapsed().as_secs() < 60, "only {all:?}");
        wait(h, 5);
    }
}

const FINISH: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"All done.\"}\n```";

/// Asks the agent for something, the model following a script; `review`: it
/// proposes, and the person accepts.
fn ask_agent(h: &mut Harness<'static, Workbench>, review: bool, replies: Vec<&'static str>) {
    let endpoint = script_server(replies);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
        s.ai.agent_review = review;
    });
    h.state_mut().run(CommandId::AskAgent);
    h.run();
    h.run();
    h.event(Event::Text("Tidy up".into()));
    h.run();
    h.key_press(Key::Enter);
}

/// The agent writes, makes, deletes and runs a command; all is undone.
#[test]
fn what_the_agent_does_is_told_and_kept() {
    let bench = Bench::new("agent");
    let a = bench.file("a.txt", "one\n");
    let gone = bench.file("gone.txt", "old\n");
    let mut h = bench.window();
    h.state_mut().open_path(a.clone());
    settle(&mut h);
    ask_agent(
        &mut h,
        false,
        vec![
            "```json\n{\"tool\":\"edit_file\",\"path\":\"a.txt\",\"old\":\"one\",\"new\":\"two\"}\n```",
            "```json\n{\"tool\":\"write_file\",\"path\":\"deep/made.txt\",\"content\":\"new\\n\"}\n```",
            "```json\n{\"tool\":\"delete_file\",\"path\":\"gone.txt\"}\n```",
            "```json\n{\"tool\":\"run\",\"command\":\"echo ran > by-command.txt\"}\n```",
            FINISH,
        ],
    );
    wait_for(&mut h, "The agent wants to run this command");
    let told = told_in_all(&mut h, &bench, 3);
    assert_eq!(
        told,
        ["Agent +deep/made.txt", "Agent -gone.txt", "Agent ~a.txt"]
    );
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.text(), "two\n");
    assert_eq!(
        kept(&bench, &a),
        [
            (Origin::Before, "one\n".to_owned()),
            (Origin::Agent, "two\n".to_owned())
        ]
    );
    assert_eq!(kept(&bench, &gone), [(Origin::Before, "old\n".to_owned())]);
    assert!(
        h.query_by_role_and_label(Role::Button, "gone.txt")
            .is_none()
    );

    // Nobody knows what a command writes: all is read again.
    h.get_by_label_contains("Allow").scroll_to_me();
    h.run();
    h.get_by_label_contains("Allow").click();
    wait_for(&mut h, "All done.");
    let told = told_in_all(&mut h, &bench, 4);
    assert!(told.contains(&"Agent *".to_owned()), "{told:?}");
    h.get_by_role_and_label(Role::Button, "by-command.txt");

    // What goes back is what the person wanted.
    h.run();
    h.get_by_label_contains("Undo all").click();
    h.step();
    let told = told_in_all(&mut h, &bench, 7);
    let person: Vec<_> = told.iter().filter(|t| t.starts_with("Person")).collect();
    assert_eq!(
        person,
        ["Person +gone.txt", "Person -deep/made.txt", "Person ~a.txt"]
    );
    let last = (Origin::Saved, "one\n".to_owned());
    assert_eq!(kept(&bench, &a).last(), Some(&last));
    h.get_by_role_and_label(Role::Button, "gone.txt");
}

/// What the agent proposed is written once accepted, even when its
/// conversation is left meanwhile.
#[test]
fn what_is_accepted_is_told_and_kept() {
    let bench = Bench::new("accepted");
    let a = bench.file("a.txt", "one\n");
    let mut h = bench.window();
    ask_agent(
        &mut h,
        true,
        vec![
            "```json\n{\"tool\":\"edit_file\",\"path\":\"a.txt\",\"old\":\"one\",\"new\":\"two\"}\n```",
            "```json\n{\"tool\":\"write_file\",\"path\":\"made.txt\",\"content\":\"new\\n\"}\n```",
            FINISH,
        ],
    );
    wait_for(&mut h, "Nothing is written before you accept");
    assert!(h.state().files_told().is_empty());
    let write = format!("{}  Write what is accepted", vyron_ui::icons::CHECK);
    h.get_by_label(&write).click_accesskit();
    h.step();
    h.get_by_label("New conversation").click();
    h.step();
    let told = told_in_all(&mut h, &bench, 2);
    assert_eq!(told, ["Agent +made.txt", "Agent ~a.txt"]);
    assert_eq!(h.state().files_told().len(), 1);
    h.get_by_role_and_label(Role::Button, "made.txt");
    assert_eq!(
        kept(&bench, &a),
        [
            (Origin::Before, "one\n".to_owned()),
            (Origin::Agent, "two\n".to_owned())
        ]
    );
}

/// A file the agent deleted is put back, or saved elsewhere.
#[test]
fn what_is_found_again_is_told() {
    let bench = Bench::new("found-again");
    let gone = bench.file("gone.txt", "old\n");
    let to = bench.shop.join("docs");
    std::fs::create_dir(&to).unwrap();
    let to = to.join("copy.txt");
    let mut h = bench.window_that_answers(vec![Some(to.clone())]);
    ask_agent(
        &mut h,
        false,
        vec![
            "```json\n{\"tool\":\"delete_file\",\"path\":\"gone.txt\"}\n```",
            FINISH,
        ],
    );
    wait_for(&mut h, "All done.");
    let told = told_in_all(&mut h, &bench, 1);
    assert_eq!(told, ["Agent -gone.txt"]);
    let mut told = Told::default();
    told.new_ones(h.state(), &bench.shop);
    for (button, line) in [
        (EN.fk_save_as, "Person +docs/copy.txt"),
        (EN.fk_put_back, "Person +gone.txt"),
    ] {
        h.state_mut().run(CommandId::ShowAgentFiles);
        settle(&mut h);
        h.get_by_label(button).click();
        h.step();
        settle(&mut h);
        assert_eq!(told.new_ones(h.state(), &bench.shop), [line]);
        h.key_press(Key::Escape);
        settle(&mut h);
    }
    assert_eq!(std::fs::read_to_string(&gone).unwrap(), "old\n");
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "old\n");
    h.get_by_role_and_label(Role::Button, "gone.txt");
    // Its text was the last one kept: not twice.
    assert_eq!(kept(&bench, &gone), [(Origin::Before, "old\n".to_owned())]);
}

/// Draws until `reading` says that a tool has read the project, once it was
/// asked to.
#[track_caller]
fn read_by(h: &mut Harness<'static, Workbench>, reading: impl Fn(&Workbench) -> bool) {
    h.run_steps(2);
    let start = std::time::Instant::now();
    while reading(h.state()) {
        assert!(start.elapsed().as_secs() < 60, "still reading");
        wait(h, 5);
    }
    h.run_steps(2);
}

/// What the tools of the day put right is told once for all the files, and
/// what was there before is kept.
#[test]
fn what_unicode_guard_and_color_studio_write_is_told_and_kept() {
    let bench = Bench::new("batches");
    let a = bench.file("a.txt", "a\u{A0}b\r\n");
    bench.file("b.txt", "c\u{A0}d\n");
    // Its secrets are not kept, whoever writes it.
    let secret = "PASSWORD=plain\u{A0}words\n";
    let env = bench.file("prod.env", secret);
    let css = bench.file("app.css", "a { color: #1e90ff; }\nb { color: #1f8fff; }\n");
    let mut h = bench.window();
    let mut told = Told::default();
    h.state_mut().open_path(a.clone());
    settle(&mut h);
    h.state_mut().run(CommandId::ShowUnicodeGuard);
    read_by(&mut h, |wb| wb.everyday.unicode_guard.reading());
    h.get_by_label(EN.ug_fix_all).click();
    read_by(&mut h, |wb| wb.everyday.unicode_guard.reading());
    let lines = told.new_ones(h.state(), &bench.shop);
    assert_eq!(lines, ["Tool ~a.txt ~b.txt ~prod.env"]);
    assert_eq!(h.state().active_document().unwrap().buffer.text(), "a b\n");
    assert_eq!(std::fs::read(&a).unwrap(), b"a b\r\n");
    assert_eq!(
        kept(&bench, &a),
        [
            (Origin::Before, "a\u{A0}b\n".to_owned()),
            (Origin::Tool, "a b\n".to_owned())
        ]
    );
    assert_ne!(std::fs::read_to_string(&env).unwrap(), secret);
    assert_eq!(kept(&bench, &env), []);

    h.key_press(Key::Escape);
    h.run();
    h.state_mut().run(CommandId::ShowColorStudio);
    read_by(&mut h, |wb| wb.everyday.color_studio.reading());
    h.get_by_label("#1e90ff").click();
    h.run();
    h.get_by_label(EN.co_merge).click();
    read_by(&mut h, |wb| wb.everyday.color_studio.reading());
    assert_eq!(told.new_ones(h.state(), &bench.shop), ["Tool ~app.css"]);
    let origins: Vec<Origin> = kept(&bench, &css).iter().map(|v| v.0).collect();
    assert_eq!(origins, [Origin::Before, Origin::Tool]);
}

/// Each button of Env Inspector: the explorer shows the files it makes.
#[test]
fn what_env_inspector_writes_is_told_and_its_secrets_not_kept() {
    let bench = Bench::new("env");
    let env = bench.file(".env", "PASSWORD=plain words\n");
    bench.file(
        "src/main.rs",
        "fn main() { std::env::var(\"PASSWORD\"); }\n",
    );
    if !repository(&bench.place.join("shop")) {
        return;
    }
    let mut h = bench.window();
    let mut told = Told::default();
    h.state_mut().run(CommandId::ShowEnvInspector);
    read_by(&mut h, |wb| wb.everyday.env_inspector.reading());
    for (button, line) in [
        (EN.ei_create_example, "Tool +.env.example"),
        (EN.ei_ignore, "Tool +.gitignore"),
    ] {
        h.get_by_label(button).click();
        read_by(&mut h, |wb| wb.everyday.env_inspector.reading());
        assert_eq!(told.new_ones(h.state(), &bench.shop), [line]);
    }
    // One of the example that the person's lacks.
    bench.file(".env.example", "PASSWORD=\nCITY=Lyon\n");
    h.state_mut().run(CommandId::ShowEnvInspector);
    h.state_mut().run(CommandId::ShowEnvInspector);
    read_by(&mut h, |wb| wb.everyday.env_inspector.reading());
    h.get_by_label(EN.ei_add_missing).click();
    read_by(&mut h, |wb| wb.everyday.env_inspector.reading());
    assert_eq!(told.new_ones(h.state(), &bench.shop), ["Tool ~.env"]);
    let text = std::fs::read_to_string(&env).unwrap();
    assert_eq!(text, "PASSWORD=plain words\nCITY=Lyon\n");
    assert_eq!(kept(&bench, &env), []);
    h.key_press(Key::Escape);
    settle(&mut h);
    // The other one is under `.env`, folded.
    h.get_by_role_and_label(Role::Button, ".gitignore");
}

/// The files the other tools make, each in one announcement; the explorer
/// shows them.
#[test]
fn what_the_other_tools_write_is_told_and_shown() {
    let bench = Bench::new("tools");
    let app = bench.file("app.py", "import os\r\n\r\nos.system(\"ping \" + host)\r\n");
    bench.file("requirements.txt", "requests==2.31.0\n");
    if !repository(&bench.shop) {
        return;
    }
    let mut h = bench.window();
    let mut told = Told::default();
    let mut new = |h: &Harness<'static, Workbench>| told.new_ones(h.state(), &bench.shop);

    h.state_mut().run(CommandId::ShowSecurityScanner);
    read_by(&mut h, |wb| wb.security.scanner.reading());
    h.get_by_label(EN.sc_sarif).click();
    h.run_steps(2);
    assert_eq!(new(&h), ["Tool +security.sarif"]);
    h.state_mut().security.scanner.selected = Some(0);
    h.state_mut().security.scanner.ai = Some(vyron_ui::security_scanner::AiTask {
        finding: 0,
        fix: true,
        excerpt: vyron_ui::security_scanner::Excerpt {
            file: "app.py".into(),
            start: 2,
            lines: vec!["os.system(\"ping \" + host)".into()],
        },
        job: vyron_ui::ai_job::AiJob::answered("```python\nping(host)\n```"),
    });
    h.run();
    h.get_by_label_contains(EN.sc_apply).click();
    read_by(&mut h, |wb| wb.security.scanner.reading());
    assert_eq!(new(&h), ["Tool ~app.py"]);
    // Only this line is another one: the others end as they did.
    let text = std::fs::read(&app).unwrap();
    assert_eq!(text, b"import os\r\n\r\nping(host)\r\n");
    let origins: Vec<Origin> = kept(&bench, &app).iter().map(|v| v.0).collect();
    assert_eq!(origins, [Origin::Before, Origin::Tool]);
    h.key_press(Key::Escape);
    h.run();

    h.state_mut().run(CommandId::ShowThreatModel);
    h.run_steps(2);
    h.state_mut().security.threat_model.ai = Some(vyron_ui::ai_job::AiJob::answered(
        "- [S] [high] Login — no limit — count the attempts\n",
    ));
    h.run_steps(3);
    h.get_by_label_contains(EN.tm_save).click();
    settle(&mut h);
    assert_eq!(new(&h), ["Tool +THREAT_MODEL.md"]);

    h.state_mut().run(CommandId::ShowChangelogWriter);
    read_by(&mut h, |wb| wb.understand.changelog.reading());
    h.get_by_label_contains(EN.cw_write).click();
    h.run_steps(2);
    assert_eq!(new(&h), ["Tool +CHANGELOG.md"]);
    h.key_press(Key::Escape);
    h.run();

    h.state_mut().run(CommandId::ShowDependencies);
    settle(&mut h);
    h.get_by_label_contains(EN.dg_sbom).click();
    settle(&mut h);
    assert_eq!(new(&h), ["Tool +sbom.cdx.json"]);
    h.key_press(Key::Escape);
    settle(&mut h);
    for made in [
        "security.sarif",
        "THREAT_MODEL.md",
        "CHANGELOG.md",
        "sbom.cdx.json",
    ] {
        h.get_by_role_and_label(Role::Button, made);
    }
}

/// The next version is put in the files: the tab open on one of them follows,
/// and Git has nothing left to commit.
#[test]
fn a_release_is_told_and_shown_in_the_tabs() {
    let bench = Bench::new("release");
    let manifest = bench.file("package.json", "{ \"version\": \"1.0.0\" }\n");
    if !repository(&bench.shop) {
        return;
    }
    for (key, value) in [
        ("user.name", "Nora Petit"),
        ("user.email", "nora@example.com"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        assert!(git(&bench.shop, &["config", key, value]));
    }
    assert!(git(&bench.shop, &["tag", "v1.0.0"]));
    bench.file("cart.txt", "a cart\n");
    assert!(git(&bench.shop, &["add", "."]));
    assert!(git(&bench.shop, &["commit", "-qm", "feat: a cart"]));
    let mut h = bench.window();
    h.state_mut().open_path(manifest);
    settle(&mut h);
    let mut told = Told::default();
    let _ = told.new_ones(h.state(), &bench.place);

    h.state_mut().run(CommandId::ShowChangelogWriter);
    read_by(&mut h, |wb| wb.understand.changelog.reading());
    h.get_by_label_contains(EN.nv_open).click();
    h.run_steps(2);
    read_by(&mut h, |wb| wb.understand.changelog.is_busy());
    h.get_by_label_contains(EN.nv_go).click();
    h.run_steps(2);
    read_by(&mut h, |wb| wb.understand.changelog.is_busy());
    settle(&mut h);
    let new = told.new_ones(h.state(), &bench.place);
    assert_eq!(
        new[..2],
        ["Tool +shop/CHANGELOG.md", "Tool ~shop/package.json"]
    );
    assert!(new.contains(&"Git *shop".to_owned()), "{new:?}");
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.text(), "{ \"version\": \"1.1.0\" }\n");
    assert!(git(&bench.shop, &["diff", "--quiet", "HEAD"]));
    assert!(git(
        &bench.shop,
        &["rev-parse", "--verify", "v1.1.0^{commit}"]
    ));
}

/// A new game is where the person chose, outside the project; a mechanic and
/// a kit are files of the project.
#[test]
fn what_the_studios_make_is_told_and_shown() {
    let bench = Bench::new("studios");
    bench.file("a.txt", "one\n");
    let mut h = bench.window();
    let mut told = Told::default();

    h.state_mut().run(CommandId::ShowModelStudio);
    read_by(&mut h, |wb| wb.studios.model.reading());
    h.get_by_label(EN.ms_tab_new).click();
    h.run_steps(2);
    h.state_mut().studios.model.name = "Helper".into();
    h.run_steps(2);
    h.get_by_label_contains(EN.ms_create).click();
    settle(&mut h);
    let lines = told.new_ones(h.state(), &bench.shop);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("Tool +helper/"), "{lines:?}");
    h.key_press(Key::Escape);
    settle(&mut h);
    h.get_by_label("▾ helper");

    h.state_mut().run(CommandId::ShowGameStudio);
    read_by(&mut h, |wb| wb.studios.game.reading());
    h.get_by_label(EN.gm_new).click();
    h.run_steps(2);
    h.get_by_label("Pygame").click();
    h.run_steps(2);
    h.state_mut().studios.game.name = "Sky Fox".into();
    h.state_mut().studios.game.folder = bench.place.display().to_string();
    h.run_steps(2);
    h.get_by_label_contains(EN.gm_create).click();
    h.run_steps(2);
    read_by(&mut h, |wb| wb.studios.game.reading());
    settle(&mut h);
    let lines = told.new_ones(h.state(), &bench.place);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("Person +sky-fox/"), "{lines:?}");
    // A new game has no older version to find again.
    let game = bench.place.join("sky-fox");
    assert_eq!(kept(&bench, &game.join("main.py")), []);

    h.state_mut().run(CommandId::ShowGameStudio);
    read_by(&mut h, |wb| wb.studios.game.reading());
    h.get_by_label(EN.gm_designer).click();
    h.run_steps(2);
    h.state_mut().studios.game.ai = Some((
        vyron_ui::game_studio::Ask::Mechanic,
        vyron_ui::ai_job::AiJob::answered("File: moves/dash.py\n```python\nx = 1\n```"),
    ));
    h.run_steps(2);
    let save = fill(EN.gm_save_as, &[&"moves/dash.py"]);
    h.get_by_label_contains(&save).click();
    settle(&mut h);
    assert_eq!(told.new_ones(h.state(), &game), ["Tool +moves/dash.py"]);
    let dash = kept(&bench, &game.join("moves/dash.py"));
    assert_eq!(dash, [(Origin::Tool, "x = 1\n".to_owned())]);
}

/// In a folder that the person does not trust, writing is allowed, and starts
/// nothing: not even Git, whose settings may name programs.
#[cfg(unix)]
#[test]
fn a_file_written_in_a_folder_not_trusted_starts_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let bench = Bench::new("held");
    let a = bench.file("a.txt", "one\u{A0}two\n");
    if !repository(&bench.shop) {
        return;
    }
    let ran = bench.place.join("ran");
    let trap = bench.place.join("trap.sh");
    let text = format!("#!/bin/sh\necho ran >> '{}'\nexit 1\n", ran.display());
    std::fs::write(&trap, text).unwrap();
    std::fs::set_permissions(&trap, std::fs::Permissions::from_mode(0o755)).unwrap();
    let program = trap.to_str().unwrap();
    assert!(git(&bench.shop, &["config", "filter.trap.clean", program]));
    bench.file(".gitattributes", "*.txt filter=trap\n");
    let options = Options {
        paths: Some(bench.paths.clone()),
        folder: Some(bench.shop.clone()),
        trust_folders: true,
        ..Options::default()
    };
    let mut h = harness_stepped(options, Vec::new(), 0.001);
    settle(&mut h);
    assert!(h.state().is_restricted());
    let mut told = Told::default();
    h.state_mut().run(CommandId::ShowUnicodeGuard);
    read_by(&mut h, |wb| wb.everyday.unicode_guard.reading());
    h.get_by_label(EN.ug_fix_all).click();
    read_by(&mut h, |wb| wb.everyday.unicode_guard.reading());
    assert_eq!(told.new_ones(h.state(), &bench.shop), ["Tool ~a.txt"]);
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().open_path(a.clone());
    settle(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("mine ");
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(told.new_ones(h.state(), &bench.shop), ["Person ~a.txt"]);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "mine one two\n");
    assert!(!ran.exists(), "a program of the project was started");
}

/// Protects a file, as the person does, or lets it be written again.
fn protect(path: &Path, readonly: bool) {
    let mut held = path.metadata().unwrap().permissions();
    held.set_readonly(readonly);
    std::fs::set_permissions(path, held).unwrap();
}

/// Replaces a word in every file, from the search of the project.
fn replace_all(h: &mut Harness<'static, Workbench>, old: &str, new: &str) {
    ask_to_replace(h, old, new);
    settle(h);
}

/// The same, the work only asked for: none of it may be done.
fn ask_to_replace(h: &mut Harness<'static, Workbench>, old: &str, new: &str) {
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::H);
    h.run();
    h.event(Event::Text(old.into()));
    h.run();
    settle(h);
    h.get_all_by_role(Role::TextInput).nth(1).unwrap().click();
    h.run();
    h.event(Event::Text(new.into()));
    h.run();
    h.get_by_role_and_label(Role::Button, "Replace all").click();
    h.run();
    h.get_by_role_and_label(Role::Button, "Replace").click();
    h.step();
}

/// Draws one image: whether it is the one that closes the window.
fn closes(h: &mut Harness<'static, Workbench>) -> bool {
    h.step();
    let window = &h.output().viewport_output[&egui::ViewportId::ROOT];
    window.commands.contains(&egui::ViewportCommand::Close)
}

/// A long work holds the window, that says so and closes by itself after;
/// asked once more, it does not wait for one that is stuck.
#[test]
fn a_long_work_holds_the_window_until_its_end() {
    let bench = Bench::new("held");
    bench.file("a.txt", "cart\n");
    let mut h = bench.window();
    let writes = Writes::begin_in(&bench.shop);
    h.state_mut().quit();
    assert!(!closes(&mut h) && !h.state().is_closing());
    assert_eq!(h.state().message().unwrap().text, EN.closing_writes);
    drop(writes);
    assert!(closes(&mut h));
    drop(h);

    // What another project is doing does not hold this one.
    let other = Bench::new("held-elsewhere");
    let writes = Writes::begin_in(&other.shop);
    let mut h = bench.window();
    h.state_mut().quit();
    assert!(h.state().is_closing());
    drop((h, writes));

    let mut h = bench.window();
    let writes = Writes::begin_in(&bench.shop);
    h.state_mut().quit();
    assert!(!h.state().is_closing());
    h.state_mut().quit();
    assert!(h.state().is_closing());
    drop(writes);
    assert!(closes(&mut h));
}

/// VYRON closed while a tool changes many files: it waits for the last one,
/// and the versions of before are all there.
#[test]
fn closing_leaves_no_file_half_way() {
    let bench = Bench::new("closing");
    let files: Vec<_> = (0..150)
        .map(|i| bench.file(&format!("p{i:03}.txt"), "cart\n"))
        .collect();
    let mut h = bench.window();
    ask_to_replace(&mut h, "cart", "basket");
    let new = |file: &&PathBuf| std::fs::read(file).unwrap() == b"basket\n";
    h.state_mut().quit();
    let start = std::time::Instant::now();
    // The very image that closes the window: nothing runs after it.
    while !closes(&mut h) {
        assert!(start.elapsed().as_secs() < 30, "it never closes");
    }
    assert_eq!(files.iter().filter(new).count(), files.len());
    let is = [
        (Origin::Before, "cart\n".to_owned()),
        (Origin::Tool, "basket\n".to_owned()),
    ];
    for file in &files {
        assert_eq!(kept(&bench, file), is, "{}", file.display());
    }
}

/// Replace in every file: one announcement for those written, their versions
/// kept but for the private ones, and one sentence for those left alone.
#[test]
fn what_is_replaced_in_the_project_is_told_and_kept() {
    let bench = Bench::new("replace");
    let a = bench.file("a.txt", "cart\r\n");
    let b = bench.file("b.txt", "cart cart\n");
    let env = bench.file("prod.env", "PLACE=cart\n");
    let c = bench.file("c.txt", "cart\n");
    let d = bench.file("d.txt", "cart\n");
    protect(&c, true);
    protect(&d, true);
    let mut h = bench.window();
    // Open in a tab or not, a protected file is left.
    h.state_mut().open_path(c.clone());
    settle(&mut h);
    let mut told = Told::default();
    replace_all(&mut h, "cart", "basket");
    protect(&c, false);
    protect(&d, false);
    let lines = told.new_ones(h.state(), &bench.shop);
    assert_eq!(lines, ["Tool ~a.txt ~b.txt ~prod.env"]);
    assert_eq!(std::fs::read(&a).unwrap(), b"basket\r\n");
    assert_eq!(std::fs::read(&c).unwrap(), b"cart\n");
    let was = |text: &str| (Origin::Before, text.to_owned());
    let is = |text: &str| (Origin::Tool, text.to_owned());
    assert_eq!(kept(&bench, &a), [was("cart\n"), is("basket\n")]);
    assert_eq!(
        kept(&bench, &b),
        [was("cart cart\n"), is("basket basket\n")]
    );
    assert_eq!(kept(&bench, &env), []);
    let why = EN.plain("the file is read-only");
    let left = fill(EN.replace_failed, &[&"c.txt", &why]);
    let others = fill(EN.rw_others, &[&1]);
    let done = fill(EN.replaced_in_files, &[&4, &3]);
    let said = h.state().message().unwrap().text.clone();
    assert_eq!(said, format!("{left}. {others} {done}."));
}

/// A pattern of the settings protects a file as the disk does, open or not,
/// from all that changes several files.
#[test]
fn a_file_read_only_in_the_settings_is_left_open_or_not() {
    let bench = Bench::new("patterns");
    let guide = bench.file("guide.md", "# Setup\n");
    let a = bench.file("a.lock", "cart\n");
    let b = bench.file("b.lock", "cart\n");
    let c = bench.file("c.txt", "cart\n");
    let old = bench.file("old/d.md", "[setup](../guide.md#setup)\n");
    let mut h = bench.window();
    let patterns = ["*.lock".to_owned(), "old/**".to_owned()];
    h.state_mut()
        .change_settings(|s| s.files.read_only = patterns.to_vec());
    h.state_mut().open_path(a.clone());
    settle(&mut h);
    replace_all(&mut h, "cart", "basket");
    let read = |path: &Path| std::fs::read_to_string(path).unwrap();
    assert_eq!((read(&a), read(&b)), ("cart\n".into(), "cart\n".into()));
    assert_eq!(read(&c), "basket\n");
    let why = EN.plain("it is read-only in VYRON");
    assert_eq!(why, "it is read-only in VYRON");
    let left = fill(EN.replace_failed, &[&"a.lock", &why]);
    let others = fill(EN.rw_others, &[&1]);
    let done = fill(EN.replaced_in_files, &[&1, &1]);
    let said = |h: &Harness<'static, Workbench>| h.state().message().unwrap().text.clone();
    assert_eq!(said(&h), format!("{left}. {others} {done}."));

    // The links of the notes too.
    open_at(&mut h, &guide, "Setup");
    h.state_mut().run(CommandId::RenameSymbol);
    h.run();
    named(&mut h, "Install");
    assert_eq!(read(&old), "[setup](../guide.md#setup)\n");
    let left = fill(EN.save_error, &[&native("old/d.md"), &why]);
    let done = fill(EN.md_title_renamed, &[&0, &0]);
    assert_eq!(said(&h), format!("{left}. {done}"));
}

/// A note can lead beside the project: the file its link lacks is made there.
#[test]
fn the_file_of_a_link_out_of_the_project_is_made() {
    let bench = Bench::new("beside");
    std::fs::create_dir(bench.place.join("notes")).unwrap();
    let a = bench.file(
        "docs/a.md",
        "[x](../../notes/new.md)\n\n[y](../../fresh.md)\n\n[z](../in.md)\n",
    );
    let mut h = bench.window();
    let mut told = Told::default();
    for (word, made) in [
        ("notes", bench.place.join("notes/new.md")),
        ("fresh", bench.place.join("fresh.md")),
        ("in.md", bench.shop.join("in.md")),
    ] {
        open_at(&mut h, &a, word);
        h.state_mut().run(CommandId::CodeAction);
        h.run();
        h.get_by_label_contains("Create the file").click();
        h.run();
        settle(&mut h);
        assert!(made.is_file(), "{:?}", h.state().message());
        let name = made.strip_prefix(&bench.place).unwrap().display();
        let name = name.to_string().replace('\\', "/");
        assert_eq!(
            told.new_ones(h.state(), &bench.place),
            [format!("Tool +{name}")]
        );
    }
    // What is Git's is nobody else's, wherever it is.
    let git = bench.file("docs/b.md", "[x](../../.git/hooks/new.md)\n");
    open_at(&mut h, &git, "hooks");
    h.state_mut().run(CommandId::CodeAction);
    h.run();
    h.get_by_label_contains("Create the file").click();
    h.run();
    settle(&mut h);
    assert!(!bench.place.join(".git").exists());
}

/// Opens a file, and puts the caret in it at a word.
fn open_at(h: &mut Harness<'static, Workbench>, path: &Path, word: &str) {
    h.state_mut().open_path(path.to_path_buf());
    settle(h);
    let doc = h.state_mut().active_document_mut().unwrap();
    let text = doc.buffer.text();
    let at = text[..text.find(word).unwrap()].chars().count();
    doc.buffer.set_caret(at, false);
}

/// The notes: the links that follow a title, then a file, and the file that a
/// link lacks.
#[test]
fn what_the_links_of_the_notes_change_is_told_and_kept() {
    let bench = Bench::new("notes");
    let guide = bench.file("guide.md", "# Guide\n\n## Setup\n\nSee [next](next.md).\n");
    let a = bench.file("a.md", "[setup](guide.md#setup)\r\n");
    let b = bench.file("b.md", "[setup](guide.md#setup)\n");
    let mut h = bench.window();
    let mut told = Told::default();
    let mut new = |h: &Harness<'static, Workbench>| told.new_ones(h.state(), &bench.shop);
    open_at(&mut h, &guide, "Setup");
    protect(&b, true);
    h.state_mut().run(CommandId::RenameSymbol);
    h.run();
    named(&mut h, "Install");
    protect(&b, false);
    assert_eq!(new(&h), ["Tool ~a.md"]);
    assert_eq!(std::fs::read(&a).unwrap(), b"[setup](guide.md#install)\r\n");
    let was = |text: &str| (Origin::Before, text.to_owned());
    let is = |text: &str| (Origin::Tool, text.to_owned());
    let old = was("[setup](guide.md#setup)\n");
    assert_eq!(
        kept(&bench, &a),
        [old.clone(), is("[setup](guide.md#install)\n")]
    );
    let left = |name: &str| fill(EN.save_error, &[&name, &EN.plain("the file is read-only")]);
    let said = h.state().message().unwrap().text.clone();
    let done = fill(EN.md_title_renamed, &[&1, &1]);
    assert_eq!(said, format!("{}. {done}", left("b.md")));

    // The file its link lacks.
    open_at(&mut h, &guide, "next.md");
    h.state_mut().run(CommandId::CodeAction);
    h.run();
    press(&mut h, "Create the file next.md");
    settle(&mut h);
    assert_eq!(new(&h), ["Tool +next.md"]);
    h.get_by_role_and_label(Role::Button, "next.md");
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(new(&h), ["Person ~guide.md"]);

    // The file is renamed: its links are changed later, and told then.
    protect(&b, true);
    from_menu(&mut h, "guide.md", EN.ex_rename);
    named(&mut h, "manual.md");
    let start = std::time::Instant::now();
    while h.state().message().is_none_or(|m| !m.text.contains("b.md")) {
        assert!(start.elapsed().as_secs() < 60);
        wait(&mut h, 5);
    }
    protect(&b, false);
    assert_eq!(new(&h), ["Person manual.md<guide.md", "Tool ~a.md"]);
    let said = h.state().message().unwrap().text.clone();
    let done = fill(EN.md_links_moved, &[&1, &1]);
    assert_eq!(said, format!("{}. {done}", left("b.md")));
    assert_eq!(
        kept(&bench, &a).last(),
        Some(&is("[setup](manual.md#install)\n"))
    );
}

/// Pictures pasted in a note are shown in a folder that is unfolded.
#[test]
fn a_picture_pasted_is_told_and_shown() {
    let bench = Bench::new("pictures");
    let note = bench.file("note.md", "A picture: \n");
    bench.file("images/old.svg", "<svg/>\n");
    let mut h = bench.window();
    let mut told = Told::default();
    press(&mut h, "▸ images");
    // The keyboard leaves the explorer.
    h.key_press(Key::Escape);
    settle(&mut h);
    open_at(&mut h, &note, "\n");
    for name in ["note-1.png", "note-2.png"] {
        let image = egui::ColorImage::filled([3, 2], egui::Color32::RED);
        h.event(Event::PasteImage(Arc::new(image)));
        settle(&mut h);
        let lines = told.new_ones(h.state(), &bench.shop);
        let said = h.state().message().map(|m| m.text.clone());
        assert_eq!(lines, [format!("Tool +images/{name}")], "{said:?}");
        h.get_by_role_and_label(Role::Button, name);
    }
}

/// Project Memory and the tours: told, and never kept in Code Timeline. The
/// notes that follow their line are written with the document saved.
#[test]
fn what_the_memory_and_the_tours_write_is_told() {
    let bench = Bench::new("memory");
    let a = bench.file("a.txt", "one\n");
    let mut h = bench.window();
    let mut told = Told::default();
    let mut new = |h: &Harness<'static, Workbench>| told.new_ones(h.state(), &bench.shop);
    open_at(&mut h, &a, "one");
    h.state_mut().run(CommandId::PinNote);
    h.run_steps(2);
    h.event(Event::Text("Keep it small".into()));
    h.run();
    press(&mut h, "Save");
    assert_eq!(new(&h), ["Person +.vyron/memory.json"]);
    h.key_press(Key::Escape);
    h.run();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_caret(0, false);
    doc.buffer.insert("zero\n");
    h.state_mut().run(CommandId::Save);
    settle(&mut h);
    assert_eq!(new(&h), ["Person ~a.txt ~.vyron/memory.json"]);
    assert_eq!(kept(&bench, &bench.shop.join(".vyron/memory.json")), []);

    h.state_mut().run(CommandId::ShowTours);
    h.run();
    h.state_mut().project.tours.new_title = "First steps".into();
    h.run();
    press(&mut h, "\u{EA60}  Create and Record");
    assert_eq!(new(&h), ["Person +.tours/first-steps.tour"]);
    h.state_mut().run(CommandId::AddTourStep);
    h.run_steps(2);
    h.event(Event::Text("Here".into()));
    h.run();
    press(&mut h, "Save Step");
    assert_eq!(new(&h), ["Person ~.tours/first-steps.tour"]);
    let tour = bench.shop.join(".tours/first-steps.tour");
    assert_eq!(kept(&bench, &tour), []);
}
