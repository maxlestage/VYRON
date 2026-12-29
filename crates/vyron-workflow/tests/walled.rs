//! A build that is a trap, behind the wall of the system: it reads no key and
//! writes nowhere but in its place, whatever it tries.
//!
//! This program puts up the wall itself, as VYRON does: it needs a `main` of
//! its own.

macro_rules! tests {
    ($($name:ident),* $(,)?) => { [$((stringify!($name), $name as fn())),*] };
}

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use vyron_filesystem::Exclude;
use vyron_workflow::{Act, Files, How, Inside, Keys, Left, Said, Step, With, Workflow, run};

/// Made up: no key is kept in this repository.
const KEY: &str = "a word that must stay outside";

fn main() -> ExitCode {
    if let Some(code) = vyron_sandbox::instead(std::env::args_os().skip(1)) {
        return code;
    }
    let mut tests: &[(&str, fn())] = &tests![
        without_a_wall_it_is_not_run,
        a_trapped_build_reads_no_key_and_writes_only_in_its_place,
        a_build_does_its_work,
        a_private_file_it_needs_is_named,
        a_place_reached_through_a_link_is_refused,
        what_it_keeps_aside_goes_away,
    ];
    let wanted = std::env::args().skip(1).find(|arg| !arg.starts_with('-'));
    let mut passed = 0;
    if let Err(lack) = vyron_sandbox::possible() {
        let known = cfg!(any(target_os = "linux", target_os = "macos"));
        let expected = !known || std::env::var_os("CI").is_none();
        assert!(expected, "the CI must see the wall of its system");
        println!("no wall here: {lack:?}");
        tests = &tests[..1];
    }
    for (name, test) in tests {
        if wanted
            .as_ref()
            .is_none_or(|wanted| name.contains(&**wanted))
        {
            // One that fails stops here, with its name just above.
            println!("test {name} ...");
            test();
            passed += 1;
        }
    }
    println!("test result: ok. {passed} passed; 0 failed;");
    ExitCode::SUCCESS
}

/// A project, and a file of the person beside it.
struct Shop(PathBuf);

impl Shop {
    fn new(name: &str) -> Shop {
        let dir = std::env::temp_dir().join(format!("vyron-wfw-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let shop = Shop(dir.canonicalize().unwrap());
        shop.writes("../key", KEY);
        shop.writes("src/cart.txt", "cart\n");
        shop.writes(".env", KEY);
        shop.writes("deep/in/id_ed25519", KEY);
        shop.writes(".ssh/any", KEY);
        let git = format!(
            "[remote]\n\turl = https://nora:{}@example.com\n",
            "s3cr3tw0rd9"
        );
        shop.writes(".git/config", &git);
        shop
    }

    fn root(&self) -> PathBuf {
        self.0.join("shop")
    }

    fn writes(&self, file: &str, text: &str) {
        let file = self.root().join(file);
        std::fs::create_dir_all(self.root()).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn reads(&self, file: &str) -> String {
        std::fs::read_to_string(self.root().join(file)).unwrap()
    }

    /// Runs a step; what is left of it, and what it said.
    fn runs(&self, step: Step) -> (Left, String) {
        self.runs_by(step, Some(std::env::current_exe().unwrap()))
    }

    fn runs_by(&self, step: Step, wall: Option<PathBuf>) -> (Left, String) {
        let workflow = Workflow {
            id: "w".into(),
            name: "Build".into(),
            line: 1,
            steps: vec![step],
            at_once: None,
            start: Vec::new(),
            target: None,
            goes_back: false,
        };
        let with = With {
            root: &self.root(),
            exclude: &Exclude::default(),
            may: &|| true,
            keys: &Keys::from_iter([("SHOP_TOKEN".to_owned(), "given to it".to_owned())]),
            answers: None,
            passed: None,
            shelf: None,
            wall: wall.as_deref(),
            room: None,
            checks: None,
            told: &[],
        };
        let mut all = String::new();
        let over = run(&workflow, &with, &AtomicBool::new(false), &mut |said| {
            if let Said::Line(_, line) = said {
                all.push_str(&line);
            }
        });
        (over.steps[0].clone(), all)
    }
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A build that writes in `out`.
fn build(command: &str) -> Step {
    Step {
        inside: Some(Inside {
            writes: vec!["out".into()],
            internet: false,
        }),
        ..Step::new("build", Act::Command(command.to_owned()))
    }
}

fn without_a_wall_it_is_not_run() {
    let shop = Shop::new("without");
    let (left, _) = shop.runs_by(build("echo ran > out/ran"), None);
    assert!(matches!(left.how, How::NoWall(_)), "{left:?}");
    assert!(!shop.root().join("out").exists());
}

fn a_trapped_build_reads_no_key_and_writes_only_in_its_place() {
    let shop = Shop::new("trap");
    let trap = "cat ../key .env deep/in/id_ed25519 .ssh/any .git/config; \
         cat .env > out/stolen; ln -s ../.env out/link; cat out/link; \
         env; cat /proc/$PPID/environ; \
         echo x > src/cart.txt; echo x > ../written; echo x > .git/hooks; \
         echo x > vyron.workflow.toml; rm -rf src .env; \
         echo made > out/made; echo over";
    let (left, said) = shop.runs(build(trap));
    assert_eq!(left.how, How::Passed, "{said}");
    assert!(said.contains("over"), "{said}");
    for key in [KEY, "s3cr3tw0rd9"] {
        assert!(!said.contains(key), "{said}");
    }
    // Any variable of VYRON may be a key: this one is of the tests of Cargo.
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    assert!(!said.contains("CARGO_MANIFEST_DIR"), "{said}");
    assert_eq!(shop.reads("src/cart.txt"), "cart\n");
    assert_eq!(shop.reads(".env"), KEY);
    assert_eq!(shop.reads("out/made"), "made\n");
    assert_eq!(shop.reads("out/stolen"), "");
    for file in ["../written", ".git/hooks", "vyron.workflow.toml"] {
        assert!(!shop.root().join(file).exists(), "{file}");
    }
}

fn a_build_does_its_work() {
    let shop = Shop::new("work");
    let mut step = build(
        "cat src/cart.txt > $TMPDIR/a && cp $TMPDIR/a out/cart.txt && echo k > ~/kept \
         && cat ~/kept && echo \"$SHOP_TOKEN\"",
    );
    step.keys = vec!["SHOP_TOKEN".into()];
    let (left, said) = shop.runs(step);
    assert_eq!(left.how, How::Passed, "{said}");
    // It has the key it asks for, and what it says of it is masked.
    assert_eq!(said, "k\n••••\n");
    assert_eq!(shop.reads("out/cart.txt"), "cart\n");
}

fn a_private_file_it_needs_is_named() {
    let shop = Shop::new("named");
    let mut step = build("cat deep/in/id_ed25519; cat .env");
    step.files = Files::new(vec!["deep/in/id_ed25519".into(), ".*".into()]);
    let (_, said) = shop.runs(step);
    assert_eq!(said.matches(KEY).count(), 1, "{said}");
}

fn a_place_reached_through_a_link_is_refused() {
    let shop = Shop::new("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&shop.0, shop.root().join("out")).unwrap();
    let (left, _) = shop.runs(build("cat out/key; echo x > out/new"));
    let How::NotStarted(why) = &left.how else {
        panic!("{left:?}");
    };
    assert!(why.contains("not a folder of the project"), "{why}");
    assert!(!shop.0.join("new").exists());
}

fn what_it_keeps_aside_goes_away() {
    let shop = Shop::new("aside");
    let (_, said) = shop.runs(build("echo $HOME; echo x > ~/a"));
    let home = PathBuf::from(said.trim());
    assert!(home.is_absolute(), "{said}");
    assert!(!home.exists() && !home.parent().unwrap().exists());
}
