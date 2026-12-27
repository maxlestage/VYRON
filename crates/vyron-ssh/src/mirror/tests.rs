use super::*;
use crate::wire::tests::{Tree, wire_of};
use std::sync::{Arc, Mutex};

pub(super) type Far = Arc<Mutex<Tree>>;

const LINK: u32 = 0o120_777;

pub(super) fn go() -> AtomicBool {
    AtomicBool::new(false)
}

fn same(name: &str) -> Cow<'_, str> {
    Cow::Borrowed(name)
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-mirror-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A shop there, and its copy here.
pub(super) fn shop(name: &str) -> (Far, Wire, PathBuf, Mirror) {
    let tree = Far::default();
    {
        let mut tree = tree.lock().unwrap();
        tree.file("/srv/shop/README.md", "# The shop of Nora\n");
        tree.file("/srv/shop/src/cart.py", "TOTAL = 0\n");
        tree.file("/srv/shop/src/shop.py", "NAME = 'Nora'\n");
        tree.file("/srv/shop/.git/config", "[core]\n");
        tree.file("/srv/shop/node_modules/a/index.js", "1\n");
    }
    let shelf = temp(name);
    let wire = wire_of(&tree);
    let mirror = open(&shelf).unwrap();
    (tree, wire, shelf, mirror)
}

fn open(shelf: &Path) -> Result<Mirror, Trouble> {
    let address = Address::read("nora@workshop:/srv/shop").unwrap();
    Mirror::open(shelf, &address, same)
}

pub(super) fn hidden() -> Exclude {
    Exclude::new(&["node_modules"])
}

pub(super) fn bring(mirror: &Mirror, wire: &mut Wire, list: &List, files: &[&str]) -> Vec<Came> {
    let files: Vec<String> = files.iter().map(|f| (*f).to_owned()).collect();
    let done = AtomicUsize::new(0);
    let brought = mirror.bring(wire, list, &files, &done, &go());
    assert!(brought.stopped.is_none(), "{:?}", brought.stopped);
    assert_eq!(done.into_inner(), files.len());
    let mut came = brought.files;
    files
        .iter()
        .map(|f| {
            let at = came.iter().position(|(name, _)| name == f).unwrap();
            came.swap_remove(at).1
        })
        .collect()
}

fn read(mirror: &Mirror, file: &str) -> String {
    std::fs::read_to_string(mirror.path(file)).unwrap()
}

#[test]
fn a_file_comes_when_it_is_asked_for_and_stays() {
    let (tree, mut wire, shelf, mirror) = shop("comes");
    let list = mirror.list(&mut wire, &hidden(), &go()).unwrap();
    assert_eq!(list.files, ["README.md", "src/cart.py", "src/shop.py"]);
    assert!(list.git && list.odd.is_empty() && list.closed.is_empty());
    // What is hidden is not even asked for.
    assert_eq!(tree.lock().unwrap().listed, ["/srv/shop", "/srv/shop/src"]);
    assert_eq!(mirror.folder().file_name().unwrap(), "shop");
    assert_eq!(mirror.away(&list).unwrap().len(), 3);

    let [Came::Here] = &bring(&mirror, &mut wire, &list, &["src/cart.py"])[..] else {
        panic!("it did not come");
    };
    assert_eq!(read(&mirror, "src/cart.py"), "TOTAL = 0\n");
    let away = mirror.away(&list).unwrap();
    assert_eq!(away.len(), 2);
    assert!(!away.contains(&mirror.folder().join("src").join("cart.py")));
    assert!(away.contains(&mirror.folder().join("src").join("shop.py")));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&mirror.path("src/cart.py")), 0o600);
        assert_eq!(mode(&mirror.dir), 0o700);
        assert_eq!(mode(&mirror.dir.join(COPY)), 0o600);
    }

    // The next time, without the other computer.
    drop((wire, mirror));
    let mirror = open(&shelf).unwrap();
    assert_eq!(mirror.last_list().unwrap(), list);
    assert_eq!(mirror.known().unwrap().len(), 1);
    assert_eq!(mirror.away(&list).unwrap().len(), 2);
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn what_was_changed_here_is_never_written_over() {
    let (tree, mut wire, shelf, mirror) = shop("changed");
    let list = mirror.list(&mut wire, &hidden(), &go()).unwrap();
    let both = ["src/cart.py", "src/shop.py"];
    bring(&mirror, &mut wire, &list, &both);
    std::fs::write(mirror.path("src/cart.py"), "TOTAL = 1\n").unwrap();
    for file in both {
        let path = format!("/srv/shop/{file}");
        tree.lock().unwrap().file(&path, "written there\n");
    }
    let came = bring(&mirror, &mut wire, &list, &both);
    assert!(matches!(came[..], [Came::Changed, Came::Here]), "{came:?}");
    assert_eq!(read(&mirror, "src/cart.py"), "TOTAL = 1\n");
    assert_eq!(read(&mirror, "src/shop.py"), "written there\n");
    // What is known of it is what the person started from.
    assert_eq!(mirror.known().unwrap()["src/cart.py"].time, 1000);
    // The same text on both sides: nothing left to send.
    tree.lock()
        .unwrap()
        .file("/srv/shop/src/cart.py", "TOTAL = 1\n");
    let came = bring(&mirror, &mut wire, &list, &both[..1]);
    assert!(matches!(came[..], [Came::Here]), "{came:?}");
    assert_eq!(mirror.known().unwrap()["src/cart.py"].time, 1002);
    std::fs::remove_dir_all(shelf).unwrap();
}

/// VYRON stopped once the file was written, before it was known.
#[test]
fn a_cut_never_makes_an_old_text_pass_for_the_new_one() {
    let (tree, mut wire, shelf, mirror) = shop("cut");
    let list = mirror.list(&mut wire, &hidden(), &go()).unwrap();
    let file = ["src/cart.py"];
    bring(&mirror, &mut wire, &list, &file);
    tree.lock()
        .unwrap()
        .file("/srv/shop/src/cart.py", "TOTAL = 2\n");
    let before = std::fs::read(mirror.dir.join(COPY)).unwrap();
    bring(&mirror, &mut wire, &list, &file);
    std::fs::write(mirror.dir.join(COPY), &before).unwrap();
    // It is known again once compared, without a word to the person.
    let came = bring(&mirror, &mut wire, &list, &file);
    assert!(matches!(came[..], [Came::Here]), "{came:?}");
    assert_eq!(mirror.known().unwrap()["src/cart.py"].time, 1001);
    // Nothing is known any more: the file here stays, whatever is there.
    std::fs::write(mirror.dir.join(COPY), "{").unwrap();
    std::fs::remove_file(safe_file::previous_of(&mirror.dir.join(COPY))).unwrap();
    tree.lock()
        .unwrap()
        .file("/srv/shop/src/cart.py", "TOTAL = 3\n");
    let came = bring(&mirror, &mut wire, &list, &file);
    assert!(matches!(came[..], [Came::Changed]), "{came:?}");
    assert_eq!(read(&mirror, "src/cart.py"), "TOTAL = 2\n");
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn a_name_from_the_server_never_leaves_the_copy() {
    let (tree, mut wire, shelf, mirror) = shop("names");
    let names: &[&[u8]] = &[
        b".GIT",
        b"git~1",
        b".git.",
        b"..\\..\\up",
        b"C:x",
        b"con",
        b"end.",
        b"Caf\xe9",
        b"README.MD",
        b"line\nline",
        b"-rf",
    ];
    let more = names.iter().map(|n| (n.to_vec(), 0o100_644)).collect();
    tree.lock().unwrap().more.insert("/srv/shop".into(), more);
    let look_on = |wire: &mut Wire, windows: bool, one_case: bool| {
        let written = same;
        let disk = Disk {
            one_case,
            windows,
            written,
        };
        look(wire, "/srv/shop", &hidden(), disk, MOST, &go()).unwrap()
    };
    let odd = |list: &List, why| {
        let of = list.odd.iter().filter(|o| o.why == why);
        of.map(|o| o.path.clone()).collect::<Vec<_>>()
    };
    let list = look_on(&mut wire, true, true);
    assert_eq!(
        list.files,
        ["-rf", "README.MD", "src/cart.py", "src/shop.py"]
    );
    assert_eq!(odd(&list, Odd::Twin), ["README.md"]);
    let never = [".GIT", ".git.", "..\\..\\up", "C:x", "Caf\u{fffd}", "con"];
    let on_windows = odd(&list, Odd::Name);
    for name in never.iter().chain(&["end.", "git~1", "line\nline"]) {
        assert!(on_windows.iter().any(|n| n == name), "{name:?}");
    }
    // Elsewhere, these are names as others, but for the folder of Git.
    let list = look_on(&mut wire, false, false);
    assert_eq!(
        odd(&list, Odd::Name),
        [".GIT", ".git.", "Caf\u{fffd}", "git~1"]
    );
    assert!(list.files.iter().any(|f| f == "con"));

    // A list changed by hand writes nothing elsewhere.
    let out = [
        "../../../up.txt",
        "/up.txt",
        "src/../../up",
        ".git/config",
        "",
        "a//b",
    ];
    let mut list = list;
    list.files = out.iter().map(|f| (*f).to_owned()).collect();
    let came = bring(&mirror, &mut wire, &list, &out);
    assert!(came.iter().all(|c| matches!(c, Came::Leads)), "{came:?}");
    assert_eq!(std::fs::read_dir(mirror.folder()).unwrap().count(), 0);
    std::fs::write(mirror.dir.join(LIST), serde_json::to_vec(&list).unwrap()).unwrap();
    assert_eq!(mirror.last_list(), None);
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn a_link_is_read_as_its_file_and_only_inside() {
    let (tree, mut wire, shelf, mirror) = shop("links");
    {
        let mut tree = tree.lock().unwrap();
        tree.file("/etc/secret", "secret\n");
        for (name, to) in [
            ("in", "/srv/shop/src/cart.py"),
            ("out", "/etc/secret"),
            ("beside", "/srv/shop2/a"),
            ("git", "/srv/shop/.git/config"),
            ("folder", "/srv/shop/src"),
            ("lost", "/srv/shop/lost.txt"),
        ] {
            tree.other(&format!("/srv/shop/l-{name}"), LINK, to);
        }
        tree.other("/srv/shop/pipe", 0o010_644, "");
    }
    let list = mirror.list(&mut wire, &hidden(), &go()).unwrap();
    assert_eq!(list.links.len(), 6);
    let pipe = Shown {
        path: "pipe".into(),
        why: Odd::Special,
    };
    assert_eq!(list.odd, [pipe]);
    let links = ["l-in", "l-out", "l-beside", "l-git", "l-folder", "l-lost"];
    let came = bring(&mirror, &mut wire, &list, &links);
    assert!(
        matches!(
            came[..],
            [
                Came::Here,
                Came::Leads,
                Came::Leads,
                Came::Leads,
                Came::Failed(Fault::NotFile),
                Came::Failed(Fault::Missing),
            ]
        ),
        "{came:?}"
    );
    assert!(!mirror.path("l-in").is_symlink());
    assert_eq!(read(&mirror, "l-in"), "TOTAL = 0\n");
    assert_eq!(std::fs::read_dir(mirror.folder()).unwrap().count(), 1);
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn a_file_that_moves_is_not_kept_half_written() {
    let (tree, mut wire, shelf, mirror) = shop("moves");
    let list = mirror.list(&mut wire, &hidden(), &go()).unwrap();
    tree.lock().unwrap().busy = Some("/srv/shop/README.md".into());
    let both = ["README.md", "src/cart.py"];
    let came = bring(&mirror, &mut wire, &list, &both);
    assert!(matches!(came[..], [Came::Moving, Came::Here]), "{came:?}");
    assert!(!mirror.path("README.md").exists());
    tree.lock().unwrap().busy = None;
    let came = bring(&mirror, &mut wire, &list, &both);
    assert!(matches!(came[..], [Came::Here, Came::Here]), "{came:?}");
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn a_folder_without_end_is_left() {
    let (tree, mut wire, shelf, mirror) = shop("endless");
    let disk = mirror.disk;
    let few = look(&mut wire, "/srv/shop", &hidden(), disk, 3, &go());
    assert!(matches!(few, Err(Trouble::TooMany)), "{few:?}");
    // Folders one in the other, further than any path.
    {
        let mut tree = tree.lock().unwrap();
        let mut path = "/srv/shop/src".to_owned();
        for _ in 0..30 {
            path = format!("{path}/{}", "x".repeat(200));
            tree.other(&path, 0o040_755, "");
        }
    }
    let list = mirror.list(&mut wire, &hidden(), &go()).unwrap();
    assert_eq!(list.odd.len(), 1);
    assert_eq!(list.odd[0].why, Odd::Deep);
    assert!(list.odd[0].path.len() <= LONGEST);
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn a_copy_of_a_newer_vyron_or_of_another_folder_is_left_alone() {
    let (_tree, mut wire, shelf, mirror) = shop("versions");
    let list = mirror.list(&mut wire, &hidden(), &go()).unwrap();
    let place = mirror.dir.join(COPY);
    let kept = std::fs::read_to_string(&place).unwrap();
    // A field added by the same format is read and does not harm.
    let more = kept.replacen('{', "{\"later\":1,", 1);
    std::fs::write(&place, more).unwrap();
    assert!(open(&shelf).is_ok());
    let newer = kept.replacen("\"version\":1", "\"version\":2", 1);
    assert_ne!(newer, kept);
    std::fs::write(&place, &newer).unwrap();
    assert!(matches!(open(&shelf), Err(Trouble::Newer)));
    let files = ["src/cart.py".to_owned()];
    let brought = mirror.bring(&mut wire, &list, &files, &AtomicUsize::new(0), &go());
    assert!(matches!(brought.stopped, Some(Trouble::Newer)));
    assert!(!mirror.path("src/cart.py").exists());
    assert_eq!(std::fs::read_to_string(&place).unwrap(), newer);

    let other = kept.replacen("/srv/shop", "/srv/other", 1);
    std::fs::write(&place, &other).unwrap();
    assert!(matches!(open(&shelf), Err(Trouble::Other)));
    std::fs::remove_dir_all(shelf).unwrap();
}

#[test]
fn the_folder_here_has_the_name_of_the_one_there() {
    for (folder, name) in [
        ("/srv/shop", "shop"),
        ("/srv/shop/", "shop"),
        ("/", "project"),
        ("/srv/con", "project"),
        ("/srv/a:b", "project"),
        ("/srv/.git", "project"),
        ("/srv/été", "été"),
    ] {
        assert_eq!(name_here(folder), name, "{folder}");
    }
}

#[test]
fn the_copies_are_listed_without_opening_them() {
    let (_tree, _wire, shelf, mirror) = shop("copies");
    let address = Address::read("nora@garden:2222/srv/plants").unwrap();
    let other = Mirror::open(&shelf, &address, |n| n.into()).unwrap();
    other.change(|kept| kept.opened += 10).unwrap();
    let new = mirror.path("new.md");
    std::fs::write(&new, "new").unwrap();
    mirror.changed(&[new]).unwrap();
    std::fs::create_dir(shelf.join("something")).unwrap();
    std::fs::write(shelf.join("something").join(COPY), "{").unwrap();
    let all = copies(&shelf);
    let found: Vec<_> = all
        .iter()
        .map(|c| (&c.address, &*c.folder, c.waiting))
        .collect();
    assert_eq!(
        found,
        [
            (other.address(), other.folder(), 0),
            (mirror.address(), mirror.folder(), 1)
        ]
    );
    assert!(copies(&shelf.join("nowhere")).is_empty());
    std::fs::remove_dir_all(shelf).unwrap();
}
