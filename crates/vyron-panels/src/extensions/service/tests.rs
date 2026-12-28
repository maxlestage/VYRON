use super::*;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use vyron_settings::{Keys, MemoryVault};

/// An extension whose service is at this address.
fn stock(address: &str, key: &str) -> Manifest {
    let text = format!(
        r#"
id = "nora.stock"
name = "Stock"
version = "1.0.0"
api = "1.6"
main = "main.ry"
permissions = ["service"]
[service]
address = "{address}"
{key}
[[commands]]
id = "go"
title = "Go"
"#
    );
    Manifest::parse(&text).expect("a manifest")
}

const KEY: &str = r#"key = "X-Api-Key: {key}""#;

fn drawer(vault: MemoryVault) -> Drawer {
    // A file that is not there: nothing is read from it, nor written.
    let file = std::env::temp_dir().join("vyron-extension-keys-none.toml");
    Keys::open(&file, Arc::new(vault)).drawer("extension")
}

/// Waits for the keychain: what it leads to, if it is something to say.
fn wait(services: &mut Services) -> Option<News> {
    let start = Instant::now();
    loop {
        let news = services.poll();
        let busy = services.asking.as_ref().is_some_and(Asking::is_busy);
        if news.is_some() || !busy {
            return news;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "no answer");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn give(services: &mut Services, m: &Manifest, drawer: &Drawer, key: &str) -> Option<News> {
    let repaint = Arc::new(OnceLock::new());
    services.ask(m, "en", drawer.clone(), &repaint);
    assert_eq!(wait(services), None);
    let asking = services.asking.as_mut().expect("the window");
    asking.typed = format!("  {key}\n");
    assert!(!asking.does(Click::Keep, &repaint));
    wait(services)
}

fn key_of(services: &Services, m: &Manifest, drawer: &Drawer) -> Option<String> {
    services.caller(m, || drawer.clone())?.talk().key
}

#[test]
fn a_key_goes_only_to_the_address_it_was_given_for() {
    let (mut services, drawer) = (Services::default(), drawer(MemoryVault::default()));
    let one = stock("https://a.example.com/v1/", KEY);
    let news = give(&mut services, &one, &drawer, "shop-key");
    assert_eq!(news, Some(News::Kept("Stock".into())));
    assert!(services.asking.is_none());
    assert_eq!(
        key_of(&services, &one, &drawer).as_deref(),
        Some("shop-key")
    );
    for other in ["https://a.example.com/v2/", "https://b.example.com/v1/"] {
        assert_eq!(key_of(&services, &stock(other, KEY), &drawer), None);
    }
}

#[test]
fn a_service_without_a_key_asks_for_none() {
    let mut services = Services::default();
    let open = stock("https://a.example.com/", "");
    let repaint = Arc::new(OnceLock::new());
    services.ask(&open, "en", drawer(MemoryVault::default()), &repaint);
    assert!(services.asking.is_none());
    let caller = services.caller(&open, || drawer(MemoryVault::default()));
    assert_eq!(caller.expect("a service").talk().key, None);
}

/// Told apart, and never written anywhere: it serves until VYRON closes.
#[test]
fn a_keychain_that_does_not_keep_is_told() {
    let missing = MemoryVault {
        missing: true,
        ..MemoryVault::default()
    };
    let locked = MemoryVault {
        locked: true,
        ..MemoryVault::default()
    };
    let one = stock("https://a.example.com/v1/", KEY);
    let repaint = Arc::new(OnceLock::new());
    for (vault, chain) in [(missing, Chain::Missing), (locked, Chain::Locked)] {
        let (mut services, drawer) = (Services::default(), drawer(vault));
        services.ask(&one, "en", drawer.clone(), &repaint);
        wait(&mut services);
        assert_eq!(services.asking.as_ref().expect("asked").chain, chain);
        let news = give(&mut services, &one, &drawer, "shop-key");
        assert_eq!(news, Some(News::ForNow));
        assert_eq!(
            key_of(&services, &one, &drawer).as_deref(),
            Some("shop-key")
        );
        services.forget(&one, drawer.clone(), &repaint);
        assert_eq!(key_of(&services, &one, &drawer), None);
    }
}
