//! The past of the notes of a project, read in the commits of a real
//! repository.

use std::path::{Path, PathBuf};
use std::process::Command;
use vyron_git::Repo;
use vyron_understand::memory::{self, Entry, Kind, Memory, Reply, Settled};
use vyron_understand::past::{self, What};

struct Shop(PathBuf);

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Shop {
    fn new() -> Shop {
        let name = format!(
            "vyron-past-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        );
        let root = std::env::temp_dir().join(name.replace(['(', ')'], ""));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".vyron")).unwrap();
        let shop = Shop(root);
        shop.git("Nora Petit", &["init", "-q", "-b", "main"]);
        shop
    }

    fn git(&self, who: &str, args: &[&str]) {
        let done = Command::new("git")
            .current_dir(&self.0)
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "user.email=nora@example.com",
            ])
            .args(["-c", &format!("user.name={who}")])
            .args(args)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{args:?}: {said}");
    }

    fn commit(&self, who: &str, subject: &str, entries: &[Entry]) {
        let memory = Memory {
            entries: entries.to_vec(),
            ..Memory::default()
        };
        self.text(who, subject, &memory.text().unwrap());
    }

    fn text(&self, who: &str, subject: &str, text: &str) {
        std::fs::write(memory::path(&self.0), text).unwrap();
        self.git(who, &["add", "-A"]);
        self.git(who, &["commit", "-q", "-m", subject]);
    }

    fn past(&self) -> Vec<String> {
        let repo = Repo::discover(&self.0).unwrap();
        let past = past::read(&repo, Path::new(&self.0)).unwrap();
        assert!(!past.more);
        let word = |what: &What| match what {
            What::Written => "written".to_owned(),
            What::Changed(was) => format!("was {}", was.title),
            What::Answered(reply) => format!("answered {}", reply.text),
            What::Settled => "settled".to_owned(),
            What::Reopened => "reopened".to_owned(),
            What::TakenOut => "taken out".to_owned(),
        };
        let steps = past.steps.iter();
        steps
            .map(|s| {
                format!(
                    "{}: {} {} ({})",
                    s.who,
                    s.entry.title,
                    word(&s.what),
                    s.subject
                )
            })
            .collect()
    }
}

fn entry(id: u64, title: &str) -> Entry {
    Entry {
        id,
        kind: Kind::Decision,
        title: title.into(),
        ..Entry::default()
    }
}

#[test]
fn each_commit_says_what_became_of_a_decision() {
    let shop = Shop::new();
    assert_eq!(shop.past(), [""; 0], "nothing is in a commit");
    let mut cents = entry(1, "Prices in cents");
    cents.author = "Nora".into();
    shop.commit("Nora Petit", "One", std::slice::from_ref(&cents));
    // A line that moved, and a file that cannot be read, say nothing.
    cents.pin = Some(memory::Pin {
        file: "a.py".into(),
        line: 3,
        code: "x".into(),
        rest: Default::default(),
    });
    shop.commit("Nora Petit", "Pinned", std::slice::from_ref(&cents));
    cents.pin.as_mut().unwrap().line = 9;
    shop.commit("Nora Petit", "Moved", std::slice::from_ref(&cents));
    shop.text("Nora Petit", "Broken", "<<<<<<< HEAD\n");
    cents.title = "Prices in euros".into();
    cents.replies.push(Reply {
        id: 7,
        text: "Why?".into(),
        author: "Ada".into(),
        ..Reply::default()
    });
    shop.commit("Ada Lovelace", "Mended", std::slice::from_ref(&cents));
    cents.settled = Some(Settled {
        by: "Ada".into(),
        ..Settled::default()
    });
    shop.commit("Ada Lovelace", "Over", std::slice::from_ref(&cents));
    cents.settled = None;
    shop.commit("Nora Petit", "Not over", std::slice::from_ref(&cents));
    shop.commit("Nora Petit", "Clean", &[]);
    let past = shop.past();
    assert_eq!(
        past,
        [
            "Nora Petit: Prices in euros taken out (Clean)",
            "Nora Petit: Prices in euros reopened (Not over)",
            "Ada: Prices in euros settled (Over)",
            "Ada: Prices in euros answered Why? (Mended)",
            "Ada Lovelace: Prices in euros was Prices in cents (Mended)",
            "Nora Petit: Prices in cents was Prices in cents (Pinned)",
            "Nora: Prices in cents written (One)",
        ]
    );
}

/// What two people wrote apart is told once, by the commit of each.
#[test]
fn a_merge_says_only_what_it_made() {
    let shop = Shop::new();
    let first = entry(1, "One");
    shop.commit("Nora Petit", "One", std::slice::from_ref(&first));
    shop.git("Ada", &["switch", "-q", "-c", "ada"]);
    let hers = entry(2, "Hers");
    shop.commit("Ada", "Hers", &[first.clone(), hers.clone()]);
    shop.git("Nora Petit", &["switch", "-q", "main"]);
    let mine = entry(3, "Mine");
    shop.commit("Nora Petit", "Mine", &[first.clone(), mine.clone()]);
    shop.git(
        "Nora Petit",
        &["merge", "-q", "-s", "ours", "--no-commit", "ada"],
    );
    let mut kept = mine;
    kept.title = "Mine, agreed".into();
    shop.commit("Nora Petit", "Together", &[first, hers, kept]);
    let mut past = shop.past();
    past.sort();
    assert_eq!(
        past,
        [
            "Ada: Hers written (Hers)",
            "Nora Petit: Mine written (Mine)",
            "Nora Petit: Mine, agreed was Mine (Together)",
            "Nora Petit: One written (One)",
        ]
    );
}
