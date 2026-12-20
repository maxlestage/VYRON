//! Makes a new key pair for the updates of VYRON.
//!
//! `cargo run -p vyron-update --example update_key -- PATH` writes the
//! private key (PKCS#8, base64) to PATH, readable by its owner only, and
//! prints the public key, to add to `TRUSTED_KEYS`. The private key goes
//! in the secret `VYRON_UPDATE_KEY` of the repository, then PATH is
//! deleted: it must never be committed.

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: update_key PATH");
        std::process::exit(2);
    };
    let (private, public) = match vyron_update::new_key() {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&path)
        .and_then(|mut f| std::io::Write::write_all(&mut f, private.as_bytes()));
    if let Err(e) = written {
        eprintln!("{path}: {e}");
        std::process::exit(1);
    }
    println!("{public}");
}
