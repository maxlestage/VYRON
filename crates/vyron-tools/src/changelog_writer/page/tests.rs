//! The page of a release, from the window to a fake GitHub.

use super::super::ChangelogState;
use super::super::release::tests::{DAY, button, ends, prepared, said};
use super::super::tests::git;
use crate::fake_forge::{self, Asked, Reply, secret};
use crate::stage::{Folder, Stage};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_artifacts::{Made, Making, Origin, Ran};
use vyron_core::log::Level;
use vyron_forge::{Kind, Token};
use vyron_panel::icons;
use vyron_panel::servers::Server;

/// A GitHub with the project of Nora.
struct Hub {
    server: fake_forge::Server,
    /// Whether it has the tag.
    tag: Arc<AtomicBool>,
    /// Whether the release has its page.
    page: Arc<AtomicBool>,
    /// Whether it takes a new page.
    takes: Arc<AtomicBool>,
}

fn hub() -> Hub {
    let new = |yes| Arc::new(AtomicBool::new(yes));
    let (tag, page, takes) = (new(true), new(false), new(true));
    let all = (Arc::clone(&tag), Arc::clone(&page), Arc::clone(&takes));
    let server = fake_forge::Server::new(move |asked| {
        let is = |one: &AtomicBool| one.load(Ordering::SeqCst);
        let host = asked.header("host").unwrap();
        let shown = json!({"html_url": format!("http://{host}/nora/shop/releases/v1.3.0")});
        let mut shown = shown;
        shown["id"] = json!(7);
        shown["upload_url"] = json!(format!("http://{host}/up/7/assets{{?name,label}}"));
        let end = asked.path.split("/repos/nora/shop").nth(1);
        let end = end.unwrap_or(&asked.path);
        match end {
            "/releases" if asked.head.starts_with("POST ") => {
                if !is(&all.2) {
                    return Reply::new(403, r#"{"message": "no"}"#);
                }
                let draft = asked.body.contains("\"draft\":true");
                all.1.store(!draft, Ordering::SeqCst);
                Reply::new(201, shown.to_string())
            }
            "/up/7/assets" if asked.value("name").as_deref() == Some("big.zip") => {
                Reply::new(413, r#"{"message": "too large"}"#)
            }
            "/up/7/assets" => {
                if asked.value("name").as_deref() == Some("slow.zip") {
                    std::thread::sleep(std::time::Duration::from_millis(800));
                }
                Reply::new(201, "{}")
            }
            "/releases/7" if asked.head.starts_with("PATCH ") => {
                all.1.store(true, Ordering::SeqCst);
                Reply::new(200, shown.to_string())
            }
            "/releases/7" => Reply::new(204, ""),
            "" => Reply::new(200, "{}"),
            "/git/ref/tags/v1.3.0" if is(&all.0) => Reply::new(200, "{}"),
            "/releases/tags/v1.3.0" if is(&all.1) => Reply::new(200, shown.to_string()),
            _ => Reply::new(404, r#"{"message": "Not Found"}"#),
        }
    });
    Hub {
        server,
        tag,
        page,
        takes,
    }
}

impl Hub {
    fn seen_by(&self, login: Option<&str>) -> Server {
        let signed = login.is_some();
        Server {
            kind: Some(Kind::GitHub),
            address: self.server.address(),
            path: "nora/shop".into(),
            login: login.map(str::to_owned),
            token: Arc::new(move || Ok(signed.then(|| Token::new(&secret()).unwrap()))),
        }
    }

    fn posts(&self) -> Vec<Asked> {
        let seen = self.server.seen().into_iter();
        seen.filter(|asked| asked.head.starts_with("POST "))
            .collect()
    }
}

/// The release made and sent, by the account `login`.
fn sent(hub: &Hub, login: Option<&str>) -> (Folder, Folder, Stage<ChangelogState>) {
    let (folder, there, mut stage) = prepared(|_| {});
    stage.host().server = Some(hub.seen_by(login));
    stage.click("Commit and tag");
    ends(&mut stage);
    stage.assert_hides(&["Page of the release"]);
    stage.click("Send the branch and the tag…");
    stage.click(&button(icons::SEND, "Send"));
    ends(&mut stage);
    (folder, there, stage)
}

fn looks(stage: &mut Stage<ChangelogState>) {
    stage.click("Page of the release on");
    ends(stage);
}

#[test]
fn the_page_is_made_after_a_yes_with_the_notes_of_the_project() {
    let hub = hub();
    let (folder, _there, mut stage) = sent(&hub, Some("nora"));
    // Nothing is asked to the server before the person wants to see.
    assert!(hub.server.seen().is_empty());
    let notes = folder.0.join("CHANGELOG.md");
    let text = std::fs::read_to_string(&notes).unwrap();
    std::fs::write(
        &notes,
        text.replace("### Added", "Said by Nora.\n\n### Added"),
    )
    .unwrap();
    looks(&mut stage);
    stage.assert_shows(&[
        // With its port: another server may be on the same computer.
        &format!(
            "Make the page of v1.3.0 for nora/shop on {}, with",
            hub.server.origin.trim_start_matches("http://")
        ),
        "with the account nora?",
        "Said by Nora.",
    ]);
    stage.click("Cancel");
    assert!(hub.posts().is_empty());
    looks(&mut stage);
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    stage.assert_shows(&["The page of v1.3.0 is on 127.0.0.1", "Open the page"]);
    let posts = hub.posts();
    let [post] = &posts[..] else {
        panic!("{posts:?}")
    };
    let body: Value = serde_json::from_str(&post.body).unwrap();
    assert_eq!(
        (&body["tag_name"], &body["name"]),
        (&json!("v1.3.0"), &json!("Version 1.3.0"))
    );
    assert_eq!(body["prerelease"], json!(false));
    let sent = body["body"].as_str().unwrap();
    assert!(sent.starts_with("Said by Nora.\n\n### Added"), "{sent}");
    assert_eq!(stage.host().said.last().unwrap().0, Level::Info);
    // From the notes too, where there is no new commit.
    stage.click("Back to the notes");
    stage.click("Publish v1.3.0…");
    ends(&mut stage);
    stage.draw();
    ends(&mut stage);
    stage.assert_shows(&["v1.3.0 has its page on 127.0.0.1"]);
    stage.assert_hides(&["choose another number"]);
    assert_eq!(hub.posts().len(), 1);
}

/// The server would make it on another commit: the tag goes first.
#[test]
fn a_tag_that_the_server_has_not_is_sent_first() {
    let hub = hub();
    hub.tag.store(false, Ordering::SeqCst);
    let (folder, there, mut stage) = prepared(|_| {});
    git(&folder.0, DAY, &["tag", "v1.3.0"]);
    stage.click("Back to the notes");
    stage.host().server = Some(hub.seen_by(Some("nora")));
    stage.view().version = "v1.3.0".into();
    stage.click("Prepare the release…");
    ends(&mut stage);
    stage.assert_hides(&["Send the branch and the tag…"]);
    looks(&mut stage);
    stage.assert_shows(&["The tag v1.3.0 is not on 127.0.0.1"]);
    stage.assert_hides(&["Make the page"]);
    stage.click("Send the branch and the tag…");
    stage.click(&button(icons::SEND, "Send"));
    ends(&mut stage);
    let refs = ["for-each-ref", "--format=%(refname)"];
    assert_eq!(said(&there.0, &refs), "refs/heads/main\nrefs/tags/v1.3.0");
    hub.tag.store(true, Ordering::SeqCst);
    looks(&mut stage);
    stage.assert_shows(&["Make the page of v1.3.0", "says nothing of v1.3.0"]);
    assert!(hub.posts().is_empty());
}

#[test]
fn without_an_account_the_page_waits_for_one() {
    let hub = hub();
    let (_folder, _there, mut stage) = sent(&hub, None);
    looks(&mut stage);
    stage.assert_shows(&["It takes an account on 127.0.0.1"]);
    stage.assert_hides(&["Make the page"]);
    stage.click("Connect an account");
    assert_eq!(stage.host().connected.len(), 1);
    // Another account sees another page.
    stage.host().server = Some(hub.seen_by(Some("nora")));
    stage.draw();
    stage.assert_hides(&["It takes an account"]);
    looks(&mut stage);
    stage.assert_shows(&["with the account nora?"]);
}

#[test]
fn a_refusal_is_said_and_nothing_is_tried_again_alone() {
    let hub = hub();
    hub.takes.store(false, Ordering::SeqCst);
    let (_folder, _there, mut stage) = sent(&hub, Some("nora"));
    looks(&mut stage);
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    stage.assert_shows(&["Contents: Read and write", "Page of the release on"]);
    assert_eq!(stage.host().said.last().unwrap().0, Level::Error);
    // Someone else made it meanwhile.
    hub.page.store(true, Ordering::SeqCst);
    looks(&mut stage);
    stage.assert_shows(&["v1.3.0 has its page on 127.0.0.1"]);
    assert_eq!(hub.posts().len(), 1);
}

/// Bitbucket and the like have no page for a release.
#[test]
fn a_service_without_such_pages_is_offered_none() {
    let hub = hub();
    let (_folder, _there, mut stage) = sent(&hub, Some("nora"));
    let mut server = hub.seen_by(Some("nora"));
    server.kind = Some(Kind::Bitbucket);
    stage.host().server = Some(server);
    stage.draw();
    stage.assert_shows(&["v1.3.0 is sent"]);
    stage.assert_hides(&["Page of the release"]);
    stage.click("Back to the notes");
    stage.click("Publish v1.3.0…");
    ends(&mut stage);
    stage.assert_shows(&["This project is not on a server where VYRON can show releases"]);
    assert!(hub.server.seen().is_empty());
    // A server of one's own, before its account.
    let mut server = hub.seen_by(None);
    server.kind = None;
    stage.host().server = Some(server);
    stage.draw();
    stage.assert_shows(&["VYRON does not know what software runs 127.0.0.1"]);
    stage.assert_hides(&["This project is not on a server"]);
    stage.click("Connect an account");
    assert_eq!(stage.host().connected.len(), 1);
    // The page is looked at as soon as there is one.
    stage.host().server = Some(hub.seen_by(Some("nora")));
    stage.draw();
    ends(&mut stage);
    stage.assert_shows(&["with the account nora?"]);
}

/// Presses the button before the name of a file joined.
fn leaves_out(stage: &mut Stage<ChangelogState>, name: &str) {
    let placed = stage.placed();
    let at = placed.iter().position(|(text, _)| text.starts_with(name));
    let (icon, place) = &placed[at.unwrap() - 1];
    assert_eq!(icon, icons::CLOSE);
    stage.click_at(place.center());
}

/// Joins this file, picked by the person.
fn joins(stage: &mut Stage<ChangelogState>, folder: &Folder, name: &str, text: &str) {
    let path = folder.0.join(name);
    std::fs::write(&path, text).unwrap();
    stage.host().picked = Some(path);
    stage.click("Join a file…");
    stage.draw();
}

#[test]
fn the_files_the_person_joins_are_on_the_page() {
    let hub = hub();
    let (_folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[]);
    looks(&mut stage);
    joins(&mut stage, &built, "My shop.zip", "for Linux");
    joins(&mut stage, &built, "other.zip", "for others");
    stage.assert_shows(&["My.shop.zip · 9 B", "other.zip · 10 B"]);
    leaves_out(&mut stage, "other.zip");
    stage.draw();
    stage.assert_hides(&["other.zip"]);
    // Picked once more, it takes its own place.
    joins(&mut stage, &built, "My shop.zip", "for Linux, again");
    stage.assert_hides(&["9 B"]);
    assert!(hub.posts().is_empty());
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    stage.assert_shows(&["The page of v1.3.0 is on 127.0.0.1"]);
    let posts = hub.posts();
    let [page, file, list] = &posts[..] else {
        panic!("{posts:?}")
    };
    assert!(page.path.ends_with("/releases"));
    assert_eq!(file.value("name").as_deref(), Some("My.shop.zip"));
    assert_eq!(file.body, "for Linux, again");
    // What `sha256sum -c` reads, with the name it has there.
    assert_eq!(list.value("name").as_deref(), Some("SHA256SUMS"));
    assert_eq!(
        list.body,
        "9c8a3692d9ece4a1d5af2630d59c16426f0adf2d1467548f10083b21f1450755  My.shop.zip\n"
    );
}

/// A release is read by everyone who sees the project.
#[test]
fn a_file_of_keys_is_never_joined() {
    let hub = hub();
    let (_folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[]);
    looks(&mut stage);
    for name in ["server.key", ".env"] {
        joins(&mut stage, &built, name, "made up");
        stage.assert_shows(&[&format!("{name} may hold keys or passwords")]);
        stage.assert_hides(&["7 B"]);
    }
    joins(&mut stage, &built, "none.zip", "");
    stage.assert_shows(&["none.zip is empty"]);
    stage.assert_hides(&["may hold keys"]);
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    let posts = hub.posts();
    let [page] = &posts[..] else {
        panic!("{posts:?}")
    };
    assert!(page.body.contains("\"draft\":false"), "{}", page.body);
}

#[test]
fn a_file_that_does_not_arrive_is_named_and_can_be_left_out() {
    let hub = hub();
    let (_folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[]);
    looks(&mut stage);
    joins(&mut stage, &built, "small.zip", "small");
    joins(&mut stage, &built, "big.zip", "big");
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    stage.assert_shows(&[
        "big.zip did not arrive, and the page was not made.",
        "too large",
    ]);
    // The draft was taken away.
    stage.assert_hides(&["A draft or files stayed"]);
    assert!(!hub.page.load(Ordering::SeqCst));
    looks(&mut stage);
    // The choice is still there.
    stage.assert_shows(&["small.zip · 5 B"]);
    leaves_out(&mut stage, "big.zip");
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    stage.assert_shows(&["The page of v1.3.0 is on 127.0.0.1"]);
}

/// Stopping is no fault, and shows nothing to anyone.
#[test]
fn the_sending_can_be_stopped() {
    let hub = hub();
    let (_folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[]);
    looks(&mut stage);
    joins(&mut stage, &built, "slow.zip", "slow");
    stage.click(&button(icons::GLOBE, "Make the page"));
    stage.wait(|_| names(&hub).iter().any(|name| name == "slow.zip"));
    stage.assert_shows(&["Sending slow.zip: "]);
    stage.click("Stop");
    ends(&mut stage);
    stage.assert_shows(&["Sending stopped, as you asked. The page was not made."]);
    stage.assert_hides(&["did not arrive", "A draft or files stayed"]);
    assert_eq!(stage.host().said.last().unwrap().0, Level::Info);
    assert!(!hub.page.load(Ordering::SeqCst));
}

/// The names of what was sent.
fn names(hub: &Hub) -> Vec<String> {
    let posts = hub.posts();
    posts.iter().filter_map(|post| post.value("name")).collect()
}

#[test]
fn the_list_of_the_prints_can_stay_here() {
    let hub = hub();
    let (_folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[]);
    looks(&mut stage);
    // There is nothing to check without a file.
    stage.assert_hides(&["SHA256SUMS"]);
    joins(&mut stage, &built, "shop.zip", "for Linux");
    stage.assert_shows(&["Join SHA256SUMS too"]);
    // The person has no key.
    stage.assert_hides(&["Sign this list"]);
    // They made one already.
    joins(&mut stage, &built, "sha256sums.txt", "theirs");
    stage.assert_hides(&["Join SHA256SUMS too"]);
    leaves_out(&mut stage, "sha256sums.txt");
    stage.click("Join SHA256SUMS too");
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    assert_eq!(names(&hub), ["shop.zip"]);
}

/// Gives the project a key of SSH to sign with.
fn key(folder: &Folder, program: &str, key: &str) {
    for (name, value) in [
        ("gpg.format", "ssh"),
        ("gpg.ssh.program", program),
        ("user.signingkey", key),
    ] {
        git(&folder.0, DAY, &["config", name, value]);
    }
}

#[test]
fn the_list_is_signed_with_the_key_of_git_once_it_is_ticked() {
    let hub = hub();
    let (folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[]);
    let mut made = std::process::Command::new("ssh-keygen");
    let made = vyron_core::process::no_window(&mut made).current_dir(&built.0);
    let made = made.args(["-q", "-t", "ed25519", "-N", "", "-C", "nora", "-f", "nora"]);
    if !made.output().is_ok_and(|made| made.status.success()) {
        return;
    }
    let file = built.0.join("nora.pub").to_string_lossy().into_owned();
    key(&folder, "ssh-keygen", &file.replace('\\', "/"));
    looks(&mut stage);
    joins(&mut stage, &built, "shop.zip", "for Linux");
    stage.assert_shows(&["Sign this list with your Git key", "nora.pub"]);
    stage.click("Sign this list");
    // The project can name the program that signs: not before it is trusted.
    let root = folder.0.clone();
    stage.host().held.push(root);
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    assert!(hub.posts().is_empty());
    stage.host().held.clear();
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    stage.assert_shows(&["The page of v1.3.0 is on 127.0.0.1"]);
    assert_eq!(names(&hub), ["shop.zip", "SHA256SUMS", "SHA256SUMS.sig"]);
    let signature = &hub.posts()[3].body;
    let begins = "-----BEGIN SSH SIGNATURE-----";
    assert!(signature.starts_with(begins), "{signature}");
}

#[test]
fn nothing_is_sent_when_the_list_cannot_be_signed() {
    let hub = hub();
    let (folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[]);
    key(&folder, "vyron-no-such-program", "nora.pub");
    looks(&mut stage);
    joins(&mut stage, &built, "shop.zip", "for Linux");
    // It is never signed without being asked to.
    stage.click("Sign this list");
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    stage.assert_shows(&[
        "The list of the prints could not be signed, and nothing was sent.",
        "The program vyron-no-such-program is not on this computer.",
    ]);
    assert!(hub.posts().is_empty());
    // The choice is still there; without it, the page is made.
    looks(&mut stage);
    stage.click("Sign this list");
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    assert_eq!(names(&hub), ["shop.zip", "SHA256SUMS"]);
}

/// The list says what was read before: a file that changes in between would
/// not be the one of the list.
#[test]
fn a_file_that_changes_on_its_way_is_not_shown() {
    let hub = hub();
    let (_folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[]);
    looks(&mut stage);
    joins(&mut stage, &built, "slow.zip", "one");
    joins(&mut stage, &built, "shop.zip", "old");
    stage.click(&button(icons::GLOBE, "Make the page"));
    stage.wait(|_| names(&hub).iter().any(|name| name == "slow.zip"));
    std::fs::write(built.0.join("shop.zip"), "new").unwrap();
    ends(&mut stage);
    stage.assert_shows(&[
        "shop.zip did not arrive",
        "or changed while it was being sent",
    ]);
    assert!(!hub.page.load(Ordering::SeqCst));
}

/// The file `shop.zip` as the step `build` made it and VYRON kept it, from
/// this commit.
fn kept(
    stage: &mut Stage<ChangelogState>,
    root: &std::path::Path,
    commit: Option<String>,
    unsaved: usize,
) {
    use crate::workflows::shelf::{place, shelf};
    std::fs::write(root.join("shop.zip"), "for Linux").unwrap();
    let origin = Origin {
        commit,
        unsaved: vec!["notes/mine.txt".into(); unsaved],
        unsaved_in_all: unsaved,
        commands: vec![Ran {
            step: "build".into(),
            command: "make shop API_TOKEN=hunter2hunter2".into(),
        }],
        tools: vec![],
        system: "linux x86_64".into(),
    };
    let made = Made {
        at: 1_798_520_400_000,
        workflow: "release".into(),
        step: "build".into(),
        origin: Some(origin),
    };
    let at = place(stage.host(), root).unwrap();
    let files = ["shop.zip".into()];
    let made = Making::Now(made);
    let shelf = shelf(at).unwrap();
    shelf
        .keep(root, &files, made, &AtomicBool::new(false))
        .unwrap();
    std::fs::remove_file(root.join("shop.zip")).unwrap();
}

#[test]
fn the_page_says_where_its_files_come_from_once_it_is_ticked() {
    let hub = hub();
    let (folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[]);
    let vyron = Folder::with(&[]);
    stage.host().kept = Some(vyron.0.clone());
    let repo = vyron_git::Repo::discover(&folder.0).unwrap();
    let commit = repo.commit_of_tag("v1.3.0").unwrap();
    kept(&mut stage, &folder.0, Some(commit.clone()), 0);
    looks(&mut stage);
    // Nobody saw this one being made.
    joins(&mut stage, &built, "other.zip", "elsewhere");
    ends(&mut stage);
    stage.assert_hides(&["provenance.jsonl", "Made by"]);
    // Known by its content, whatever its name.
    joins(&mut stage, &built, "shop-linux.zip", "for Linux");
    ends(&mut stage);
    let line = format!("Made by the step “build”, at the commit {}.", &commit[..8]);
    stage.assert_shows(&[&line, "Join provenance.jsonl too"]);
    stage.assert_hides(&["It will say nothing of"]);
    stage.click("Join provenance.jsonl too");
    stage.draw();
    stage.assert_shows(&["It will say nothing of other.zip"]);
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    stage.assert_shows(&["The page of v1.3.0 is on 127.0.0.1"]);
    assert_eq!(
        names(&hub),
        [
            "other.zip",
            "shop-linux.zip",
            "provenance.jsonl",
            "SHA256SUMS"
        ]
    );
    let posts = hub.posts();
    let (said, list) = (&posts[3].body, &posts[4].body);
    // The list holds it: it is signed with the files.
    assert!(list.ends_with("  provenance.jsonl\n"), "{list}");
    let line: Value = serde_json::from_str(said).unwrap();
    assert_eq!(line["subject"].as_array().unwrap().len(), 1);
    assert_eq!(line["subject"][0]["name"], "shop-linux.zip");
    let digest = line["subject"][0]["digest"]["sha256"].as_str().unwrap();
    assert!(
        list.contains(&format!("{digest}  shop-linux.zip")),
        "{list}"
    );
    let built = &line["predicate"]["buildDefinition"];
    let source = &built["resolvedDependencies"][0];
    assert_eq!(source["digest"]["gitCommit"], commit);
    assert!(source["uri"].as_str().unwrap().ends_with("/nora/shop"));
    assert!(!said.contains("hunter2"), "{said}");
}

#[test]
fn a_file_made_from_something_else_than_the_tag_is_told() {
    let hub = hub();
    let (folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[]);
    let vyron = Folder::with(&[]);
    stage.host().kept = Some(vyron.0.clone());
    kept(&mut stage, &folder.0, Some("a".repeat(40)), 2);
    looks(&mut stage);
    joins(&mut stage, &built, "shop.zip", "for Linux");
    ends(&mut stage);
    stage.assert_shows(&[
        "Made by the step “build” at the commit aaaaaaaa, which is not the one of v1.3.0.",
        "With 2 files that were not in it.",
    ]);
    // It never goes without being asked for.
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    assert_eq!(names(&hub), ["shop.zip", "SHA256SUMS"]);
}

/// What was seen is of a content: another one under the same name is not it.
#[test]
fn a_file_that_changed_since_it_was_looked_at_does_not_go() {
    let hub = hub();
    let (folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[]);
    let vyron = Folder::with(&[]);
    stage.host().kept = Some(vyron.0.clone());
    kept(&mut stage, &folder.0, None, 0);
    looks(&mut stage);
    joins(&mut stage, &built, "shop.zip", "for Linux");
    ends(&mut stage);
    stage.assert_shows(&["Made by the step “build”, at an unknown commit."]);
    stage.click("Join provenance.jsonl too");
    std::fs::write(built.0.join("shop.zip"), "for Lunix").unwrap();
    stage.click(&button(icons::GLOBE, "Make the page"));
    ends(&mut stage);
    stage.assert_shows(&["shop.zip did not arrive"]);
    assert!(hub.posts().is_empty());
}

fn ready(page: &mut super::Page, host: &mut vyron_panel::fake::Fake, root: &std::path::Path) {
    while page.is_waited() {
        std::thread::sleep(std::time::Duration::from_millis(5));
        page.poll(host, root);
    }
}

/// Yes was said while VYRON was still looking: what it found is shown first,
/// but for what changes nothing.
#[test]
fn a_yes_said_too_early_does_not_hide_what_is_found() {
    use super::Page;
    let hub = hub();
    let (folder, _there, mut stage) = sent(&hub, Some("nora"));
    let built = Folder::with(&[("shop.zip", "for Linux"), ("other.zip", "elsewhere")]);
    let vyron = Folder::with(&[]);
    stage.host().kept = Some(vyron.0.clone());
    kept(&mut stage, &folder.0, Some("a".repeat(40)), 0);
    let server = hub.seen_by(Some("nora"));
    let (host, root) = (stage.host(), &folder.0);
    let t = vyron_core::i18n::Locale::En.strings();
    for (file, goes) in [("shop.zip", false), ("other.zip", true)] {
        let mut page = Page::look(host, server.clone(), root, "v1.3.0", "1.3.0".into(), false);
        ready(&mut page, host, root);
        page.join(&built.0.join(file), t);
        page.poll(host, root);
        // What was found is taken by the next look only.
        page.make(host, root);
        assert!(hub.posts().is_empty());
        ready(&mut page, host, root);
        assert_eq!(!hub.posts().is_empty(), goes, "{file}");
    }
}

/// The packages of the release are beside its page, which stays where it is
/// when they come.
#[test]
fn the_page_and_the_packages_are_side_by_side() {
    let hub = hub();
    let (_folder, _there, mut stage) = sent(&hub, Some("nora"));
    stage.wait(|p| !p.view.is_busy());
    stage.draw();
    stage.assert_shows(&["Page of the release on"]);
    stage.click("Packages");
    stage.assert_shows(&["shop 1.3.0  ·  crates.io"]);
    stage.assert_hides(&["Page of the release on"]);
    stage.click("Page of the release");
    stage.assert_shows(&["Page of the release on"]);
    assert!(hub.server.seen().is_empty());
}
