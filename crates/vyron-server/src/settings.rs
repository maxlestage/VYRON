//! `server.toml`, beside what the server keeps.

use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde::Deserialize;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The name of the file.
pub const FILE: &str = "server.toml";

/// What is written in the folder of a new server.
pub const FIRST: &str = "\
# The settings of this VYRON server. It reads them when it starts.

# Where it answers. 127.0.0.1 is this computer alone. For a team, put a server
# that has a certificate in front (Caddy, nginx), or give one below and answer
# on 0.0.0.0.
listen = \"127.0.0.1:7447\"

# Your certificate and its key, in PEM. Without them, it answers in clear, and
# only this computer may ask.
# certificate = \"certificate.pem\"
# key = \"key.pem\"

# true when another server is in front, on this computer: it says who asks.
behind_a_server = false

# How much room the files that people share may take, in gigabytes. 0: none is
# taken. When it is full, nothing goes by itself: someone takes files away.
gigabytes_of_files = 20

# The servers of notices this one may write to when something waits for
# someone, by their name: [\"ntfy.example.com\"]. Each person gives their own
# address there, in the console. Empty: no notice goes anywhere.
notices = []
";

/// The settings.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    /// Where it answers.
    pub listen: SocketAddr,
    /// The certificate it shows, in PEM.
    pub certificate: Option<PathBuf>,
    /// Its key.
    pub key: Option<PathBuf>,
    /// Another server is in front, that says who asks.
    pub behind_a_server: bool,
    /// The most the files that people share take, in gigabytes.
    pub gigabytes_of_files: u64,
    /// The servers of notices it may write to.
    pub notices: Vec<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            listen: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 7447),
            certificate: None,
            key: None,
            behind_a_server: false,
            gigabytes_of_files: 20,
            notices: Vec::new(),
        }
    }
}

impl Settings {
    /// Reads those of a folder; those of a new server when there are none.
    pub fn read(folder: &Path) -> Result<Settings, String> {
        let path = folder.join(FILE);
        let settings: Settings = match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        settings.checked()
    }

    /// Refuses what would send the sessions of people in clear.
    fn checked(self) -> Result<Settings, String> {
        if self.certificate.is_some() != self.key.is_some() {
            return Err(format!(
                "{FILE}: certificate and key go together, one is missing"
            ));
        }
        if self.certificate.is_none() && !self.listen.ip().is_loopback() {
            return Err(format!(
                "{FILE}: {} would answer other computers in clear, and anyone on the way could \
                 take a session. Give a certificate and a key, or answer on 127.0.0.1 behind a \
                 server that has one",
                self.listen
            ));
        }
        if self.behind_a_server && !self.listen.ip().is_loopback() {
            return Err(format!(
                "{FILE}: behind_a_server is for a server on this computer: answer on 127.0.0.1"
            ));
        }
        Ok(self)
    }

    /// Its certificate, read from the folder.
    pub fn certificate(&self, folder: &Path) -> Result<Option<Arc<ServerConfig>>, String> {
        let (Some(certificate), Some(key)) = (&self.certificate, &self.key) else {
            return Ok(None);
        };
        let (certificate, key) = (folder.join(certificate), folder.join(key));
        let said = |path: &Path, e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let chain = CertificateDer::pem_file_iter(&certificate)
            .and_then(Iterator::collect::<Result<Vec<_>, _>>)
            .map_err(|e| said(&certificate, &e))?;
        if chain.is_empty() {
            return Err(said(&certificate, &"no certificate in it"));
        }
        let secret = PrivateKeyDer::from_pem_file(&key).map_err(|e| said(&key, &e))?;
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_single_cert(chain, secret)
            .map_err(|e| said(&certificate, &e))?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Some(Arc::new(config)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Settings, String> {
        let settings: Settings = toml::from_str(text).map_err(|e| e.to_string())?;
        settings.checked()
    }

    #[test]
    fn the_first_settings_answer_this_computer_alone() {
        let first = read(FIRST).unwrap();
        assert_eq!(first, Settings::default());
        assert!(first.listen.ip().is_loopback());
    }

    #[test]
    fn it_never_answers_others_in_clear() {
        for open in ["0.0.0.0:7447", "192.168.1.4:80", "[::]:7447"] {
            let said = read(&format!("listen = \"{open}\"")).unwrap_err();
            assert!(said.contains("in clear"), "{said}");
            let both = "certificate = \"c.pem\"\nkey = \"k.pem\"";
            assert!(read(&format!("listen = \"{open}\"\n{both}")).is_ok());
            let front = format!("listen = \"{open}\"\n{both}\nbehind_a_server = true");
            assert!(read(&front).is_err(), "who asks could be written by anyone");
        }
        assert!(read("listen = \"[::1]:7447\"").is_ok());
        assert!(read("certificate = \"c.pem\"").is_err());
        // A word written wrong is not left out without a word.
        assert!(read("listenn = \"0.0.0.0:7447\"").is_err());
    }
}
