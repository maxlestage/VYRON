//! An extension that talks to a service: the address read before it is
//! installed, the key given once, and what leaves.

use crate::common::*;
use egui::{Event, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use vyron_core::CommandId;
use vyron_extensions::Reach;
use vyron_extensions::service::{Answer, Ready, Trouble};
use vyron_settings::{MemoryVault, Paths};
use vyron_ui::{Options, Workbench};

/// The network of the tests: what was asked of it, with which key.
#[derive(Default)]
struct Made(Mutex<Vec<(String, Option<String>)>>);

impl Reach for Made {
    fn call(&self, ready: &Ready, _: Duration) -> Result<Answer, Trouble> {
        let key = ready.key.as_ref().map(|(_, key)| key.clone());
        let asked = format!("{} {}", ready.method, ready.address);
        self.0.lock().unwrap().push((asked, key));
        Ok(Answer {
            status: "200".into(),
            kind: "text/plain".into(),
            body: "12 bottles".into(),
        })
    }
}

impl Made {
    fn asked(&self) -> Vec<(String, Option<String>)> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

/// The folder of an extension that asks how much is left, at this address.
fn stock(name: &str, version: &str, address: &str) -> PathBuf {
    let folder = temp(name);
    let manifest = format!(
        r#"id = "nora.stock"
name = "Stock"
version = "{version}"
api = "1.6"
main = "main.ry"
permissions = ["editor.read", "notify", "service", "on.save"]

[service]
address = "{address}"
key = "Authorization: Bearer {{key}}"

[[commands]]
id = "left"
title = "What is left"
on = ["save"]
"#
    );
    std::fs::write(folder.join("extension.toml"), manifest).unwrap();
    let program = "fn run(cx) = match cx.get(\"milk\")\n  \
        Ok(answer) -> {notify: answer.body}\n  \
        Err(why) -> {notify: why}\nend\n";
    std::fs::write(folder.join("main.ry"), program).unwrap();
    folder
}

struct Bench {
    made: Arc<Made>,
    vault: Arc<MemoryVault>,
    config: PathBuf,
}

impl Bench {
    fn new(name: &str, vault: MemoryVault) -> Bench {
        Bench {
            made: Arc::default(),
            vault: Arc::new(vault),
            config: temp(name),
        }
    }

    fn open(&self, folders: &[&Path]) -> Harness<'static, Workbench> {
        let options = Options {
            paths: Some(Paths::under(&self.config, &self.config)),
            vault: Some(self.vault.clone()),
            reach: Some(self.made.clone()),
            ..Options::default()
        };
        let folders = folders.iter().map(|f| Some(f.to_path_buf())).collect();
        let mut h = harness(options, folders);
        h.state_mut().run(CommandId::ShowExtensions);
        settle(&mut h);
        h
    }

    fn keys(&self) -> Vec<(String, String)> {
        let keys = self.vault.keys.lock().unwrap();
        keys.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }
}

/// Chooses a folder, and waits for what it holds to be offered.
fn offer(h: &mut Harness<'static, Workbench>) {
    h.state_mut().run(CommandId::InstallExtension);
    settle(h);
    let error = h.state().message().map(|m| m.text.clone());
    let error = error.filter(|text| text.contains("cannot be installed"));
    assert_eq!(error, None);
}

fn allow(h: &mut Harness<'static, Workbench>) {
    h.get_by_label("Allow and install").click();
    settle(h);
}

fn give(h: &mut Harness<'static, Workbench>, key: &str) {
    // Its field has the keyboard from the start.
    h.get_by_role_and_label(Role::PasswordInput, "The key of “Stock”");
    h.event(Event::Paste(key.into()));
    h.run();
    h.get_by_label("Keep the key").click();
    settle(h);
}

/// Runs its command, and gives what it said.
fn left(h: &mut Harness<'static, Workbench>) -> String {
    palette_run(h, "what is left");
    settle(h);
    h.state().message().unwrap().text.clone()
}

const FIRST: &str = "https://stock.example.com/v1";

#[test]
fn an_extension_talks_to_the_address_agreed_to_with_the_key_given() {
    let bench = Bench::new("service", MemoryVault::default());
    let one = stock("service-1", "1.0.0", FIRST);
    let same = stock("service-2", "1.0.1", FIRST);
    let other = stock("service-3", "1.1.0", "https://nora.example.org");
    let mut h = bench.open(&[&one, &same, &other]);

    // The address is read before, and nothing says it has no network.
    offer(&mut h);
    h.get_by_label("Install “Stock”?");
    h.get_by_label("https://stock.example.com/v1/");
    h.get_by_label_contains("What it reads and what it keeps may go there");
    assert!(h.query_by_label_contains("with no network").is_none());
    allow(&mut h);

    // Its key is asked for at once, and goes to the keychain alone.
    h.get_by_label_contains("Paste the key that stock.example.com gave you");
    give(&mut h, "shop-key-1234");
    let kept = bench.keys();
    assert_eq!(kept.len(), 1);
    assert!(
        kept[0]
            .0
            .ends_with("nora.stock https://stock.example.com/v1/"),
        "{}",
        kept[0].0
    );
    assert_eq!(kept[0].1, "shop-key-1234");
    assert!(!holds(&bench.config, "shop-key-1234"));

    let text = left(&mut h);
    assert!(text.contains("12 bottles"), "{text}");
    let asked = |address: &str, key: Option<&str>| {
        vec![(
            format!("GET {address}"),
            key.map(|key| format!("Bearer {key}")),
        )]
    };
    assert_eq!(
        bench.made.asked(),
        asked("https://stock.example.com/v1/milk", Some("shop-key-1234"))
    );
    // What left is in its card.
    h.get_by_label_contains("Log · 1 line").click();
    h.run();
    h.get_by_label_contains("GET https://stock.example.com/v1/milk → 200");

    // By itself, nothing leaves.
    let file = temp("service-files").join("list.txt");
    std::fs::write(&file, "milk").unwrap();
    h.state_mut().open_path(file);
    settle(&mut h);
    h.event(Event::Paste("more ".into()));
    h.run();
    h.state_mut().run(CommandId::Save);
    let told = |wb: &Workbench| {
        wb.message()
            .is_some_and(|m| m.text.contains("nothing leaves"))
    };
    wait_for_extension(&mut h, told);
    settle(&mut h);
    assert!(bench.made.asked().is_empty());

    // An update that talks to the same address asks for nothing.
    offer(&mut h);
    assert!(h.query_by_label("Allow and install").is_none());
    assert!(h.query_by_label("Keep the key").is_none());
    assert_eq!(
        h.state().message().unwrap().text,
        "“Stock” updated from 1.0.0 to 1.0.1."
    );

    // One that talks to another is agreed to again; the key stays with the
    // address it was given for, and goes with it.
    offer(&mut h);
    h.get_by_label("https://nora.example.org/");
    allow(&mut h);
    h.get_by_label_contains("Paste the key that nora.example.org gave you");
    h.get_by_label("Cancel").click();
    settle(&mut h);
    assert!(bench.keys().is_empty());
    // Nothing leaves without it, and the person is told where to give it.
    let text = left(&mut h);
    assert!(text.contains("the key of its service is missing"), "{text}");
    assert!(bench.made.asked().is_empty());

    // Given from its card, then gone with the extension.
    h.get_by_label("Key of its service…").click();
    settle(&mut h);
    give(&mut h, "other-key-5678");
    left(&mut h);
    let given = Some("other-key-5678");
    assert_eq!(
        bench.made.asked(),
        asked("https://nora.example.org/milk", given)
    );
    assert_eq!(bench.keys().len(), 1);
    h.get_by_label("Uninstall").click();
    settle(&mut h);
    assert!(bench.keys().is_empty());
}

/// Whether a file under this folder holds this text.
fn holds(folder: &Path, text: &str) -> bool {
    std::fs::read_dir(folder).unwrap().flatten().any(|entry| {
        let path = entry.path();
        match path.is_dir() {
            true => holds(&path, text),
            false => {
                let bytes = std::fs::read(&path).unwrap_or_default();
                String::from_utf8_lossy(&bytes).contains(text)
            }
        }
    })
}

#[test]
fn without_a_keychain_the_key_serves_until_the_end() {
    let missing = MemoryVault {
        missing: true,
        ..MemoryVault::default()
    };
    let bench = Bench::new("service-none", missing);
    let one = stock("service-none-1", "1.0.0", FIRST);
    let mut h = bench.open(&[&one]);
    offer(&mut h);
    allow(&mut h);
    h.get_by_label_contains("There is no keychain on this system");
    give(&mut h, "shop-key-1234");
    left(&mut h);
    let asked = "GET https://stock.example.com/v1/milk".to_owned();
    let key = Some("Bearer shop-key-1234".to_owned());
    assert_eq!(bench.made.asked(), [(asked, key)]);
    assert!(!holds(&bench.config, "shop-key-1234"));

    // Forgotten from its card.
    h.get_by_label("Key of its service…").click();
    settle(&mut h);
    h.get_by_label("Forget it").click();
    settle(&mut h);
    let text = left(&mut h);
    assert!(text.contains("the key of its service is missing"), "{text}");
    assert!(bench.made.asked().is_empty());
}
