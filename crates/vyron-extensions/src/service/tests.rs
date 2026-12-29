use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;

fn address(text: &str) -> Result<Address, String> {
    Address::try_from(text.to_owned())
}

/// The network of the tests: what it was asked, and what it answers.
struct Made {
    asked: Mutex<Vec<(Ready, Duration)>>,
    answer: Result<Answer, Trouble>,
}

impl Reach for Made {
    fn call(&self, ready: &Ready, within: Duration) -> Result<Answer, Trouble> {
        self.asked.lock().unwrap().push((ready.clone(), within));
        self.answer.clone()
    }
}

fn made(answer: Result<&str, Trouble>) -> Arc<Made> {
    Arc::new(Made {
        asked: Mutex::default(),
        answer: answer.map(|body| Answer {
            status: "200".into(),
            kind: "text/plain".into(),
            body: body.into(),
        }),
    })
}

fn line(made: &Arc<Made>, header: Option<&str>, key: Option<&str>) -> Line {
    let service = Service {
        address: address("https://api.example.com/v1").unwrap(),
        key: header.map(|header| Header::try_from(header.to_owned()).unwrap()),
    };
    let talk = Talk {
        reach: made.clone(),
        key: key.map(str::to_owned),
    };
    Line::new(service, Some(talk), "fr")
}

fn get(path: &str) -> Call {
    Call {
        path: path.into(),
        ..Call::default()
    }
}

#[test]
fn an_address_is_https_and_of_the_internet() {
    for (written, read) in [
        ("https://api.example.com", "https://api.example.com/"),
        ("https://api.example.com/v1", "https://api.example.com/v1/"),
        ("https://a.example:8443/x/", "https://a.example:8443/x/"),
    ] {
        assert_eq!(address(written).unwrap().to_string(), read);
    }
    assert_eq!(
        address("https://a.example").unwrap().server(),
        "a.example:443"
    );
    for wrong in [
        "",
        "http://api.example.com",
        "HTTPS://api.example.com",
        "https://",
        "https://localhost",
        "https://printer.local",
        "https://git.corp",
        "https://127.0.0.1",
        "https://192.168.1.1/admin",
        "https://0x7f.1",
        "https://[::1]",
        "https://api.example.com.",
        "https://nora@api.example.com",
        "https://nora:key@api.example.com",
        "https://api.example.com:0",
        "https://api.example.com:99999",
        "https://api.example.com/v1?to=x",
        "https://api.example.com/v1#x",
        "https://api.example.com/../x",
        "https://api.example.com/a b",
        "https://api_x.example.com",
        "https://Api.example.com",
        "https://api.exämple.com",
    ] {
        assert!(address(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn a_path_stays_under_its_address() {
    let api = address("https://api.example.com/v1").unwrap();
    for (path, whole) in [
        ("", "https://api.example.com/v1/"),
        ("notes", "https://api.example.com/v1/notes"),
        (
            "/notes?of=../nora",
            "https://api.example.com/v1/notes?of=../nora",
        ),
        ("a%20b", "https://api.example.com/v1/a%20b"),
    ] {
        assert_eq!(api.of(path).as_deref(), Ok(whole));
    }
    for out in [
        "..",
        "../admin",
        "a/../../admin",
        "%2e%2e/admin",
        "%2E./admin",
        "a%2f..%2f..%2fadmin",
        "..%5cadmin",
        "%252e%252e/admin",
        "..;/admin",
        "//elsewhere.example/x",
        "@elsewhere.example/ x",
        "a\r\nHost: elsewhere.example",
        "a#b",
        "é",
    ] {
        assert!(api.of(out).is_err(), "{out}");
    }
    // A name glued to that of the server would be another server.
    let bare = address("https://api.example.com").unwrap();
    assert_eq!(
        bare.of(".elsewhere.example").as_deref(),
        Ok("https://api.example.com/.elsewhere.example")
    );
    assert!(
        bare.of("\\elsewhere")
            .is_ok_and(|a| a.starts_with("https://api.example.com/"))
    );
}

#[test]
fn a_header_says_where_the_key_goes() {
    for (written, name, around) in [
        (
            "Authorization: Bearer {key}",
            "Authorization",
            ("Bearer ", ""),
        ),
        ("X-Api-Key: {key}", "X-Api-Key", ("", "")),
        (
            "Authorization: Key key={key}, v=1",
            "Authorization",
            ("Key key=", ", v=1"),
        ),
    ] {
        let header = Header::try_from(written.to_owned()).unwrap();
        assert_eq!(header.name, name);
        assert_eq!((header.around.0.as_str(), header.around.1.as_str()), around);
    }
    for wrong in [
        "",
        "{key}",
        "Authorization: Bearer",
        "Authorization: {key}{key}",
        "Host: {key}",
        "content-length: {key}",
        "X Y: {key}",
        "X: {key}\r\nHost: elsewhere.example",
    ] {
        assert!(Header::try_from(wrong.to_owned()).is_err(), "{wrong:?}");
    }
}

#[test]
fn the_key_is_put_by_vyron_and_never_comes_back() {
    let made = made(Ok("you sent shop-key-1234, thank you"));
    let mut line = line(
        &made,
        Some("Authorization: Bearer {key}"),
        Some("shop-key-1234"),
    );
    let (answer, said) = line.call(get("notes?q=milk"));
    assert_eq!(answer.unwrap().body, "you sent •••, thank you");
    // What was looked for is not in the log.
    assert_eq!(
        said.as_deref(),
        Some("GET https://api.example.com/v1/notes → 200")
    );
    let (sent, within) = made.asked.lock().unwrap()[0].clone();
    assert_eq!(
        sent.key,
        Some(("Authorization".into(), "Bearer shop-key-1234".into()))
    );
    assert_eq!(within, ANSWERS_IN);
    assert!(!format!("{sent:?} {:?}", line.talk).contains("1234"));
}

#[test]
fn nothing_leaves_without_what_it_needs() {
    let made = made(Ok("ok"));
    let bearer = Some("Authorization: Bearer {key}");
    let refused = |mut line: Line, call: Call| {
        let (answer, said) = line.call(call);
        assert_eq!(said, None);
        answer.unwrap_err()
    };
    assert_eq!(refused(line(&made, bearer, None), get("a")), NO_KEY[1]);
    assert_eq!(refused(line(&made, bearer, Some("")), get("a")), NO_KEY[1]);
    assert_eq!(
        refused(line(&made, bearer, Some("a\nb")), get("a")),
        BAD_KEY[1]
    );
    let mut alone = line(&made, None, None);
    alone.talk = None;
    assert_eq!(refused(alone, get("a")), ALONE[1]);
    let with = |change: fn(&mut Call)| {
        let mut call = get("a");
        change(&mut call);
        refused(line(&made, None, None), call)
    };
    assert!(with(|c| c.method = "CONNECT".into()).contains("GET, HEAD"));
    assert!(with(|c| c.body = Some("x".repeat(MOST_SENT + 1))).contains("bytes"));
    assert!(with(|c| c.kind = "a\r\nb".into()).contains("type"));
    assert!(with(|c| c.path = "../a".into()).contains("path"));
    assert!(made.asked.lock().unwrap().is_empty());
}

#[test]
fn a_command_has_so_many_requests_and_so_much_time() {
    let made = made(Ok("ok"));
    let mut line = line(&made, None, None);
    for _ in 0..MOST_CALLS {
        assert!(line.call(get("a")).0.is_ok());
    }
    assert!(line.call(get("a")).0.unwrap_err().contains("no more than"));

    line.calls = 0;
    line.waited = WAITS - Duration::from_secs(2);
    assert!(line.call(get("a")).0.is_ok());
    let last = made.asked.lock().unwrap().last().unwrap().1;
    assert!(last <= Duration::from_secs(2), "{last:?}");
    line.waited = WAITS;
    assert_eq!(line.call(get("a")).0.unwrap_err(), LATE[1]);
}

#[test]
fn what_went_wrong_is_said_in_the_language_of_the_person() {
    for (trouble, said) in [
        (Trouble::AtHome, AT_HOME[1]),
        (Trouble::Late, LATE[1]),
        (Trouble::TooBig, TOO_BIG[1]),
        (Trouble::Other("no luck".into()), "no luck"),
    ] {
        let made = made(Err(trouble));
        let (answer, log) = line(&made, None, None).call(get("a"));
        assert_eq!(answer.unwrap_err(), said);
        assert_eq!(
            log.unwrap(),
            format!("GET https://api.example.com/v1/a: {said}")
        );
    }
}

/// A server on this machine that answers `answer` once, and gives back what it
/// was sent.
fn serve(answer: Vec<u8>) -> (String, std::thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1/notes", listener.local_addr().unwrap());
    let work = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut seen = Vec::new();
        let mut some = [0u8; 1024];
        let whole = |seen: &[u8]| {
            let text = String::from_utf8_lossy(seen).to_ascii_lowercase();
            let bare = text.starts_with("get") || text.contains("\r\ncontent-length: 0\r\n");
            text.ends_with("milk") || (bare && text.ends_with("\r\n\r\n"))
        };
        while !whole(&seen) {
            let n = stream.read(&mut some).unwrap();
            assert_ne!(n, 0, "{}", String::from_utf8_lossy(&seen));
            seen.extend_from_slice(&some[..n]);
        }
        // What is too large is not read to its end.
        let _ = stream.write_all(&answer);
        String::from_utf8_lossy(&seen).into_owned()
    });
    (address, work)
}

fn here() -> ureq::Agent {
    let client = Client::new(Wait::Within(Duration::from_secs(20)));
    client.direct(true).no_redirects().agent()
}

fn ready(method: &'static str, address: String, body: Option<&str>) -> Ready {
    Ready {
        method,
        server: String::new(),
        address,
        key: Some(("X-Api-Key".into(), "shop-key-1234".into())),
        body: body.map(|body| (body.into(), "text/plain".into())),
    }
}

#[test]
fn a_request_goes_as_it_is_and_a_redirect_is_not_followed() {
    let (address, seen) = serve(
        b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Type: text/html\r\nContent-Length: 4\r\nConnection: close\r\n\r\naway"
            .to_vec(),
    );
    let answer = ask(&here(), &ready("POST", address, Some("milk"))).unwrap();
    assert_eq!(answer.status, "302");
    assert_eq!(
        (answer.kind.as_str(), answer.body.as_str()),
        ("text/html", "away")
    );
    let seen = seen.join().unwrap().to_ascii_lowercase();
    assert!(seen.starts_with("post /v1/notes "), "{seen}");
    assert!(seen.contains("x-api-key: shop-key-1234"), "{seen}");
    assert!(seen.contains("content-type: text/plain"), "{seen}");
}

#[test]
fn a_request_without_a_body_says_so() {
    let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
    for method in ["POST", "PUT", "PATCH"] {
        let (address, seen) = serve(answer.to_vec());
        let got = ask(&here(), &ready(method, address, None)).unwrap();
        assert_eq!(got.body, "ok");
        let seen = seen.join().unwrap().to_ascii_lowercase();
        assert!(seen.contains("\r\ncontent-length: 0\r\n"), "{seen}");
        assert!(!seen.contains("transfer-encoding"), "{seen}");
    }
}

#[test]
fn an_answer_too_large_is_refused() {
    let size = MOST_READ + 1;
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n");
    let (address, seen) = serve([head.into_bytes(), vec![b'x'; size]].concat());
    let answer = ask(&here(), &ready("GET", address, None));
    assert_eq!(answer, Err(Trouble::TooBig));
    seen.join().unwrap();
}

#[test]
fn the_network_of_an_extension_is_not_that_of_the_house() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    for name in ["127.0.0.1", "localhost"] {
        let ready = Ready {
            server: format!("{name}:{port}"),
            ..ready("GET", format!("http://{name}:{port}/"), None)
        };
        let answer = Network.call(&ready, Duration::from_secs(20));
        assert_eq!(answer, Err(Trouble::AtHome), "{name}");
    }
    assert!(listener.accept().is_err(), "nothing came to it");
}
