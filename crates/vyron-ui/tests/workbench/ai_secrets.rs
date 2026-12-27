//! No secret leaves for a model, by any way to one: each feature is run as
//! a person would, against a model of the test, and what it received is
//! read. Where the answer becomes code, the real secret is back in it.

use crate::common::*;
use base64::Engine;
use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable, by};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vyron_core::i18n::fill;
use vyron_core::{CommandId, Locale, Strings};
use vyron_ui::{Options, Workbench};

type Window = egui_kittest::Harness<'static, Workbench>;
type Seen = Arc<Mutex<Vec<String>>>;

/// A password made here: no file of VYRON holds one.
fn password() -> String {
    ["Zq8v/Rt", "2pLx91"].concat()
}

fn t() -> &'static Strings {
    Locale::En.strings()
}

/// Whether what was sent holds the secret, as it is or encoded.
fn holds(sent: &str, secret: &str) -> bool {
    let engine = &base64::engine::general_purpose::STANDARD;
    // Base64 changes with what stands before: the middle of each shift.
    let shifted = |n: usize| {
        let text = engine.encode(format!("{}{secret}", "a".repeat(n)));
        text[4..text.len() - 4].to_owned()
    };
    sent.contains(secret)
        || (0..3).any(|n| sent.contains(&shifted(n)))
        || sent.contains(&secret.replace('/', "%2F"))
}

/// A window that asks a model of the test, which gives this answer.
fn window(answer: &'static str, folder: Option<&Path>) -> (Window, Seen) {
    let (endpoint, seen) = model_server(answer);
    let folders = folder.map(|f| Some(f.to_path_buf())).into_iter().collect();
    let mut h = harness(Options::default(), folders);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    if folder.is_some() {
        h.state_mut().run(CommandId::OpenFolder);
        settle(&mut h);
    }
    (h, seen)
}

/// A new document that holds this text.
fn write(h: &mut Window, text: &str) {
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Paste(text.into()));
    h.run();
}

fn text(h: &Window) -> String {
    h.state().active_document().unwrap().buffer.text()
}

/// The questions the model received.
fn sent(seen: &Seen) -> Vec<String> {
    let seen = seen.lock().unwrap();
    seen.iter()
        .filter(|r| r.starts_with("POST"))
        .cloned()
        .collect()
}

/// Draws until this is so.
#[track_caller]
fn wait(h: &mut Window, what: &str, ok: impl Fn(&Window) -> bool) {
    let start = Instant::now();
    while !ok(h) {
        assert!(start.elapsed() < Duration::from_secs(15), "{what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Waits for so many questions, and checks that none holds the secret.
#[track_caller]
fn asked(h: &mut Window, seen: &Seen, count: usize, secret: &str) -> String {
    wait(h, "no question came", |_| sent(seen).len() >= count);
    // The question may leave in the frame of the click: what is on the screen
    // is drawn before it, its buttons not greyed yet.
    h.step();
    let all = sent(seen).join("\n");
    assert!(!holds(&all, secret), "{all}");
    all
}

/// Asks the AI to change what is selected.
fn edit(h: &mut Window, instruction: &str) {
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::I);
    h.run_steps(3);
    h.event(Event::Text(instruction.into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
}

/// Whether the change of the AI can be accepted.
fn offered(h: &Window) -> bool {
    h.query(by().label_contains(t().ai_accept))
        .is_some_and(|a| !a.accesskit_node().is_disabled())
}

fn shows(h: &Window, label: &str) -> bool {
    h.query(by().label_contains(label)).is_some()
}

#[test]
fn a_change_gives_the_real_secret_back() {
    let (mut h, seen) = window(
        "```python\npassword = \"VYRON_SECRET_1_KEEP\"  # of Nora\nretries = 3\n```",
        None,
    );
    let secret = password();
    let line = format!("password = \"{secret}\"\n");
    write(&mut h, &format!("import shop\n{line}shop.open()\n"));
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.select(12, 14);
    // Said again by the person: hidden there too.
    edit(&mut h, &format!("say whose {secret} is"));
    wait(&mut h, "no change came", offered);
    let all = asked(&mut h, &seen, 1, &secret);
    assert!(all.contains("say whose VYRON_SECRET_1_KEEP is"), "{all}");
    assert!(!shows(&h, t().ai_secret_gone));
    h.get(by().label_contains(t().ai_accept)).click();
    h.run();
    assert_eq!(
        text(&h),
        format!("import shop\npassword = \"{secret}\"  # of Nora\nretries = 3\nshop.open()\n")
    );
}

#[test]
fn a_change_that_lost_the_secret_is_not_offered() {
    for answer in [
        "```python\npassword = \"••••\"\nretries = 3\n```",
        "```python\npassword = \"VYRON_SECRET_2_KEEP\"\nretries = 3\n```",
        "```python\npassword = \"VYRON_SECRET_1\"\nretries = 3\n```",
        "```python\npassword = \"********\"\nretries = 3\n```",
    ] {
        let (mut h, seen) = window(answer, None);
        let secret = password();
        let before = format!("password = \"{secret}\"\n");
        write(&mut h, &before);
        h.state_mut().run(CommandId::SelectAll);
        edit(&mut h, "add the retries");
        wait(&mut h, "nothing was said", |h| shows(h, t().ai_secret_lost));
        asked(&mut h, &seen, 1, &secret);
        assert!(!offered(&h), "{answer}");
        h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
        h.run_steps(3);
        assert_eq!(text(&h), before, "{answer}");
    }
}

#[test]
fn a_change_that_leaves_the_line_of_the_secret_out_says_so() {
    let (mut h, seen) = window("```python\nretries = 3\n```", None);
    let secret = password();
    write(&mut h, &format!("password = \"{secret}\"\nretries = 2\n"));
    h.state_mut().run(CommandId::SelectAll);
    edit(&mut h, "three retries");
    wait(&mut h, "no change came", offered);
    asked(&mut h, &seen, 1, &secret);
    assert!(shows(&h, t().ai_secret_gone));
}

#[test]
fn a_suggestion_gives_the_real_secret_back() {
    let (mut h, seen) = window("\"VYRON_SECRET_1_KEEP\")", None);
    let secret = password();
    let code = format!("password = \"{secret}\"\nconnect(");
    write(&mut h, &code);
    h.state_mut().run(CommandId::SuggestCode);
    let (_, ghost) = wait_for_ghost(&mut h);
    assert_eq!(ghost, format!("\"{secret}\")"));
    let all = asked(&mut h, &seen, 1, &secret);
    assert!(all.contains("connect(<CURSOR>"), "{all}");
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(text(&h), format!("{code}\"{secret}\")"));
}

#[test]
fn a_key_cut_by_what_a_suggestion_sends_does_not_leave() {
    let (mut h, seen) = window("1", None);
    let kind = "RSA PRIVATE KEY";
    // Longer than what goes: its beginning is out of it.
    let body = format!("{}\n", "MIIEq7Zx+/9A".repeat(5)).repeat(150);
    write(
        &mut h,
        &format!("-----BEGIN {kind}-----\n{body}Qh4=\n-----END {kind}-----\nretries = "),
    );
    h.state_mut().run(CommandId::SuggestCode);
    wait(&mut h, "no question came", |_| !sent(&seen).is_empty());
    let all = sent(&seen).join("\n");
    assert!(!all.contains("Zx+/9A"), "{all}");
    assert!(all.contains("retries = <CURSOR>"), "{all}");
}

#[test]
fn a_question_sends_no_secret_typed_or_known_from_a_file() {
    let (mut h, seen) = window("Use it:\n\n```python\npassword = \"••••\"\n```\n", None);
    let secret = password();
    let code = format!("password = \"{secret}\"\n");
    write(&mut h, &code);
    h.state_mut().run(CommandId::AskAssistant);
    h.run_steps(3);
    h.event(Event::Text(format!("Why is {secret} refused?")));
    h.run_steps(2);
    h.key_press(Key::Enter);
    let all = asked(&mut h, &seen, 1, &secret);
    assert!(all.contains("Why is •••• refused?"), "{all}");
    // Nor in what goes again with the next question.
    let insert = |h: &Window| shows(h, t().ai_insert);
    wait(&mut h, "no answer", insert);
    wait(&mut h, "still writing", |h| {
        h.query(by().label_contains(t().ai_stop)).is_none()
    });
    // Its dots do not take the place of a secret.
    h.state_mut().run(CommandId::SelectAll);
    h.get(by().label_contains(t().ai_insert)).click();
    h.run_steps(3);
    assert_eq!(text(&h), code);
    h.state_mut().run(CommandId::AskAssistant);
    h.run_steps(3);
    h.event(Event::Text("And then?".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    let all = asked(&mut h, &seen, 2, &secret);
    assert!(all.contains("And then?"), "{all}");
}

/// The lines changed use a function of another file: it goes with them, once,
/// without its secrets, and the person sees it. What only has the same name
/// in another language does not go.
#[test]
fn a_change_takes_with_it_what_its_lines_use() {
    let dir = temp("edit-beside");
    let secret = password();
    let shop = "from cart import price_of\n\ndef total(items):\n    return sum(price_of(i) for i in items)\n";
    std::fs::write(dir.join("shop.py"), shop).unwrap();
    let cart = format!(
        "import os\n\ndef price_of(item):\n    password = \"{secret}\"\n    return item.price\n\ndef not_used():\n    return 'nothing'\n"
    );
    std::fs::write(dir.join("cart.py"), cart).unwrap();
    std::fs::write(
        dir.join("cart.lua"),
        "function price_of(item)\n  return 'lua'\nend\n",
    )
    .unwrap();
    let (mut h, seen) = window(
        "```python\ndef total(items):\n    return 0\n```",
        Some(&dir),
    );
    let file = std::fs::canonicalize(dir.join("shop.py")).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    h.state_mut().run(CommandId::SelectAll);
    edit(&mut h, "Return zero");
    let all = asked(&mut h, &seen, 1, &secret);
    let body = all.replace("\\n", "\n");
    assert!(body.contains("Defined in cart.py:3"), "{body}");
    assert_eq!(body.matches("return item.price").count(), 1, "{body}");
    assert!(!body.contains("return 'nothing'") && !body.contains("return 'lua'"));
    wait(&mut h, "no change", offered);
    let told = fill(t().sent_parts, &[&2]);
    h.get(by().label_contains(&told)).click();
    h.run_steps(6);
    assert!(shows(
        &h,
        &fill(t().sent_row, &[&"cart.py:3", &t().sent_used])
    ));
    assert!(shows(
        &h,
        &fill(t().sent_row, &[&"shop.py", &t().sent_around])
    ));
    let _ = std::fs::remove_dir_all(dir);
}

/// A suggestion does not wait for the index of the project: the first may go
/// without what the lines use, those after it have it. Its mark tells what
/// went.
#[test]
fn a_suggestion_takes_with_it_what_the_lines_before_it_use() {
    let dir = temp("suggest-beside");
    let secret = password();
    let shop = "from cart import price_of\n\ndef total(items):\n    first = price_of(items[0])\n    return ";
    std::fs::write(dir.join("shop.py"), shop).unwrap();
    let cart = format!(
        "def price_of(item):\n    password = \"{secret}\"\n    return item.price\n\ndef not_used():\n    return 'nothing'\n"
    );
    std::fs::write(dir.join("cart.py"), cart).unwrap();
    let (mut h, seen) = window("first", Some(&dir));
    let file = std::fs::canonicalize(dir.join("shop.py")).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    let end = shop.chars().count();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_caret(end, false);
    let mut body = String::new();
    for n in 1..=50 {
        h.state_mut().run(CommandId::SuggestCode);
        let (at, text) = wait_for_ghost(&mut h);
        assert_eq!((at, text.as_str()), (end, "first"));
        let all = asked(&mut h, &seen, n, &secret);
        body = all.replace("\\n", "\n");
        if body.contains("Defined in cart.py:1") {
            break;
        }
        assert_eq!(told(&h), [fill(t().sent_inline, &[&1]), around()]);
        h.key_press(Key::Escape);
        h.run_steps(3);
    }
    assert_eq!(body.matches("return item.price").count(), 1, "{body}");
    assert!(body.contains("    return <CURSOR>"), "{body}");
    assert!(!body.contains("return 'nothing'"), "{body}");
    let used = row("cart.py:1", t().sent_used, 3);
    assert_eq!(told(&h), [fill(t().sent_inline, &[&2]), around(), used]);
    let _ = std::fs::remove_dir_all(dir);

    fn told(h: &Window) -> Vec<String> {
        let view = &h.state().active_document().unwrap().view;
        view.ghost_note.lines().map(str::to_owned).collect()
    }
    fn around() -> String {
        row("shop.py", t().sent_around, 5)
    }
    fn row(path: &str, why: &str, lines: usize) -> String {
        let lines = fill(t().sent_lines, &[&lines, &lines]);
        fill(t().sent_row, &[&path, &format!("{why} · {lines}")])
    }
}

/// Asks this about two lines that use a function of another file, and looks at
/// what goes: all it always had (the lines, the rules, the question), and that
/// function, each once. The person sees all of it.
fn goes_with_what_it_uses(name: &str, command: CommandId, answer: &'static str) {
    let dir = temp(name);
    let secret = password();
    let shop = "from cart import price_of\n\ndef total(items):\n    return sum(price_of(i) for i in items)\n";
    std::fs::write(dir.join("shop.py"), shop).unwrap();
    let cart = format!(
        "import os\n\ndef price_of(item):\n    password = \"{secret}\"\n    return item.price\n\ndef not_used():\n    return 'nothing'\n"
    );
    std::fs::write(dir.join("cart.py"), cart).unwrap();
    std::fs::write(dir.join("AGENTS.md"), "Two spaces.\n").unwrap();
    let (mut h, seen) = window(answer, Some(&dir));
    let file = std::fs::canonicalize(dir.join("shop.py")).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    h.state_mut().run(CommandId::SelectAll);
    h.state_mut().run(command);
    h.run_steps(3);
    h.event(Event::Text("What does it do?".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    let all = asked(&mut h, &seen, 1, &secret);
    let body = all.replace("\\n", "\n");
    for had in ["return sum(price_of(i)", "Two spaces.", "What does it do?"] {
        assert_eq!(body.matches(had).count(), 1, "{had}: {body}");
    }
    assert!(body.contains("Defined in cart.py:3"), "{body}");
    assert!(body.contains("return item.price") && !body.contains("return 'nothing'"));
    let told = fill(t().sent_asked, &[&3]);
    wait(&mut h, "nothing told", |h| shows(h, &told));
    h.run_steps(4);
    h.get(by().label_contains(&told)).click();
    h.run_steps(6);
    for (path, why) in [
        ("cart.py:3", t().sent_used),
        ("shop.py · lines 1–5", t().sent_joined),
        ("AGENTS.md", t().sent_rules),
    ] {
        assert!(shows(&h, &fill(t().sent_row, &[&path, &why])), "{path}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_question_takes_with_it_what_the_lines_joined_use() {
    let answer = "It adds the prices.";
    goes_with_what_it_uses("ask-beside", CommandId::AskAssistant, answer);
}

#[test]
fn a_task_of_the_agent_takes_with_it_what_the_lines_use() {
    let answer = "```json\n{\"tool\":\"finish\",\"summary\":\"It adds the prices.\"}\n```";
    goes_with_what_it_uses("agent-beside", CommandId::AskAgent, answer);
}

/// The problem reported in the lines changed, what the team wrote down about
/// their file and its rules go too; a problem elsewhere in the file does not.
#[test]
fn a_change_knows_the_problems_and_the_memory_of_its_lines() {
    let dir = temp("edit-known");
    std::fs::create_dir_all(dir.join(".vyron")).unwrap();
    let secret = password();
    let memory = format!(
        r#"{{"version":1,"entries":[
            {{"id":1,"kind":"warning","title":"Never rename the shop","body":"password = '{secret}'","pin":{{"file":"shop.json","line":1,"code":"{{"}}}},
            {{"id":2,"kind":"decision","title":"About the cart","pin":{{"file":"cart.json","line":1,"code":"{{"}}}}
        ]}}"#
    );
    std::fs::write(dir.join(".vyron/memory.json"), memory).unwrap();
    std::fs::write(dir.join("AGENTS.md"), "Two spaces.\n").unwrap();
    std::fs::write(
        dir.join("shop.json"),
        "{\n  \"open\": tru,\n  \"name\": 3\n}\n",
    )
    .unwrap();
    let (mut h, seen) = window("```json\n  \"open\": true,\n```", Some(&dir));
    let file = std::fs::canonicalize(dir.join("shop.json")).unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    h.run_steps(4);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.select(2, 2 + "  \"open\": tru,\n".len());
    edit(&mut h, "Repair this line");
    let all = asked(&mut h, &seen, 1, &secret);
    assert!(all.contains("Problems reported in these lines"), "{all}");
    assert!(all.contains("shop.json:2:"), "{all}");
    assert!(all.contains("Never rename the shop") && !all.contains("About the cart"));
    assert!(all.contains("Two spaces."));
    wait(&mut h, "no change", offered);
    h.get(by().label_contains(&fill(t().sent_parts, &[&4])))
        .click();
    h.run_steps(6);
    for why in [t().sent_reported, t().sent_remembered, t().sent_around] {
        assert!(
            shows(&h, &fill(t().sent_row, &[&"shop.json", &why])),
            "{why}"
        );
    }
    assert!(shows(
        &h,
        &fill(t().sent_row, &[&"AGENTS.md", &t().sent_rules])
    ));
    // The change left, what went is not shown any more.
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!shows(&h, t().sent_reported));
    // Another line of the file: its problem is not told.
    let doc = h.state_mut().active_document_mut().unwrap();
    let last = doc.buffer.rope().line_to_char(2);
    doc.buffer.select(last, last + 5);
    edit(&mut h, "Say four");
    asked(&mut h, &seen, 2, &secret);
    let said = sent(&seen).pop().unwrap();
    assert!(!said.contains("Problems reported in these lines"), "{said}");
    let _ = std::fs::remove_dir_all(dir);
}

/// More lines than the model takes: said at once, nothing is sent.
#[test]
fn lines_too_long_for_the_model_are_not_sent() {
    let (mut h, _) = window("```\nx\n```", None);
    h.state_mut()
        .change_settings(|s| s.ai.provider = "pollinations".into());
    write(&mut h, &"let price = 3;\n".repeat(2_000));
    h.state_mut().run(CommandId::SelectAll);
    edit(&mut h, "Make it shorter");
    assert!(shows(&h, &fill(t().sent_too_long, &[&30_000, &16_000])));
}

/// A repository with changes not committed: a secret in the code, and a
/// private file. None without Git here.
fn changed(name: &str) -> Option<std::path::PathBuf> {
    let dir = temp(name);
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args(["-c", "user.name=Nora Petit"])
            .args(["-c", "user.email=nora@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    std::fs::write(dir.join("shop.py"), "open()\n").unwrap();
    std::fs::write(dir.join(".env"), "CITY=Lyon\n").unwrap();
    if !git(&["init", "-q"]) {
        return None;
    }
    assert!(git(&["add", "-A"]) && git(&["commit", "-q", "-m", "First"]));
    let code = format!("password = \"{}\"\nopen()\n", password());
    std::fs::write(dir.join("shop.py"), code).unwrap();
    std::fs::write(dir.join(".env"), "CITY=Grenoble\n").unwrap();
    Some(dir)
}

#[test]
fn the_commit_message_the_review_and_the_changes_named_send_no_secret() {
    let Some(dir) = changed("secret-diff") else {
        return; // No git here.
    };
    let (mut h, seen) = window("feat: a VYRON_SECRET_1_KEEP", Some(&dir));
    let secret = password();
    h.state_mut().run(CommandId::WriteCommitMessage);
    let all = asked(&mut h, &seen, 1, &secret);
    assert!(all.contains("password = "), "{all}");
    // The private file changed: said, without its lines.
    assert!(all.contains("+++ b/.env"), "{all}");
    assert!(!all.contains("Lyon") && !all.contains("Grenoble"), "{all}");
    // What is written never has a secret put back.
    wait(&mut h, "no message", |h| {
        !h.state().commit_message_draft().is_empty()
    });
    assert_eq!(
        h.state().commit_message_draft(),
        "feat: a VYRON_SECRET_1_KEEP"
    );
    // What it was written from is told with it, and goes with it: one
    // written by hand after a commit comes from nothing sent.
    h.state_mut().run(CommandId::ShowGit);
    h.run_steps(3);
    let told = fill(t().sent_files, &[&1, &2]);
    assert!(shows(&h, &told));
    let field = by()
        .role(egui::accesskit::Role::MultilineTextInput)
        .predicate(|n| n.value().as_deref() == Some("feat: a VYRON_SECRET_1_KEEP"));
    h.get(field).focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Delete);
    h.run_steps(3);
    assert_eq!(h.state().commit_message_draft(), "");
    h.event(Event::Text("By hand".into()));
    h.run_steps(3);
    assert_eq!(h.state().commit_message_draft(), "By hand");
    assert!(!shows(&h, &told));

    h.state_mut().run(CommandId::ShowAiReview);
    h.run_steps(3);
    h.get(by().label_contains(t().ax_review_ask)).click();
    let all = asked(&mut h, &seen, 2, &secret);
    assert!(!all.contains("Lyon") && !all.contains("Grenoble"), "{all}");
    h.key_press(Key::Escape);
    h.run_steps(3);

    h.state_mut().run(CommandId::AskAssistant);
    h.run_steps(3);
    h.event(Event::Text(format!("Is @{} fine?", t().ai_at_diff)));
    h.run_steps(2);
    h.key_press(Key::Enter);
    let all = asked(&mut h, &seen, 3, &secret);
    assert!(!all.contains("Lyon") && !all.contains("Grenoble"), "{all}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Many show the changes with a program of their own, set in Git: the lines of
/// a private file are not told from the others in what it writes.
#[cfg(unix)]
#[test]
fn a_program_that_shows_the_changes_its_way_sends_no_private_file() {
    use std::os::unix::fs::PermissionsExt;
    let Some(dir) = changed("secret-difft") else {
        return; // No git here.
    };
    let program = dir.join(".git/show");
    std::fs::write(&program, "#!/bin/sh\necho \"== $1\"\ncat \"$5\"\n").unwrap();
    let rights = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&program, rights).unwrap();
    let set = std::process::Command::new("git")
        .current_dir(&dir)
        .args(["config", "diff.external", ".git/show"])
        .status();
    assert!(set.is_ok_and(|s| s.success()));
    let (mut h, seen) = window("feat: a", Some(&dir));
    let secret = password();
    h.state_mut().run(CommandId::WriteCommitMessage);
    let all = asked(&mut h, &seen, 1, &secret);
    assert!(!all.contains("Lyon") && !all.contains("Grenoble"), "{all}");
    assert!(all.contains("+++ b/.env"), "{all}");
    h.state_mut().run(CommandId::ShowAiReview);
    h.run_steps(3);
    h.get(by().label_contains(t().ax_review_ask)).click();
    let all = asked(&mut h, &seen, 2, &secret);
    assert!(!all.contains("Lyon") && !all.contains("Grenoble"), "{all}");
    h.key_press(Key::Escape);
    h.run_steps(3);
    h.state_mut().run(CommandId::AskAssistant);
    h.run_steps(3);
    h.event(Event::Text(format!("Is @{} fine?", t().ai_at_diff)));
    h.run_steps(2);
    h.key_press(Key::Enter);
    let all = asked(&mut h, &seen, 3, &secret);
    assert!(!all.contains("Lyon") && !all.contains("Grenoble"), "{all}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The lock file comes first in the changes, and is longer than what goes:
/// the code goes all the same, and the person is told what did not.
#[test]
fn a_review_reads_the_code_and_says_what_it_did_not_read() {
    let Some(dir) = changed("review-lock") else {
        return; // No git here.
    };
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .current_dir(&dir)
            .args(args)
            .status();
        assert!(done.is_ok_and(|s| s.success()));
    };
    std::fs::write(dir.join("Cargo.lock"), "a = \"0123456789\"\n".repeat(4_000)).unwrap();
    git(&["add", "-A"]);
    let (mut h, seen) = window("[high] shop.py:1 — a password in the code", Some(&dir));
    h.state_mut().run(CommandId::ShowAiReview);
    h.run_steps(3);
    h.get(by().label_contains(t().ax_review_ask)).click();
    let all = asked(&mut h, &seen, 1, &password());
    assert!(all.contains("+++ b/shop.py"), "the code went");
    assert!(
        all.contains("not shown here: Cargo.lock"),
        "the model knows"
    );
    wait(&mut h, "no finding", |h| {
        !h.state().ai.tools.review.findings.is_empty()
    });
    // One of the three went whole; the list says it of each.
    let told = fill(t().sent_files, &[&1, &3]);
    h.get(by().label_contains(&told)).click();
    h.run_steps(6);
    for (file, why) in [
        ("Cargo.lock", t().sent_generated),
        (".env", t().sent_private),
        ("shop.py", t().sent_changed),
    ] {
        assert!(shows(&h, &fill(t().sent_row, &[&file, &why])), "{file}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn the_terminal_explained_and_a_command_asked_send_no_secret() {
    let (mut h, seen) = window("```sh\ncurl -p VYRON_SECRET_1_KEEP\n```", None);
    let secret = password();
    h.state_mut().run(CommandId::ToggleTerminal);
    h.run_steps(3);
    // The second time, nothing says that it is a password.
    h.event(Event::Text(format!(
        "echo DB_PASSWORD={secret}; echo signed in with {secret} do''ne-42"
    )));
    h.key_press(Key::Enter);
    // Until the shell wrote it.
    let start = Instant::now();
    loop {
        h.run_steps(2);
        h.state_mut().run(CommandId::TerminalOutputToEditor);
        h.run_steps(2);
        let written = h.state().active_document().map(|d| d.buffer.text());
        if written.is_some_and(|w| w.contains("done-42")) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(15), "no shell");
        std::thread::sleep(Duration::from_millis(25));
    }
    h.state_mut().run(CommandId::ShowAiShell);
    h.run_steps(3);
    h.get(by().label_contains(t().ax_explain_terminal)).click();
    let all = asked(&mut h, &seen, 1, &secret);
    assert!(all.contains("DB_PASSWORD="), "{all}");
    assert!(all.contains("signed in with •••• done-42"), "{all}");

    h.state_mut().ai.tools.shell.wish = format!("sign in with --password {secret}");
    h.run_steps(2);
    h.get(by().label_contains(t().ax_shell_ask)).click();
    asked(&mut h, &seen, 2, &secret);
    wait(&mut h, "no command", |h| {
        !h.state().ai.tools.shell.command.is_empty()
    });
    // Nor is one put back in a command.
    assert_eq!(
        h.state().ai.tools.shell.command,
        "curl -p VYRON_SECRET_1_KEEP"
    );
    // Dots are not a password: not to run, until the real one is there.
    let runs = |h: &Window| {
        let label = format!("{}  {}", vyron_ui::icons::PLAY, t().ax_run);
        !h.get_by_label(&label).accesskit_node().is_disabled()
    };
    h.state_mut().ai.tools.shell.command = "curl -p ••••".into();
    h.run_steps(2);
    assert!(shows(&h, t().ai_answer_hidden) && !runs(&h));
    h.state_mut().ai.tools.shell.command = "curl -p mine".into();
    h.run_steps(2);
    assert!(!shows(&h, t().ai_answer_hidden) && runs(&h));
    h.key_press(Key::Escape);
    h.run_steps(3);

    // Named in a question, the terminal hides it in the words too.
    h.state_mut().run(CommandId::AskAssistant);
    h.run_steps(3);
    h.event(Event::Text(format!(
        "Why is {secret} in @{} here",
        t().ai_at_terminal
    )));
    h.run_steps(2);
    h.key_press(Key::Enter);
    let all = asked(&mut h, &seen, 3, &secret);
    assert!(all.contains("Why is •••• in"), "{all}");
}

#[test]
fn a_translation_opens_with_the_real_secret() {
    let (mut h, seen) = window(
        "```js\nconst password = \"VYRON_SECRET_1_KEEP\";\n```",
        None,
    );
    let secret = password();
    write(&mut h, &format!("password = \"{secret}\"\n"));
    h.state_mut().run(CommandId::ShowAiTranslate);
    h.run_steps(3);
    let button = format!("{}  {}", vyron_ui::icons::SPARKLE, t().ax_translate_ask);
    h.get_by_label(&button).click();
    asked(&mut h, &seen, 1, &secret);
    wait(&mut h, "no translation", |h| shows(h, t().ax_open_new_tab));
    h.get(by().label_contains(t().ax_open_new_tab)).click();
    h.run_steps(3);
    assert_eq!(text(&h), format!("const password = \"{secret}\";"));
}

#[test]
fn models_compared_read_no_secret() {
    let (mut h, seen) = window("password = \"VYRON_SECRET_1_KEEP\"", None);
    let secret = password();
    h.state_mut().run(CommandId::CompareModels);
    h.run_steps(3);
    h.state_mut().ai.tools.compare.question = format!("fix password = \"{secret}\"");
    h.run_steps(2);
    h.get(by().label_contains(t().mc_send)).click();
    asked(&mut h, &seen, 2, &secret);
    wait(&mut h, "no answer", |h| {
        !h.state().ai.tools.compare.lanes.is_empty() && !h.state().ai.tools.compare.writing()
    });
    for lane in &h.state().ai.tools.compare.lanes {
        assert_eq!(lane.text, format!("password = \"{secret}\""));
    }
}

#[test]
fn the_fix_of_a_weakness_keeps_the_real_secret() {
    let dir = temp("secret-fix");
    let secret = password();
    let before = format!("password = \"{secret}\"\nresult = eval(source)\n");
    std::fs::write(dir.join("app.py"), &before).unwrap();
    let (mut h, seen) = window(
        "```python\npassword = \"VYRON_SECRET_1_KEEP\"\nresult = parse(source)\n```",
        Some(&dir),
    );
    h.state_mut().run(CommandId::ShowSecurityScanner);
    h.run_steps(2);
    wait(&mut h, "nothing found", |h| {
        h.state().security.scanner.data.is_some()
    });
    h.state_mut().security.scanner.selected = Some(0);
    h.run_steps(3);
    // Explained: its lines are read, the secret is not.
    h.get(by().label_contains(t().sc_explain_ai)).click();
    let all = asked(&mut h, &seen, 1, &secret);
    assert!(all.contains("eval(source)"), "{all}");
    let ready = |h: &Window| {
        h.query(by().label_contains(t().sc_fix_ai))
            .is_some_and(|b| !b.accesskit_node().is_disabled())
    };
    wait(&mut h, "still explaining", ready);
    h.get(by().label_contains(t().sc_fix_ai)).click();
    asked(&mut h, &seen, 2, &secret);
    let label = format!("{}  {}", vyron_ui::icons::CHECK, t().sc_apply);
    wait(&mut h, "no fix came", |h| {
        h.query_by_label(&label)
            .is_some_and(|b| !b.accesskit_node().is_disabled())
    });
    h.get_by_label(&label).click();
    h.run_steps(3);
    let after = std::fs::read_to_string(dir.join("app.py")).unwrap();
    assert_eq!(after, before.replace("eval", "parse"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_weakness_explained_sends_no_secret_said_again_near_it() {
    let dir = temp("secret-explain");
    let secret = password();
    // Said to be one far above the lines sent, and only there.
    let code = format!(
        "password = \"{secret}\"\n{}login(\"{secret}\")\nresult = eval(source)\n",
        "open()\n".repeat(60)
    );
    std::fs::write(dir.join("app.py"), &code).unwrap();
    let (mut h, seen) = window("Do not run it.", Some(&dir));
    h.state_mut().run(CommandId::ShowSecurityScanner);
    h.run_steps(2);
    wait(&mut h, "nothing found", |h| {
        h.state().security.scanner.data.is_some()
    });
    let data = h.state().security.scanner.data.as_ref().unwrap();
    let place = data.findings.iter().position(|f| f.line == 62);
    assert!(place.is_some(), "{:?}", data.findings);
    h.state_mut().security.scanner.selected = place;
    h.run_steps(3);
    h.get(by().label_contains(t().sc_explain_ai)).click();
    let all = asked(&mut h, &seen, 1, &secret);
    // Each line with its own number.
    assert!(all.contains("   62 | login(\\\"••••\\\")"), "{all}");
    assert!(all.contains("   63 | result = eval(source)"), "{all}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_long_text_cut_by_the_decoder_shows_no_half_of_a_secret() {
    let token = ["ghp_", &"Q7w8E9r0T1".repeat(4)].concat();
    let engine = &base64::engine::general_purpose::STANDARD;
    // The Decoder sends 4000 characters of its input, 1500 of each layer.
    let plain = format!("{}{token} and more", "nora ".repeat(796));
    let layer = engine.encode(format!("{}{token} and more", "nora ".repeat(296)));
    for input in [plain, layer] {
        let (mut h, seen) = window("A token.", None);
        h.state_mut().run(CommandId::ShowDecoder);
        h.run_steps(3);
        h.state_mut().security.decoder.input = input;
        h.run_steps(3);
        h.get(by().label_contains(t().sc_explain_ai)).click();
        let all = asked(&mut h, &seen, 1, &token);
        assert!(!all.contains("Q7w8E9"), "{all}");
        assert!(all.contains("••••"), "{all}");
    }
}

#[test]
fn code_with_dots_is_not_inserted_where_there_are_secrets() {
    let answer = "Use it:\n\n```python\npassword = \"••••\"\n```\n";
    let secret = password();
    let other = "hint = \"••••\"\n";
    let cases = [
        // Dots elsewhere in the file do not make these ones right.
        (format!("password = \"{secret}\"\n{other}"), false),
        (other.to_owned(), true),
    ];
    for (code, inserted) in cases {
        let (mut h, seen) = window(answer, None);
        write(&mut h, &code);
        h.state_mut().run(CommandId::AskAssistant);
        h.run_steps(3);
        h.event(Event::Text("How".into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        asked(&mut h, &seen, 1, &secret);
        wait(&mut h, "no answer", |h| {
            shows(h, t().ai_insert) && !shows(h, t().ai_stop)
        });
        let doc = h.state_mut().active_document_mut().unwrap();
        doc.buffer.select(0, 0);
        h.get(by().label_contains(t().ai_insert)).click();
        h.run_steps(3);
        assert_eq!(text(&h) != code, inserted, "{}", text(&h));
    }
}

/// Every tool of VYRON asks by the same door (`Host::ask_ai`): here the
/// Decoder, which sends what it is given and each layer under it.
#[test]
fn a_tool_sends_no_secret_even_encoded() {
    use vyron_panel::host::Host;
    let (mut h, seen) = window("It is VYRON_SECRET_1_KEEP.", None);
    let secret = password();
    let engine = &base64::engine::general_purpose::STANDARD;
    let inside = engine.encode(format!("{{\"password\": \"{secret}\"}}"));
    h.state_mut().run(CommandId::ShowDecoder);
    h.run_steps(3);
    h.state_mut().security.decoder.input = engine.encode(&inside);
    h.run_steps(3);
    h.get(by().label_contains(t().sc_explain_ai)).click();
    let all = asked(&mut h, &seen, 1, &secret);
    assert!(!all.contains(&inside), "{all}");
    assert!(!all.contains(&engine.encode(&inside)), "{all}");
    // What left is under the answer, folded, as the model received it.
    wait(&mut h, "nothing told", |h| shows(h, t().sent_text));
    let sent = h.state().security.decoder.ai.as_ref();
    let sent = sent.and_then(|job| job.sent.clone()).unwrap();
    for line in sent.lines() {
        let written = serde_json::to_string(line).unwrap();
        assert!(all.contains(written.trim_matches('"')), "{line}: {all}");
    }
    assert!(sent.contains("••••") && !holds(&sent, &secret), "{sent}");
    let line = sent.lines().find(|l| l.contains("••••")).unwrap();
    assert!(!shows(&h, line));
    // The answer has found its place: what is clicked does not move.
    settle(&mut h);
    h.get_by_label(t().sent_text).click();
    wait(&mut h, "still folded", |h| shows(h, line));
    // And the door itself, as the other tools use it.
    let mut job = Host::ask_ai(
        h.state_mut(),
        &format!("The password is password: \"{secret}\""),
        format!("GET /?key={} for {secret}", secret.replace('/', "%2F")),
    );
    asked(&mut h, &seen, 2, &secret);
    let start = Instant::now();
    while !job.done {
        assert!(start.elapsed() < Duration::from_secs(10));
        job.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(job.answer, "It is VYRON_SECRET_1_KEEP.");
}

/// A folder with a private file that says a city, and a password.
fn private(name: &str, answer: &'static str) -> (Window, Seen, std::path::PathBuf) {
    let dir = temp(name);
    let file = format!("CITY=Lyon\nPASSWORD={}\n", password());
    std::fs::write(dir.join(".env"), file).unwrap();
    std::fs::write(dir.join("shop.py"), "open()\n").unwrap();
    let (mut h, seen) = window(answer, Some(&dir));
    h.state_mut().open_path(dir.join(".env"));
    settle(&mut h);
    (h, seen, dir)
}

#[test]
fn a_private_file_is_changed_only_once_the_person_agreed() {
    let (mut h, seen, dir) = private(
        "private-edit",
        "```\nCITY=Grenoble\nPASSWORD=VYRON_SECRET_1_KEEP\n```",
    );
    let secret = password();
    h.state_mut().run(CommandId::SelectAll);
    edit(&mut h, "another city");
    // The question says which file, and where it would go.
    wait(&mut h, "nothing was asked", |h| {
        shows(h, t().ai_private_title)
    });
    assert!(shows(&h, "“.env” is a private file"));
    assert!(shows(&h, "http://127.0.0.1:"));
    assert!(shows(&h, t().ai_private_known));
    h.get_by_label(t().ai_private_keep).click();
    h.run_steps(2);
    let refused = fill(t().ai_private_refused, &[&".env"]);
    wait(&mut h, "nothing was said", |h| shows(h, &refused));
    assert!(sent(&seen).is_empty(), "{:?}", sent(&seen));

    // Asked again by the person: asked about again, and agreed.
    h.get(by().label_contains(t().ai_send)).click();
    wait(&mut h, "nothing was asked", |h| {
        shows(h, t().ai_private_title)
    });
    h.get_by_label(t().ai_private_send).click();
    wait(&mut h, "no change came", offered);
    let all = asked(&mut h, &seen, 1, &secret);
    assert!(all.contains("CITY=Lyon"), "{all}");
    h.get(by().label_contains(t().ai_accept)).click();
    h.run();
    assert_eq!(text(&h), format!("CITY=Grenoble\nPASSWORD={secret}\n"));

    // Once is enough: the next question goes, translated or not.
    h.state_mut().run(CommandId::ShowAiTranslate);
    h.run_steps(3);
    let button = format!("{}  {}", vyron_ui::icons::SPARKLE, t().ax_translate_ask);
    h.get_by_label(&button).click();
    asked(&mut h, &seen, 2, &secret);
    assert!(!shows(&h, t().ai_private_title));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_private_file_kept_goes_with_no_question() {
    let (mut h, seen, dir) = private("private-ask", "Lyon.");
    let secret = password();
    let ask = |h: &mut Window, question: &str| {
        h.state_mut().run(CommandId::AskAssistant);
        h.run_steps(3);
        h.event(Event::Text(question.into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(2);
    };
    ask(&mut h, "Which city");
    wait(&mut h, "nothing was asked", |h| {
        shows(h, t().ai_private_title)
    });
    h.get_by_label(t().ai_private_keep).click();
    let refused = fill(t().ai_private_refused, &[&".env"]);
    wait(&mut h, "nothing was said", |h| shows(h, &refused));
    assert!(sent(&seen).is_empty(), "{:?}", sent(&seen));
    // The next one goes, without the file: it is not asked about again.
    ask(&mut h, "And what is a city");
    let all = asked(&mut h, &seen, 1, &secret);
    assert!(!shows(&h, t().ai_private_title));
    assert!(!all.contains("CITY="), "{all}");
    assert!(all.contains("did not let its text be sent"), "{all}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Without a model chosen, Ollama gives its first one, which may be of its
/// cloud: that is known only once it is asked.
#[test]
fn a_private_file_does_not_go_to_the_cloud_of_ollama_without_a_question() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let posts = Seen::default();
    let log = posts.clone();
    std::thread::spawn(move || {
        for mut socket in visitors(listener) {
            let mut buf = [0u8; 16384];
            let n = socket.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).to_string();
            if !head.starts_with("GET") {
                log.lock().unwrap().push(head);
            }
            let body = r#"{"models":[{"name":"glm-5:cloud"}]}"#;
            let _ = write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let (mut h, _, dir) = private("private-cloud", "");
    h.state_mut().change_settings(|s| {
        s.ai.provider = "ollama".into();
        s.ai.addresses.insert("ollama".into(), address);
    });
    h.state_mut().run(CommandId::SelectAll);
    edit(&mut h, "another city");
    wait(&mut h, "nothing was asked", |h| {
        shows(h, t().ai_private_title)
    });
    assert!(shows(&h, "glm-5:cloud"));
    assert!(sent(&posts).is_empty());
    h.get_by_label(t().ai_private_keep).click();
    let refused = fill(t().ai_private_refused, &[&".env"]);
    wait(&mut h, "nothing was said", |h| shows(h, &refused));
    assert!(sent(&posts).is_empty(), "{:?}", sent(&posts));
    let _ = std::fs::remove_dir_all(dir);
}

/// What a model said of a private file is of that file: another provider
/// has it only if the person agrees.
#[test]
fn what_was_said_of_a_private_file_does_not_go_to_another_provider() {
    let (mut h, seen, dir) = private("private-said", "The city is Grenadine.");
    let ask = |h: &mut Window, command: CommandId, question: &str| {
        h.state_mut().run(command);
        h.run_steps(3);
        h.event(Event::Text(question.into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(2);
    };
    let asks = |h: &Window| shows(h, t().ai_private_title);
    ask(&mut h, CommandId::AskAssistant, "Which city");
    wait(&mut h, "nothing was asked", asks);
    h.get_by_label(t().ai_private_send).click();
    asked(&mut h, &seen, 1, &password());
    let ended = |h: &Window| !shows(h, t().ai_stop);
    wait(&mut h, "no answer", ended);
    assert!(shows(&h, "The city is Grenadine."));

    // Another provider, and another file open.
    let (endpoint, other) = model_server("Done.");
    h.state_mut().change_settings(|s| {
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().open_path(dir.join("shop.py"));
    settle(&mut h);
    ask(&mut h, CommandId::AskAssistant, "And how big");
    wait(&mut h, "nothing was asked", asks);
    assert!(sent(&other).is_empty());
    h.get_by_label(t().ai_private_keep).click();
    wait(&mut h, "still waiting", ended);
    assert!(sent(&other).is_empty(), "{:?}", sent(&other));
    ask(&mut h, CommandId::AskAssistant, "And how old");
    let all = asked(&mut h, &other, 1, &password());
    assert!(
        !all.contains("Grenadine") && !all.contains("CITY="),
        "{all}"
    );
    wait(&mut h, "no answer", ended);
    // Nor to its agent. The person still reads it.
    ask(&mut h, CommandId::AskAgent, "Build the shop");
    let all = asked(&mut h, &other, 2, &password());
    assert!(all.contains("Earlier in this conversation"), "{all}");
    assert!(
        !all.contains("Grenadine") && !all.contains("CITY="),
        "{all}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The agent read a private file with a command the person let run: as when
/// it reads it itself, another provider has what was said only with a yes.
#[test]
fn a_private_file_read_by_a_command_of_the_agent_is_remembered() {
    let dir = temp("private-command");
    std::fs::write(dir.join(".env"), "CITY=Lyon\n").unwrap();
    let endpoint = script_server(vec![
        if cfg!(windows) {
            "```json\n{\"tool\":\"run\",\"command\":\"type .env\"}\n```"
        } else {
            "```json\n{\"tool\":\"run\",\"command\":\"cat .env\"}\n```"
        },
        "```json\n{\"tool\":\"finish\",\"summary\":\"The city is Grenadine.\"}\n```",
    ]);
    let (other_endpoint, other) = model_server("Done.");
    let mut h = harness(crate::ai::with_a_place(), vec![]);
    let address = |h: &mut Window, endpoint: String| {
        h.state_mut().change_settings(|s| {
            s.ai.provider = "custom".into();
            s.ai.addresses.insert("custom".into(), endpoint);
        });
    };
    address(&mut h, endpoint);
    h.state_mut().open_folder(dir.clone());
    settle(&mut h);
    let ask = |h: &mut Window, command: CommandId, question: &str| {
        h.state_mut().run(command);
        h.run_steps(3);
        h.event(Event::Text(question.into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(2);
    };
    ask(&mut h, CommandId::AskAgent, "Which city");
    wait_for(&mut h, "The agent wants to run this command");
    let allow = || egui_kittest::kittest::by().label_contains("Allow");
    h.get(allow()).scroll_to_me();
    h.run();
    h.get(allow()).click();
    wait_for(&mut h, "The city is Grenadine.");

    // The agent of another provider goes on without what was said.
    address(&mut h, other_endpoint);
    ask(&mut h, CommandId::AskAgent, "And how big");
    let all = asked(&mut h, &other, 1, &password());
    assert!(all.contains("Earlier in this conversation"), "{all}");
    assert!(!all.contains("Grenadine"), "{all}");
    wait(&mut h, "still at work", |h| !shows(h, t().ai_stop));
    // Its model asks the person.
    let before = sent(&other).len();
    let agent = format!("{}  {}", vyron_ui::icons::ROCKET, t().agent);
    h.get_by_label(&agent).click();
    h.run_steps(3);
    ask(&mut h, CommandId::AskAssistant, "And how old");
    wait(&mut h, "nothing was asked", |h| {
        shows(h, t().ai_private_title)
    });
    assert_eq!(sent(&other).len(), before);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_question_about_a_private_file_leaves_with_what_asked_it() {
    let (mut h, seen, dir) = private("private-left", "Lyon.");
    h.state_mut().run(CommandId::SelectAll);
    edit(&mut h, "another city");
    wait(&mut h, "nothing was asked", |h| {
        shows(h, t().ai_private_title)
    });
    // Escape: not sent.
    h.key_press(Key::Escape);
    wait(&mut h, "still asking", |h| !shows(h, t().ai_private_title));
    h.run_steps(5);
    assert!(sent(&seen).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nothing_is_suggested_in_a_private_file() {
    let (mut h, seen, dir) = private("private-suggest", "Lyon");
    let end = text(&h).chars().count();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_caret(end, false);
    h.state_mut().run(CommandId::SuggestCode);
    h.run_steps(5);
    assert!(shows(&h, &fill(t().ai_inline_private, &[&".env"])));
    // Nor as the person types.
    h.state_mut().run(CommandId::ToggleInlineSuggestions);
    h.run();
    h.event(Event::Text("A=".into()));
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(sent(&seen).is_empty() && !shows(&h, t().ai_private_title));
    let _ = std::fs::remove_dir_all(dir);
}
