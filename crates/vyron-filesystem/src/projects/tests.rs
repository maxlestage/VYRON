use super::*;
use std::cell::{Cell, RefCell};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};

thread_local! {
    /// VYRON stops at the place of this number.
    static STOP: Cell<Option<usize>> = const { Cell::new(None) };
    /// The disk is slow for this thread: each copy is told, and waits.
    static SLOW: RefCell<Option<std::sync::mpsc::Sender<()>>> = const { RefCell::new(None) };
}

pub(super) fn cut_here(name: &str) {
    if name == "copy"
        && SLOW.with_borrow(|told| told.as_ref().is_some_and(|told| told.send(()).is_ok()))
    {
        std::thread::sleep(Duration::from_millis(150));
    }
    match STOP.get() {
        Some(0) => {
            STOP.set(None);
            // Not a panic that says something: nothing is wrong.
            std::panic::resume_unwind(Box::new("stopped"));
        }
        Some(n) => STOP.set(Some(n - 1)),
        None => {}
    }
}

/// Runs `work` with the program stopped at the place `n`. False when there
/// are fewer places.
fn stopped_at(n: usize, work: impl FnOnce()) -> bool {
    STOP.set(Some(n));
    let stopped = catch_unwind(AssertUnwindSafe(work)).is_err();
    STOP.set(None);
    stopped
}

/// The folder of VYRON and the projects of a person, gone at the end.
struct Bench {
    dir: PathBuf,
    register: Register,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Bench {
    fn new(name: &str) -> Bench {
        let dir =
            std::env::temp_dir().join(format!("vyron-projects-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("data")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let register = Register::beside(&dir.join("data/state.toml"));
        Bench { dir, register }
    }

    fn data(&self) -> PathBuf {
        self.dir.join("data")
    }

    /// A new folder, made some time after the one before, as a person does:
    /// on Windows, two folders made within the same tick of the clock have
    /// the same date, and nothing tells them apart once they change places.
    /// What VYRON does then is seen on the disk of the tests.
    fn folder(&self, name: &str) -> PathBuf {
        std::thread::sleep(Duration::from_millis(20));
        let folder = self.dir.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn open(&self, folder: &Path) -> Arc<Project> {
        let answer = self.register.project_of(&Asked::of(folder));
        assert!(answer.trouble.is_none(), "{:?}", answer.trouble);
        answer.project.unwrap()
    }

    fn id(&self, folder: &Path) -> ProjectId {
        self.open(folder).id
    }

    /// Writes what VYRON keeps under this name.
    fn keep(&self, kind: &str, file: &str, text: &str) -> PathBuf {
        let dir = self.data().join(kind);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(file), text).unwrap();
        dir.join(file)
    }

    fn kept(&self, kind: &str, file: &str) -> String {
        fs::read_to_string(self.data().join(kind).join(file)).unwrap_or_default()
    }

    /// Every file of VYRON but the register, with what it says.
    fn all(&self) -> BTreeMap<String, String> {
        let mut all = BTreeMap::new();
        for kind in ["health", "test-radar", "dependencies", "embeddings"] {
            for file in fs::read_dir(self.data().join(kind)).into_iter().flatten() {
                let name = file.unwrap().file_name().into_string().unwrap();
                all.insert(format!("{kind}/{name}"), self.kept(kind, &name));
            }
        }
        all
    }

    fn records(&self) -> Vec<Record> {
        let (projects, trouble) = self.register.read(None);
        assert!(trouble.is_none(), "{trouble:?}");
        projects.records().cloned().collect()
    }
}

/// The name an older VYRON gave to the files of a folder.
fn number(folder: &Path) -> String {
    keep::names(folder)[0].name.clone()
}

/// Whether the disk of the tests says when a folder was made: without it, a
/// folder moved is not found, and its test says nothing. Nor where the date
/// changes with what the folder holds, as a program for Windows sees it on
/// another system.
fn dates(bench: &Bench) -> bool {
    let probe = bench.folder("probe");
    let made = || mark::RealDisk.look(&probe).unwrap().mark.made;
    let first = made();
    later();
    fs::write(probe.join("file"), "").unwrap();
    let same = first.is_some() && first == made();
    fs::remove_dir_all(&probe).unwrap();
    same
}

/// A disk that says what a test wants.
#[derive(Default)]
struct FakeDisk {
    folders: RefCell<BTreeMap<PathBuf, Look>>,
    links: BTreeMap<PathBuf, PathBuf>,
    /// When something last arrived in these folders or left them.
    written: RefCell<BTreeMap<PathBuf, i64>>,
    dates_go_back: bool,
}

impl FakeDisk {
    fn put(&self, path: &str, file: Option<u64>, made: Option<u64>, disk: Option<u64>) {
        let mark = Mark { file, made };
        let changed = None;
        let look = Look {
            mark,
            disk,
            changed,
        };
        self.folders.borrow_mut().insert(path.into(), look);
        self.changes(path);
    }

    /// Renames a folder, with what it holds.
    fn rename(&self, from: &str, to: &str) {
        for (path, look) in self.take(from) {
            let end = path.strip_prefix(from).unwrap();
            let path = Path::new(to).join(end).components().collect();
            self.folders.borrow_mut().insert(path, look);
        }
        self.changes(to);
    }

    fn delete(&self, path: &str) {
        self.take(path);
    }

    fn take(&self, path: &str) -> Vec<(PathBuf, Look)> {
        let mut folders = self.folders.borrow_mut();
        let taken = folders.extract_if(.., |at, _| at.starts_with(path));
        let taken: Vec<_> = taken.collect();
        assert!(!taken.is_empty(), "{path}");
        self.changes(path);
        taken
    }

    /// Something arrived there or left.
    fn changes(&self, path: &str) {
        let above = Path::new(path).parent().unwrap().to_path_buf();
        self.written.borrow_mut().insert(above, now());
    }
}

impl Disk for FakeDisk {
    fn look(&self, folder: &Path) -> Option<Look> {
        self.folders.borrow().get(&self.real(folder)?).copied()
    }

    fn real(&self, folder: &Path) -> Option<PathBuf> {
        Some(self.links.get(folder).map_or(folder, |to| to).to_path_buf())
    }

    fn made_in(&self, folder: &Path, made: u64) -> Vec<PathBuf> {
        let folders = self.folders.borrow();
        let same = folders
            .iter()
            .filter(|(path, look)| path.parent() == Some(folder) && look.mark.made == Some(made));
        same.map(|(path, _)| path.clone()).collect()
    }

    fn written(&self, folder: &Path) -> Option<i64> {
        Some(self.written.borrow().get(folder).copied().unwrap_or(0))
    }

    fn dates_go_back(&self) -> bool {
        self.dates_go_back
    }
}

impl Bench {
    fn id_on(&self, disk: &FakeDisk, folder: &str) -> ProjectId {
        let answer = self.register.project_on(&Asked::of(folder.as_ref()), disk);
        assert!(answer.trouble.is_none(), "{:?}", answer.trouble);
        answer.project.unwrap().id
    }
}

/// A precise date, and another one.
const MADE: Option<u64> = Some(1_766_500_000_123_456_700);
const LATER: Option<u64> = Some(1_766_500_000_987_654_300);

#[test]
fn a_folder_moved_is_the_same_project_and_its_copy_is_another() {
    let b = Bench::new("moved");
    if !dates(&b) {
        return;
    }
    let shop = b.folder("shop");
    fs::write(shop.join("notes.txt"), "notes").unwrap();
    let id = b.id(&shop);
    assert_eq!(b.id(&shop), id);

    let copy = b.folder("shop copy");
    fs::write(copy.join("notes.txt"), "notes").unwrap();
    let other = b.id(&copy);
    assert_ne!(other, id);

    let moved = b.folder("work/2026").join("The shop");
    fs::rename(&shop, &moved).unwrap();
    let project = b.open(&moved);
    assert_eq!(project.id, id);
    let former: Vec<PathBuf> = project.former.iter().map(Former::folder).collect();
    assert_eq!(former, std::slice::from_ref(&shop));
    assert_eq!(project.former[0].since, 0);
    // The copy takes the name of the original: it is still the copy.
    fs::rename(&copy, &shop).unwrap();
    assert_eq!(b.id(&shop), other);
    assert_eq!(b.id(&moved), id);

    // They change places.
    let aside = b.dir.join("aside");
    fs::rename(&shop, &aside).unwrap();
    fs::rename(&moved, &shop).unwrap();
    fs::rename(&aside, &moved).unwrap();
    assert_eq!((b.id(&shop), b.id(&moved)), (id, other));
    assert_eq!(b.records().len(), 2);
    // Nothing was written in the projects.
    assert_eq!(fs::read_dir(&shop).unwrap().count(), 1);
}

#[test]
fn a_folder_made_in_the_place_of_another_is_a_new_project() {
    let b = Bench::new("replaced");
    if !dates(&b) {
        return;
    }
    let shop = b.folder("shop");
    b.keep(
        "health",
        &format!("{}.jsonl", number(&shop)),
        "{\"day\":\"2026-12-01\"}\n",
    );
    let id = b.id(&shop);
    fs::rename(&shop, b.dir.join("gone")).unwrap();
    b.folder("shop");
    let new = b.id(&shop);
    assert_ne!(new, id);
    // What was named after the path was about the first one.
    assert_eq!(b.kept("health", &format!("{new}.jsonl")), "");
    assert_eq!(b.id(&b.dir.join("gone")), id);
}

#[test]
fn a_name_that_changes_by_its_case_only() {
    let b = Bench::new("case");
    let shop = b.folder("shop");
    let id = b.id(&shop);
    let upper = b.dir.join("Shop");
    fs::rename(&shop, &upper).unwrap();
    if dates(&b) {
        assert_eq!(b.id(&upper), id);
    }
    // A disk for which the two are one folder, that says no date.
    let b = Bench::new("case-fake");
    let mut disk = FakeDisk::default();
    disk.put("/shop", None, None, None);
    let id = b.id_on(&disk, "/shop");
    disk.rename("/shop", "/Shop");
    disk.links.insert("/shop".into(), "/Shop".into());
    assert_eq!(b.id_on(&disk, "/Shop"), id);
    assert!(b.records()[0].is_at(Path::new("/Shop")));
    assert_eq!(b.records().len(), 1);
}

#[test]
fn what_the_disk_does_not_prove_is_another_project() {
    // Each time: a folder known at `/a`, and what is seen at `/b`.
    let numbers = (Some(7), MADE, Some(1));
    for (name, a, b_look, gone, same) in [
        ("moved", numbers, numbers, true, true),
        (
            "moved, disk numbered again",
            numbers,
            (Some(7), MADE, Some(2)),
            true,
            true,
        ),
        (
            "its number given to another",
            numbers,
            (Some(7), LATER, Some(1)),
            true,
            false,
        ),
        (
            "a copy with its date",
            numbers,
            (Some(8), MADE, Some(1)),
            true,
            false,
        ),
        (
            "the disk was copied",
            numbers,
            (Some(7), MADE, Some(2)),
            false,
            false,
        ),
        ("shown at two places", numbers, numbers, false, true),
        (
            "no number",
            (None, MADE, None),
            (None, MADE, None),
            true,
            true,
        ),
        (
            "no number, both there",
            (None, MADE, None),
            (None, MADE, None),
            false,
            false,
        ),
        (
            "no number, a round date",
            (None, Some(1_766_500_000_000_000_000), None),
            (None, Some(1_766_500_000_000_000_000), None),
            true,
            false,
        ),
        (
            "no date",
            (Some(7), None, Some(1)),
            (Some(7), None, Some(1)),
            true,
            false,
        ),
    ] {
        let b = Bench::new("proof");
        let disk = FakeDisk::default();
        disk.put("/a", a.0, a.1, a.2);
        let id = b.id_on(&disk, "/a");
        disk.put("/b", b_look.0, b_look.1, b_look.2);
        if gone {
            disk.delete("/a");
        }
        assert_eq!(b.id_on(&disk, "/b") == id, same, "{name}");
        if !gone {
            assert_eq!(b.id_on(&disk, "/a"), id, "{name}");
        }
    }
}

#[test]
fn two_projects_that_could_be_it_leave_a_new_one() {
    let b = Bench::new("two");
    let disk = FakeDisk::default();
    disk.put("/a", None, MADE, None);
    let a = b.id_on(&disk, "/a");
    disk.put("/b", None, MADE, None);
    let other = b.id_on(&disk, "/b");
    assert_ne!(a, other);
    // Each is still found where it is.
    assert_eq!((b.id_on(&disk, "/a"), b.id_on(&disk, "/b")), (a, other));
    disk.delete("/a");
    disk.rename("/b", "/c");
    let new = b.id_on(&disk, "/c");
    assert!(new != a && new != other);
}

#[test]
fn a_disk_that_numbers_its_folders_again_keeps_its_projects() {
    let b = Bench::new("numbers");
    let disk = FakeDisk::default();
    disk.put("/net/shop", Some(1), None, Some(1));
    let id = b.id_on(&disk, "/net/shop");
    disk.put("/net/shop", Some(2), None, Some(9));
    assert_eq!(b.id_on(&disk, "/net/shop"), id);
    // It says a date after an update of the system: the same still.
    disk.put("/net/shop", Some(2), MADE, Some(9));
    assert_eq!(b.id_on(&disk, "/net/shop"), id);
    disk.put("/net/shop", Some(2), LATER, Some(9));
    assert_ne!(b.id_on(&disk, "/net/shop"), id);
}

#[test]
fn an_online_project_is_known_by_its_name() {
    let b = Bench::new("online");
    let of = |branch| ProjectId::of_online("example.com", "nora/shop", branch);
    let main = of("main");
    let open = |folder: &Path, online, from| {
        let mut asked = Asked::of(folder);
        asked.online = Some(online);
        asked.from = from;
        b.register.project_of(&asked).project.unwrap().id
    };
    let first = b.folder("online/1");
    assert_eq!(open(&first, main, None), main);
    b.keep(
        "health",
        &format!("{main}.jsonl"),
        "{\"day\":\"2026-12-01\"}\n",
    );
    // Its folder was cleaned, and it is opened in another one.
    fs::remove_dir_all(&first).unwrap();
    let second = b.folder("online/2");
    assert_eq!(open(&second, main, None), main);
    // Again while it is still there: this one is its own, each time.
    let third = b.folder("online/3");
    let twin = open(&third, main, None);
    assert_ne!(twin, main);
    assert_eq!(open(&third, main, None), twin);
    assert_eq!(open(&second, main, None), main);
    // Published to a new branch, it starts from what the other had.
    let new = of("new");
    assert_eq!(open(&second, new, Some(main)), new);
    let there = "{\"day\":\"2026-12-01\"}\n";
    assert_eq!(b.kept("health", &format!("{new}.jsonl")), there);
    // Only what it had that day.
    b.keep(
        "health",
        &format!("{main}.jsonl"),
        "{\"day\":\"2026-12-02\"}\n",
    );
    assert_eq!(open(&second, new, None), new);
    assert_eq!(b.kept("health", &format!("{new}.jsonl")), there);
    // A folder of the person never becomes one, nor the other way.
    fs::rename(&second, b.dir.join("mine")).unwrap();
    let mine = b.id(&b.dir.join("mine"));
    assert!(mine != new && mine != main);
}

#[test]
fn what_an_older_vyron_kept_is_taken_over_once_and_followed() {
    let b = Bench::new("older");
    let shop = b.folder("shop");
    let n = number(&shop);
    let day = |day: u8, score: u8| format!("{{\"day\":\"2026-12-{day:02}\",\"score\":{score}}}\n");
    let run = |at: u8, what: &str| format!("{{\"at\":{at},\"command\":\"{what}\"}}\n");
    // A cut line, that nobody understands, is kept too.
    let health = b.keep(
        "health",
        &format!("{n}.jsonl"),
        &(day(1, 60) + "{\"day\n" + &day(3, 61)),
    );
    b.keep("test-radar", &format!("{n}.jsonl"), &run(5, "a"));
    b.keep("dependencies", &format!("{n}.json"), "{\"at\": 5}");
    b.keep("embeddings", &format!("{n}-00000000000000aa.json"), "v");
    // Of another project, or no file of a project.
    b.keep("health", "0123456789abcdef.jsonl", &day(9, 9));
    b.keep("health", &format!("{n}.jsonl.new"), "half");
    let project = b.open(&shop);
    let id = project.id;
    let of = |kind: &str, end: &str| b.kept(kind, &format!("{id}{end}"));
    assert_eq!(
        of("health", ".jsonl"),
        day(1, 60) + "{\"day\n" + &day(3, 61)
    );
    assert_eq!(of("test-radar", ".jsonl"), run(5, "a"));
    assert_eq!(of("dependencies", ".json"), "{\"at\": 5}");
    assert_eq!(of("embeddings", "-00000000000000aa.json"), "v");
    assert_eq!(b.all().len(), 10);
    assert_eq!(project.older(&b.data().join("health")), [health]);

    // This VYRON goes on, then an older one is used, then this one.
    b.keep(
        "health",
        &format!("{id}.jsonl"),
        &(day(1, 60) + "{\"day\n" + &day(3, 61) + &day(4, 70)),
    );
    b.keep(
        "health",
        &format!("{n}.jsonl"),
        &(day(1, 60) + "{\"day\n" + &day(3, 61) + &day(4, 10) + &day(6, 62)),
    );
    b.keep(
        "test-radar",
        &format!("{id}.jsonl"),
        &(run(5, "a") + &run(9, "c")),
    );
    b.keep(
        "test-radar",
        &format!("{n}.jsonl"),
        &(run(5, "a") + &run(7, "b")),
    );
    b.keep(
        "dependencies",
        &format!("{n}.json"),
        "{\"at\": 4, \"older\": 1}",
    );
    for _ in 0..2 {
        assert_eq!(b.id(&shop), id);
        // Each day once, ours; each run once, in their order.
        let days = day(1, 60) + "{\"day\n" + &day(3, 61) + &day(4, 70) + &day(6, 62);
        assert_eq!(of("health", ".jsonl"), days);
        assert_eq!(
            of("test-radar", ".jsonl"),
            run(5, "a") + &run(7, "b") + &run(9, "c")
        );
        assert_eq!(of("dependencies", ".json"), "{\"at\": 5}");
    }

    if !dates(&b) {
        return;
    }
    // It leaves its path: what is written there now is about another one.
    let moved = b.dir.join("moved");
    fs::rename(&shop, &moved).unwrap();
    assert_eq!(b.id(&moved), id);
    let before = of("health", ".jsonl");
    b.keep("health", &format!("{n}.jsonl"), &day(20, 1));
    let project = b.open(&moved);
    assert_eq!((project.id, of("health", ".jsonl")), (id, before));
    assert!(project.older(&b.data().join("health")).is_empty());
    assert_eq!(project.older(&b.data().join("test-radar")).len(), 1);

    // What is named after a place it arrives at says nothing of whose it is:
    // another project may have been there. It is left as it is.
    let place = b.dir.join("place");
    let file = format!("{}.jsonl", number(&place));
    b.keep("health", &file, &day(21, 1));
    fs::rename(&moved, &place).unwrap();
    assert_eq!(b.id(&place), id);
    assert!(!of("health", ".jsonl").contains(&day(21, 1)));
    assert_eq!(b.kept("health", &file), day(21, 1));
}

#[test]
fn stopped_at_any_moment_the_taking_over_starts_again() {
    for n in 0.. {
        let b = Bench::new("cut");
        let shop = b.folder("shop");
        let name = number(&shop);
        for (kind, end, text) in [
            ("health", ".jsonl", "{\"day\":\"2026-12-01\"}\n"),
            ("test-radar", ".jsonl", "{\"at\":1}\n"),
            ("dependencies", ".json", "{\"at\":1}"),
            ("embeddings", "-00000000000000aa.json", "v"),
        ] {
            b.keep(kind, &format!("{name}{end}"), text);
        }
        let before = b.all();
        let stopped = stopped_at(n, || {
            b.id(&shop);
        });
        let id = b.id(&shop);
        let mut there = before.clone();
        for (file, text) in &before {
            there.insert(file.replace(&name, &id.to_string()), text.clone());
        }
        assert_eq!(b.all(), there, "stopped at {n}");
        assert_eq!(b.records().len(), 1, "stopped at {n}");
        if !stopped {
            // The register twice, and two places for each file.
            assert_eq!(n, 10);
            break;
        }
    }
}

#[test]
fn many_windows_at_once_give_one_identity() {
    let b = Bench::new("windows");
    let shop = b.folder("shop");
    b.keep(
        "test-radar",
        &format!("{}.jsonl", number(&shop)),
        "{\"at\":1}\n",
    );
    let others: Vec<PathBuf> = (0..4).map(|n| b.folder(&format!("other-{n}"))).collect();
    let ids: Vec<ProjectId> = std::thread::scope(|s| {
        let open = |folder: &PathBuf| {
            let (b, folder) = (&b, folder.clone());
            s.spawn(move || b.id(&folder))
        };
        let same: Vec<_> = (0..4).map(|_| open(&shop)).collect();
        let others: Vec<_> = others.iter().map(open).collect();
        others.into_iter().for_each(|t| {
            t.join().unwrap();
        });
        same.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert!(ids.iter().all(|id| *id == ids[0]));
    assert_eq!(b.records().len(), 5);
    assert_eq!(
        b.kept("test-radar", &format!("{}.jsonl", ids[0])),
        "{\"at\":1}\n"
    );
}

/// What Git says in these tests: the commits are the files of the folder.
const GIT: Git = Git {
    head: |folder| fs::read_to_string(folder.join("HEAD")).ok(),
    has: |folder, id| folder.join(id).exists(),
};

impl Bench {
    /// A trusted repository, with these commits.
    fn repository(&self, name: &str, commits: &[&str]) -> PathBuf {
        let folder = self.folder(name);
        for id in commits {
            fs::write(folder.join(id), "").unwrap();
            fs::write(folder.join("HEAD"), id).unwrap();
        }
        folder
    }

    fn trusted(&self, folder: &Path) -> Answer {
        let mut asked = Asked::of(folder);
        asked.git = Some(GIT);
        self.register.project_of(&asked)
    }

    /// Opens it, and gives it a day of health.
    fn lived(&self, folder: &Path) -> ProjectId {
        let answer = self.trusted(folder);
        assert_eq!(answer.question, None);
        let id = answer.project.unwrap().id;
        self.keep(
            "health",
            &format!("{id}.jsonl"),
            "{\"day\":\"2026-12-01\"}\n",
        );
        id
    }
}

#[test]
fn a_clone_made_again_is_the_project_only_if_the_person_says_so() {
    let b = Bench::new("clone");
    if !dates(&b) {
        return;
    }
    let shop = b.repository("shop", &["c1"]);
    let old = b.lived(&shop);
    fs::rename(&shop, b.dir.join("kept-by-the-disk")).unwrap();
    b.repository("shop", &["c1", "c2"]);
    // Not trusted, git is not asked: neither is the person.
    let new = b.id(&shop);
    assert_ne!(new, old);
    let answer = b.trusted(&shop);
    let question = answer.question.unwrap();
    assert_eq!((question.id, question.old), (new, old));
    assert_eq!(question.path, shop);
    assert_eq!(b.kept("health", &format!("{new}.jsonl")), "", "not before");
    // Not answered: asked again.
    assert_eq!(b.trusted(&shop).question, Some(question.clone()));
    b.register.answer(&question, true).unwrap();
    let there = "{\"day\":\"2026-12-01\"}\n";
    assert_eq!(b.kept("health", &format!("{new}.jsonl")), there);
    let answer = b.trusted(&shop);
    assert_eq!(answer.question, None);
    let project = answer.project.unwrap();
    assert_eq!(project.id, new);
    assert_eq!(project.former[0].folder(), shop);
    // The first folder comes back: it has its own past still.
    let back = b.dir.join("kept-by-the-disk");
    assert_eq!(b.trusted(&back).project.unwrap().id, old);
    assert_eq!(b.kept("health", &format!("{old}.jsonl")), there);
}

#[test]
fn the_question_is_asked_once_and_only_when_it_has_a_sense() {
    let b = Bench::new("question");
    if !dates(&b) {
        return;
    }
    let ask = |folder: &Path| b.trusted(folder).question;
    let shop = b.repository("shop", &["c1"]);
    let old = b.lived(&shop);
    // It is still there.
    assert_eq!(ask(&b.repository("a/shop", &["c1"])), None);
    fs::remove_dir_all(&shop).unwrap();
    // Asked nothing the first time, asked nothing later.
    assert_eq!(ask(&b.dir.join("a/shop")), None);
    // Another name; none of its commits; no repository.
    assert_eq!(ask(&b.repository("market", &["c1"])), None);
    assert_eq!(ask(&b.repository("b/shop", &["other"])), None);
    assert_eq!(ask(&b.folder("c/shop")), None);
    // The person says no.
    let question = ask(&b.repository("d/shop", &["c1"])).unwrap();
    assert_eq!(question.old, old);
    b.register.answer(&question, false).unwrap();
    assert_eq!(ask(&b.dir.join("d/shop")), None);
    let id = question.id;
    assert_eq!(b.kept("health", &format!("{id}.jsonl")), "");
    // Said yes for another one, it is not proposed again.
    let question = ask(&b.repository("e/shop", &["c1"])).unwrap();
    b.register.answer(&question, true).unwrap();
    let (id, day) = (question.id, "{\"day\":\"2026-12-01\"}\n");
    assert_eq!(b.kept("health", &format!("{id}.jsonl")), day);
    assert_eq!(ask(&b.repository("f/shop", &["c1"])), None);
    // Nothing would be lost of this one.
    let empty = b.repository("empty", &["c1"]);
    b.trusted(&empty);
    fs::remove_dir_all(&empty).unwrap();
    assert_eq!(ask(&b.repository("g/empty", &["c1"])), None);
}

#[test]
fn the_register_keeps_what_it_does_not_know() {
    let b = Bench::new("rest");
    let shop = b.folder("shop");
    let id = b.id(&shop);
    let file = b.data().join(REGISTER);
    let read = || -> Value { serde_json::from_slice(&fs::read(&file).unwrap()).unwrap() };
    let mut json = read();
    json["later"] = 1.into();
    json["projects"][0]["colour"] = "red".into();
    json["projects"][0]["place"]["shared"] = true.into();
    json["projects"][0]["from"][0]["why"] = "x".into();
    let other = serde_json::json!({"id": "of another kind", "x": [1]});
    json["projects"].as_array_mut().unwrap().push(other.clone());
    fs::write(&file, json.to_string()).unwrap();
    // Something to write.
    let second = b.folder("second");
    b.id(&second);
    assert_eq!(b.id(&shop), id);
    let there = read();
    assert_eq!(there["later"], 1);
    assert_eq!(there["projects"][0]["colour"], "red");
    assert_eq!(there["projects"][0]["place"]["shared"], true);
    assert_eq!(there["projects"][0]["from"][0]["why"], "x");
    assert_eq!(there["projects"][1], other);
    assert_eq!(there["projects"].as_array().unwrap().len(), 3);
}

#[test]
fn a_register_that_is_damaged_or_newer() {
    let b = Bench::new("damaged");
    let shop = b.folder("shop");
    let id = b.id(&shop);
    let file = b.data().join(REGISTER);
    // Damaged: the copy before says the same, and is copied back.
    fs::write(&file, "{\"version\":1,\"proj").unwrap();
    assert_eq!(b.id(&shop), id);
    assert!(fs::read_to_string(&file).unwrap().contains(&id.to_string()));
    // A newer one: nothing is touched, nothing is kept.
    let newer = "{\"version\":99,\"projects\":{\"in another way\":1}}";
    fs::write(&file, newer).unwrap();
    let all = b.all();
    let answer = b.register.project_of(&Asked::of(&shop));
    assert!(matches!(answer.trouble, Some(Trouble::Newer(_))));
    assert!(answer.project.is_none());
    assert!(matches!(
        b.register.note(std::slice::from_ref(&shop)),
        Some(Trouble::Newer(_))
    ));
    assert_eq!(fs::read_to_string(&file).unwrap(), newer);
    assert_eq!(b.all(), all);
    // Both damaged: put aside, and said.
    fs::write(&file, "no").unwrap();
    fs::write(safe_file::previous_of(&file), "no").unwrap();
    let answer = b.register.project_of(&Asked::of(&shop));
    let Some(Trouble::Lost(aside)) = answer.trouble else {
        panic!("{:?}", answer.trouble);
    };
    assert_eq!(fs::read_to_string(aside).unwrap(), "no");
    let new = answer.project.unwrap().id;
    assert_ne!(new, id);
    assert_eq!(b.id(&shop), new);
}

#[test]
fn a_register_that_cannot_be_written_still_says_what_it_knows() {
    let b = Bench::new("held");
    let (shop, other) = (b.folder("shop"), b.folder("other"));
    let id = b.id(&shop);
    let file = b.data().join(REGISTER);
    // Another window holds it for long.
    let _held = Held::lock(&file, PATIENCE).unwrap();
    let ask = |folder: &Path| b.register.project_of(&Asked::of(folder));
    std::thread::scope(|s| {
        let known = s.spawn(|| ask(&shop).project.map(|p| p.id));
        let new = s.spawn(|| ask(&other));
        assert_eq!(known.join().unwrap(), Some(id));
        let new = new.join().unwrap();
        assert!(new.project.is_none());
        assert!(matches!(new.trouble, Some(Trouble::Disk(_))));
    });
}

#[test]
fn the_recent_folders_are_noted_before_they_move() {
    let b = Bench::new("recent");
    let (shop, gone) = (b.folder("shop"), b.dir.join("gone"));
    let day = "{\"day\":\"2026-12-01\"}\n";
    b.keep("health", &format!("{}.jsonl", number(&shop)), day);
    assert!(b.register.note(&[]).is_none());
    assert!(!b.data().join(REGISTER).exists());
    assert!(b.register.note(&[shop.clone(), gone]).is_none());
    assert_eq!(b.records().len(), 1);
    if dates(&b) {
        let moved = b.dir.join("moved");
        fs::rename(&shop, &moved).unwrap();
        let id = b.id(&moved);
        assert_eq!(b.kept("health", &format!("{id}.jsonl")), day);
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_another_way_to_the_same_project_and_any_name_is_kept() {
    use std::os::unix::ffi::OsStrExt;
    let b = Bench::new("link");
    let shop = b.folder("shop");
    let id = b.id(&shop);
    let link = b.dir.join("link");
    std::os::unix::fs::symlink(&shop, &link).unwrap();
    if dates(&b) {
        assert_eq!(b.id(&link), id);
        assert!(b.records()[0].is_at(&shop));
    }
    // macOS refuses a name that is no text.
    let odd = b.dir.join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
    if fs::create_dir(&odd).is_ok() {
        let id = b.id(&odd);
        assert_eq!(b.id(&odd), id);
        assert!(b.records().iter().any(|r| r.is_at(&odd)));
        assert_eq!(keep::names(&odd).len(), 2);
    }
}

#[test]
fn nobody_waits_for_ever() {
    let (known, teller) = Known::later();
    assert!(known.now().is_none());
    let waits = std::thread::spawn({
        let known = known.clone();
        move || known.wait()
    });
    drop(teller);
    assert!(waits.join().unwrap().is_none());
    assert_eq!(known.now(), Some(None));
    let project = Arc::new(Project::new(ProjectId::random().unwrap()));
    let known = Known::at_once(Some(project.clone()));
    assert_eq!(known.wait(), Some(project));
}

impl Bench {
    /// Saves a version of a file, as the window does.
    fn save(&self, file: &Path, text: &str) {
        fs::write(file, text).unwrap();
        let history = self.data().join("history");
        crate::history::record(&history, file, text, crate::history::Origin::Saved).unwrap();
    }

    /// The versions of a file of the project in `folder`, as Code Timeline
    /// shows them.
    fn versions(&self, folder: &Path, project: &Project, file: &str) -> Vec<String> {
        let history = self.data().join("history");
        let list = crate::history::versions_since(&history, &folder.join(file), folder, project);
        list.iter().map(|v| v.text().unwrap()).collect()
    }
}

/// A little later: the clock of the disk is not as fine as the other.
fn later() {
    std::thread::sleep(Duration::from_millis(60));
}

#[test]
fn a_branch_published_keeps_the_versions_of_its_files() {
    let b = Bench::new("branch-saves");
    let of = |branch: &str| ProjectId::of_online("example.com", "nora/shop", branch);
    let shop = b.folder("online/1");
    let open = |branch, from: Option<&str>| {
        let mut asked = Asked::of(&shop);
        asked.online = Some(of(branch));
        asked.from = from.map(of);
        b.register.project_of(&asked).project.unwrap()
    };
    let shown = |project: &Project| b.versions(&shop, project, "a.rs");
    open("main", None);
    b.save(&shop.join("a.rs"), "one");
    let first = open("first", Some("main"));
    assert_eq!(shown(&first), ["one"]);
    later();
    b.save(&shop.join("a.rs"), "two");
    let second = open("second", Some("first"));
    assert_eq!(shown(&second), ["one", "two"]);
    later();
    b.save(&shop.join("a.rs"), "three");
    // Published back to one that is known: the files are the same still.
    let main = open("main", Some("second"));
    assert_eq!(shown(&main), ["one", "two", "three"]);
    assert_eq!(shown(&open("main", None)), ["one", "two", "three"]);
    assert_eq!(main.former.len(), 1, "one period, not three");
}

#[test]
fn a_project_cloned_again_at_its_place_is_asked_about_whatever_its_commits() {
    for commits in [&["squashed"][..], &[]] {
        let b = Bench::new("same-place");
        if !dates(&b) {
            return;
        }
        let shop = b.repository("shop", &["c1"]);
        let old = b.lived(&shop);
        fs::remove_dir_all(&shop).unwrap();
        later();
        b.repository("shop", commits);
        let question = b.trusted(&shop).question.unwrap();
        assert_eq!((question.old, &question.path), (old, &shop));
        b.register.answer(&question, true).unwrap();
        let day = "{\"day\":\"2026-12-01\"}\n";
        assert_eq!(b.kept("health", &format!("{}.jsonl", question.id)), day);
    }
}

#[test]
fn a_clone_elsewhere_is_asked_about_once_its_commits_are_there() {
    let b = Bench::new("fetched");
    if !dates(&b) {
        return;
    }
    let shop = b.repository("shop", &["c1"]);
    let old = b.lived(&shop);
    fs::remove_dir_all(&shop).unwrap();
    let clone = b.repository("work/shop", &["latest"]);
    assert_eq!(b.trusted(&clone).question, None);
    fs::write(clone.join("c1"), "").unwrap();
    assert_eq!(b.trusted(&clone).question.unwrap().old, old);
}

#[test]
fn cloned_twice_before_the_answer_the_first_one_is_still_offered() {
    let b = Bench::new("chain");
    if !dates(&b) {
        return;
    }
    let day = |day: u8| format!("{{\"day\":\"2026-11-{day:02}\"}}\n");
    let shop = b.repository("shop", &["c1"]);
    let first = b.lived(&shop);
    b.keep("health", &format!("{first}.jsonl"), &(day(1) + &day(2)));
    let again = || {
        fs::remove_dir_all(&shop).unwrap();
        later();
        b.repository("shop", &["c1"]);
        b.trusted(&shop).question.unwrap()
    };
    let second = again();
    assert_eq!(second.old, first);
    b.keep("health", &format!("{}.jsonl", second.id), &day(20));
    let third = again();
    assert_eq!(third.old, second.id);
    b.register.answer(&third, true).unwrap();
    let next = b.trusted(&shop).question.unwrap();
    assert_eq!((next.id, next.old), (third.id, first));
    b.register.answer(&next, true).unwrap();
    assert_eq!(
        b.kept("health", &format!("{}.jsonl", third.id)),
        day(1) + &day(2) + &day(20)
    );
    assert_eq!(b.trusted(&shop).question, None);
}

/// What is saved in the folder that took the place of a project is not a
/// version of its files, whichever of the two is opened first.
#[test]
fn the_time_of_a_project_somewhere_ends_when_it_leaves() {
    for new_first in [false, true] {
        let b = Bench::new("left");
        if !dates(&b) {
            return;
        }
        // The two are made at once: on Windows, they can have the same date.
        let (shop, old) = (b.folder("work/shop"), b.dir.join("work/old-shop"));
        b.id(&shop);
        b.save(&shop.join("a.rs"), "of the first");
        later();
        fs::rename(&shop, &old).unwrap();
        later();
        b.folder("work/shop");
        // The folder that holds both is the one open.
        b.id(&b.dir.join("work"));
        b.save(&shop.join("a.rs"), "of the new one");
        later();
        if new_first {
            b.id(&shop);
        }
        let first = b.open(&old);
        let new = b.open(&shop);
        assert_eq!(
            b.versions(&old, &first, "a.rs"),
            ["of the first"],
            "{new_first}"
        );
        let shown = b.versions(&shop, &new, "a.rs");
        // Without the moment of the move, VYRON does not choose.
        let expected: &[&str] = if cfg!(unix) { &["of the new one"] } else { &[] };
        assert_eq!(shown, expected, "{new_first}");
    }
}

/// On Windows, the only thing known of a move is when the folder found there
/// was made.
#[test]
fn a_disk_that_does_not_date_the_moves_never_gives_the_versions_of_another() {
    use crate::history::{record_at, versions_since};
    let precise = |ms: i64| Some(ms as u64 * 1_000_000 + 1_234_567);
    for (made_since, new_first) in [(true, false), (true, true), (false, false), (false, true)] {
        let b = Bench::new("no-move-date");
        let disk = FakeDisk::default();
        let history = b.data().join("history");
        let save = |text: &str| {
            let file = Path::new("/work/shop").join("a.rs");
            record_at(&history, &file, text, now()).unwrap();
        };
        let shown = |folder: &str| {
            let asked = Asked::of(Path::new(folder));
            let project = b.register.project_on(&asked, &disk).project.unwrap();
            let (folder, file) = (Path::new(folder), Path::new(folder).join("a.rs"));
            let list = versions_since(&history, &file, folder, &project);
            let texts = list.iter().map(|v| v.text().unwrap());
            texts.collect::<Vec<_>>()
        };
        disk.put("/work/shop", None, precise(now() - 60_000), None);
        let before = now() - 30_000;
        b.id_on(&disk, "/work/shop");
        save("of the first");
        later();
        disk.rename("/work/shop", "/work/old");
        let made = if made_since { now() } else { before };
        disk.put("/work/shop", None, precise(made), None);
        later();
        if made_since {
            save("of the new one");
            later();
        }
        if new_first {
            assert_eq!(shown("/work/shop"), [""; 0]);
        }
        assert_eq!(shown("/work/old"), ["of the first"]);
        assert_eq!(shown("/work/shop"), [""; 0]);
    }
}

#[test]
fn many_moves_never_give_the_time_of_another_project() {
    let b = Bench::new("many-moves");
    let disk = FakeDisk::default();
    disk.put("/p", Some(1), MADE, Some(1));
    let id = b.id_on(&disk, "/p");
    let mut of_others = Vec::new();
    for n in 0..60 {
        disk.rename("/p", "/q");
        later_ms();
        assert_eq!(b.id_on(&disk, "/q"), id);
        disk.put("/p", Some(100 + n), LATER.map(|at| at + n), Some(1));
        assert_ne!(b.id_on(&disk, "/p"), id);
        // Nobody saves in the very millisecond of the opening.
        later_ms();
        of_others.push(now());
        later_ms();
        disk.delete("/p");
        disk.rename("/q", "/p");
        assert_eq!(b.id_on(&disk, "/p"), id);
        let records = b.records();
        let record = records.iter().find(|r| r.id == id).unwrap();
        let there = |f: &Former| f.folder() == Path::new("/p");
        let its = record.former.iter().filter(|f| there(f));
        let mut its = its.map(|f| (f.since, f.until));
        let wrong = its.find(|(from, to)| of_others.iter().any(|at| from <= at && at <= to));
        assert_eq!(wrong, None, "{of_others:?} {:?}", record.former);
        // It still knows the two, and its list does not grow for ever.
        assert!(record.was_at(Path::new("/q")) && record.was_at(Path::new("/p")));
        assert!(record.former.len() <= 20);
    }
}

fn later_ms() {
    std::thread::sleep(Duration::from_millis(3));
}

#[test]
fn a_folder_whose_date_goes_back_is_the_same_where_a_disk_does_that() {
    for (dates_go_back, number, date, same) in [
        (true, 5, MADE, true),
        (true, 6, MADE, false),
        (true, 5, LATER.map(|at| at + 1), false),
        (false, 5, MADE, false),
    ] {
        let b = Bench::new("back");
        let disk = FakeDisk {
            dates_go_back,
            ..FakeDisk::default()
        };
        disk.put("/m", Some(5), LATER, Some(1));
        let id = b.id_on(&disk, "/m");
        disk.put("/m", Some(number), date, Some(1));
        assert_eq!(b.id_on(&disk, "/m") == id, same);
    }
}

#[test]
fn the_vectors_of_the_branches_left_do_not_pile_up() {
    let b = Bench::new("pile");
    let of = |branch: usize| ProjectId::of_online("example.com", "nora/shop", &branch.to_string());
    let shop = b.folder("online/1");
    let open = |branch, from: Option<usize>| {
        let mut asked = Asked::of(&shop);
        asked.online = Some(of(branch));
        asked.from = from.map(of);
        b.register.project_of(&asked).project.unwrap()
    };
    let mine = b.folder("mine");
    let mine = format!("{}-00000000000000aa.json", b.id(&mine));
    b.keep("embeddings", &mine, "mine");
    open(0, None);
    for kind in ["embeddings", "health"] {
        let end = if kind == "health" {
            ".jsonl"
        } else {
            "-00000000000000aa.json"
        };
        b.keep(
            kind,
            &format!("{}{end}", of(0)),
            "{\"day\":\"2026-12-01\"}\n",
        );
    }
    for n in 1..=20 {
        open(n, Some(n - 1));
        later_ms();
    }
    let all = b.all();
    let of_kind = |kind: &str| all.keys().filter(|f| f.starts_with(kind)).count();
    assert!(of_kind("embeddings") <= 6, "{}", of_kind("embeddings"));
    assert_eq!(of_kind("health"), 21, "made again by nobody");
    assert!(all.contains_key(&format!("embeddings/{}-00000000000000aa.json", of(20))));
    assert!(all.contains_key(&format!("embeddings/{mine}")));
}

#[test]
fn the_project_opened_does_not_wait_for_all_the_recent_ones() {
    let b = Bench::new("turns");
    let recent: Vec<PathBuf> = (0..8).map(|n| b.folder(&format!("recent-{n}"))).collect();
    for folder in &recent {
        let file = format!("{}-00000000000000aa.json", number(folder));
        b.keep("embeddings", &file, "v");
    }
    let shop = b.folder("shop");
    let (started, starts) = std::sync::mpsc::channel();
    std::thread::scope(|s| {
        let noting = s.spawn(|| {
            SLOW.replace(Some(started));
            b.register.note(&recent)
        });
        starts.recv().unwrap();
        b.id(&shop);
        assert!(!noting.is_finished());
        assert!(b.records().len() < recent.len());
        assert!(noting.join().unwrap().is_none());
    });
    assert_eq!(b.records().len(), 9);
}

/// The disk of Windows, where the folders of `/m` were made within one tick
/// of its clock: they have one date.
fn made_together(paths: &[&str]) -> FakeDisk {
    let disk = FakeDisk::default();
    disk.put("/m", None, LATER, None);
    for path in paths {
        disk.put(path, None, MADE, None);
    }
    // Long before VYRON sees them.
    disk.written.borrow_mut().clear();
    disk
}

/// A project and the folder that holds it, made at the same moment: the first
/// is renamed, and another one takes its name. Whatever is opened first, each
/// is itself.
#[test]
fn a_project_renamed_is_not_the_folder_made_with_it() {
    let (work, shop, old) = ("/m/work", "/m/work/shop", "/m/work/old-shop");
    for order in [
        [work, shop, old],
        [work, old, shop],
        [shop, work, old],
        [shop, old, work],
        [old, work, shop],
        [old, shop, work],
    ] {
        for renamed_too in [false, true] {
            let b = Bench::new("together");
            let disk = made_together(&[work, shop]);
            let first = b.id_on(&disk, shop);
            // What it holds comes later.
            disk.put("/m/work/shop/src", None, LATER, None);
            assert_eq!(b.id_on(&disk, shop), first);
            disk.rename(shop, old);
            disk.put(shop, None, LATER, None);
            let ids = order.map(|folder| b.id_on(&disk, folder));
            for (folder, id) in order.iter().zip(ids) {
                assert_eq!(id == first, *folder == old, "{folder} {order:?}");
            }
            assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
            // Once all are known, the folder above can be renamed.
            if renamed_too {
                disk.rename(work, "/m/w");
            }
            let again = order.map(|folder| match renamed_too {
                true => b.id_on(&disk, &folder.replace(work, "/m/w")),
                false => b.id_on(&disk, folder),
            });
            assert_eq!(again, ids, "{order:?}");
        }
    }
}

/// A clone makes many folders at the same moment. One that was open is gone:
/// none of the others is it, wherever it is and whenever it is opened.
#[test]
fn no_folder_is_taken_for_one_made_at_the_same_moment() {
    let (web, api, tool) = ("/m/apps/web", "/m/apps/api", "/m/libs/ui/tool");
    let all = [web, api, "/m/libs", "/m/libs/ui", tool];
    for open in [web, api, tool] {
        for seen_before in [false, true] {
            for other in all.into_iter().filter(|other| *other != open) {
                let b = Bench::new("same-moment");
                let disk = made_together(&all);
                disk.put("/m/apps", None, LATER, None);
                disk.written.borrow_mut().clear();
                let known = seen_before.then(|| b.id_on(&disk, other));
                let gone = b.id_on(&disk, open);
                std::thread::sleep(Duration::from_millis(30));
                disk.delete(open);
                let id = b.id_on(&disk, other);
                assert_ne!(id, gone, "{open} {other}");
                assert!(known.is_none_or(|known| known == id));
            }
        }
    }
    // Nor once it is renamed, beside the one that is gone.
    for (open, other) in [(web, api), (api, web)] {
        let b = Bench::new("same-moment");
        let disk = made_together(&all);
        let gone = b.id_on(&disk, open);
        disk.delete(open);
        disk.rename(other, "/m/apps/new");
        assert_ne!(b.id_on(&disk, "/m/apps/new"), gone, "{open} {other}");
    }
}

/// What a clone or a new project makes in its folder has its date too: it is
/// still found when it is renamed, but not what is taken out of it.
#[test]
fn a_project_made_with_what_it_holds_is_found() {
    let all = ["/m/shop", "/m/shop/.git", "/m/shop/src"];
    for deleted in [None, Some("/m/shop/src")] {
        for to in ["/m/market", "/market", "/n/work/shop"] {
            let b = Bench::new("holds");
            let disk = made_together(&all);
            let id = b.id_on(&disk, "/m/shop");
            deleted.into_iter().for_each(|path| disk.delete(path));
            disk.rename("/m/shop", to);
            // A folder of it first, or not.
            if deleted.is_none() {
                assert_ne!(b.id_on(&disk, &format!("{to}/src")), id);
            }
            assert_eq!(b.id_on(&disk, to), id, "{to} {deleted:?}");
        }
    }
    let b = Bench::new("taken-out");
    let disk = made_together(&all);
    let id = b.id_on(&disk, "/m/shop");
    disk.rename("/m/shop/src", "/m/src");
    disk.delete("/m/shop");
    assert_ne!(b.id_on(&disk, "/m/src"), id);
}

/// The person renames the folder under an open window, that then asks again
/// which project is there: what moved is still found where it went.
#[test]
fn a_project_asked_for_after_it_left_is_found() {
    let b = Bench::new("asked-after");
    let disk = made_together(&["/m/shop", "/m/shop/.git"]);
    let id = b.id_on(&disk, "/m/shop");
    disk.rename("/m/shop", "/m/market");
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(b.id_on(&disk, "/m/shop"), id);
    assert_eq!(b.id_on(&disk, "/m/market"), id);
}

/// VYRON cannot tell which of the folders made together it is: it says so,
/// and the person does.
#[test]
fn a_folder_that_may_be_the_project_is_asked_about() {
    let b = Bench::new("may-be");
    let disk = made_together(&["/m/a", "/m/b"]);
    let trusted = |folder: &str| {
        let mut asked = Asked::of(Path::new(folder));
        asked.git = Some(GIT);
        let answer = b.register.project_on(&asked, &disk);
        (answer.project.unwrap().id, answer.question)
    };
    let (a, _) = trusted("/m/a");
    let day = "{\"day\":\"2026-12-01\"}\n";
    b.keep("health", &format!("{a}.jsonl"), day);
    disk.delete("/m/a");
    // It is where it was when the other one was: nothing to ask.
    let (other, question) = trusted("/m/b");
    assert!(other != a && question.is_none());
    disk.delete("/m/b");
    // One of the two, under another name.
    disk.put("/m/c", None, MADE, None);
    let (new, question) = trusted("/m/c");
    let question = question.unwrap();
    assert_eq!((question.id, question.old), (new, a));
    assert!(new != a && new != other);
    b.register.answer(&question, true).unwrap();
    assert_eq!(b.kept("health", &format!("{new}.jsonl")), day);
}

/// What the disk of the computer says of the folders made together.
#[test]
fn the_folders_made_at_a_moment_are_listed() {
    let b = Bench::new("listed");
    let disk = mark::RealDisk;
    let shop = b.folder("work/shop");
    fs::write(b.dir.join("work/file"), "").unwrap();
    let Some(made) = disk.look(&shop).unwrap().mark.made else {
        return;
    };
    let work = shop.parent().unwrap();
    assert_eq!(disk.made_in(work, made), std::slice::from_ref(&shop));
    assert!(disk.made_in(&b.dir, made + 1).is_empty());
    assert!(disk.made_in(&b.dir.join("nowhere"), made).is_empty());
    let before = disk.written(work).unwrap();
    later();
    fs::rename(&shop, work.join("old")).unwrap();
    assert!(disk.written(work).unwrap() > before);
}
