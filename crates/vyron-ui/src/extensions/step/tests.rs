use super::*;
use crate::Options;
use vyron_extensions::{Package, Sandbox};
use vyron_settings::Paths;

/// One command for each thing a check can answer.
const CHECKER: &str = r#"
fn found(cx) = match cx.command
  "longs" -> {problems: [{line: 2 text: "too long"}] notify: "seen {cx.path}"}
  "tidy" -> {replace: upper(cx.text)}
  "elsewhere" -> {problems: [{file: "b/c.py" line: 4 text: "there"} {file: "../out.txt" line: 7 text: "outside"}]}
  "refuses" -> Err("not this one")
  "known" -> {problems: [{line: 3 kind: "info" text: "only to know"} {line: 1 kind: "error" text: "wrong"}]}
  "many" -> {problems: map(chars(repeat("x" 150)) fn(x) = {line: 1 text: x})}
  _ -> "nothing"
end

fn run(cx)
  print("{cx.command} {cx.path} {cx.language}")
  found(cx)
end
"#;

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let name = format!("vyron-step-{name}-{}", std::process::id());
        let place = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&place);
        for dir in ["shop/b", "checker"] {
            std::fs::create_dir_all(place.join(dir)).unwrap();
        }
        let place = Place(place.canonicalize().unwrap());
        place.write("a.py", b"one\nTWO\nthree\n");
        place.write("b/c.py", b"ONE\n");
        place.write(".env", b"KEY=hidden\n");
        place.write("logo.bin", &[0, 159, 146, 150, 0]);
        std::fs::write(place.0.join("checker/main.ry"), CHECKER).unwrap();
        place
    }

    fn write(&self, file: &str, bytes: &[u8]) {
        std::fs::write(self.0.join("shop").join(file), bytes).unwrap();
    }

    /// The project open, with the extension given these permissions.
    fn window(&self, permissions: &str) -> Workbench {
        let ids = ["longs", "tidy", "elsewhere", "refuses", "many", "known"];
        let commands =
            ids.map(|id| format!("\n[[commands]]\nid = \"{id}\"\ntitle = \"Do {id}\"\n"));
        let manifest = format!(
            "id = \"nora.checker\"\nname = \"Checker\"\nversion = \"1.0.0\"\napi = \"1.9\"\n\
             main = \"main.ry\"\npermissions = [{permissions}]\n{}",
            commands.concat()
        );
        std::fs::write(self.0.join("checker/extension.toml"), manifest).unwrap();
        let data = self.0.join("data");
        let mut wb = Workbench::new(Options {
            paths: Some(Paths::under(&data, &data)),
            folder: Some(self.0.join("shop")),
            ..Options::default()
        });
        wb.wait_until_idle();
        let checker = Package::from_folder(&Sandbox::new(), &self.0.join("checker")).unwrap();
        wb.install_extension(&checker);
        wb
    }

    fn checks(&self, wb: &mut Workbench) -> Arc<dyn Checks> {
        checks(wb, &self.0.join("shop")).unwrap()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What came of a command on these files, and what it wrote.
fn run(checks: &dyn Checks, command: &str, files: Option<&[&str]>) -> (Checked, Vec<String>) {
    let mut said = Vec::new();
    let files = files.map(|files| files.iter().map(PathBuf::from).collect::<Vec<_>>());
    let done = checks.check(
        &format!("nora.checker/{command}"),
        files.as_deref(),
        &AtomicBool::new(false),
        &mut |line| said.push(line),
    );
    (done, said)
}

fn problem(file: &str, line: usize, what: &str) -> Problem {
    Problem {
        file: Path::new(file).components().collect(),
        line,
        what: what.into(),
    }
}

const READS: &str = "\"editor.read\", \"editor.write\", \"notify\"";

#[test]
fn it_looks_at_each_file_and_says_what_it_found_where() {
    let place = Place::new("each");
    let mut wb = place.window(READS);
    let checks = place.checks(&mut wb);
    let (done, said) = run(&*checks, "longs", Some(&["a.py", "b/c.py"]));
    let both = ["a.py", "b/c.py"].map(|file| problem(file, 2, "too long"));
    assert_eq!(done, Checked::Over(both.into()));
    let expected = [
        "longs a.py python",
        "seen a.py",
        "longs b/c.py python",
        "seen b/c.py",
    ];
    assert_eq!(said, expected);

    // What it says of another file; nothing leads out of the project.
    let (done, _) = run(&*checks, "elsewhere", Some(&["a.py"]));
    let there = [
        problem("b/c.py", 4, "there"),
        problem("a.py", 1, "../out.txt:7 outside"),
    ];
    assert_eq!(done, Checked::Over(there.into()));

    // What it refuses is a problem of the file it was given.
    let (done, _) = run(&*checks, "refuses", Some(&["a.py"]));
    assert_eq!(
        done,
        Checked::Over([problem("a.py", 1, "not this one")].into())
    );
}

#[test]
fn what_is_only_to_know_fails_nothing() {
    let place = Place::new("known");
    let mut wb = place.window(READS);
    let checks = place.checks(&mut wb);
    let (done, said) = run(&*checks, "known", Some(&["a.py"]));
    let wrong = [problem("a.py", 1, "wrong")];
    assert_eq!(done, Checked::Over(wrong.into()));
    assert_eq!(said, ["known a.py python", "a.py:3 only to know"]);
}

#[test]
fn what_it_would_change_is_found_and_never_written() {
    let place = Place::new("tidy");
    let mut wb = place.window(READS);
    let checks = place.checks(&mut wb);
    // The second file is already as it wants it.
    let (done, _) = run(&*checks, "tidy", Some(&["a.py", "b/c.py"]));
    let what = "“nora.checker/tidy” would change this file";
    assert_eq!(done, Checked::Over([problem("a.py", 1, what)].into()));
    let a = std::fs::read_to_string(place.0.join("shop/a.py")).unwrap();
    assert_eq!(a, "one\nTWO\nthree\n");
    // Its card says what it read, and not that it changed something.
    drop(checks);
    let library = wb.app.extensions.library.as_mut().unwrap();
    library.look_at_all();
    let used = &library.get("nora.checker").unwrap().used;
    let read = used.of(Permission::EditorRead).unwrap();
    assert_eq!((read.times, read.last.as_str()), (2, "b/c.py"));
    assert_eq!(used.of(Permission::EditorWrite), None);
}

#[test]
fn a_private_file_is_never_given_nor_what_is_not_text() {
    let place = Place::new("private");
    let mut wb = place.window(READS);
    let checks = place.checks(&mut wb);
    let (done, said) = run(&*checks, "longs", Some(&[".env", "logo.bin", "a.py"]));
    let one = [problem("a.py", 2, "too long")];
    assert_eq!(done, Checked::Over(one.into()));
    let expected = [
        "longs a.py python",
        "seen a.py",
        ".env: not given, this file keeps secrets",
        "logo.bin: not given, it is not text",
    ];
    assert_eq!(said, expected);
    // It does not pass without having looked at anything.
    let (done, _) = run(&*checks, "longs", Some(&[".env"]));
    let why = "none of these files could be given to it";
    assert_eq!(done, Checked::Unable(why.into()));
}

#[test]
fn it_stops_between_two_files_and_once_there_is_enough() {
    let place = Place::new("stops");
    let files: Vec<String> = (0..12).map(|i| format!("{i}.py")).collect();
    for file in &files {
        place.write(file, b"x\n");
    }
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let mut wb = place.window(READS);
    let checks = place.checks(&mut wb);
    let (done, said) = run(&*checks, "many", Some(&files));
    let Checked::Over(found) = done else {
        panic!("{done:?}")
    };
    // The seventh file brings it past a thousand.
    assert_eq!(found.len(), 7 * 150);
    assert_eq!(said.len(), 8, "{said:?}");
    let last = said.last().unwrap();
    assert!(
        last.ends_with("the files after are not looked at"),
        "{last}"
    );

    let stop = AtomicBool::new(false);
    let paths = files.iter().map(PathBuf::from).collect::<Vec<_>>();
    let mut said = 0;
    let done = checks.check("nora.checker/longs", Some(&paths), &stop, &mut |_| {
        said += 1;
        stop.store(true, Ordering::Relaxed);
    });
    assert_eq!((done, said), (Checked::Stopped, 2));
}

#[test]
fn it_has_no_more_rights_than_those_agreed_to() {
    let place = Place::new("rights");
    let mut wb = place.window("");
    let checks = place.checks(&mut wb);
    let (done, said) = run(&*checks, "longs", Some(&["a.py"]));
    let Checked::Unable(why) = done else {
        panic!("{done:?}")
    };
    assert!(why.contains("permission"), "{why}");
    assert!(said.is_empty());
}

#[test]
fn who_cannot_run_says_why() {
    let place = Place::new("who");
    let mut wb = place.window(READS);
    let checks = place.checks(&mut wb);
    let unable = |checks: &dyn Checks, command: &str| {
        let stop = AtomicBool::new(false);
        match checks.check(command, None, &stop, &mut |_| ()) {
            Checked::Unable(why) => why,
            done => panic!("{done:?}"),
        }
    };
    assert_eq!(
        unable(&*checks, "nora.none/longs"),
        "the extension “nora.none” is not installed"
    );
    assert_eq!(
        unable(&*checks, "nora.checker/none"),
        "the extension “nora.checker” has no command “none”"
    );
    let all = checks.all();
    assert_eq!(all.len(), 6);
    assert_eq!(
        all[0],
        ("nora.checker/longs".into(), "Checker · Do longs".into())
    );
    assert!(checks.print("nora.checker/longs").is_some());

    wb.enable_extension("nora.checker", false);
    let checks = place.checks(&mut wb);
    assert_eq!(
        unable(&*checks, "nora.checker/longs"),
        "the extension “nora.checker” is turned off"
    );
    assert!(checks.all().is_empty());
}

/// What reads the project by itself, or remembers, may answer something else
/// for the same files: it is never left aside.
#[test]
fn a_print_is_given_only_when_the_files_say_it_all() {
    for (permissions, whole) in [
        (READS, true),
        ("\"editor.read\", \"project.read\"", false),
        ("\"editor.read\", \"storage\"", false),
    ] {
        let place = Place::new("print");
        let mut wb = place.window(permissions);
        let checks = place.checks(&mut wb);
        let print = checks.print("nora.checker/longs");
        assert_eq!(print.is_some(), whole, "{permissions}");
    }
}
