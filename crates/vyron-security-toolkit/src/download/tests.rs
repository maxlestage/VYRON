use super::*;
use crate::stage::{Folder, Stage};
use crate::{Tab, ToolkitState, window};
use vyron_panel::fake::Fake;

const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn looked(said: Vec<Said>) -> Looked {
    Looked {
        name: "shop.zip".into(),
        sums: hashes::sums(b"abc"),
        said,
    }
}

fn list(says: Says) -> Said {
    Said::List("SHA256SUMS".into(), says)
}

fn known(of: &str) -> Said {
    let seen = Seen::Known {
        who: "nora@example.com".into(),
        key: "SHA256:abcd".into(),
    };
    Said::Signed(of.into(), Ok(seen))
}

/// The tab of the checksums, once this file was chosen.
fn chosen(folder: &Folder) -> Stage<ToolkitState> {
    let host = Fake {
        picked: Some(folder.0.join("shop.zip")),
        ..Default::default()
    };
    let mut state = ToolkitState {
        tab: Tab::Hashes,
        ..Default::default()
    };
    state.show("");
    let mut stage = Stage::with(host, state, |ui, view, host, t, colors| {
        view.poll(host);
        window(view, host, &ui.ctx().clone(), t, colors)
    });
    stage.click("Choose a file…");
    stage.wait(|p| !p.view.busy());
    stage
}

#[test]
fn a_file_is_of_someone_only_when_all_that_is_beside_it_agrees() {
    let who = |said: &[Said]| proved("shop.zip", said).map(str::to_owned);
    let nora = Some("nora@example.com".to_owned());
    assert_eq!(who(&[known("shop.zip")]), nora);
    assert_eq!(who(&[list(Says::Same), known("SHA256SUMS")]), nora);
    // A list signed that says nothing of this file proves nothing of it.
    assert_eq!(who(&[known("SHA256SUMS")]), None);
    assert_eq!(who(&[list(Says::Same)]), None);
    let other = Said::List("SHA512SUMS".into(), Says::Other);
    assert_eq!(who(&[known("shop.zip"), other]), None);
    let broken = Said::Signed("SHA256SUMS".into(), Ok(Seen::Broken));
    assert_eq!(who(&[known("shop.zip"), broken]), None);
}

#[test]
fn a_file_is_compared_with_the_list_beside_it() {
    let list = format!("{ABC}  shop.zip\n");
    let folder = Folder::with(&[("shop.zip", "abc"), ("SHA256SUMS", &list)]);
    chosen(&folder).assert_shows(&[
        ABC,
        "SHA256SUMS gives the same print: the file arrived whole.",
        "The list is not signed",
    ]);
    std::fs::write(folder.0.join("shop.zip"), "abd").unwrap();
    let stage = chosen(&folder);
    stage.assert_shows(&["it is not the same file, do not open it."]);
    // Its signatures were not looked at: nothing is said of them.
    stage.assert_hides(&["arrived whole", "is not signed"]);
}

#[test]
fn a_signature_that_cannot_be_read_is_told() {
    // Of no known kind: left out. Of a known one, and cut: said.
    let folder = Folder::with(&[("shop.zip", "abc"), ("shop.zip.sig", "MEUCIQ")]);
    chosen(&folder).assert_shows(&["Nothing beside this file says whose it is."]);
    let cut = "-----BEGIN SSH SIGNATURE-----\nU1NI\n-----END SSH SIGNATURE-----\n";
    std::fs::write(folder.0.join("shop.zip.sig"), cut).unwrap();
    let stage = chosen(&folder);
    // Without this program, or with it.
    stage.assert_shows(&["The signature of shop.zip "]);
    stage.assert_hides(&["is signed by"]);
}

#[test]
fn what_a_signature_is_worth_is_said_in_words() {
    let shown = |said: Vec<Said>| {
        let state = looked(said);
        Stage::with(Fake::default(), state, |ui, view, _, t, colors| {
            draw(ui, view, t, colors);
            false
        })
    };
    let signed = |seen| vec![list(Says::Same), Said::Signed("SHA256SUMS".into(), seen)];
    let key = || "SHA256:abcd".to_owned();
    let nora = || Some("Nora Petit".to_owned());
    shown(vec![list(Says::Same), known("SHA256SUMS")])
        .assert_shows(&["This file is the one of nora@example.com."]);
    let stage = shown(signed(Ok(Seen::Stranger {
        who: nora(),
        key: key(),
    })));
    stage.assert_shows(&[
        "you have not accepted this key yet: SHA256:abcd",
        "anyone can write",
    ]);
    stage.assert_hides(&["This file is the one of"]);
    let refused = Seen::Refused {
        who: nora(),
        key: key(),
    };
    shown(signed(Ok(refused))).assert_shows(&["expired, was revoked or is refused"]);
    shown(signed(Ok(Seen::NoKey(key())))).assert_shows(&["a key that is not on this computer"]);
    shown(signed(Ok(Seen::Broken))).assert_shows(&["does not match its signature"]);
    let missing = Unsigned::Missing("gpg".into());
    shown(signed(Err(missing))).assert_shows(&["the program gpg is not on this computer"]);
    shown(vec![list(Says::Under("till.zip".into()))]).assert_shows(&["another name: till.zip."]);
}

/// What another file says of how this one was made.
fn provenance(commit: &str) -> String {
    let said = serde_json::json!({
        "_type": "https://in-toto.io/Statement/v1",
        "subject": [{"name": "shop.zip", "digest": {"sha256": ABC}}],
        "predicateType": "https://slsa.dev/provenance/v1",
        "predicate": {"buildDefinition": {
            "externalParameters": {"commands": [{"step": "build", "command": "make shop"}]},
            "internalParameters": {"system": "linux x86_64", "uncommittedFiles": 2},
            "resolvedDependencies": [{
                "uri": "git+https://example.com/nora/shop",
                "digest": {"gitCommit": commit},
            }],
        }},
    });
    format!("{said}\n")
}

/// Anyone can write where a file comes from: it is worth what the list that
/// holds it is, and nothing once it changed.
#[test]
fn how_a_file_was_made_is_worth_the_signature_that_holds_it() {
    let text = provenance("c0ffee");
    let print = hashes::sums(text.as_bytes()).sha256;
    let all = format!("{ABC}  shop.zip\n{print}  provenance.jsonl\n");
    let names = [
        ("shop.zip", "abc"),
        ("provenance.jsonl", &text),
        ("SHA256SUMS", &all),
    ];
    let folder = Folder::with(&names);
    let file = folder.0.join("shop.zip");
    let worth =
        |said: &[Said], own: Vec<Said>| match made(&file, &hashes::sums(b"abc"), said, |_| {
            own.clone()
        }) {
            Some(Said::Made(_, told, worth)) => {
                assert_eq!(told.commit.as_deref(), Some("c0ffee"));
                Some(worth)
            }
            _ => None,
        };
    let signed = [list(Says::Same), known("SHA256SUMS")];
    assert_eq!(worth(&signed, vec![]), Some(Worth::Signed));
    assert_eq!(
        worth(&[], vec![known("provenance.jsonl")]),
        Some(Worth::Signed)
    );
    assert_eq!(worth(&[list(Says::Same)], vec![]), Some(Worth::Nobody));
    // That of the file alone does not hold it.
    assert_eq!(worth(&[known("shop.zip")], vec![]), Some(Worth::Nobody));
    let broken = Said::Signed("SHA256SUMS".into(), Ok(Seen::Broken));
    let both = [known("SHA256SUMS"), broken];
    assert_eq!(worth(&both, vec![]), Some(Worth::Nobody));
    std::fs::write(
        folder.0.join("provenance.jsonl"),
        provenance("c0ffee") + "\n",
    )
    .unwrap();
    assert_eq!(worth(&signed, vec![]), Some(Worth::Changed));
}

#[test]
fn how_a_file_was_made_is_said_in_words() {
    let text = provenance("c0ffee");
    let folder = Folder::with(&[("shop.zip", "abc"), ("provenance.jsonl", &text)]);
    chosen(&folder).assert_shows(&[
        "Made at the commit c0ffee of https://example.com/nora/shop, by: make shop (linux x86_64)",
        "With 2 files that were not in it",
        "provenance.jsonl says so, but nothing proves who wrote it.",
    ]);
    let list = format!("{ABC}  shop.zip\n{}  provenance.jsonl\n", "0".repeat(64));
    std::fs::write(folder.0.join("SHA256SUMS"), list).unwrap();
    let stage = chosen(&folder);
    stage.assert_shows(&["provenance.jsonl is not the one the author gave"]);
    stage.assert_hides(&["c0ffee"]);
}
