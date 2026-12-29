//! The console in a browser: coming in with a code, reading, answering, and
//! what a page never lets happen.

mod up;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;
use up::{One, Up};
use vyron_collaboration::wire::*;
use vyron_understand::memory::Memory;

/// A browser, that keeps its cookie and runs nothing.
struct Browser {
    at: SocketAddr,
    cookie: Option<String>,
    language: &'static str,
}

struct Page {
    status: u16,
    head: BTreeMap<String, String>,
    body: String,
}

impl Page {
    /// The mark of its forms.
    fn mark(&self) -> String {
        let start = "name=\"mark\" value=\"";
        let at = self.body.find(start).expect("a form") + start.len();
        self.body[at..].split('"').next().unwrap().to_owned()
    }

    #[track_caller]
    fn shows(&self, parts: &[&str]) {
        for part in parts {
            assert!(self.body.contains(part), "no {part:?} in {}", self.body);
        }
    }
}

fn escaped(text: &str) -> String {
    let good = |b: u8| b.is_ascii_alphanumeric();
    text.bytes()
        .map(|b| {
            if good(b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

impl Browser {
    fn new(up: &Up) -> Browser {
        Browser {
            at: up.at,
            cookie: None,
            language: "en",
        }
    }

    fn ask(&mut self, way: &str, path: &str, form: &[(&str, &str)]) -> Page {
        let body: Vec<String> = form
            .iter()
            .map(|(name, value)| format!("{name}={}", escaped(value)))
            .collect();
        let body = body.join("&");
        let cookie = self
            .cookie
            .as_ref()
            .map_or_else(String::new, |c| format!("Cookie: a=b; {c}\r\n"));
        let mut stream = TcpStream::connect(self.at).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        write!(
            stream,
            "{way} {path} HTTP/1.1\r\nHost: {}\r\nAccept-Language: {}\r\n{cookie}Connection: close\r\n\
             Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
            self.at,
            self.language,
            body.len()
        )
        .unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        let mut lines = head.lines();
        let status = lines
            .next()
            .unwrap()
            .split(' ')
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let head: BTreeMap<String, String> = lines
            .filter_map(|line| line.split_once(": "))
            .map(|(name, value)| (name.to_lowercase(), value.to_owned()))
            .collect();
        if let Some(set) = head.get("set-cookie") {
            self.cookie = Some(set.split(';').next().unwrap().to_owned());
        }
        Page {
            status,
            head,
            body: body.to_owned(),
        }
    }

    fn get(&mut self, path: &str) -> Page {
        self.ask("GET", path, &[])
    }

    /// Sends a form, and goes where it leads.
    fn send(&mut self, path: &str, form: &[(&str, &str)]) -> Page {
        let done = self.ask("POST", path, form);
        match done.head.get("location").cloned() {
            Some(to) if done.status == 303 => self.get(to.split('#').next().unwrap()),
            _ => done,
        }
    }

    fn enters(&mut self, one: &One) -> Page {
        let code: Code = one.post("/v1/me/console", &()).unwrap();
        self.send("/console/enter", &[("code", &code.code)])
    }
}

#[test]
fn a_person_reads_and_answers_from_a_phone() {
    let up = Up::new();
    let nora = up.admin("Nora Petit");
    let (team, shop) = nora.makes("The <friends>");
    let mut phone = Browser::new(&up);
    let outside = phone.get("/console");
    assert_eq!(outside.status, 401);
    outside.shows(&["Come in", "it gives a code"]);
    let home = phone.enters(&nora);
    assert_eq!(home.status, 200);
    home.shows(&[
        "The shop",
        "The &lt;friends&gt;",
        "Nora Petit",
        "laptop",
        "lang=\"en\"",
    ]);
    // As VYRON has them: with a note whose text tries to be something else.
    let hers = r#"{"version":1,"entries":[{"id":5,"kind":"decision","author":"Ada","time":10,
        "title":"<script>alert(1)</script>","body":"a \"quote\" & 'more'",
        "pin":{"file":"src/cart.rs","line":3},"color":"red"}]}"#;
    nora.writes(shop, "notes", 0, hers).unwrap();
    let path = format!("/console/projects/{shop}");
    let page = phone.get(&path);
    page.shows(&[
        "&lt;script&gt;alert(1)&lt;/script&gt;",
        "a &quot;quote&quot; &amp; &#39;more&#39;",
        "src/cart.rs:3",
        "Decision",
        "Nora Petit wrote in the notes",
    ]);
    assert!(!page.body.contains("<script"));
    let mark = page.mark();
    let page = phone.send(
        &path,
        &[
            ("mark", &mark),
            ("do", "reply"),
            ("note", "5"),
            ("text", "Since May.\r\nReally."),
        ],
    );
    page.shows(&["Since May.\nReally."]);
    phone
        .send(
            &path,
            &[
                ("mark", &mark),
                ("do", "add"),
                ("title", "Accents: é ñ"),
                ("body", ""),
            ],
        )
        .shows(&["Accents: é ñ"]);
    phone
        .send(&path, &[("mark", &mark), ("do", "settle"), ("note", "5")])
        .shows(&["Settled · 1", "Open again"]);
    // VYRON reads it, and what the page does not know is still there.
    let there = nora.reads(shop, "notes").unwrap();
    assert!(there.text.contains("\"color\": \"red\""));
    let memory = Memory::parse(&there.text).unwrap();
    assert_eq!(memory.entries[0].replies[0].author, "Nora Petit");
    assert!(memory.entries[0].settled.is_some());
    assert_eq!(memory.entries[1].title, "Accents: é ñ");
    assert_eq!(there.written, 4);

    // Who is there, as it is.
    let mut ear = nora.listens();
    let file = Some("src/<b>.rs".into());
    ear.say(&Say::Watch {
        workspace: shop,
        after: 0,
    });
    ear.say(&Say::Here {
        workspace: shop,
        file,
    });
    ear.until(
        "there",
        |t| matches!(t, Tell::Present { people, .. } if people.len() == 1),
    );
    phone
        .get(&path)
        .shows(&["Nora Petit <span class=\"soft code\">src/&lt;b&gt;.rs"]);
    phone.language = "fr-FR,fr;q=0.9";
    phone.get(&path).shows(&["Là maintenant", "lang=\"fr\""]);
    phone.language = "en";

    // An owner invites, changes a role and takes someone out.
    let path = format!("/console/teams/{team}");
    let page = phone.send(&path, &[("mark", &mark), ("role", "member")]);
    let given = page
        .body
        .split("class=\"code\">")
        .nth(1)
        .unwrap()
        .split('<')
        .next()
        .unwrap();
    let ada = up.join(given, "Ada King").unwrap();
    assert!(!phone.get(&path).body.contains(given), "shown once");
    let hers = format!("{path}/people/{}", ada.joined.person);
    phone.send(&hers, &[("mark", &mark), ("role", "guest")]);
    assert_eq!(ada.writes(shop, "notes", 4, "x"), Err(Refusal::Forbidden));
    // Looking at the page that asks does nothing.
    phone
        .get(&hers)
        .shows(&["Really take this person out of the team?"]);
    assert!(ada.reads(shop, "notes").is_ok());
    phone.send(&hers, &[("mark", &mark), ("out", "yes")]);
    assert_eq!(ada.reads(shop, "notes"), Err(Refusal::Missing));
    // Nora is the only owner.
    let mine = format!("{path}/people/{}", nora.joined.person);
    let page = phone.send(&mine, &[("mark", &mark), ("out", "yes")]);
    assert_eq!(page.status, 409);
    page.shows(&["A team needs an owner"]);

    let page = phone.send("/console/leave", &[("mark", &mark)]);
    assert_eq!(page.status, 401);
    assert!(nora.get::<Me>("/v1/me").is_ok(), "only the page is closed");
}

/// The files of the team are saved from a page, and never opened in it.
#[test]
fn files_are_saved_with_their_name() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (_, shop) = nora.makes("Friends");
    let mallory = up.admin("Mallory");
    let hello = "<script>alert(1)</script>";
    let print = vyron_collaboration::proof::print(hello);
    let keep = Keep {
        id: vyron_platform_core::ArtifactId::of([7; 32]),
        files: vec![Piece {
            path: "dist/a \"b\" é.html".into(),
            print: print.clone(),
            size: hello.len() as u64,
            runs: false,
        }],
        made: r#"{"step":"<b>Package</b>"}"#.into(),
    };
    let path = format!("/v1/workspaces/{shop}/artifacts");
    let awaited: Awaited = nora.post(&path, &keep).unwrap();
    assert_eq!(awaited.missing, [print.as_str()]);
    let sent = std::process::Command::new("curl")
        .args([
            "-sS",
            "--noproxy",
            "*",
            "-X",
            "PUT",
            "--data-binary",
            hello,
            "-H",
        ])
        .arg(format!("Authorization: Bearer {}", nora.token))
        .arg(format!(
            "http://{}/v1/workspaces/{shop}/contents/{print}",
            up.at
        ))
        .status();
    assert!(sent.unwrap().success());
    let awaited: Awaited = nora.post(&path, &keep).unwrap();
    assert!(awaited.missing.is_empty());

    let mut phone = Browser::new(&up);
    phone.enters(&nora);
    let page = phone.get(&format!("/console/projects/{shop}"));
    page.shows(&[
        "Files",
        "&lt;b&gt;Package&lt;/b&gt;",
        "a &quot;b&quot; é.html",
        "25 B",
        "Nora sent files",
    ]);
    let path = format!("/console/projects/{shop}/files/{}/0", keep.id);
    assert!(page.body.contains(&path));
    let file = phone.get(&path);
    assert_eq!((file.status, file.body.as_str()), (200, hello));
    assert_eq!(file.head["content-type"], "application/octet-stream");
    assert_eq!(
        file.head["content-disposition"],
        "attachment; filename*=UTF-8''a%20%22b%22%20%C3%A9.html"
    );
    assert!(file.head["content-security-policy"].contains("default-src 'none'"));
    assert_eq!(phone.get(&path.replace("/0", "/1")).status, 404);
    let mut theirs = Browser::new(&up);
    assert_eq!(theirs.get(&path).status, 401);
    theirs.enters(&mallory);
    assert_eq!(theirs.get(&path).status, 404);
}

/// A guest reads; someone else sees nothing, not even that it is there.
#[test]
fn a_page_gives_no_right_of_its_own() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, shop) = nora.makes("Friends");
    nora.writes(
        shop,
        "notes",
        0,
        r#"{"version":1,"entries":[{"id":5,"title":"Ours"}]}"#,
    )
    .unwrap();
    let guest = up.join(&nora.invites(team, Role::Guest), "Grace").unwrap();
    let mallory = up.admin("Mallory");
    let (mut hers, mut theirs) = (Browser::new(&up), Browser::new(&up));
    let mark = hers.enters(&guest).mark();
    let path = format!("/console/projects/{shop}");
    let page = hers.get(&path);
    page.shows(&["Ours"]);
    assert!(
        !page.body.contains("name=\"do\""),
        "a guest has no form to write"
    );
    let done = hers.ask(
        "POST",
        &path,
        &[("mark", &mark), ("do", "settle"), ("note", "5")],
    );
    assert_eq!(done.status, 403);
    let done = hers.ask(
        "POST",
        &format!("/console/teams/{team}"),
        &[("mark", &mark), ("role", "owner")],
    );
    assert_eq!(done.status, 403);

    let mark = theirs.enters(&mallory).mark();
    let nowhere = "/console/projects/w-00000000000000000000000000000000";
    let (there, not) = (theirs.get(&path), theirs.get(nowhere));
    assert_eq!((there.status, not.status), (404, 404));
    assert_eq!(there.body, not.body, "nothing says that it is there");
    let done = theirs.ask(
        "POST",
        &path,
        &[("mark", &mark), ("do", "settle"), ("note", "5")],
    );
    assert_eq!(done.status, 404);
    assert_eq!(theirs.get(&format!("/console/teams/{team}")).status, 404);
    assert_eq!(nora.reads(shop, "notes").unwrap().written, 1);
}

/// Another site cannot send a form in the name of the person, nor hold the
/// page; the cookie is read by nothing that runs.
#[test]
fn another_site_does_nothing_in_the_name_of_the_person() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (_, shop) = nora.makes("Friends");
    let mut phone = Browser::new(&up);
    let code: Code = nora.post("/v1/me/console", &()).unwrap();
    let done = phone.ask(
        "POST",
        "/console/enter",
        &[("code", &code.code.to_lowercase())],
    );
    assert_eq!(done.status, 303);
    let cookie = &done.head["set-cookie"];
    for part in ["HttpOnly", "SameSite=Strict", "Path=/console"] {
        assert!(cookie.contains(part), "{cookie}");
    }
    let page = phone.get("/console");
    let policy = &page.head["content-security-policy"];
    for part in [
        "default-src 'none'",
        "form-action 'self'",
        "frame-ancestors 'none'",
    ] {
        assert!(policy.contains(part), "{policy}");
    }
    assert_eq!(page.head["cache-control"], "no-store");
    assert_eq!(page.head["referrer-policy"], "no-referrer");
    let path = format!("/console/projects/{shop}");
    for form in [
        &[("do", "add"), ("title", "x")][..],
        &[("do", "add"), ("title", "x"), ("mark", "guessed")],
    ] {
        assert_eq!(phone.ask("POST", &path, form).status, 403);
    }
    assert_eq!(phone.ask("POST", "/console/leave", &[]).status, 403);
    assert_eq!(nora.reads(shop, "notes").unwrap().written, 0);
    // The session of the page opens nothing else than what the person may.
    let mark = page.mark();
    let empty = phone.ask(
        "POST",
        &path,
        &[("mark", &mark), ("do", "add"), ("title", " ")],
    );
    assert_eq!(empty.status, 422);
    let odd = phone.ask(
        "POST",
        &path,
        &[("mark", &mark), ("do", "erase"), ("note", "5")],
    );
    assert_eq!(odd.status, 404);
}

/// A code is good once, and the page ends with the computer it came from.
#[test]
fn a_code_is_good_once_and_the_page_ends_with_its_computer() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (first, second): (Code, Code) = (
        nora.post("/v1/me/console", &()).unwrap(),
        nora.post("/v1/me/console", &()).unwrap(),
    );
    let mut phone = Browser::new(&up);
    // The one before is not good any more: there is one at a time.
    for code in [&*first.code, "", "ABCDE-FGHJK"] {
        let page = phone.ask("POST", "/console/enter", &[("code", code)]);
        assert_eq!(page.status, 410, "{code}");
        page.shows(&["This code was used"]);
    }
    let typed = format!(" {} ", second.code.replace('-', " "));
    assert_eq!(
        phone.send("/console/enter", &[("code", &typed)]).status,
        200
    );
    let mut other = Browser::new(&up);
    let page = other.ask("POST", "/console/enter", &[("code", &second.code)]);
    assert_eq!(page.status, 410);
    // Tried without end, it waits.
    let refused = (0..40).filter(|_| {
        other
            .ask("POST", "/console/enter", &[("code", "ABCDE-FGHJK")])
            .status
            == 429
    });
    assert!(refused.count() >= 5);

    let device = nora.joined.device;
    up.store().remove_person(nora.joined.person).unwrap();
    assert_eq!(phone.get("/console").status, 401, "{device}");
}
