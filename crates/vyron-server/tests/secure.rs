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

/// A real server of notices, in HTTPS, that is told once that an agent waits,
/// and nothing of what it does. On Linux, where a test can have a certificate
/// trusted by one program alone.
#[cfg(target_os = "linux")]
#[test]
fn a_notice_goes_to_the_address_of_the_person() {
    use std::io::{BufRead, BufReader};
    use vyron_collaboration::wire::*;
    let folder = folder();
    Store::create(&kept(&folder), "The shop").unwrap();
    let made = rcgen::generate_simple_self_signed(["localhost".to_owned()]).unwrap();
    std::fs::write(folder.join("trusted.pem"), made.cert.pem()).unwrap();
    let key = made.signing_key.serialize_der().try_into().unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![made.cert.der().clone()], key)
        .unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let there = format!("localhost:{}", listener.local_addr().unwrap().port());
    let (told, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let talk = rustls::ServerConnection::new(Arc::new(config.clone())).unwrap();
            let mut stream = BufReader::new(StreamOwned::new(talk, stream));
            let (mut head, mut line) = (String::new(), String::new());
            while stream.read_line(&mut line).is_ok_and(|n| n > 2) {
                head += &line;
                line.clear();
            }
            let length = head.to_lowercase();
            let length = length.split("content-length: ").nth(1).unwrap_or("0");
            let length = length.split_whitespace().next().unwrap().parse().unwrap();
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.get_mut().write_all(answer);
            let _ = stream.get_mut().flush();
            told.send((head, String::from_utf8(body).unwrap())).unwrap();
        }
    });
    let settings = format!("listen = \"127.0.0.1:0\"\nnotices = [\"{there}\"]\n");
    std::fs::write(folder.join(FILE), settings).unwrap();
    let mut program = std::process::Command::new(env!("CARGO_BIN_EXE_vyron-server"));
    program.arg("serve").arg(&folder);
    program.env("SSL_CERT_FILE", folder.join("trusted.pem"));
    for proxy in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        program.env_remove(proxy);
    }
    let mut program = program
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = BufReader::new(program.stderr.take().unwrap());
    let mut line = String::new();
    while !line.contains("answering at") {
        line.clear();
        assert!(said.read_line(&mut line).unwrap() > 0, "it does not start");
    }
    let at = line.rsplit("http://").next().unwrap();
    let at: String = at
        .chars()
        .take_while(|c| c.is_ascii_digit() || ".:".contains(*c))
        .collect();
    let up = Up::elsewhere(folder, at.parse().unwrap());

    let nora = up.admin("Nora");
    let mut phone = up::Browser::new(&up);
    phone.enters(&nora);
    let page = phone.get("/console/notices");
    page.shows(&["Be told on your phone", &there]);
    let mark = page.mark();
    let to = |address: &str| [("mark", mark.clone()), ("address", address.to_owned())];
    let mut set = |address: &str| {
        let form = to(address);
        let form = form.each_ref().map(|(name, value)| (*name, value.as_str()));
        phone.ask("POST", "/console/notices", &form).status
    };
    for bad in [
        "https://evil.example/x",
        "http://localhost/x",
        "javascript:x",
    ] {
        assert_eq!(set(bad), 422, "{bad}");
    }
    assert_eq!(set(&format!("https://{there}/nora-7fK2")), 303);
    let mut desk = nora.listens();
    let work = Work {
        id: "w-1".into(),
        kind: WorkKind::Agent,
        title: "Secret plans".into(),
        project: "shop".into(),
        state: WorkState::Asks,
        said: String::new(),
        since: 1,
        stops: false,
        steps: Vec::new(),
        changes: Vec::new(),
        asks: Some(Asked {
            number: 1,
            to: AsksTo::Run,
            what: "make secret".into(),
            yes: true,
        }),
    };
    for _ in 0..3 {
        let works = vec![work.clone()];
        desk.say(&Say::Works { works });
    }
    let (head, body) = heard.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(head.starts_with("POST /nora-7fK2 HTTP/1.1"), "{head}");
    assert_eq!(body, "VYRON · shop : something waits for you.");
    assert!(
        heard.recv_timeout(Duration::from_millis(500)).is_err(),
        "once"
    );
    program.kill().unwrap();
    let _ = program.wait();
    drop(up);
}
