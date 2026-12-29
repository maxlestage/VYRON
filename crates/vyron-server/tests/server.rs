//! A team works through its server: what each may do, what they write at the
//! same time, what they miss while they are away, and what they never see of
//! another team.

mod up;

use std::collections::BTreeSet;
use std::time::Duration;
use up::{Up, ask, folder};
use vyron_collaboration::proof::{DeviceKey, to_join, to_open};
use vyron_collaboration::wire::*;
use vyron_platform_core::DeviceId;
use vyron_server::kept;
use vyron_server::store::Store;

const SHORT: Duration = Duration::from_millis(600);

fn wrote(document: &str, written: u64) -> impl Fn(&Tell) -> bool {
    let what = Happened::Wrote {
        document: document.into(),
        written,
    };
    move |tell| matches!(tell, Tell::Event(event) if event.what == what)
}

#[test]
fn a_team_shares_a_document_and_each_does_what_they_may() {
    let up = Up::new();
    let nora = up.admin("Nora Petit");
    let (team, shop) = nora.makes("The shop");
    let ada = up
        .join(&nora.invites(team, Role::Member), "Ada King")
        .unwrap();
    let guest = up.join(&nora.invites(team, Role::Guest), "Grace").unwrap();

    assert_eq!(nora.reads(shop, "notes").unwrap().written, 0);
    assert_eq!(ada.writes(shop, "notes", 0, "one"), Ok(1));
    let read = guest.reads(shop, "notes").unwrap();
    assert_eq!((&*read.text, read.by.as_deref()), ("one", Some("Ada King")));
    assert_eq!(
        guest.writes(shop, "notes", 1, "two"),
        Err(Refusal::Forbidden)
    );

    // Only an owner decides who is there; only who runs the server makes teams.
    let invite = Invite { role: Role::Owner };
    let path = format!("/v1/teams/{team}/invitations");
    for one in [&ada, &guest] {
        let refused: Result<Invitation, _> = one.post(&path, &invite);
        assert_eq!(refused, Err(Refusal::Forbidden));
        let make = Make {
            name: "Mine".into(),
            remote: None,
        };
        let refused: Result<Made, _> = one.post("/v1/teams", &make);
        assert_eq!(refused, Err(Refusal::Forbidden));
    }
    let people: Team = guest.get(&format!("/v1/teams/{team}")).unwrap();
    let seen: Vec<_> = people.people.iter().map(|p| (&*p.name, p.role)).collect();
    let wanted = [
        ("Ada King", Role::Member),
        ("Grace", Role::Guest),
        ("Nora Petit", Role::Owner),
    ];
    assert_eq!(seen, wanted);
    let me: Me = ada.get("/v1/me").unwrap();
    assert_eq!(me.teams[0].workspaces[0].access, Access::Write);
}

/// Nothing of a team is seen by another, not even that it is there.
#[test]
fn a_team_is_not_there_for_another() {
    let up = Up::new();
    let (nora, other) = (up.admin("Nora"), up.admin("Mallory"));
    let (team, shop) = nora.makes("The shop");
    let (_, theirs) = other.makes("Another");
    nora.writes(shop, "notes", 0, "ours").unwrap();
    let nowhere = "w-00000000000000000000000000000000";
    for workspace in [shop.to_string(), nowhere.into(), "w-".into(), "..".into()] {
        let base = format!("/v1/workspaces/{workspace}");
        let read: Result<Document, _> = other.get(&format!("{base}/documents/notes"));
        assert_eq!(read, Err(Refusal::Missing), "{workspace}");
        let read: Result<Events, _> = other.get(&format!("{base}/events"));
        assert_eq!(read, Err(Refusal::Missing), "{workspace}");
        let text = Write {
            over: 1,
            text: "mine".into(),
        };
        let write: Result<Written, _> = other.put(&format!("{base}/documents/notes"), &text);
        assert_eq!(write, Err(Refusal::Missing), "{workspace}");
    }
    let read: Result<Team, _> = other.get(&format!("/v1/teams/{team}"));
    assert_eq!(read, Err(Refusal::Missing));
    let path = format!("/v1/teams/{team}/people/{}", nora.joined.person);
    assert_eq!(other.delete(&path), Err(Refusal::Missing));
    // One who runs the server is no more there than another.
    let me: Me = other.get("/v1/me").unwrap();
    assert_eq!(me.teams.len(), 1);
    assert_eq!(me.teams[0].workspaces[0].workspace, theirs);

    // Nor is anything heard.
    let mut ear = other.listens();
    ear.say(&Say::Watch {
        workspace: shop,
        after: 0,
    });
    let closed = ear.until("closed", |t| matches!(t, Tell::Closed { .. }));
    assert_eq!(closed, Tell::Closed { workspace: shop });
    ear.say(&Say::Here {
        workspace: shop,
        file: None,
    });
    nora.writes(shop, "notes", 1, "ours again").unwrap();
    assert_eq!(ear.hears(SHORT), None);
    let mut hers = nora.listens();
    hers.say(&Say::Watch {
        workspace: shop,
        after: 0,
    });
    let there = hers.until("who is there", |t| matches!(t, Tell::Present { .. }));
    let nobody = Tell::Present {
        workspace: shop,
        people: vec![],
    };
    assert_eq!(there, nobody, "Mallory said she was there");
}

/// Ten people write at once: each writing is there, in some order, and none
/// went over another without a word.
#[test]
fn those_who_write_at_once_lose_nothing() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, shop) = nora.makes("The shop");
    let people: Vec<_> = (0..5)
        .map(|n| {
            up.join(&nora.invites(team, Role::Member), &format!("P{n}"))
                .unwrap()
        })
        .collect();
    std::thread::scope(|scope| {
        for (n, one) in people.iter().enumerate() {
            scope.spawn(move || {
                for turn in 0..6 {
                    // As a window does: read, add, write; and again when
                    // someone was faster.
                    loop {
                        let read = one.reads(shop, "notes").unwrap();
                        let text = format!("{}{n}-{turn}\n", read.text);
                        match one.writes(shop, "notes", read.written, &text) {
                            Ok(written) => {
                                assert_eq!(written, read.written + 1);
                                break;
                            }
                            Err(Refusal::Changed { written }) => assert!(written > read.written),
                            Err(why) => panic!("{why:?}"),
                        }
                    }
                }
            });
        }
    });
    let all = nora.reads(shop, "notes").unwrap();
    assert_eq!(all.written, 30);
    let lines: BTreeSet<&str> = all.text.lines().collect();
    assert_eq!(lines.len(), 30);
    // Each writing was told once, in the order it was done.
    let events: Events = nora
        .get(&format!("/v1/workspaces/{shop}/events?after=0"))
        .unwrap();
    let versions: Vec<u64> = events
        .events
        .iter()
        .filter_map(|e| match e.what {
            Happened::Wrote { written, .. } => Some(written),
            _ => None,
        })
        .collect();
    assert_eq!(versions, (1..=30).collect::<Vec<_>>());
    assert!(
        events
            .events
            .windows(2)
            .all(|two| two[0].number < two[1].number)
    );
}

/// A window that was away hears what it missed, once, then what comes; a
/// server that starts again changes nothing to that.
#[test]
fn one_who_comes_back_hears_what_they_missed_once() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, shop) = nora.makes("The shop");
    let mut ada = up.join(&nora.invites(team, Role::Member), "Ada").unwrap();
    let mut ear = ada.listens();
    let watch = |after| Say::Watch {
        workspace: shop,
        after,
    };
    ear.say(&watch(0));
    ear.until("ready", |t| matches!(t, Tell::Present { .. }));
    nora.writes(shop, "notes", 0, "1").unwrap();
    let Tell::Event(heard) = ear.until("the first", wrote("notes", 1)) else {
        unreachable!()
    };
    assert_eq!(heard.by, "Nora");
    drop(ear);

    // The network of Ada is gone; the server is started again meanwhile.
    nora.writes(shop, "notes", 1, "2").unwrap();
    nora.writes(shop, "notes", 2, "3").unwrap();
    let up = Up::on(up.down());
    ada.at = up.at;
    // Her session is still good: it is kept, as its print.
    let mut ear = ada.listens();
    ear.say(&watch(heard.number));
    let mut heard = Vec::new();
    while let Some(tell) = ear.hears(SHORT) {
        if let Tell::Event(event) = tell {
            heard.push(event.what);
        }
    }
    let one = |written| Happened::Wrote {
        document: "notes".into(),
        written,
    };
    assert_eq!(heard, [one(2), one(3)]);
    assert_eq!(ada.writes(shop, "notes", 3, "4"), Ok(4));
    ear.until("the next", wrote("notes", 4));
}

/// Cut before anything happened, a talk still knows from where it goes on.
#[test]
fn a_talk_cut_at_once_misses_nothing() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (_, shop) = nora.makes("Friends");
    nora.writes(shop, "notes", 0, "1").unwrap();
    let watch = |after| Say::Watch {
        workspace: shop,
        after,
    };
    let from = |ear: &mut up::Ear| {
        let told = ear.until("from where", |t| matches!(t, Tell::Watching { .. }));
        let Tell::Watching { after, .. } = told else {
            unreachable!()
        };
        after
    };
    let mut ear = nora.listens();
    ear.say(&watch(0));
    let after = from(&mut ear);
    assert!(after > 0);
    drop(ear);
    nora.writes(shop, "notes", 1, "2").unwrap();
    let mut ear = nora.listens();
    ear.say(&watch(after));
    assert_eq!(from(&mut ear), after);
    ear.until("what was missed", wrote("notes", 2));
}

/// What is taken back is taken at once, for a talk that is open too.
#[test]
fn a_right_taken_back_is_gone_at_once() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, shop) = nora.makes("The shop");
    let ada = up.join(&nora.invites(team, Role::Member), "Ada").unwrap();
    let grace = up.join(&nora.invites(team, Role::Member), "Grace").unwrap();
    let watch = Say::Watch {
        workspace: shop,
        after: 0,
    };
    let here = |file: &str| Say::Here {
        workspace: shop,
        file: Some(file.into()),
    };
    let (mut hers, mut noras) = (ada.listens(), nora.listens());
    noras.say(&watch);
    hers.say(&watch);
    hers.say(&here("src/cart.rs"));
    let ada_is_there = |t: &Tell| matches!(t, Tell::Present { people, .. } if people.iter().any(|p| p.name == "Ada" && p.file.as_deref() == Some("src/cart.rs")));
    noras.until("Ada is there", ada_is_there);

    // Read only, for this one.
    let path = format!("/v1/workspaces/{shop}/people/{}", ada.joined.person);
    let set = |access| SetAccess { access };
    nora.put::<()>(&path, &set(Some(Access::Read))).unwrap();
    assert_eq!(ada.writes(shop, "notes", 0, "x"), Err(Refusal::Forbidden));
    assert!(ada.reads(shop, "notes").is_ok());
    // Nothing at all: it is as if it had never been.
    nora.put::<()>(&path, &set(Some(Access::None))).unwrap();
    hers.until("closed", |t| *t == Tell::Closed { workspace: shop });
    assert_eq!(ada.reads(shop, "notes"), Err(Refusal::Missing));
    let me: Me = ada.get("/v1/me").unwrap();
    assert!(me.teams[0].workspaces.is_empty());
    noras.until(
        "Ada is gone",
        |t| matches!(t, Tell::Present { people, .. } if people.is_empty()),
    );
    nora.writes(shop, "notes", 0, "secret").unwrap();
    while let Some(tell) = hers.hears(SHORT) {
        assert!(!matches!(tell, Tell::Event(_)), "{tell:?}");
    }
    // Only an owner decides, and an owner is never kept out.
    let path = format!("/v1/workspaces/{shop}/people/{}", nora.joined.person);
    assert_eq!(grace.put::<()>(&path, &set(None)), Err(Refusal::Forbidden));
    nora.put::<()>(&path, &set(Some(Access::None))).unwrap();
    assert!(nora.reads(shop, "notes").is_ok());

    // Out of the team: the talk goes on, about nothing of it.
    let path = format!("/v1/teams/{team}/people/{}", grace.joined.person);
    nora.delete(&path).unwrap();
    assert_eq!(grace.reads(shop, "notes"), Err(Refusal::Missing));
}

/// A computer that was lost is taken out: its session, and its talk, end.
#[test]
fn a_computer_taken_out_ends_its_session_and_its_talk() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let given: Invitation = nora.post("/v1/me/invitations", &()).unwrap();
    let phone = up.join(&given.invitation, "Whoever").unwrap();
    // It is hers: the name of the person does not change.
    let me: Me = phone.get("/v1/me").unwrap();
    assert_eq!((&*me.name, me.devices.len()), ("Nora", 2));
    let mut ear = phone.listens();
    // Another person takes nothing of hers out.
    let (team, _) = nora.makes("The shop");
    let ada = up.join(&nora.invites(team, Role::Member), "Ada").unwrap();
    let path = format!("/v1/devices/{}", phone.joined.device);
    assert_eq!(ada.delete(&path), Err(Refusal::Missing));
    nora.delete(&path).unwrap();
    assert!(ear.is_over());
    let me: Result<Me, _> = phone.get("/v1/me");
    assert_eq!(me, Err(Refusal::Session));
    let mut phone = phone;
    assert_eq!(phone.open(), Err(Refusal::Session));
    assert!(phone.tries_to_listen().is_err());
    assert!(nora.get::<Me>("/v1/me").is_ok());
}

/// An invitation is good once; what was drawn is signed once, by the computer
/// it was drawn for.
#[test]
fn nothing_is_good_twice() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, _) = nora.makes("The shop");
    let invitation = nora.invites(team, Role::Member);
    let ada = up.join(&invitation, "Ada").unwrap();
    let again = up.join(&invitation, "Mallory").map(|_| ());
    assert_eq!(again, Err(Refusal::Invitation));
    let never = up.join("never-was", "Mallory").map(|_| ());
    assert_eq!(never, Err(Refusal::Invitation));

    let draw = |device| -> String {
        let drawn: Drawn = ask(up.at, "POST", "/v1/draw", None, &Draw { device }).unwrap();
        drawn.drawn
    };
    let open = |device, drawn: &str, key: &DeviceKey, signed: &str| -> Result<Session, Refusal> {
        let text = to_open(ada.hello.server, device, signed);
        let open = Open {
            device,
            drawn: drawn.into(),
            signature: key.sign(&text).unwrap(),
        };
        ask(up.at, "POST", "/v1/session", None, &open)
    };
    let hers = ada.joined.device;
    let drawn = draw(hers);
    // With another key, then with hers but too late: it was used.
    let other = DeviceKey::new().unwrap();
    assert_eq!(open(hers, &drawn, &other, &drawn), Err(Refusal::Session));
    assert_eq!(open(hers, &drawn, &ada.key, &drawn), Err(Refusal::Session));
    let drawn = draw(hers);
    assert!(open(hers, &drawn, &ada.key, &drawn).is_ok());
    assert_eq!(open(hers, &drawn, &ada.key, &drawn), Err(Refusal::Session));
    // What was drawn for Nora is not for Ada; a computer nobody knows is told
    // nothing more than the others.
    let drawn = draw(nora.joined.device);
    assert_eq!(open(hers, &drawn, &ada.key, &drawn), Err(Refusal::Session));
    let nobody = DeviceId::random().unwrap();
    let drawn = draw(nobody);
    assert_eq!(
        open(nobody, &drawn, &ada.key, &drawn),
        Err(Refusal::Session)
    );

    // A key that one does not have, or that of another computer.
    let invitation = nora.invites(team, Role::Member);
    let text = to_join(ada.hello.server, &invitation, ada.key.public());
    let mut join = Join {
        invitation,
        name: "Mallory".into(),
        device: "x".into(),
        key: ada.key.public().into(),
        signature: other.sign(&text).unwrap(),
    };
    let come =
        |join: &Join| -> Result<Joined, Refusal> { ask(up.at, "POST", "/v1/join", None, join) };
    assert_eq!(come(&join), Err(Refusal::Unreadable));
    join.signature = ada.key.sign(&text).unwrap();
    assert_eq!(
        come(&join),
        Err(Refusal::Unreadable),
        "a key is of one computer"
    );
    // Refused, the invitation is still good.
    assert!(up.join(&join.invitation, "Grace").is_ok());
}

#[test]
fn a_team_always_has_an_owner() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, shop) = nora.makes("The shop");
    let ada = up.join(&nora.invites(team, Role::Member), "Ada").unwrap();
    let of = |one: &up::One| format!("/v1/teams/{team}/people/{}", one.joined.person);
    assert_eq!(nora.delete(&of(&nora)), Err(Refusal::Last));
    let set = SetRole { role: Role::Guest };
    assert_eq!(nora.put::<()>(&of(&nora), &set), Err(Refusal::Last));
    assert_eq!(
        up.store().remove_person(nora.joined.person),
        Err(Refusal::Last)
    );
    assert!(nora.reads(shop, "notes").is_ok(), "nothing was done");
    let set = SetRole { role: Role::Owner };
    nora.put::<()>(&of(&ada), &set).unwrap();
    nora.delete(&of(&nora)).unwrap();
    assert_eq!(nora.reads(shop, "notes"), Err(Refusal::Missing));
    assert!(ada.reads(shop, "notes").is_ok());
    up.store().remove_person(nora.joined.person).unwrap();
    assert_eq!(nora.get::<Me>("/v1/me"), Err(Refusal::Session));
}

/// What has no session, or no sense, is refused in the same few words.
#[test]
fn what_makes_no_sense_is_refused() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, shop) = nora.makes("The shop");
    for path in ["/v1/me", "/v1/live", &format!("/v1/teams/{team}")] {
        for token in [None, Some(""), Some("not-a-session")] {
            let refused: Result<serde_json::Value, _> = ask(up.at, "GET", path, token, &());
            assert_eq!(refused, Err(Refusal::Session), "{path} {token:?}");
        }
    }
    for path in ["/", "/v1", "/v2/me", "/v1/../server.db", "/server.db"] {
        let refused: Result<serde_json::Value, _> = nora.get(path);
        assert_eq!(refused, Err(Refusal::Missing), "{path}");
    }
    assert_eq!(nora.delete("/v1/hello"), Err(Refusal::Missing));
    let long = "x".repeat(MOST_NAME + 1);
    for name in ["", "  ", "a\nb", "a\u{202e}b", &long] {
        let make = Make {
            name: name.into(),
            remote: None,
        };
        let refused: Result<Made, _> = nora.post("/v1/teams", &make);
        assert_eq!(refused, Err(Refusal::Unreadable), "{name:?}");
    }
    let with = |remote: &str| -> Result<Made, Refusal> {
        let make = Make {
            name: "Shop".into(),
            remote: Some(remote.into()),
        };
        nora.post(&format!("/v1/teams/{team}/workspaces"), &make)
    };
    assert_eq!(
        with("https://nora:secret@example.com/shop"),
        Err(Refusal::Unreadable)
    );
    assert!(with("https://example.com/nora/shop").is_ok());
    assert!(with("git@example.com:nora/shop.git").is_ok());
    for name in ["Notes", "a%20b", "..", "%C3%A9", "a%2Fb"] {
        assert_eq!(
            nora.reads(shop, name).map(|_| ()),
            Err(Refusal::Missing),
            "{name}"
        );
    }
    let huge = "x".repeat(MOST_DOCUMENT + 1);
    assert_eq!(
        nora.writes(shop, "notes", 0, &huge),
        Err(Refusal::Unreadable)
    );
    let refused: Result<Made, _> = nora.post("/v1/teams", &"not what is asked");
    assert_eq!(refused, Err(Refusal::Unreadable));
}

/// One address that knocks without end is told to wait, and keeps no other
/// question from being answered.
#[test]
fn one_who_knocks_without_end_is_told_to_wait() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let device = DeviceId::random().unwrap();
    let knock =
        || -> Result<Drawn, Refusal> { ask(up.at, "POST", "/v1/draw", None, &Draw { device }) };
    let refused = (0..40).filter(|_| knock() == Err(Refusal::Busy)).count();
    assert!(refused >= 10, "{refused}");
    assert!(nora.get::<Me>("/v1/me").is_ok());
}

/// Time passes: what is over is over.
#[test]
fn what_is_over_is_forgotten() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};
    let folder = folder();
    let path = kept(&folder);
    Store::create(&path, "The shop").unwrap();
    let now = Arc::new(AtomicI64::new(1_000_000));
    let clock = Arc::clone(&now);
    let store = Store::at(&path, Box::new(move || clock.load(Ordering::SeqCst))).unwrap();
    let later = |seconds| now.fetch_add(seconds, Ordering::SeqCst);
    let server = store.hello().server;
    let key = DeviceKey::new().unwrap();
    let join = |invitation: &str| {
        let text = to_join(server, invitation, key.public());
        store.join(&Join {
            invitation: invitation.into(),
            name: "Nora".into(),
            device: "laptop".into(),
            key: key.public().into(),
            signature: key.sign(&text).unwrap(),
        })
    };
    let old = store.invite_admin().unwrap();
    later(8 * 24 * 3600);
    assert_eq!(join(&old.invitation), Err(Refusal::Invitation));
    let joined = join(&store.invite_admin().unwrap().invitation).unwrap();
    let open = |drawn: Drawn| {
        let text = to_open(server, joined.device, &drawn.drawn);
        store.open_session(&Open {
            device: joined.device,
            drawn: drawn.drawn,
            signature: key.sign(&text).unwrap(),
        })
    };
    let drawn = store.draw(joined.device).unwrap();
    later(61);
    assert_eq!(open(drawn).map(|_| ()), Err(Refusal::Session));
    let session = open(store.draw(joined.device).unwrap()).unwrap();
    assert!(store.caller(&session.token).is_ok());
    later(12 * 3600 + 1);
    assert_eq!(store.caller(&session.token), Err(Refusal::Session));

    // No secret is in the file, only prints.
    store.clean().unwrap();
    let copy = folder.join("copy.db");
    store.copy_to(&copy).unwrap();
    assert!(store.copy_to(&copy).is_err(), "never over another");
    for file in [&path, &copy] {
        let bytes = std::fs::read(file).unwrap();
        for secret in [&session.token, &old.invitation, key.secret()] {
            let found = bytes.windows(secret.len()).any(|w| w == secret.as_bytes());
            assert!(!found, "a secret is in {}", file.display());
        }
    }
    assert_eq!(Store::open(&copy).unwrap().people().unwrap().len(), 1);
    drop(store);
    let _ = std::fs::remove_dir_all(&folder);
}
