use super::*;
use crate::file::{Act, FORMAT, read};
use std::path::PathBuf;
use vyron_core::i18n::Locale;

struct Folder(PathBuf);

impl Folder {
    fn with(name: &str, files: &[&str]) -> Folder {
        let all = std::env::temp_dir().join(format!("vyron-ready-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&all);
        let root = all.join("shop");
        std::fs::create_dir_all(&root).unwrap();
        for file in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        Folder(root)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

const MINE: &str = "# Mine\nformat = 1\n\n[[workflow]]\nid = \"deploy\"\ntarget = \"production\"\n\n\
                    [[workflow.step]]\nid = \"a\"\nrun = \"echo a\" # last";

fn one<'a>(all: &'a [Ready], name: &str) -> &'a Ready {
    all.iter().find(|one| one.name == name).unwrap()
}

#[test]
fn each_of_them_is_a_workflow_with_a_target_in_every_language() {
    let folder = Folder::with("each", &[]);
    for locale in Locale::ALL {
        let t = locale.strings();
        let first = format!("format = {FORMAT}\n");
        for one in ready(&folder.0, &[], t) {
            let text = one.after(&first);
            let all = read(&text, &[]).unwrap_or_else(|why| panic!("{}: {why:?}", one.name));
            let its = all.iter().find(|w| w.id == one.id).unwrap();
            assert_eq!(its.target.as_ref().unwrap().name, "production");
            assert!(its.name.contains(one.name));
            assert!(its.start.is_empty(), "never by itself");
        }
    }
}

#[test]
fn what_the_person_wrote_stays_and_no_name_is_taken_twice() {
    let folder = Folder::with("stays", &["fly.toml"]);
    let t = Locale::En.strings();
    let has = read(MINE, &[]).unwrap();
    let all = ready(&folder.0, &has, t);
    // The one of the project comes first.
    assert_eq!(all[0].name, "Fly.io");
    assert_eq!(all[0].sign.as_deref(), Some(Path::new("fly.toml")));
    assert!(all[1..].iter().all(|one| one.sign.is_none()));
    assert_eq!(all[0].id, "deploy-2");
    let text = all[0].after(MINE);
    assert!(
        text.starts_with(&format!("{MINE}\n\n[[workflow]]\n")),
        "{text}"
    );
    let after = read(&text, &[]).unwrap();
    assert_eq!(after[0], has[0]);
    assert_eq!(after[1].target.as_ref().unwrap().name, "production-2");
    // With the ends of line of the file.
    let text = all[0].after(&MINE.replace('\n', "\r\n"));
    assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
    assert_eq!(read(&text, &[]).unwrap().len(), 2);
}

#[test]
fn the_key_is_only_a_line_to_uncomment() {
    let folder = Folder::with("key", &[]);
    let all = ready(&folder.0, &[], Locale::En.strings());
    let text = one(&all, "Fly.io").after("format = 1\n");
    assert!(read(&text, &[]).unwrap()[0].steps[0].keys.is_empty());
    let text = text.replace("# keys = ", "keys = ");
    assert_eq!(
        read(&text, &[]).unwrap()[0].steps[0].keys,
        ["FLY_API_TOKEN"]
    );
}

#[test]
fn one_that_can_go_back_is_told_the_commit_on_each_system() {
    let folder = Folder::with("back", &["hostrix.toml"]);
    let all = ready(&folder.0, &[], Locale::En.strings());
    let all = read(&all[0].after("format = 1\n"), &[]).unwrap();
    let [there, back] = &all[..] else {
        panic!("two workflows: {all:?}");
    };
    assert_eq!(there.target.as_ref().unwrap().back.as_ref(), Some(&back.id));
    assert!(back.goes_back);
    for workflow in &all {
        for system in System::ALL {
            let its = |step: &&crate::Step| step.on.contains(&system);
            let its: Vec<_> = workflow.steps.iter().filter(its).collect();
            let [step] = &its[..] else {
                panic!("one step for {system:?}");
            };
            let Act::Command(command) = &step.act else {
                panic!("a command");
            };
            let commit = match system {
                System::Windows => "%VYRON_COMMIT%",
                _ => "$VYRON_COMMIT",
            };
            assert_eq!(
                *command,
                format!("hostrix deploy shop --commit {commit} --wait")
            );
        }
    }
}

#[test]
fn a_program_of_the_project_is_the_one_that_runs() {
    let files = ["wrangler.jsonc", "node_modules/.bin/wrangler"];
    let folder = Folder::with("own", &files);
    let all = ready(&folder.0, &[], Locale::En.strings());
    assert!(all[0].own && all[0].there);
    // `--no`: npm never brings another one without the person.
    assert!(all[0].text.contains("\"npx --no -- wrangler deploy\""));
}

#[test]
fn a_folder_with_an_odd_name_is_not_put_in_a_command() {
    for odd in ["my shop", "a;b", "$(id)", "-rf", "été"] {
        assert_eq!(app(&Path::new("/srv").join(odd)), "app", "{odd}");
    }
    assert_eq!(app(Path::new("/srv/Shop-2")), "shop-2");
}
