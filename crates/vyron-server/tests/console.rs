//! The console in a browser: coming in with a code, reading, answering, and
//! what a page never lets happen.

mod up;

use std::time::Duration;
use up::{Browser, Up};
use vyron_collaboration::wire::*;
use vyron_understand::memory::Memory;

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
    // Something to do, for someone: on their first page until it is done.
    let form = [
        ("mark", &*mark),
        ("do", "add"),
        ("title", "Call the bank"),
        ("todo", "yes"),
        ("who", "Nora Petit"),
    ];
    let option = "<option>Nora Petit</option>";
    phone
        .send(&path, &form)
        .shows(&["To do · Nora Petit", "It is done", option]);
    phone
        .get("/console")
        .shows(&["For you to do", "Call the bank"]);
    let notes = Memory::parse(&nora.reads(shop, "notes").unwrap().text).unwrap();
    let task = notes.entries.last().unwrap().clone();
    assert_eq!(task.task.unwrap().who, "Nora Petit");
    let id = task.id.to_string();
    phone.send(&path, &[("mark", &mark), ("do", "settle"), ("note", &id)]);
    assert!(!phone.get("/console").body.contains("Call the bank"));
    phone
        .send(&path, &[("mark", &mark), ("do", "settle"), ("note", "5")])
        .shows(&["Settled · 2", "Open again"]);
    // VYRON reads it, and what the page does not know is still there.
    let there = nora.reads(shop, "notes").unwrap();
    assert!(there.text.contains("\"color\": \"red\""));
    let memory = Memory::parse(&there.text).unwrap();
    assert_eq!(memory.entries[0].replies[0].author, "Nora Petit");
    assert!(memory.entries[0].settled.is_some());
    assert_eq!(memory.entries[1].title, "Accents: é ñ");
    assert_eq!(there.written, 6);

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
    assert_eq!(ada.writes(shop, "notes", 6, "x"), Err(Refusal::Forbidden));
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

fn at_work(id: &str, asks: Option<Asked>) -> Work {
    Work {
        id: id.into(),
        kind: WorkKind::Agent,
        title: "Prices in <cents>".into(),
        project: "shop".into(),
        state: if asks.is_some() {
            WorkState::Asks
        } else {
            WorkState::Runs
        },
        said: "Step 3 of 20".into(),
        since: 1,
        stops: true,
        steps: Vec::new(),
        changes: vec![WorkChange {
            path: "src/cart.rs".into(),
            added: 1,
            removed: 1,
            lines: "@@ 3\n-let a = \"<b>\";\n+let a = 2;\n".into(),
        }],
        asks,
    }
}

/// An agent that waits on a computer is answered from a phone: by its person,
/// once, and only when it can be from afar.
#[test]
fn an_agent_is_answered_from_a_phone() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, _) = nora.makes("Friends");
    let ada = up.join(&nora.invites(team, Role::Owner), "Ada").unwrap();
    let mut phone = Browser::new(&up);
    phone.enters(&nora).shows(&["Your work"]);
    phone.get("/console/work").shows(&["Nothing goes on now."]);
    let mut desk = nora.listens();
    let asked = |number, yes| {
        Some(Asked {
            number,
            to: AsksTo::Run,
            what: "cargo test && echo '<done>'".into(),
            yes,
        })
    };
    let tells = |desk: &mut up::Ear, works: Vec<Work>| desk.say(&Say::Works { works });
    tells(
        &mut desk,
        vec![at_work("a-1", asked(7, true)), at_work("b-1", None)],
    );
    let sees = |phone: &mut Browser, part: &str| {
        let end = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let page = phone.get("/console/work");
            if page.body.contains(part) {
                return page;
            }
            assert!(std::time::Instant::now() < end, "no {part}: {}", page.body);
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let page = sees(&mut phone, "Allow once");
    page.shows(&[
        "Waits for you",
        "Prices in &lt;cents&gt;",
        "laptop",
        "It asks to run this command:",
        "cargo test &amp;&amp; echo &#39;&lt;done&gt;&#39;",
        "Step 3 of 20",
        "src/cart.rs",
        "+1",
    ]);
    assert_eq!(page.head["refresh"], "15");
    phone.get("/console").shows(&["Waits for you · 1"]);
    let after = "/console/work/";
    let at = page.body.find(after).unwrap() + after.len();
    let window = page.body[at..].split('/').next().unwrap().to_owned();
    let place = format!("/console/work/{window}/a-1");
    let lines = phone.get(&format!("{place}/0"));
    lines.shows(&["-let a = &quot;&lt;b&gt;&quot;;", "+let a = 2;"]);

    // Someone else, an owner of the same team, neither sees nor answers.
    let mut theirs = Browser::new(&up);
    let their_mark = theirs.enters(&ada).mark();
    theirs.get("/console/work").shows(&["Nothing goes on now."]);
    let yes = |mark: &str, number: &str| {
        [("mark", mark), ("do", "yes"), ("number", number)]
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
    };
    let send = |who: &mut Browser, place: &str, form: &[(String, String)]| {
        let form: Vec<(&str, &str)> = form.iter().map(|(a, b)| (&**a, &**b)).collect();
        who.ask("POST", place, &form).status
    };
    assert_eq!(send(&mut theirs, &place, &yes(&their_mark, "7")), 404);
    assert_eq!(theirs.get(&format!("{place}/0")).status, 404);

    let mark = page.mark();
    assert_eq!(send(&mut phone, &place, &yes("wrong", "7")), 403);
    assert_eq!(
        send(&mut phone, &place, &yes(&mark, "6")),
        404,
        "another question"
    );
    assert_eq!(send(&mut phone, &place, &yes(&mark, "7")), 303);
    assert_eq!(send(&mut phone, &place, &yes(&mark, "7")), 404, "once");
    let answer = |t: &Tell| matches!(t, Tell::Answer { .. } | Tell::Stop { .. });
    let told = desk.until("the answer", answer);
    let wanted = Tell::Answer {
        work: "a-1".into(),
        number: 7,
        yes: true,
    };
    assert_eq!(told, wanted);

    // What could be lost is allowed on the computer only; no is always heard.
    tells(&mut desk, vec![at_work("a-1", asked(8, false))]);
    let page = sees(&mut phone, "Yes is said on the computer only");
    assert!(!page.body.contains("Allow once"));
    assert_eq!(send(&mut phone, &place, &yes(&mark, "8")), 404);
    let no = [("mark", &*mark), ("do", "no"), ("number", "8")];
    assert_eq!(phone.ask("POST", &place, &no).status, 303);
    assert!(matches!(
        desk.until("no", answer),
        Tell::Answer { yes: false, .. }
    ));
    let stop = [("mark", &*mark), ("do", "stop")];
    assert_eq!(phone.ask("POST", &place, &stop).status, 303);
    desk.until("stop", |t| *t == Tell::Stop { work: "a-1".into() });

    // VYRON is closed: nothing is left of it on the server.
    drop(desk);
    sees(&mut phone, "Nothing goes on now.");
    assert_eq!(phone.ask("POST", &place, &stop).status, 404);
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

/// A phone puts the console on its first screen: what it reads for that is
/// there before anyone comes in, and says only the name of the server.
#[test]
fn a_phone_keeps_the_console_as_an_application() {
    let up = Up::new();
    let mut phone = Browser::new(&up);
    let page = phone.get("/console");
    page.shows(&[
        "rel=\"manifest\" href=\"/console/app.webmanifest\"",
        "rel=\"apple-touch-icon\" href=\"/console/pictures/180.png\"",
    ]);
    let said = phone.get("/console/app.webmanifest");
    assert_eq!(said.status, 200);
    let said: serde_json::Value = serde_json::from_str(&said.body).unwrap();
    assert_eq!(said["name"], "VYRON · The shop");
    assert_eq!(
        (&said["start_url"], &said["display"]),
        (&"/console".into(), &"standalone".into())
    );
    for picture in said["icons"].as_array().unwrap() {
        let path = picture["src"].as_str().unwrap();
        assert_eq!(phone.get(path).status, 200, "{path}");
    }
    assert_eq!(phone.get("/console/pictures/180.png").status, 200);
    assert_eq!(phone.get("/console/pictures/other.png").status, 404);
}
