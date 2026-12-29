//! Where a workflow puts the project, and what is kept of it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use vyron_core::i18n::Locale;
use vyron_filesystem::Exclude;
use vyron_workflow::{
    Deliveries, Ended, Fault, Keys, Said, Source, Target, There, With, Workflow, read, run,
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let root = std::env::temp_dir().join(format!("vyron-dlv-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Folder(root)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    vyron_core::process::no_window(&mut command);
    let out = command
        .args([
            "-c",
            "user.name=Nora Petit",
            "-c",
            "user.email=nora@example.com",
        ])
        .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn there(name: &str) -> Target {
    Target {
        name: name.into(),
        address: None,
        back: None,
    }
}

fn of_commit(commit: &str) -> Source {
    Source {
        commit: Some(commit.into()),
        ..Source::default()
    }
}

const SHOP: &str = "\
format = 1
[[workflow]]
id = \"online\"
target = \"production\"
address = \"https://shop.example.com/\"
back = \"before\"
[[workflow.step]]
id = \"send\"
run = \"echo to $VYRON_TARGET\"
[[workflow]]
id = \"before\"
[[workflow.step]]
id = \"undo\"
run = \"echo back\"
";

fn wrong(text: &str) -> Vec<(usize, String)> {
    let said = |fault: &Fault| (fault.line, fault.what.said(Locale::En.strings()));
    read(text, &[]).unwrap_err().iter().map(said).collect()
}

#[test]
fn a_workflow_says_where_it_puts_the_project_and_how_to_go_back() {
    let all = read(SHOP, &[]).unwrap();
    let target = all[0].target.clone().unwrap();
    assert_eq!(target.name, "production");
    assert_eq!(target.address.unwrap(), "https://shop.example.com/");
    assert_eq!(target.back.unwrap(), "before");
    assert!(!all[0].goes_back && all[1].goes_back && all[1].target.is_none());
}

#[test]
fn what_would_mislead_about_a_target_is_refused_with_its_line() {
    let of = |old: &str, new: &str| wrong(&SHOP.replace(old, new));
    let alone = of(
        "target = \"production\"\n",
        "target = \"production\"\nstart = [\"save\"]\n",
    );
    assert_eq!(alone.len(), 1);
    assert!(alone[0].0 == 5 && alone[0].1.starts_with("“start” has no place beside"));
    // Without a target, neither of the two others means anything.
    let none = of("target = \"production\"\n", "");
    assert_eq!(
        none.iter().map(|(line, _)| *line).collect::<Vec<_>>(),
        [4, 5]
    );
    for bad in ["", "  ", "a\\nb", &"x".repeat(61)] {
        assert_eq!(of("\"production\"", &format!("\"{bad}\""))[0].0, 4, "{bad}");
    }
    // It opens in a browser: only a page, and no password in sight.
    for bad in [
        "shop.example.com",
        "file:///etc/passwd",
        "https://",
        "https://nora:key@a.b/",
        "https://a b",
    ] {
        assert_eq!(of("https://shop.example.com/", bad)[0].0, 5, "{bad}");
    }
    let nobody = of("back = \"before\"", "back = \"nobody\"");
    assert!(
        nobody[0].0 == 6 && nobody[0].1.contains("“nobody”"),
        "{nobody:?}"
    );
    assert_eq!(of("back = \"before\"", "back = \"online\"")[0].0, 6);
    let starts = of(
        "id = \"before\"\n",
        "id = \"before\"\nstart = [\"commit\"]\n",
    );
    assert_eq!(starts[0].0, 6);
    // One that is wrong itself is told for that, not for its name.
    let broken = of("id = \"undo\"\nrun = \"echo back\"\n", "id = \"undo\"\n");
    assert!(broken.len() == 1 && broken[0].0 == 13, "{broken:?}");
}

#[test]
fn what_goes_is_the_commit_its_tag_and_what_is_in_no_commit() {
    let folder = Folder::new("source");
    let root = folder.0.canonicalize().unwrap();
    assert_eq!(Source::of(&root), Source::default(), "without Git");
    git(&root, &["init", "-q"]);
    std::fs::write(root.join("a.txt"), "1").unwrap();
    assert_eq!(Source::of(&root), Source::default(), "without a commit");
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "First\n\nMore of it"]);
    let head = git(&root, &["rev-parse", "HEAD"]);
    let source = Source::of(&root);
    assert_eq!(source.commit.as_ref(), Some(&head));
    assert_eq!(source.short(), head.get(..8));
    assert_eq!(
        (&*source.subject, source.version, source.apart),
        ("First", None, 0)
    );
    git(&root, &["tag", "-a", "v1.0.0", "-m", "v1.0.0"]);
    std::fs::write(root.join("a.txt"), "2").unwrap();
    std::fs::write(root.join("b.txt"), "new").unwrap();
    let source = Source::of(&root);
    assert_eq!(
        (source.version.as_deref(), source.apart),
        (Some("v1.0.0"), 2)
    );
    let told = source.told(&there("production"));
    let told: Vec<(&str, &str)> = told.iter().map(|(a, b)| (&**a, &**b)).collect();
    assert_eq!(
        told,
        [
            ("VYRON_TARGET", "production"),
            ("VYRON_COMMIT", &*head),
            ("VYRON_VERSION", "v1.0.0")
        ]
    );
}

#[test]
fn a_command_is_told_where_it_goes_and_what() {
    let folder = Folder::new("told");
    let show = match cfg!(windows) {
        true => "echo [%VYRON_TARGET%] [%VYRON_COMMIT%]",
        false => "echo \"[$VYRON_TARGET] [$VYRON_COMMIT]\"",
    };
    let text = SHOP.replace("\"echo to $VYRON_TARGET\"", &format!("'{show}'"));
    let all: Vec<Workflow> = read(&text, &[]).unwrap();
    let told = of_commit("abc").told(all[0].target.as_ref().unwrap());
    let with = With {
        root: &folder.0,
        exclude: &Exclude::new(&[".git"]),
        may: &|| true,
        keys: &Keys::default(),
        answers: None,
        passed: None,
        shelf: None,
        wall: None,
        room: None,
        checks: None,
        told: &told,
    };
    let mut said = String::new();
    let over = run(&all[0], &with, &AtomicBool::new(false), &mut |what| {
        if let Said::Line(_, line) = what {
            said.push_str(&line);
        }
    });
    assert!(over.passed(), "{over:?}");
    assert_eq!(said.trim(), "[production] [abc]");
}

#[test]
fn what_is_in_place_is_the_last_one_that_went_to_its_end() {
    let folder = Folder::new("place");
    let all = Deliveries::new(folder.0.join("runs"));
    assert!(all.all().unwrap().is_empty());
    let (shop, trial) = (there("production"), there("essai / à part"));
    let goes = |target: &Target, commit: &str, how: Ended| {
        let open = all.start(target, &of_commit(commit), false).unwrap();
        open.over(how).unwrap();
    };
    goes(&shop, "one", Ended::Done);
    goes(&trial, "two", Ended::Done);
    goes(&shop, "three", Ended::Done);
    goes(&shop, "four", Ended::Failed);
    let kept = all.all().unwrap();
    let commit = |one: Option<&vyron_workflow::Delivery>| one?.source.commit.clone();
    let shops = There::of(&kept, "production");
    assert_eq!(commit(shops.done).as_deref(), Some("three"));
    assert_eq!(commit(shops.doubt).as_deref(), Some("four"));
    let trials = There::of(&kept, "essai / à part");
    assert_eq!(commit(trials.done).as_deref(), Some("two"));
    assert_eq!(trials.doubt, None);
    assert_eq!(There::of(&kept, "elsewhere"), There::default());
}

#[test]
fn one_that_was_cut_never_looks_done_and_one_that_goes_on_keeps_the_way() {
    let folder = Folder::new("cut");
    let all = Deliveries::new(folder.0.join("runs"));
    let shop = there("production");
    let open = all.start(&shop, &of_commit("one"), false).unwrap();
    assert_eq!(all.all().unwrap()[0].ended, Ended::Goes);
    // Another window cannot go there meanwhile; elsewhere it can.
    let taken = all.start(&shop, &of_commit("two"), false).unwrap_err();
    assert_eq!(taken.kind(), std::io::ErrorKind::WouldBlock);
    let other = all
        .start(&there("staging"), &of_commit("two"), true)
        .unwrap();
    // Forgetting leaves those that go on.
    all.erase().unwrap();
    assert_eq!(all.all().unwrap().len(), 2);
    other.over(Ended::Stopped).unwrap();
    // The end of VYRON lets go of it, and writes nothing.
    drop(open);
    let kept = all.all().unwrap();
    assert_eq!((kept[0].ended, kept[0].back), (Ended::Stopped, true));
    assert_eq!((kept[1].ended, kept[1].took), (Ended::Cut, None));
    // A later one to the same place does not make it look as going on.
    let _open = all.start(&shop, &of_commit("three"), false).unwrap();
    let states: Vec<Ended> = all.all().unwrap().iter().map(|one| one.ended).collect();
    assert_eq!(states, [Ended::Goes, Ended::Stopped, Ended::Cut]);
}

#[test]
fn a_file_of_a_newer_vyron_or_damaged_is_said_and_left_as_it_is() {
    let folder = Folder::new("newer");
    let runs = folder.0.join("runs");
    std::fs::create_dir_all(&runs).unwrap();
    let file = runs.join("deliveries.json");
    let all = Deliveries::new(runs);
    for text in [
        "{\"version\": 2, \"places\": []}",
        "{\"version\": 1, \"deliv",
    ] {
        std::fs::write(&file, text).unwrap();
        assert!(all.all().is_err(), "{text}");
        assert!(all.start(&there("a"), &Source::default(), false).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }
}

#[test]
fn only_the_last_ones_are_kept() {
    let folder = Folder::new("many");
    let runs = folder.0.join("runs");
    std::fs::create_dir_all(&runs).unwrap();
    let one = |n: usize| {
        serde_json::json!({ "id": n.to_string(), "target": "a", "source": {}, "at": n,
            "over": { "at": n + 5, "how": "done" } })
    };
    let kept =
        serde_json::json!({ "version": 1, "deliveries": (0..500).map(one).collect::<Vec<_>>() });
    std::fs::write(runs.join("deliveries.json"), kept.to_string()).unwrap();
    let all = Deliveries::new(runs);
    all.start(&there("a"), &of_commit("last"), false)
        .unwrap()
        .over(Ended::Done)
        .unwrap();
    let kept = all.all().unwrap();
    assert_eq!((kept.len(), kept[0].source.short()), (500, Some("last")));
    assert_eq!(kept.last().unwrap().id, "1");
}
