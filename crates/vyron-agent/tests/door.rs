//! The door every request to a model goes through: nobody goes around it,
//! and no secret passes it, whatever the answer is for.

use base64::Engine;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use vyron_agent::door::{self, Back, Part, Question, Target};
use vyron_ai::{Event, Provider};

/// The sources of the crates, by the path from their folder.
fn sources() -> Vec<(String, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut folders: Vec<PathBuf> = std::fs::read_dir(&crates)
        .unwrap()
        .map(|e| e.unwrap().path().join("src"))
        .collect();
    let mut out = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let name = path.strip_prefix(&crates).unwrap();
                let name = name.to_string_lossy().replace('\\', "/");
                out.push((name, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    assert!(out.len() > 100);
    out
}

/// `vyron_ai` sends only what its `masked_by` made of a mask: here is read
/// that the door alone gives one. A mask that hides
/// nothing, written elsewhere to go around it, fails this test.
#[test]
fn the_door_is_the_only_way_to_a_model() {
    for (name, text) in sources() {
        if name.starts_with("vyron-ai/") {
            // It makes one in its tests only.
            let code = text.split("#[cfg(test)]").next().unwrap();
            assert!(!code.contains("::masked_by("), "{name} makes its own");
            continue;
        }
        if name != "vyron-agent/src/door.rs" {
            assert!(
                !text.contains("masked_by"),
                "{name} goes to a model without vyron_agent::door"
            );
        }
        // Nor speaks to one without vyron-ai.
        for address in ["chat/completions", "v1/messages", "api/chat", "api/embed"] {
            assert!(!text.contains(address), "{name} calls {address} itself");
        }
    }
    // The door gives the real mask, each time.
    let door = include_str!("../src/door.rs");
    let code = door.split("#[cfg(test)]").next().unwrap();
    assert_eq!(code.matches("::masked_by(").count(), 2);
    for after in code.split("::masked_by(").skip(1) {
        let mask: String = after.chars().take(160).collect();
        assert!(mask.contains("dotted("), "{mask}");
    }
}

/// The changes of a project go to a model without the lines of its private
/// files, told by the form Git gives them: a program set by the person must
/// not write them another way.
#[test]
fn the_changes_are_read_as_git_writes_them() {
    for (name, text) in sources() {
        let code = text.split("#[cfg(test)]").next().unwrap();
        for call in ["output(&[\"diff\"", "output(&[\"show\"", "text(&[\"diff\""] {
            assert!(!code.contains(call), "{name}: use Repo::changes");
        }
        if code.contains("without_private(") {
            let known = ["vyron-agent/src/door.rs", "vyron-agent/src/context.rs"];
            let asks = [".changes(&[", "repo.changes(&args)"];
            let asks = asks.iter().any(|call| code.contains(call));
            assert!(known.contains(&name.as_str()) || asks, "{name}");
        }
    }
}

/// Who asks a model through the window also shows what left for it: with its
/// answer (`answer_view`), or by `ai_job::sent`.
#[test]
fn a_tool_that_asks_shows_what_it_sent() {
    let mut asks = 0;
    for (name, text) in sources() {
        let code = text.split("#[cfg(test)]\nmod tests {").next().unwrap();
        let window = ["vyron-ui/", "vyron-panel/"];
        let by_host = ["host.ask_ai", "app.ask_ai"]
            .iter()
            .any(|c| code.contains(c));
        if window.iter().any(|w| name.starts_with(w)) || !by_host {
            continue;
        }
        asks += 1;
        let shown = ["answer_view()", "ai_job::sent("];
        assert!(
            shown.iter().any(|s| code.contains(s)),
            "{name} says nothing"
        );
    }
    assert!(asks >= 10, "{asks}");
}

/// A model that answers each request with these pieces, and gives back what
/// it read.
fn model(answers: Vec<Vec<String>>) -> (Provider, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut provider = Provider::new(vyron_ai::find("custom"));
    provider.endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    provider.model = "tiny".into();
    let handle = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for pieces in answers {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = socket.read(&mut buf).unwrap();
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                let Some(end) = text.find("\r\n\r\n") else {
                    assert!(n > 0, "a request cut short");
                    continue;
                };
                let length: usize = text[..end]
                    .lines()
                    .find_map(|l| {
                        let l = l.to_ascii_lowercase();
                        l.strip_prefix("content-length:")
                            .map(|v| v.trim().parse().unwrap())
                    })
                    .unwrap_or(0);
                if request.len() >= end + 4 + length || n == 0 {
                    break;
                }
            }
            let body: String = if pieces.is_empty() {
                r#"{"data":[{"index":0,"embedding":[1,0]}]}"#.to_owned()
            } else {
                let mut body: String = pieces
                    .iter()
                    .map(|p| {
                        let p = serde_json::to_string(p).unwrap();
                        format!("data: {{\"choices\":[{{\"delta\":{{\"content\":{p}}}}}]}}\n\n")
                    })
                    .collect();
                body.push_str("data: [DONE]\n\n");
                body
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            socket.write_all(head.as_bytes()).unwrap();
            socket.write_all(body.as_bytes()).unwrap();
            seen.push(String::from_utf8_lossy(&request).to_string());
        }
        seen
    });
    (provider, handle)
}

/// What is asked for code.
fn code() -> Back {
    Back::Code {
        damaged: "a secret was lost".into(),
        into: Target::Same,
    }
}

/// The answer, and why it failed if it did.
fn ask(provider: &Provider, question: &Question, back: &Back) -> (String, Option<String>) {
    let (mut text, mut error) = (String::new(), None);
    door::ask(provider, question, back, &AtomicBool::new(false), |e| {
        assert!(error.is_none(), "{e:?} after an error");
        match e {
            Event::Text(piece) => text.push_str(&piece),
            Event::Error(e) => error = Some(e),
            _ => {}
        }
    });
    (text, error)
}

/// A password made here, so that no file of VYRON holds one.
fn password() -> String {
    ["Zq8v/Rt", "2pLx91"].concat()
}

/// Whether a request holds the secret, as it is or encoded.
fn holds(request: &str, secret: &str) -> bool {
    let engine = &base64::engine::general_purpose::STANDARD_NO_PAD;
    request.contains(secret)
        || request.contains(&engine.encode(secret))
        || request.contains(&secret.replace('/', "%2F"))
}

#[test]
fn a_mark_cut_anywhere_gives_the_real_secret_back() {
    let line = format!("password = \"{}\"", password());
    let reply = "password = \"VYRON_SECRET_1_KEEP\"\nretries = 3";
    let mut answers = Vec::new();
    for at in 0..=reply.len() {
        let (a, b) = reply.split_at(at);
        answers.push(vec![a.to_owned(), b.to_owned()]);
    }
    let count = answers.len();
    let (provider, server) = model(answers);
    let question = Question::new("Change it.", vec![line.clone().into()]);
    for at in 0..count {
        let got = ask(&provider, &question, &code());
        assert_eq!(got, (format!("{line}\nretries = 3"), None), "cut at {at}");
    }
    for request in server.join().unwrap() {
        assert!(!holds(&request, &password()), "{request}");
        assert!(request.contains("VYRON_SECRET_1_KEEP"));
    }
}

#[test]
fn an_answer_that_lost_a_secret_is_refused() {
    let question = Question::new(
        "Change it.",
        vec![format!("password = \"{}\"", password()).into()],
    );
    let lost = [
        "password = \"VYRON_SECRET_7_KEEP\"\n",
        "password = \"VYRON_SECRET_1\"\n",
        "password = \"Vyron_Secret_1_Keep\"\n",
        "password = \"••••\"\n",
        "password = \"****\"\n",
    ];
    let answers = lost
        .iter()
        .map(|a| vec![(*a).to_owned(), "and more".to_owned()])
        .collect();
    let (provider, server) = model(answers);
    for a in lost {
        let (_, error) = ask(&provider, &question, &code());
        assert_eq!(error.as_deref(), Some("a secret was lost"), "{a}");
    }
    server.join().unwrap();
}

#[test]
fn an_answer_to_read_never_gets_a_secret_back() {
    let (provider, server) = model(vec![vec!["VYRON_SECRET_1_KEEP and ••••".to_owned()]]);
    let secret = password();
    let encoded = base64::engine::general_purpose::STANDARD.encode(format!("nora:{secret}"));
    let question = Question::new(
        "Explain.",
        vec![
            format!(
                "password = \"{secret}\"\nurl = /login?p={}\n",
                secret.replace('/', "%2F")
            )
            .into(),
            format!("Authorization: Basic {encoded}").into(),
        ],
    );
    let (text, error) = ask(&provider, &question, &Back::Text);
    assert_eq!(
        (text.as_str(), error),
        ("VYRON_SECRET_1_KEEP and ••••", None)
    );
    let request = &server.join().unwrap()[0];
    assert!(
        !holds(request, &secret) && !request.contains(&encoded),
        "{request}"
    );
}

#[test]
fn a_private_key_cut_by_the_piece_does_not_leave() {
    let kind = "RSA PRIVATE KEY";
    let body = format!("{}\n", "MIIEq7Zx+/9A".repeat(5)).repeat(8);
    let file: Arc<str> =
        format!("a\n-----BEGIN {kind}-----\n{body}Qh4=\n-----END {kind}-----\nb\n").into();
    let half = file.len() / 2;
    let (provider, server) = model(vec![vec!["ok".to_owned()]; 4]);
    for piece in [0..half, half..file.len()] {
        for back in [Back::Text, code()] {
            let question = Question::new("", vec![Part::cut(file.clone(), piece.clone())]);
            assert_eq!(ask(&provider, &question, &back).1, None);
        }
    }
    for request in server.join().unwrap() {
        assert!(!request.contains("Zx+/9A"), "{request}");
    }
}

#[test]
fn the_search_by_meaning_sends_no_secret() {
    let (provider, server) = model(vec![vec![]]);
    let secret = password();
    let question = format!("where is password = \"{secret}\" used?");
    assert!(door::embed(&provider, &[question]).is_ok());
    let request = &server.join().unwrap()[0];
    assert!(
        !holds(request, &secret) && request.contains("where is"),
        "{request}"
    );
}

#[test]
fn a_secret_of_one_text_is_hidden_in_the_others_sent_with_it() {
    let secret = password();
    let texts = [
        format!("password = \"{secret}\"\nconnect(\"{secret}\")"),
        format!("// it was {secret}"),
    ];
    let (provider, server) = model(vec![vec![], vec!["ok".to_owned()]]);
    // The fake model gives one vector: what it was sent is what matters.
    let _ = door::embed(&provider, &texts);
    let parts = texts.into_iter().map(Part::from).collect();
    assert_eq!(
        ask(&provider, &Question::new("", parts), &Back::Text).1,
        None
    );
    for request in server.join().unwrap() {
        assert!(!holds(&request, &secret), "{request}");
        assert!(request.contains("// it was ••••"), "{request}");
    }
}

#[test]
fn only_the_secrets_of_the_lines_replaced_must_come_back() {
    let around = format!("password = \"{}\"\n", password());
    let field = "<input placeholder=\"Password\">\n".to_owned();
    let changed = "<input placeholder=\"••••••••\">\n".to_owned();
    let (provider, server) = model(vec![vec![changed.clone()]; 2]);
    let ask_with = |around: Part, field: Part| {
        let question = Question::new("Change it.", vec![around, field]);
        ask(&provider, &question, &code())
    };
    let (secret, input) = (Part::from(around), Part::from(field));
    // The secret is beside the lines: these dots are the change asked.
    let got = ask_with(secret.clone(), input.clone().replaced());
    assert_eq!(got, (changed, None));
    // In them, it was lost.
    let got = ask_with(secret.replaced(), input.replaced());
    assert_eq!(got.1.as_deref(), Some("a secret was lost"));
    server.join().unwrap();
}
