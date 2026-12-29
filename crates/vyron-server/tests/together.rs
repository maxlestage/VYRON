//! The window's side against a real server: joining, asking, putting together
//! what two people wrote, and hearing it as it happens, whatever is cut.

mod up;

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use up::Up;
use vyron_collaboration::client::{Client, Place, Trouble};
use vyron_collaboration::live::{Heard, Live};
use vyron_collaboration::proof::DeviceKey;
use vyron_collaboration::wire::*;
use vyron_platform_core::ServerId;

fn come(up: &Up, invitation: &str, name: &str) -> Result<Client, Trouble> {
    let place = Place::parse(&format!("http://{}", up.at)).unwrap();
    let key = DeviceKey::new().unwrap();
    let account = place.join(invitation, name, "laptop", &key)?;
    Client::new(account, key)
}

fn first(up: &Up) -> Client {
    let invitation = up.store().invite_admin().unwrap().invitation;
    come(up, &invitation, "Nora Petit").unwrap()
}

fn listens(client: &Client) -> (Live, Receiver<Heard>) {
    let (tell, told) = channel();
    let live = Live::start(client.clone(), move |heard| tell.send(heard).is_ok());
    (live.unwrap(), told)
}

#[track_caller]
fn until(told: &Receiver<Heard>, what: &str, like: impl Fn(&Heard) -> bool) -> Heard {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        if let Ok(heard) = told.recv_timeout(Duration::from_millis(200))
            && like(&heard)
        {
            return heard;
        }
    }
    panic!("never heard: {what}");
}

fn wrote(times: u64) -> impl Fn(&Heard) -> bool {
    move |heard| matches!(heard, Heard::Told(Tell::Event(Event { what: Happened::Wrote { written, .. }, .. })) if *written == times)
}

/// Lines from both sides, once each: a rule simple enough for a test.
fn lines_of_both(here: &str) -> impl FnMut(&Document) -> Option<String> {
    let here = here.to_owned();
    move |there| {
        let mut all: Vec<&str> = there.text.lines().chain(here.lines()).collect();
        all.sort_unstable();
        all.dedup();
        Some(all.join("\n"))
    }
}

#[test]
fn two_people_put_together_what_they_wrote_and_hear_it() {
    let up = Up::new();
    let nora = first(&up);
    let team = nora.make_team("The shop").unwrap();
    let shop = nora.make_workspace(team, "Shop", Some("https://example.com/nora/shop"));
    let shop = shop.unwrap();
    let invitation = nora.invite(team, Role::Member).unwrap();
    let ada = come(&up, &invitation.invitation, "Ada King").unwrap();
    assert_eq!(ada.me().unwrap().teams[0].workspaces[0].workspace, shop);

    let (live, told) = listens(&ada);
    live.watch(shop, 0);
    live.here(shop, Some("src/cart.rs".into()));
    until(&told, "open", |heard| *heard == Heard::Open);
    until(&told, "she is there", |heard| {
        matches!(heard, Heard::Told(Tell::Present { people, .. })
            if people.len() == 1 && people[0].file.as_deref() == Some("src/cart.rs"))
    });
    nora.bring_together(shop, "notes", &mut lines_of_both("nora"))
        .unwrap();
    until(&told, "Nora wrote", wrote(1));
    let all = ada
        .bring_together(shop, "notes", &mut lines_of_both("ada"))
        .unwrap();
    assert_eq!((&*all.text, all.written), ("ada\nnora", 2));
    // The same once more: nothing is written.
    let all = ada
        .bring_together(shop, "notes", &mut lines_of_both("ada"))
        .unwrap();
    assert_eq!(all.written, 2);
    // Both at once, many times.
    std::thread::scope(|scope| {
        for (who, name) in [(&nora, "n"), (&ada, "a")] {
            scope.spawn(move || {
                for turn in 0..10 {
                    let line = format!("{name}{turn}");
                    who.bring_together(shop, "notes", &mut lines_of_both(&line))
                        .unwrap();
                }
            });
        }
    });
    let all = nora.document(shop, "notes").unwrap();
    assert_eq!(all.text.lines().count(), 22);
    until(&told, "the last", wrote(22));
    drop(live);
}

/// The server stops, and starts again elsewhere in time: the talk opens again
/// by itself, and what was missed is heard once.
#[test]
fn a_talk_that_is_cut_opens_again_and_misses_nothing() {
    let up = Up::new();
    let nora = first(&up);
    let team = nora.make_team("The shop").unwrap();
    let shop = nora.make_workspace(team, "Shop", None).unwrap();
    let (live, told) = listens(&nora);
    live.watch(shop, 0);
    until(&told, "who is there", |heard| {
        matches!(heard, Heard::Told(Tell::Present { .. }))
    });
    nora.bring_together(shop, "notes", &mut lines_of_both("1"))
        .unwrap();
    until(&told, "the first", wrote(1));

    let at = up.at;
    let folder = up.down();
    let cut = |heard: &Heard| matches!(heard, Heard::Cut(Trouble::Unreachable, _));
    until(&told, "cut", cut);
    assert_eq!(nora.me(), Err(Trouble::Unreachable));
    // Written while nobody could hear: by another, on the server itself.
    let settings = vyron_server::settings::Settings {
        listen: at,
        ..Default::default()
    };
    let up = Up::with(folder, settings);
    nora.bring_together(shop, "notes", &mut lines_of_both("2"))
        .unwrap();
    until(&told, "what was missed", wrote(2));
    let again = std::iter::from_fn(|| told.recv_timeout(Duration::from_millis(500)).ok());
    assert_eq!(
        again
            .filter(|heard| wrote(1)(heard) || wrote(2)(heard))
            .count(),
        0
    );
    drop(live);
    drop(up);
}

/// A computer taken out hears that it is over, and does not knock for ever.
#[test]
fn a_computer_taken_out_stops_asking() {
    let up = Up::new();
    let nora = first(&up);
    let invitation = nora.invite_device().unwrap();
    let phone = come(&up, &invitation.invitation, "Whoever").unwrap();
    let (_live, told) = listens(&phone);
    until(&told, "open", |heard| *heard == Heard::Open);
    nora.forget_device(phone.account().device).unwrap();
    until(&told, "over", |heard| {
        *heard == Heard::Over(Trouble::Refused(Refusal::Session))
    });
    assert_eq!(phone.me(), Err(Trouble::Refused(Refusal::Session)));
    assert!(
        told.recv_timeout(Duration::from_secs(1)).is_err(),
        "the talk ended"
    );
}

/// Another server at the same address is given nothing to use.
#[test]
fn nothing_is_signed_for_another_server() {
    let up = Up::new();
    let nora = first(&up);
    let mut account = nora.account().clone();
    account.server = ServerId::random().unwrap();
    let fooled = Client::new(account, DeviceKey::new().unwrap()).unwrap();
    assert_eq!(fooled.me(), Err(Trouble::Another));

    let nobody = Place::parse("http://127.0.0.1:1").unwrap();
    assert_eq!(nobody.hello(), Err(Trouble::Unreachable));
    // Something else answers there.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let _ = stream.read(&mut [0; 2048]);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\nConnection: close\r\n\r\n<html/>",
            );
        }
    });
    let other = Place::parse(&format!("http://{at}")).unwrap();
    assert_eq!(other.hello(), Err(Trouble::NotOne));
}
