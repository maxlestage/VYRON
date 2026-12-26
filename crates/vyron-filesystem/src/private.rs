//! The files whose content is only for the person: keys, passwords.

use std::path::Path;
use vyron_core::paths::real;

/// Whether a file of the project is private: what it holds is not for the
/// model unless the person says so (`.env`, keys, certificates, the files
/// of credentials of npm, pip, the HTTP client, `secrets.yml`,
/// `credentials.json`…). The examples of a `.env`
/// (`.env.example`, `.env.sample`, `.env.template`) are not.
pub fn is_private(path: &str) -> bool {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if name == ".env" || name.starts_with(".env.") {
        return ![".env.example", ".env.sample", ".env.template", ".env.dist"].contains(&name);
    }
    const NAMES: [&str; 6] = [
        ".npmrc",
        ".pypirc",
        ".netrc",
        "credentials",
        ".htpasswd",
        ".git-credentials",
    ];
    const ENDS: [&str; 8] = [
        ".pem",
        ".key",
        ".p12",
        ".pfx",
        ".jks",
        ".keystore",
        ".private.env.json",
        ".tfvars",
    ];
    // A file of data named after its secrets; code (`secrets.rs`) is not.
    const DATA: [&str; 10] = [
        "yml",
        "yaml",
        "toml",
        "json",
        "ini",
        "cfg",
        "conf",
        "txt",
        "properties",
        "xml",
    ];
    let bare = name.trim_start_matches('.');
    let stem = bare.split('.').next().unwrap_or(bare);
    let data = bare
        .rsplit_once('.')
        .is_none_or(|(_, end)| DATA.contains(&end));
    if data && ["secret", "secrets", "credential", "credentials"].contains(&stem) {
        return true;
    }
    NAMES.contains(&name)
        || ENDS.iter().any(|e| name.ends_with(e))
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_ecdsa")
}

/// Whether what VYRON writes in a file stays out of the local history, by its
/// name or by the one of what it leads to: the private files, and those of
/// variables that the agent may read (`prod.env`, `.envrc`), as another tool
/// may put a secret in them.
pub(crate) fn stays_out(path: &Path) -> bool {
    let named = |path: &Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let lower = name.to_ascii_lowercase();
        is_private(&name) || lower.ends_with(".env") || lower == ".envrc"
    };
    named(path) || named(&real(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_holds_a_secret_stays_out_of_the_history() {
        for name in [
            ".env",
            ".env.local",
            "prod.env",
            ".envrc",
            "id_rsa",
            "a.pem",
        ] {
            assert!(stays_out(&Path::new("shop").join(name)), "{name}");
        }
        for name in [".env.example", "env.rs", "environment.md", "secrets.rs"] {
            assert!(!stays_out(&Path::new("shop").join(name)), "{name}");
        }
        // It is the file that counts, and not the folder.
        assert!(!stays_out(Path::new("shop.env/a.txt")));
    }
}
