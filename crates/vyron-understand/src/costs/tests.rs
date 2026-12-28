use super::*;

fn planned(command: &str) -> (Option<String>, String) {
    let plan = plan(command, "c.toml").unwrap();
    (plan.build, plan.run)
}

#[test]
fn a_program_of_cargo_is_built_first_then_run_the_same_way() {
    let told = "--config c.toml --profile vyron";
    let (build, run) = planned("cargo run --release -p caisse --bin vite -- --release 'un mot'");
    let options = "-p caisse --bin vite";
    assert_eq!(build.unwrap(), format!("cargo build {told} {options}"));
    let left = "-- --release 'un mot'";
    assert_eq!(run, format!("cargo run {told} {options} {left}"));
    // What follows is for the program, without `--` too.
    let (build, run) = planned("cargo +nightly r ventes.csv -v");
    assert_eq!(build.unwrap(), format!("cargo +nightly build {told}"));
    assert_eq!(run, format!("cargo +nightly run {told} ventes.csv -v"));
    let (build, run) = planned("cargo test --profile bench remises --release -- --nocapture");
    assert_eq!(build.unwrap(), format!("cargo test --no-run {told}"));
    assert_eq!(run, format!("cargo test {told} remises -- --nocapture"));
    let (build, run) = planned("cargo bench");
    assert_eq!(build.unwrap(), format!("cargo bench --no-run {told}"));
    assert_eq!(run, format!("cargo bench {told}"));
}

#[test]
fn another_program_runs_as_it_is_and_several_are_refused() {
    let line = "./caisse \"un & deux\" 'a;b' --vite";
    assert_eq!(planned(line), (None, line.to_owned()));
    for several in [
        "make && ./caisse",
        "./caisse | sort",
        "A=1 ./caisse",
        "./caisse > sortie",
        "./caisse $HOME",
        "./caisse \"$HOME\"",
        "./caisse 'pas fini",
        "",
    ] {
        assert_eq!(plan(several, ""), Err(Problem::NotOneProgram), "{several}");
    }
    for nothing in ["cargo build --release", "cargo", "cargo clippy"] {
        assert_eq!(plan(nothing, ""), Err(Problem::RunsNothing), "{nothing}");
    }
}

#[test]
fn cargo_is_told_how_to_build_and_what_starts_the_program() {
    let alone = cargo_config(&[]);
    assert!(alone.contains("[profile.vyron]\ninherits = \"release\""));
    assert!(!alone.contains("runner"));
    let with = cargo_config(&["C:\\outils\\h".to_owned(), "-o".to_owned()]);
    assert!(
        with.contains(r#"runner = ["C:\\outils\\h", "-o"]"#),
        "{with}"
    );
}

/// A project of one file, gone at the end.
struct Project(PathBuf);

const CODE: &str = "struct Panier;\n\nimpl Panier {\n    fn total(&self) -> u64 {\n        \
    let n = trier();\n        n + 1\n    }\n}\n\nfn trier() -> u64 {\n    let mut v = vec![3, 1];\n    \
    v.sort_by(|a, b| {\n        a.cmp(b)\n    });\n    v[0]\n}\n";

impl Project {
    fn new(name: &str) -> Project {
        let name = format!("vyron-costs-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), CODE).unwrap();
        Project(dir)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn place(function: &str, file: &str, line: usize) -> Place {
    Place {
        function: function.to_owned(),
        file: Some(file.to_owned()),
        line,
    }
}

/// A compiler gives no line to some of what it makes, as a loop it unrolls.
#[test]
fn what_has_no_line_is_charged_to_the_function_it_names() {
    let project = Project::new("lineless");
    let main = project.0.join("src/main.rs");
    let main = main.to_string_lossy();
    let mut tally = Tally::new(&project.0);
    let total = place("caisse::Panier::total", &main, 5);
    tally.add([&place("caisse::Panier::total", &main, 0)].into_iter(), 10);
    tally.add([&place("caisse::trier", &main, 0), &total].into_iter(), 60);
    tally.add([&place("caisse::trier", &main, 12), &total].into_iter(), 30);
    let costs = tally.costs(What::Time).unwrap();
    let told: Vec<_> = (costs.functions.iter())
        .map(|f| (f.name.as_str(), f.own, f.with, f.worst_line()))
        .collect();
    assert_eq!(told, [("trier", 90, 90, 12), ("Panier.total", 10, 100, 5)]);
}

#[test]
fn the_code_of_others_is_charged_to_who_calls_it() {
    let project = Project::new("others");
    let main = project.0.join("src/main.rs");
    let main = main.to_string_lossy();
    let mut tally = Tally::new(&project.0);
    let sort = place(
        "core::slice::sort",
        "/rustc/abc/library/core/src/slice/sort.rs",
        40,
    );
    let total = place("caisse::Panier::total", &main, 5);
    // The sort of the standard library, then what it calls back.
    tally.add([&sort, &place("trier", &main, 12), &total].into_iter(), 70);
    tally.add(
        [
            &place("{closure#0}", &main, 13),
            &sort,
            &place("trier", &main, 12),
            &total,
        ]
        .into_iter(),
        20,
    );
    tally.add([&place("total", "src/main.rs", 6)].into_iter(), 5);
    tally.add([&place("start", "../csu/libc-start.c", 360)].into_iter(), 5);
    let costs = tally.costs(What::Time).unwrap();
    assert_eq!((costs.total, costs.outside), (100, 5));
    let [sorts, totals] = &costs.functions[..] else {
        panic!("{:?}", costs.functions);
    };
    // What is written inside it is a part of it, whatever its compiler says.
    assert_eq!((sorts.name.as_str(), sorts.line), ("trier", 10));
    assert_eq!((sorts.own, sorts.with), (90, 90));
    assert_eq!(sorts.worst_line(), 12);
    assert_eq!((totals.name.as_str(), totals.line), ("Panier.total", 4));
    assert_eq!((totals.own, totals.with), (5, 95));
    assert_eq!(totals.worst_line(), 5);
    assert_eq!(totals.file, Path::new("src/main.rs"));
}

#[test]
fn a_function_that_calls_itself_is_counted_once() {
    let project = Project::new("itself");
    let mut tally = Tally::new(&project.0);
    let trier = |line| place("trier", "src/main.rs", line);
    let total = place("total", "src/main.rs", 5);
    let stack = [trier(12), total.clone(), trier(14), total];
    tally.add(stack.iter(), 10);
    let costs = tally.costs(What::Time).unwrap();
    let with: Vec<u64> = costs.functions.iter().map(|f| f.with).collect();
    assert_eq!(with, [10, 10]);
    let line = Line {
        line: 12,
        cost: 10,
        text: "v.sort_by(|a, b| {".to_owned(),
    };
    assert_eq!(costs.functions[0].lines, [line]);
}

#[test]
fn a_program_without_a_line_of_the_project_tells_nothing() {
    let project = Project::new("nothing");
    let mut tally = Tally::new(&project.0);
    let beside = project.0.with_extension("ailleurs").join("src/main.rs");
    tally.add([&place("f", &beside.to_string_lossy(), 5)].into_iter(), 10);
    tally.add([&place("f", "src/absent.rs", 5)].into_iter(), 10);
    assert_eq!(tally.costs(What::Time), Err(Problem::NothingSeen));
}

#[test]
fn a_member_of_a_workspace_is_known_from_the_folder_above() {
    let project = Project::new("member");
    let member = project.0.join("caisse");
    std::fs::create_dir_all(member.join("src")).unwrap();
    std::fs::write(member.join("src/main.rs"), CODE).unwrap();
    let mut tally = Tally::new(&member);
    // Its compiler ran in the folder of the workspace.
    tally.add([&place("trier", "caisse/src/main.rs", 14)].into_iter(), 1);
    let costs = tally.costs(What::Time).unwrap();
    assert_eq!(costs.functions[0].file, Path::new("src/main.rs"));
    assert_eq!(costs.functions[0].name, "trier");
}

#[test]
fn a_name_is_short() {
    assert_eq!(short("caisse::panier::remises::<u64>"), "panier::remises");
    assert_eq!(short("main"), "main");
    assert_eq!(short("a::b"), "a::b");
    assert_eq!(short("<T as U>::f"), "<T as U>::f");
}

#[test]
fn a_recording_leaves_nothing_and_what_was_left_goes_after_a_day() {
    let project = Project::new("scratch");
    let within = project.0.join("recordings");
    let old = within.join("vieux");
    std::fs::create_dir_all(&old).unwrap();
    let recent = within.join("recent");
    std::fs::create_dir_all(&recent).unwrap();
    let past = SystemTime::now() - LEFT_FOR - Duration::from_secs(60);
    let set = std::fs::File::open(&old).and_then(|folder| folder.set_modified(past));
    let scratch = Scratch::new(&within).unwrap();
    let mine = scratch.file("x");
    std::fs::write(&mine, "x").unwrap();
    // Windows does not open a folder this way.
    assert_eq!(old.exists(), set.is_err());
    assert!(recent.exists());
    drop(scratch);
    assert!(!mine.parent().unwrap().exists());
}
