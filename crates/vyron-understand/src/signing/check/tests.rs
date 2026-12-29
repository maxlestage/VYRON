use super::super::tests::{made, ran as runs};
use super::super::{Aside, sign};
use super::*;
use std::path::PathBuf;

const SUMS: &[u8] = b"0123  shop.zip\n";

fn lines(text: &str) -> Vec<String> {
    let line = |line: &str| line.trim().to_owned();
    text.trim().lines().map(line).collect()
}

fn who(name: &str) -> Option<String> {
    Some(name.to_owned())
}

#[test]
fn what_gpg_says_is_read() {
    let good = "[GNUPG:] NEWSIG
        [GNUPG:] GOODSIG 0123456789ABCDEF Nora Petit <nora@example.com>
        gpg: Good signature from \"Nora Petit <nora@example.com>\" [unknown]
        [GNUPG:] VALIDSIG AAAABBBB 2026-12-29 1798500000 0 4 0 22 10 00 AAAABBBB";
    let nora = who("Nora Petit <nora@example.com>");
    let key = || "AAAABBBB".to_owned();
    let read = |more: &str| read_gpg(&lines(&format!("{good}\n{more}")));
    let stranger = Seen::Stranger {
        who: nora.clone(),
        key: key(),
    };
    assert_eq!(
        read("[GNUPG:] TRUST_UNDEFINED 0 pgp"),
        Some(stranger.clone())
    );
    let known = Seen::Known {
        who: nora.clone().unwrap(),
        key: key(),
    };
    assert_eq!(read("[GNUPG:] TRUST_FULLY 0 pgp"), Some(known.clone()));
    assert_eq!(read("[GNUPG:] TRUST_ULTIMATE 0 pgp"), Some(known));
    let refused = Seen::Refused {
        who: nora,
        key: key(),
    };
    assert_eq!(read("[GNUPG:] TRUST_NEVER 0 pgp"), Some(refused));
    // A second one, whose key is not here, takes nothing away; one that is
    // broken does.
    assert_eq!(
        read("[GNUPG:] ERRSIG 99 22 10 00 1 9 CCCC"),
        Some(stranger.clone())
    );
    assert_eq!(read("[GNUPG:] BADSIG 99 Nobody"), Some(Seen::Broken));
}

#[test]
fn a_key_that_is_old_or_not_here_is_not_a_good_one() {
    let old = "[GNUPG:] EXPKEYSIG 01 Nora\n[GNUPG:] VALIDSIG AABB 1 2 3";
    let refused = Seen::Refused {
        who: who("Nora"),
        key: "AABB".into(),
    };
    assert_eq!(read_gpg(&lines(old)), Some(refused));
    let absent = "[GNUPG:] ERRSIG 99 22 10 00 1 9 CCCC\n[GNUPG:] NO_PUBKEY 99";
    assert_eq!(read_gpg(&lines(absent)), Some(Seen::NoKey("99".into())));
    // Words anyone can write in a name or in a comment prove nothing.
    let said = "gpg: GOODSIG 01 Nora\n[GNUPG:] NODATA 4";
    assert_eq!(read_gpg(&lines(said)), None);
}

#[test]
fn the_kind_of_a_signature_is_read_in_it() {
    let aside = Aside::new("sign").unwrap();
    let kind = |content: &[u8]| {
        let path = aside.folder().join("one.sig");
        std::fs::write(&path, content).unwrap();
        kind_of(&path)
    };
    assert_eq!(kind(b"-----BEGIN SSH SIGNATURE-----\n"), Some(Kind::Ssh));
    assert_eq!(
        kind(b"-----BEGIN PGP SIGNATURE-----\n"),
        Some(Kind::OpenPgp)
    );
    assert_eq!(kind(b"\x89\x01\x33"), Some(Kind::OpenPgp));
    for other in [&b"untrusted comment: minisign"[..], b"MEUCIQ", b""] {
        assert_eq!(kind(other), None);
    }
    assert_eq!(kind_of(&aside.folder().join("nothing")), None);
}

/// The list signed by a key of SSH made for the test; none where there is no
/// OpenSSH of this age.
fn signed() -> Option<(Aside, PathBuf, PathBuf)> {
    let aside = Aside::new("sign").unwrap();
    let key = made(aside.folder(), "")?;
    let stop = AtomicBool::new(false);
    let good = sign(&key, ("SHA256SUMS", SUMS), aside.folder(), &|| true, &stop).unwrap();
    let (file, signature) = (
        aside.folder().join("SHA256SUMS"),
        aside.folder().join("SHA256SUMS.sig"),
    );
    std::fs::write(&file, SUMS).unwrap();
    std::fs::write(&signature, good).unwrap();
    Some((aside, file, signature))
}

#[test]
fn a_signature_of_ssh_says_of_whom_a_file_is() {
    let Some((aside, file, signature)) = signed() else {
        return;
    };
    let checks = |signers: &Signers| {
        let stop = AtomicBool::new(false);
        of_whom((&file, &signature, Kind::Ssh), signers, &stop).unwrap()
    };
    // Nobody was accepted: the key is told, and nothing of whose it is.
    let mut signers = Signers::default();
    let Seen::Stranger { who: None, key } = checks(&signers) else {
        panic!()
    };
    assert!(key.starts_with("SHA256:"), "{key}");
    let public = std::fs::read_to_string(aside.folder().join("nora.pub")).unwrap();
    let allowed = aside.folder().join("signers");
    std::fs::write(&allowed, format!("nora@example.com {public}")).unwrap();
    signers.allowed = Some(allowed);
    let nora = || "nora@example.com".to_owned();
    let known = Seen::Known {
        who: nora(),
        key: key.clone(),
    };
    assert_eq!(checks(&signers), known);
    // Taken back.
    signers.revoked = Some(aside.folder().join("nora.pub"));
    let refused = Seen::Refused {
        who: Some(nora()),
        key,
    };
    assert_eq!(checks(&signers), refused);
    std::fs::write(&file, b"4567  shop.zip\n").unwrap();
    assert_eq!(checks(&signers), Seen::Broken);
}

#[test]
fn what_is_signed_for_something_else_is_not_said_to_be_broken() {
    let Some((aside, file, _)) = signed() else {
        return;
    };
    let args = ["-q", "-Y", "sign", "-n", "git", "-f", "nora", "SHA256SUMS"];
    std::fs::remove_file(aside.folder().join("SHA256SUMS.sig")).unwrap();
    assert!(runs("ssh-keygen", &args, aside.folder()));
    let stop = AtomicBool::new(false);
    let signature = aside.folder().join("SHA256SUMS.sig");
    let seen = of_whom((&file, &signature, Kind::Ssh), &Signers::default(), &stop);
    assert!(matches!(seen, Err(Unsigned::Failed(_))), "{seen:?}");
}
