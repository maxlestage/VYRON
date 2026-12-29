//! The proposals of a project, on a fake GitHub: read, answered and merged as
//! a person would.

use super::{About, ReviewsState};
use crate::fake_forge::{self as fake, Asked, Reply, secret};
use crate::stage::{Folder, Stage};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use vyron_forge::{Kind, Token};
use vyron_panel::fake::Fake;
use vyron_panel::servers::Server;

const PATCH: &str =
    "@@ -1,2 +1,3 @@ fn total()\n let a = 1;\n-let b = 2;\n+let b = 3;\n+let c = 4;\n";

/// A GitHub with one proposal of Ada, whose answers to what is sent have this
/// status.
struct Hub {
    server: fake::Server,
    status: Arc<AtomicU64>,
}

fn hub() -> Hub {
    let status = Arc::new(AtomicU64::new(200));
    let says = Arc::clone(&status);
    let one = json!({
        "number": 12, "title": "Prices in cents", "body": "No more *floats*.",
        "state": "open", "user": {"login": "ada"}, "mergeable": true,
        "mergeable_state": "clean", "updated_at": "2026-12-28T09:00:00Z",
        "head": {"ref": "prices", "sha": "abc123", "repo": {"full_name": "nora/shop"}},
        "base": {"ref": "main", "repo": {"full_name": "nora/shop"}},
    });
    let server = fake::Server::new(move |asked| {
        let ok = |value: Value| Reply::new(200, value.to_string());
        if !asked.head.starts_with("GET ") {
            let status = says.load(Ordering::SeqCst) as u16;
            let mut made = one.clone();
            made["number"] = json!(13);
            return Reply::new(status, made.to_string());
        }
        let end = asked.path.split("/nora/shop").nth(1).unwrap_or("?");
        match end {
            "" => ok(json!({"default_branch": "main"})),
            "/pulls" => ok(json!([one])),
            "/pulls/12" => ok(one.clone()),
            "/pulls/13" => {
                let mut mine = one.clone();
                mine["number"] = json!(13);
                mine["user"]["login"] = json!("nora");
                mine["title"] = json!("A cart of my own");
                ok(mine)
            }
            "/pulls/12/files" | "/pulls/13/files" => ok(json!([
                {"filename": "src/cart.rs", "status": "modified", "patch": PATCH},
                {"filename": "logo.png", "status": "added"},
            ])),
            "/pulls/12/comments" => ok(json!([
                {"id": 1, "user": {"login": "grace"}, "body": "Why three?",
                 "created_at": "2026-12-28T09:01:00Z", "path": "src/cart.rs",
                 "side": "RIGHT", "line": 2},
            ])),
            "/issues/12/comments" => ok(json!([
                {"id": 9, "user": {"login": "grace"}, "body": "Thank you, Ada.",
                 "created_at": "2026-12-28T09:09:00Z"},
            ])),
            _ => ok(json!([])),
        }
    });
    Hub { server, status }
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

    /// What was sent: where, and what.
    fn sent(&self) -> Vec<(String, Value)> {
        let seen = self.server.seen().into_iter();
        let sent = seen.filter(|asked: &Asked| !asked.head.starts_with("GET "));
        let read = |asked: Asked| {
            let end = asked.path.split("/nora/shop").nth(1).unwrap().to_owned();
            (end, serde_json::from_str(&asked.body).unwrap())
        };
        sent.map(read).collect()
    }
}

/// The project of Nora, on this branch.
fn shop(branch: &str) -> Folder {
    let folder = Folder::with(&[("src/cart.rs", "let a = 1;\nlet b = 2;\n")]);
    let nora = ["-c", "user.name=Nora", "-c", "user.email=nora@example.com"];
    let commit = [
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
    ];
    for args in [
        vec!["init", "-q", "-b", branch],
        vec!["remote", "add", "origin", "https://example.com/nora/shop"],
        [&nora[..], &commit[..], &["A cart of my own"]].concat(),
    ] {
        let mut git = std::process::Command::new("git");
        vyron_core::process::no_window(&mut git);
        git.current_dir(vyron_core::process::plain(&folder.0));
        assert!(git.args(args).status().unwrap().success());
    }
    folder
}

fn open(folder: &Folder, server: Server) -> Stage<ReviewsState> {
    let host = Fake {
        server: Some(server),
        ..Fake::on(&folder.0)
    };
    let mut stage = Stage::<ReviewsState>::open(host);
    settle(&mut stage);
    stage
}

fn settle(stage: &mut Stage<ReviewsState>) {
    stage.wait(|p| !p.view.is_busy());
    stage.draw();
}

#[test]
fn a_proposal_is_read_with_what_was_said_at_its_lines() {
    let (hub, folder) = (hub(), shop("main"));
    let mut stage = open(&folder, hub.seen_by(Some("nora")));
    stage.assert_shows(&["Prices in cents", "#12 · ada · prices → main"]);
    // On the branch proposals go to, there is nothing to propose.
    stage.assert_shows(&["You are on main"]);
    stage.click("Prices in cents");
    settle(&mut stage);
    stage.assert_shows(&["No more", "Why three?", "Thank you, Ada.", "src/cart.rs:2"]);
    stage.assert_shows(&["2 files", "+2", "−1"]);
    stage.click("cart.rs");
    stage.assert_shows(&["let b = 3;", "let b = 2;", "Why three?", "fn total()"]);
    stage.assert_hides(&["Thank you, Ada."]);
    stage.click("logo.png");
    stage.assert_shows(&["Nothing to show here"]);
    assert!(hub.sent().is_empty(), "reading sends nothing");
}

#[test]
fn a_line_is_commented_and_a_talk_answered() {
    let (hub, folder) = (hub(), shop("main"));
    let mut stage = open(&folder, hub.seen_by(Some("nora")));
    stage.click("Prices in cents");
    settle(&mut stage);
    stage.click("cart.rs");
    stage.click("let c = 4;");
    stage.write("Your reply", "Is it used?");
    // The server refuses: what was typed stays, and it is not sent again.
    hub.status.store(422, Ordering::SeqCst);
    stage.click("Send");
    settle(&mut stage);
    stage.assert_shows(&["127.0.0.1 refuses this comment"]);
    let typed = stage.view().writing.clone().unwrap();
    assert_eq!(typed.text, "Is it used?");
    assert!(matches!(typed.about, About::Line(line) if line.new == Some(3)));
    assert_eq!(hub.sent().len(), 1);

    hub.status.store(201, Ordering::SeqCst);
    stage.click("Send");
    settle(&mut stage);
    stage.assert_shows(&["Your comment is on 127.0.0.1."]);
    assert_eq!(stage.view().writing, None);
    // The file looked at is still there.
    stage.assert_shows(&["let c = 4;"]);
    let (to, what) = hub.sent().pop().unwrap();
    assert_eq!(to, "/pulls/12/comments");
    assert_eq!(
        (&what["line"], &what["commit_id"]),
        (&json!(3), &json!("abc123"))
    );

    stage.click("Reply");
    stage.write("Your reply", "A test wants it.");
    stage.click("Send");
    settle(&mut stage);
    let (to, what) = hub.sent().pop().unwrap();
    assert_eq!(to, "/pulls/12/comments/1/replies");
    assert_eq!(what, json!({"body": "A test wants it."}));
}

#[test]
fn an_opinion_and_a_merge_are_given_once_after_a_yes() {
    let (hub, folder) = (hub(), shop("main"));
    let mut stage = open(&folder, hub.seen_by(Some("nora")));
    stage.click("Prices in cents");
    settle(&mut stage);
    stage.click("Give your opinion");
    stage.click("Approve");
    settle(&mut stage);
    let (to, what) = hub.sent().pop().unwrap();
    assert_eq!(to, "/pulls/12/reviews");
    assert_eq!(
        (&what["event"], &what["commit_id"]),
        (&json!("APPROVE"), &json!("abc123"))
    );

    stage.click("Merge…");
    stage.assert_shows(&["Merge #12 into main? Everyone who works on the project gets it."]);
    stage.click("Cancel");
    assert_eq!(hub.sent().len(), 1, "nothing without a yes");
    stage.click("Merge…");
    stage.click("In a single commit");
    hub.status.store(409, Ordering::SeqCst);
    stage.click("Merge");
    settle(&mut stage);
    stage.assert_shows(&["refuses to merge it", "Nothing changed."]);
    assert_eq!(hub.sent().len(), 2, "and never by itself again");
    let (to, what) = hub.sent().pop().unwrap();
    assert_eq!(to, "/pulls/12/merge");
    assert_eq!(what, json!({"merge_method": "squash", "sha": "abc123"}));
}

#[test]
fn the_branch_checked_out_is_proposed() {
    let (hub, folder) = (hub(), shop("cart"));
    let mut stage = open(&folder, hub.seen_by(Some("nora")));
    stage.click("Propose cart");
    let draft = stage.view().draft.clone().unwrap();
    assert_eq!((&*draft.title, &*draft.into), ("A cart of my own", "main"));
    stage.click("Propose");
    settle(&mut stage);
    let (to, what) = hub.sent().pop().unwrap();
    assert_eq!(to, "/pulls");
    let wanted = json!({
        "title": "A cart of my own", "body": "", "head": "cart", "base": "main", "draft": false,
    });
    assert_eq!(what, wanted);
    // It is shown; nobody approves their own.
    stage.assert_shows(&["#13 is proposed on 127.0.0.1.", "#13  A cart of my own"]);
    stage.click("Give your opinion");
    stage.assert_shows(&["Only comment"]);
    stage.assert_hides(&["Approve", "Ask for changes"]);
}

/// Anyone reads what is public; answering takes an account.
#[test]
fn without_an_account_it_is_only_read() {
    let (hub, folder) = (hub(), shop("cart"));
    let mut stage = open(&folder, hub.seen_by(None));
    stage.assert_hides(&["Propose cart"]);
    stage.click("Prices in cents");
    settle(&mut stage);
    stage.assert_shows(&["Connect your account of 127.0.0.1 to answer."]);
    stage.assert_hides(&["Merge…", "Give your opinion", "Reply"]);
    stage.click("cart.rs");
    stage.click("let c = 4;");
    assert_eq!(stage.view().writing, None);
    for asked in hub.server.seen() {
        assert_eq!(asked.header("authorization"), None);
    }
}

#[test]
fn a_project_elsewhere_has_no_proposals_here() {
    let (hub, folder) = (hub(), shop("main"));
    let server = Server {
        kind: Some(Kind::Bitbucket),
        ..hub.seen_by(Some("nora"))
    };
    let stage = open(&folder, server);
    stage.assert_shows(&["Merge requests are read on GitHub, GitLab, Gitea and Forgejo."]);
    assert!(hub.server.seen().is_empty());
}
