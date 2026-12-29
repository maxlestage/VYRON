//! The files a team keeps: sent, taken, taken away, and never more than what
//! a person reaches.

mod up;

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write as _};
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;
use up::{One, Up, folder};
use vyron_collaboration::client::{Account, Client, Trouble};
use vyron_collaboration::proof::DeviceKey;
use vyron_collaboration::wire::*;
use vyron_platform_core::{ArtifactId, WorkspaceId};
use vyron_server::settings::Settings;
use vyron_server::store::Store;

fn print(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn piece(path: &str, bytes: &[u8]) -> Piece {
    Piece {
        path: path.into(),
        print: print(bytes),
        size: bytes.len() as u64,
        runs: false,
    }
}

fn keep(id: u8, files: &[(&str, &[u8])]) -> Keep {
    Keep {
        id: ArtifactId::of([id; 32]),
        files: files
            .iter()
            .map(|(path, bytes)| piece(path, bytes))
            .collect(),
        made: r#"{"at":1,"workflow":"release","step":"Package"}"#.into(),
    }
}

/// The client of VYRON, for someone who is there.
fn client(up: &Up, one: &One) -> Client {
    let account = Account {
        web: format!("http://{}", up.at),
        server: one.hello.server,
        called: one.hello.name.clone(),
        person: one.joined.person,
        device: one.joined.device,
    };
    let key = DeviceKey::read(one.key.secret()).unwrap();
    Client::new(account, key).unwrap()
}

fn sends(who: &Client, at: WorkspaceId, keep: &Keep, files: &[(&str, &[u8])]) {
    let contents: BTreeMap<String, Vec<u8>> = files
        .iter()
        .map(|(_, bytes)| (print(bytes), bytes.to_vec()))
        .collect();
    for missing in who.keep(at, keep).unwrap().missing {
        let piece = keep
            .files
            .iter()
            .find(|file| file.print == missing)
            .unwrap();
        let bytes = contents[&missing].clone();
        who.send_content(at, piece, &mut |to| to(&mut &bytes[..]))
            .unwrap();
    }
    assert!(who.keep(at, keep).unwrap().missing.is_empty());
}

fn takes(who: &Client, at: WorkspaceId, piece: &Piece) -> Result<Vec<u8>, Trouble> {
    let mut bytes = Vec::new();
    who.content(at, piece)?.read_to_end(&mut bytes).unwrap();
    Ok(bytes)
}

/// How many contents are on the disk of the server.
fn on_disk(folder: &Path) -> usize {
    let all = std::fs::read_dir(folder.join("files"))
        .into_iter()
        .flatten()
        .flatten();
    let inside = all.flat_map(|one| {
        std::fs::read_dir(one.path())
            .into_iter()
            .flatten()
            .flatten()
    });
    inside.count()
}

#[test]
fn what_one_sends_the_others_take_as_it_was() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (team, shop) = nora.makes("Friends");
    let ada = up.join(&nora.invites(team, Role::Member), "Ada").unwrap();
    let guest = up.join(&nora.invites(team, Role::Guest), "Grace").unwrap();
    let (nora_, ada_, guest_) = (client(&up, &nora), client(&up, &ada), client(&up, &guest));
    // Larger than what an answer may be, and than a document.
    let large: Vec<u8> = (0..9_000_000_u32).map(|n| (n * 7 % 251) as u8).collect();
    let files: [(&str, &[u8]); 4] = [
        ("dist/shop.tar", &large),
        ("dist/read me.txt", b"hello"),
        ("dist/copy.txt", b"hello"),
        ("dist/empty", b""),
    ];
    let one = keep(1, &files);
    let awaited = nora_.keep(shop, &one).unwrap();
    assert_eq!(
        awaited.missing.len(),
        3,
        "the same content is asked for once"
    );
    assert!(
        ada_.artifacts(shop).unwrap().is_empty(),
        "it is not whole yet"
    );
    let mut ear = ada.listens();
    ear.say(&Say::Watch {
        workspace: shop,
        after: 0,
    });
    sends(&nora_, shop, &one, &files);
    let heard = |t: &Tell| {
        matches!(
            t,
            Tell::Event(Event {
                what: Happened::Kept { files: 4, .. },
                ..
            })
        )
    };
    ear.until("the files", heard);

    let there = &guest_.artifacts(shop).unwrap()[0];
    assert_eq!(
        (there.id, &*there.by, &there.made),
        (one.id, "Nora", &one.made)
    );
    let paths: Vec<&str> = there.files.iter().map(|file| &*file.path).collect();
    assert_eq!(
        paths,
        [
            "dist/copy.txt",
            "dist/empty",
            "dist/read me.txt",
            "dist/shop.tar"
        ]
    );
    for (path, bytes) in files {
        let piece = there.files.iter().find(|file| file.path == path).unwrap();
        assert!(takes(&guest_, shop, piece).unwrap() == bytes, "{path}");
    }

    // Another version sends only what changed.
    let next: [(&str, &[u8]); 2] = [("dist/shop.tar", &large), ("dist/read me.txt", b"bye")];
    let two = keep(2, &next);
    assert_eq!(ada_.keep(shop, &two).unwrap().missing, [print(b"bye")]);
    sends(&ada_, shop, &two, &next);
    assert_eq!(on_disk(&up.folder), 4);

    // A guest takes nothing away, nor sends.
    let forbidden = Err(Trouble::Refused(Refusal::Forbidden));
    assert_eq!(guest_.drop_artifact(shop, one.id), forbidden);
    assert_eq!(guest_.keep(shop, &keep(3, &next)).map(|_| ()), forbidden);
    // What the others name stays.
    ada_.drop_artifact(shop, one.id).unwrap();
    assert_eq!(on_disk(&up.folder), 2);
    let large_one = &two.files[0];
    assert!(takes(&nora_, shop, large_one).unwrap() == large);
    let missing = Err(Trouble::Refused(Refusal::Missing));
    assert_eq!(takes(&nora_, shop, &one.files[1]).map(|_| ()), missing);
    assert_eq!(ada_.drop_artifact(shop, one.id), missing);
    ada_.drop_artifact(shop, two.id).unwrap();
    assert_eq!(on_disk(&up.folder), 0);
}

/// Another team learns nothing: neither that files are there, nor that a
/// content it has is there too.
#[test]
fn a_print_opens_nothing() {
    let up = Up::new();
    let (nora, mallory) = (up.admin("Nora"), up.admin("Mallory"));
    let ((_, shop), (_, other)) = (nora.makes("Friends"), mallory.makes("Others"));
    let (nora_, mallory_) = (client(&up, &nora), client(&up, &mallory));
    let files: [(&str, &[u8]); 1] = [("dist/plan.pdf", b"secret plan")];
    let one = keep(1, &files);
    sends(&nora_, shop, &one, &files);
    let missing = Err(Trouble::Refused(Refusal::Missing));
    assert_eq!(takes(&mallory_, shop, &one.files[0]).map(|_| ()), missing);
    assert_eq!(takes(&mallory_, other, &one.files[0]).map(|_| ()), missing);
    assert_eq!(mallory_.artifacts(shop).map(|_| ()), missing);
    assert_eq!(mallory_.keep(shop, &one).map(|_| ()), missing);
    assert_eq!(mallory_.drop_artifact(shop, one.id), missing);
    // They name the print of what they do not have: it is asked for.
    let awaited = mallory_.keep(other, &one).unwrap();
    assert_eq!(awaited.missing, [one.files[0].print.clone()]);
    assert_eq!(takes(&mallory_, other, &one.files[0]).map(|_| ()), missing);
}

/// Sends these bytes as a content, whatever they are: the status.
fn raw(up: &Up, one: &One, at: WorkspaceId, print: &str, size: usize, bytes: &[u8]) -> Option<u16> {
    let mut stream = TcpStream::connect(up.at).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    write!(
        stream,
        "PUT /v1/workspaces/{at}/contents/{print} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\
         Authorization: Bearer {}\r\nContent-Length: {size}\r\n\r\n",
        one.token
    )
    .unwrap();
    // Refused before the end, the rest does not go.
    let _ = stream.write_all(bytes);
    if bytes.len() < size {
        // The one who sends leaves.
        return None;
    }
    let mut text = String::new();
    let _ = stream.read_to_string(&mut text);
    text.split(' ').nth(1)?.parse().ok()
}

#[test]
fn a_content_is_what_it_says_or_is_not_kept() {
    let up = Up::new();
    let nora = up.admin("Nora");
    let (_, shop) = nora.makes("Friends");
    let nora_ = client(&up, &nora);
    let good = print(b"hello");
    assert_eq!(
        raw(&up, &nora, shop, &good, 5, b"hello"),
        Some(404),
        "it was not announced"
    );
    let one = keep(1, &[("dist/a", b"hello")]);
    assert_eq!(nora_.keep(shop, &one).unwrap().missing.len(), 1);
    assert_eq!(raw(&up, &nora, shop, &good, 5, b"hellO"), Some(422));
    assert_eq!(raw(&up, &nora, shop, &good, 4, b"hell"), Some(422));
    assert_eq!(raw(&up, &nora, shop, &good, 5000, &[b'a'; 5000]), Some(422));
    assert_eq!(
        raw(&up, &nora, shop, "../../server.db", 5, b"hello"),
        Some(404)
    );
    // Cut in the middle: what came goes away.
    raw(&up, &nora, shop, &good, 5, b"hel");
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while on_disk(&up.folder) > 0 {
        assert!(std::time::Instant::now() < end, "a piece of file stays");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(nora_.artifacts(shop).unwrap().is_empty());
    assert_eq!(raw(&up, &nora, shop, &good, 5, b"hello"), Some(204));
    assert!(nora_.keep(shop, &one).unwrap().missing.is_empty());

    // What has no place in a folder is not announced.
    let unreadable = Err(Trouble::Refused(Refusal::Unreadable));
    for path in ["../a", "/a", "a\\b", "C:a", "a/./b", "a\nb", ""] {
        let wrong = keep(2, &[(path, b"x")]);
        assert_eq!(nora_.keep(shop, &wrong).map(|_| ()), unreadable, "{path:?}");
    }
    let mut wrong = keep(2, &[("a", b"x")]);
    wrong.files[0].print = "../../../etc/passwd".into();
    assert_eq!(nora_.keep(shop, &wrong).map(|_| ()), unreadable);
    let twice = keep(2, &[("a", b"x"), ("a", b"y")]);
    assert_eq!(nora_.keep(shop, &twice).map(|_| ()), unreadable);
    // The same print cannot have two sizes.
    let mut odd = keep(2, &[("a", b"hello")]);
    odd.files[0].size = 7;
    assert_eq!(nora_.keep(shop, &odd).map(|_| ()), unreadable);
    assert!(takes(&nora_, shop, &one.files[0]).unwrap() == b"hello");
}

/// When there is no room left, nothing goes by itself, and it is said.
#[test]
fn a_full_server_says_so() {
    let place = folder();
    Store::create(&vyron_server::kept(&place), "The shop").unwrap();
    let settings = Settings {
        listen: "127.0.0.1:0".parse().unwrap(),
        gigabytes_of_files: 1,
        ..Settings::default()
    };
    let up = Up::with(place, settings);
    let nora = up.admin("Nora");
    let (_, shop) = nora.makes("Friends");
    let nora_ = client(&up, &nora);
    let mut large = keep(1, &[("a", b"a")]);
    large.files[0].size = 700_000_000;
    // Announced, it has its place, before a byte of it came.
    assert_eq!(nora_.keep(shop, &large).unwrap().missing.len(), 1);
    let mut other = keep(2, &[("b", b"b")]);
    other.files[0].size = 700_000_000;
    let full = Err(Trouble::Refused(Refusal::Full));
    assert_eq!(nora_.keep(shop, &other).map(|_| ()), full);
    let files: [(&str, &[u8]); 1] = [("c", b"small")];
    sends(&nora_, shop, &keep(3, &files), &files);
    nora_.drop_artifact(shop, large.id).unwrap();
    assert_eq!(nora_.keep(shop, &other).unwrap().missing.len(), 1);
}

/// What was announced and never came is forgotten a day after, and a content
/// that nothing names does not stay.
#[test]
fn what_never_came_is_forgotten() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};
    let up = Up::new();
    let nora = up.admin("Nora");
    let (_, shop) = nora.makes("Friends");
    let nora_ = client(&up, &nora);
    let whole: [(&str, &[u8]); 1] = [("a", b"whole")];
    sends(&nora_, shop, &keep(1, &whole), &whole);
    let half = keep(2, &[("b", b"came"), ("c", b"never")]);
    nora_.keep(shop, &half).unwrap();
    assert_eq!(
        raw(&up, &nora, shop, &half.files[0].print, 4, b"came"),
        Some(204)
    );
    let lost = up
        .folder
        .join("files")
        .join(shop.to_string())
        .join(print(b"lost"));
    std::fs::write(&lost, "lost").unwrap();
    assert_eq!(on_disk(&up.folder), 3);

    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let time = Arc::new(AtomicI64::new(now.unwrap().as_secs() as i64));
    let clock = Arc::clone(&time);
    let later = Store::at(
        &vyron_server::kept(&up.folder),
        Box::new(move || clock.load(Ordering::Relaxed)),
    )
    .unwrap();
    later.clean().unwrap();
    assert!(!lost.exists());
    assert_eq!(on_disk(&up.folder), 2, "it may still come");
    time.fetch_add(25 * 3600, Ordering::Relaxed);
    later.clean().unwrap();
    assert_eq!(on_disk(&up.folder), 1);
    assert!(takes(&nora_, shop, &piece("a", b"whole")).unwrap() == b"whole");
}
