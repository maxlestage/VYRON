//! Encrypted connections to database servers: what an address asks for
//! (`sslmode`, `sslrootcert`), the TLS settings that check the certificate
//! of the server or only encrypt, and how safe the connection obtained is.

use rustls::ClientConfig;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What an address asks of the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Never encrypted (`sslmode=disable`).
    Disable,
    /// Encrypted when the server can, the certificate checked when it can
    /// be: what is done when the address says nothing.
    #[default]
    Prefer,
    /// Encrypted or nothing (`sslmode=require`).
    Require,
    /// Encrypted and the certificate checked, or nothing
    /// (`sslmode=verify-full`).
    Verify,
}

/// How safe the connection to a server is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Security {
    /// Nothing is encrypted: the password and the rows travel in clear.
    Plain,
    /// Encrypted, but the certificate of the server could not be checked:
    /// someone in between could pose as the server.
    Encrypted,
    /// Encrypted, and the server is the one its certificate says.
    Verified,
}

/// What an address says about encryption.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    /// What it asks.
    pub mode: Mode,
    /// The certificate authority to trust (`sslrootcert`), a PEM file.
    pub root: Option<PathBuf>,
    /// The address asked nothing and the server is another computer: its
    /// certificate is checked, and an error says how to do without.
    pub by_default: bool,
}

/// Said when the certificate of another computer could not be checked and
/// the address asked nothing.
pub const UNCHECKED_HINT: &str = "the certificate of this server, on another computer, could not be checked: add sslrootcert=<authority.pem> to the address to check it with your authority, or sslmode=require to connect encrypted without checking it";

fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (bytes[i], bytes.get(i + 1), bytes.get(i + 2)) {
            (b'%', Some(&a), Some(&b)) if hex(a).is_some() && hex(b).is_some() => {
                let value = hex(a).unwrap_or(0) * 16 + hex(b).unwrap_or(0);
                out.push(u8::try_from(value).unwrap_or(b'?'));
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Takes what is about encryption out of an address: `sslmode` (or
/// `ssl-mode`, as MySQL writes it) and `sslrootcert` (or `ssl-ca`). The
/// rest of the address is given back for the driver.
pub fn options(url: &str) -> (String, Options) {
    let mut options = Options::default();
    // Another computer: someone on the way could pose as the server, so
    // its certificate is checked unless the address says otherwise.
    if !local(url) {
        options.mode = Mode::Verify;
        options.by_default = true;
    }
    let Some((base, query)) = url.split_once('?') else {
        return (url.to_owned(), options);
    };
    let mut asked = false;
    let mut kept = Vec::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name: String = key
            .to_ascii_lowercase()
            .chars()
            .filter(|c| *c != '-' && *c != '_')
            .collect();
        match name.as_str() {
            "sslmode" => {
                asked = true;
                options.by_default = false;
                options.mode = match value.to_ascii_lowercase().replace('_', "-").as_str() {
                    "disable" | "disabled" => Mode::Disable,
                    "require" | "required" => Mode::Require,
                    "verify-ca" | "verify-full" | "verify-identity" => Mode::Verify,
                    _ => Mode::Prefer,
                };
            }
            "sslrootcert" | "sslca" => {
                let path = decoded(value);
                if !path.is_empty() {
                    options.root = Some(PathBuf::from(path));
                    options.by_default = false;
                }
            }
            _ => kept.push(pair),
        }
    }
    // An authority is given to check with it.
    if options.root.is_some() && (!asked || options.mode == Mode::Require) {
        options.mode = Mode::Verify;
    }
    let rest = if kept.is_empty() {
        base.to_owned()
    } else {
        format!("{base}?{}", kept.join("&"))
    };
    (rest, options)
}

/// The host of an address, empty when it has none (a socket).
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    let place = authority.rsplit_once('@').map_or(authority, |(_, p)| p);
    if let Some(inside) = place.strip_prefix('[') {
        return inside.split(']').next().unwrap_or("").to_owned();
    }
    place.split(':').next().unwrap_or("").to_owned()
}

/// Whether an address is this machine: nothing travels on a network.
pub fn local(url: &str) -> bool {
    let host = host(url).to_ascii_lowercase();
    host.is_empty()
        || host == "localhost"
        || host == "::1"
        || host.starts_with("127.")
        || host.starts_with("%2f")
        || host.ends_with(".localhost")
}

fn provider() -> Arc<CryptoProvider> {
    CryptoProvider::get_default()
        .cloned()
        .unwrap_or_else(|| Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
}

/// Makes sure the TLS library knows which cryptography to use, whatever
/// the drivers ask it.
pub fn prepare() {
    if CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    }
}

/// TLS that checks the certificate of the server: against the authority
/// of `root` (a PEM file) when given, else against those the system
/// trusts.
pub fn verified(root: Option<&Path>) -> Result<ClientConfig, String> {
    let builder = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?;
    match root {
        Some(path) => {
            use rustls::pki_types::pem::PemObject;
            let mut store = rustls::RootCertStore::empty();
            let certs = CertificateDer::pem_file_iter(path)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            for cert in certs {
                let cert = cert.map_err(|e| format!("{}: {e}", path.display()))?;
                store
                    .add(cert)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
            if store.is_empty() {
                return Err(format!("{}: no certificate in this file", path.display()));
            }
            Ok(builder.with_root_certificates(store).with_no_client_auth())
        }
        None => {
            use rustls_platform_verifier::BuilderVerifierExt;
            Ok(builder
                .with_platform_verifier()
                .map_err(|e| e.to_string())?
                .with_no_client_auth())
        }
    }
}

/// Accepts any certificate: the connection is encrypted, the server is
/// not proven. Signatures are still checked, so that the key shown is
/// the one used.
#[derive(Debug)]
struct Unchecked(Arc<CryptoProvider>);

impl ServerCertVerifier for Unchecked {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// TLS that encrypts without checking who the server is: for the
/// self-signed certificates of development servers, when the address
/// does not ask for more.
pub fn unverified() -> Result<ClientConfig, String> {
    let provider = provider();
    Ok(ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Unchecked(provider)))
        .with_no_client_auth())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_an_address_asks() {
        // Another computer: its certificate is checked, unless asked.
        let (url, o) = options("postgres://nora:pw@db.example.com/shop");
        assert_eq!(url, "postgres://nora:pw@db.example.com/shop");
        assert_eq!(o.mode, Mode::Verify);
        assert!(o.by_default);
        let (_, o) = options("postgres://nora:pw@db.example.com/shop?sslmode=prefer");
        assert_eq!((o.mode, o.by_default), (Mode::Prefer, false));
        // This machine: encrypted when the server can, as before.
        let (_, o) = options("postgres://nora:pw@localhost/shop");
        assert_eq!(o, Options::default());
        assert_eq!(o.mode, Mode::Prefer);
        let (_, o) = options("mysql://root@127.0.0.1:3306/shop?connect_timeout=3");
        assert_eq!(o.mode, Mode::Prefer);
        let (url, o) =
            options("postgres://nora@db.example.com/shop?sslmode=require&connect_timeout=3");
        assert_eq!(url, "postgres://nora@db.example.com/shop?connect_timeout=3");
        assert_eq!(o.mode, Mode::Require);
        // As MySQL writes it.
        let (url, o) = options("mysql://nora@db.example.com/shop?ssl-mode=VERIFY_IDENTITY");
        assert_eq!(url, "mysql://nora@db.example.com/shop");
        assert_eq!(o.mode, Mode::Verify);
        let (_, o) = options("mysql://nora@db.example.com/shop?ssl-mode=DISABLED");
        assert_eq!(o.mode, Mode::Disable);
        // An authority given is there to be checked with.
        let (url, o) = options("postgres://nora@db.example.com/shop?sslrootcert=%2Fetc%2Fca.pem");
        assert_eq!(url, "postgres://nora@db.example.com/shop");
        assert_eq!(o.mode, Mode::Verify);
        assert_eq!(o.root, Some(PathBuf::from("/etc/ca.pem")));
        let (_, o) = options("mysql://nora@h/shop?ssl-ca=ca.pem&sslmode=disable");
        assert_eq!(o.mode, Mode::Disable);
    }

    #[test]
    fn knows_which_addresses_stay_on_the_machine() {
        assert_eq!(
            host("postgres://nora:p%40ss@db.example.com:5432/shop"),
            "db.example.com"
        );
        assert_eq!(host("mysql://root@[::1]:3306/shop"), "::1");
        assert_eq!(host("postgres:///shop?host=/var/run/postgresql"), "");
        for url in [
            "postgres://nora@localhost/shop",
            "mysql://root:pw@127.0.0.1:3306/shop",
            "mysql://root@[::1]/shop",
            "postgres:///shop",
            "postgres://nora@%2Fvar%2Frun%2Fpostgresql/shop",
        ] {
            assert!(local(url), "{url}");
        }
        for url in [
            "postgres://nora@db.example.com/shop",
            "mysql://root@10.0.0.5/shop",
            "postgres://nora@localhost.example.com/shop",
        ] {
            assert!(!local(url), "{url}");
        }
    }

    #[test]
    fn builds_both_kinds_of_tls() {
        prepare();
        assert!(unverified().is_ok());
        assert!(verified(None).is_ok());
        let missing = verified(Some(Path::new("/nowhere/ca.pem")));
        assert!(missing.unwrap_err().contains("/nowhere/ca.pem"));
    }
}
