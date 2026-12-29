//! The server answers in HTTPS with the certificate of its owner, and stops
//! when it is asked to.

mod up;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};
use up::{Up, folder};
use vyron_server::kept;
use vyron_server::settings::{FILE, Settings};
use vyron_server::store::Store;

fn hello(at: SocketAddr, config: &Arc<ClientConfig>) -> std::io::Result<String> {
    let name = ServerName::try_from("shop.example.com").unwrap();
    let talk = ClientConnection::new(Arc::clone(config), name).unwrap();
    let stream = TcpStream::connect(at)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut stream = StreamOwned::new(talk, stream);
    stream.write_all(
        b"GET /v1/hello HTTP/1.1\r\nHost: shop.example.com\r\nConnection: close\r\n\r\n",
    )?;
    let mut text = String::new();
    let _ = stream.read_to_string(&mut text);
    Ok(text)
}

#[test]
fn it_answers_in_https_with_the_certificate_of_its_owner() {
    let folder = folder();
    Store::create(&kept(&folder), "The shop").unwrap();
    let made = rcgen::generate_simple_self_signed(["shop.example.com".to_owned()]).unwrap();
    std::fs::write(folder.join("certificate.pem"), made.cert.pem()).unwrap();
    std::fs::write(folder.join("key.pem"), made.signing_key.serialize_pem()).unwrap();
    let text = "listen = \"127.0.0.1:0\"\ncertificate = \"certificate.pem\"\nkey = \"key.pem\"\n";
    std::fs::write(folder.join(FILE), text).unwrap();
    let up = Up::with(folder.clone(), Settings::read(&folder).unwrap());

    let with = |roots: RootCertStore| {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap();
        Arc::new(config.with_root_certificates(roots).with_no_client_auth())
    };
    let mut roots = RootCertStore::empty();
    roots.add(made.cert.der().clone()).unwrap();
    let (trusts, trusts_nobody) = (with(roots), with(RootCertStore::empty()));

    // Someone who comes and says nothing keeps nobody waiting.
    let silent: Vec<TcpStream> = (0..20)
        .map(|_| TcpStream::connect(up.at).unwrap())
        .collect();
    let start = Instant::now();
    let said = hello(up.at, &trusts).unwrap();
    assert!(said.starts_with("HTTP/1.1 200"), "{said}");
    assert!(said.contains("\"name\":\"The shop\""), "{said}");
    assert!(said.to_lowercase().contains("cache-control: no-store"));
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    drop(silent);

    assert!(hello(up.at, &trusts_nobody).is_err());
    // In clear, nothing is answered.
    let mut clear = TcpStream::connect(up.at).unwrap();
    clear
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let _ = clear.write_all(b"GET /v1/hello HTTP/1.1\r\nHost: x\r\n\r\n");
    let mut text = Vec::new();
    let _ = clear.read_to_end(&mut text);
    assert!(!String::from_utf8_lossy(&text).contains("shop"));
}

#[test]
fn a_certificate_that_is_not_one_is_said() {
    let folder = folder();
    let settings = Settings {
        certificate: Some("certificate.pem".into()),
        key: Some("key.pem".into()),
        ..Settings::default()
    };
    let missing = settings.certificate(&folder).unwrap_err();
    assert!(missing.contains("certificate.pem"), "{missing}");
    std::fs::write(folder.join("certificate.pem"), "not one").unwrap();
    std::fs::write(folder.join("key.pem"), "not one").unwrap();
    assert!(settings.certificate(&folder).is_err());
    std::fs::remove_dir_all(&folder).unwrap();
}
