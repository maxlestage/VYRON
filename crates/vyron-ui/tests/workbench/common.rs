//! What the tests of the workbench share: a workbench in a harness with prepared answers, folders of their own, and waiting for the work in the background.

use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use vyron_core::Locale;
use vyron_settings::Paths;
use vyron_ui::{Dialogs, Options, Workbench};

/// Dialogs that give prepared answers.
#[derive(Default)]
pub(crate) struct Scripted(VecDeque<Option<PathBuf>>);

impl Dialogs for Scripted {
    fn open_file(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        self.0.pop_front().flatten()
    }
    fn open_folder(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        self.0.pop_front().flatten()
    }
    fn save_file(&mut self, _: Option<&Path>, _: &str) -> Option<PathBuf> {
        self.0.pop_front().flatten()
    }
}

pub(crate) fn temp(name: &str) -> PathBuf {
    // A folder of its own for each call: the tests run side by side.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("vyron-ui-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A path of a project written with `/`, as this system shows it.
pub(crate) fn native(path: &str) -> String {
    path.replace('/', std::path::MAIN_SEPARATOR_STR)
}

/// Another way to a folder, by a link: a path that is not the one of the disk,
/// as those of a dialog are on Windows.
#[cfg(unix)]
pub(crate) fn other_way(folder: &Path) -> PathBuf {
    let link = temp("other-way").join("link");
    std::os::unix::fs::symlink(folder, &link).unwrap();
    link
}

/// The text of a file Git has just written. The Git of Windows ends its lines
/// with `\r\n`, unless the person told it not to: that is not VYRON's doing.
pub(crate) fn from_git(file: &Path) -> String {
    let text = std::fs::read_to_string(file).unwrap();
    if cfg!(windows) {
        return text.replace("\r\n", "\n");
    }
    text
}

/// Who comes to a server of a test, which speaks HTTP. Port Monitor, in a test
/// beside this one, asks every server of the machine for its first page: that
/// visit is not the test's doing, and is left out, even when it goes before
/// it said a word.
pub(crate) fn visitors(server: std::net::TcpListener) -> impl Iterator<Item = std::net::TcpStream> {
    let next = move || {
        // A visitor gone before it is let in is an error on Windows: the next
        // one still comes.
        (0..100).find_map(|_| server.accept().ok())
    };
    std::iter::from_fn(next).filter_map(|(visitor, _)| {
        let mut start = [0u8; 256];
        // One that is still there and cannot be read is told below, where its
        // request is read.
        let n = match visitor.peek(&mut start) {
            Err(e) if e.kind() != std::io::ErrorKind::ConnectionReset => return Some(visitor),
            read => read.unwrap_or(0),
        };
        let start = String::from_utf8_lossy(&start[..n]);
        let monitor =
            start.starts_with("GET / HTTP/1.0\r\n") && start.contains("\r\nUser-Agent: vyron\r\n");
        (n > 0 && !monitor).then_some(visitor)
    })
}

pub(crate) fn harness(
    options: Options,
    answers: Vec<Option<PathBuf>>,
) -> Harness<'static, Workbench> {
    harness_stepped(options, answers, 1.0 / 4.0)
}

/// A harness whose frames are `step` seconds apart: short enough to see
/// an animation of a few frames, or for the window not to look at the disk
/// again, which it does every two seconds.
pub(crate) fn harness_stepped(
    mut options: Options,
    answers: Vec<Option<PathBuf>>,
    step: f32,
) -> Harness<'static, Workbench> {
    options.dialogs = Box::new(Scripted(answers.into()));
    let mut wb = Workbench::new(options);
    wb.change_settings(|s| {
        s.appearance.locale = Some(Locale::En);
        s.editor.cursor_blink = false;
    });
    // The servers of this computer would speak in the middle of a test.
    for language in vyron_core::Language::ALL {
        wb.use_no_language_server(language);
    }
    // An animation takes many frames of a thousandth of a second.
    let most = if step < 0.01 { 512 } else { 32 };
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_step_dt(step)
        .with_max_steps(most)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    h.run();
    h
}

/// Windows names the paths of the disk with `\\?\`: a person never sees that,
/// but in code, whose strings have each `\` twice.
#[track_caller]
fn paths_are_plain(h: &Harness<'static, Workbench>) {
    let is_marked = |text: &str| text.contains(r"\\?\") && !text.contains(r"\\?\\");
    let marked = |text: Option<String>| text.filter(|t| cfg!(windows) && is_marked(t));
    let seen = h.query_all(egui_kittest::kittest::by()).find_map(|node| {
        let node = NodeT::accesskit_node(&node);
        marked(node.label()).or_else(|| marked(node.value()))
    });
    assert_eq!(seen, None, "a path as the disk writes it");
}

/// Lets the files thread (and git) finish, then draws until the window is
/// still and has nothing more to do. What is drawn can begin something else, as
/// the reading of the file just listed: it is waited for too, else the buttons
/// it holds would let a click go by.
#[track_caller]
pub(crate) fn settle(h: &mut Harness<'static, Workbench>) {
    h.state_mut().wait_until_idle();
    h.run_steps(2);
    let start = std::time::Instant::now();
    loop {
        if !h.state().is_busy() {
            // This frame takes what just ended, and begins what comes next.
            h.step();
        }
        if !h.state().is_busy() {
            let still = h.run_ok().is_some();
            if !h.state().is_busy() {
                if !still {
                    // Nothing is waited for: this says what draws for ever.
                    h.run();
                }
                paths_are_plain(h);
                return;
            }
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(60),
            "the window is still busy with: {}",
            h.state().busy_with().collect::<Vec<_>>().join(", ")
        );
        // Git runs in processes of its own: give it a moment.
        wait(h, 5);
        h.state_mut().wait_until_idle();
    }
}

/// Waits a little for something done outside of the window, then draws. The
/// clock of the window follows that of the computer meanwhile: a frame of a
/// test is a quarter of a second, and a message of the status bar, which stays
/// for eight seconds, would be gone after 33 of them, whatever it had to say.
pub(crate) fn wait(h: &mut Harness<'_, Workbench>, millis: u64) {
    let start = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_millis(millis));
    let before = h.ctx.input(|i| i.time);
    h.input_mut().time = Some(before + start.elapsed().as_secs_f64());
    h.step();
    // The frames after go on by themselves.
    h.input_mut().time = None;
}

pub(crate) fn project() -> PathBuf {
    let dir = temp("project");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("target/debug")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\r\n    println!(\"hi\");\r\n}\r\n",
    )
    .unwrap();
    dir
}

/// The height of the palette window (the area in front, 64 points from the
/// top of the window).
pub(crate) fn palette_height(h: &Harness<'static, Workbench>) -> f32 {
    h.ctx.memory(|m| {
        m.layer_ids()
            .filter(|l| l.order == egui::Order::Foreground)
            .filter_map(|l| m.area_rect(l.id))
            .filter(|r| (r.top() - 64.0).abs() < 1.0)
            .map(|r| r.height())
            .fold(0.0, f32::max)
    })
}

/// A model server on this machine that answers every conversation the
/// same way, and keeps the requests it received.
pub(crate) fn model_server(
    answer: &'static str,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for mut socket in visitors(listener) {
            let mut request = Vec::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = socket.read(&mut buf) {
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|l| {
                            let l = l.to_ascii_lowercase();
                            l.strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&request).to_string();
            let (kind, body) = if text.starts_with("GET /v1/models") {
                (
                    "application/json",
                    r#"{"data":[{"id":"tiny"},{"id":"zeta"}]}"#.to_owned(),
                )
            } else {
                let mut events = String::from(
                    "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"The user wants a greeting.\"}}]}\n\n",
                );
                for piece in answer.split_inclusive(' ') {
                    let piece = format!(
                        "\"{}\"",
                        piece
                            .replace('\\', "\\\\")
                            .replace('"', "\\\"")
                            .replace('\n', "\\n")
                    );
                    events.push_str(&format!(
                        "data: {{\"choices\":[{{\"delta\":{{\"content\":{piece}}}}}]}}\n\n"
                    ));
                }
                events.push_str("data: [DONE]\n\n");
                ("text/event-stream", events)
            };
            log.lock().unwrap().push(text);
            let _ = socket.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    (endpoint, seen)
}

/// The suggestion after the caret, once it is there.
pub(crate) fn wait_for_ghost(h: &mut egui_kittest::Harness<'_, Workbench>) -> (usize, String) {
    let start = std::time::Instant::now();
    loop {
        if let Some(ghost) = h.state().active_document().unwrap().view.ghost.clone() {
            return ghost;
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "no suggestion came"
        );
        wait(h, 20);
    }
}

/// An Ollama on this machine: two models, one more downloaded on demand,
/// and the requests it received.
pub(crate) fn ollama_server() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        let mut models = vec!["small:1b".to_owned(), "big:70b".to_owned()];
        for mut socket in visitors(listener) {
            let mut request = Vec::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = socket.read(&mut buf) {
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&request).to_string();
            let body = if text.starts_with("GET /api/tags") {
                let list: Vec<String> = models
                    .iter()
                    .map(|m| format!("{{\"name\":\"{m}\",\"size\":1000000}}"))
                    .collect();
                format!("{{\"models\":[{}]}}", list.join(","))
            } else if text.starts_with("POST /api/pull") {
                models.push("qwen3:8b".into());
                [
                    r#"{"status":"pulling manifest"}"#,
                    r#"{"status":"pulling 1234","total":100,"completed":40}"#,
                    r#"{"status":"pulling 1234","total":100,"completed":100}"#,
                    r#"{"status":"success"}"#,
                ]
                .join("\n")
                    + "\n"
            } else if text.starts_with("DELETE /api/delete") {
                models.retain(|m| !text.contains(&format!("\"{m}\"")));
                String::new()
            } else {
                "{}".to_owned()
            };
            log.lock().unwrap().push(text);
            let _ = socket.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    (endpoint, seen)
}

/// The text drawn, that of the differences too.
pub(crate) fn drawn(h: &egui_kittest::Harness<'_, Workbench>) -> String {
    fn read(shape: &egui::Shape, found: &mut String) {
        match shape {
            egui::Shape::Text(text) => {
                found.push_str(text.galley.text());
                found.push('\n');
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| read(s, found)),
            _ => {}
        }
    }
    let mut found = String::new();
    for shape in &h.output().shapes {
        read(&shape.shape, &mut found);
    }
    found
}

/// Draws frames until a label shows, for ten seconds at most.
pub(crate) fn wait_for(h: &mut egui_kittest::Harness<'_, Workbench>, label: &str) {
    let start = std::time::Instant::now();
    while h
        .query(egui_kittest::kittest::by().label_contains(label))
        .is_none()
    {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "{label} never showed:\n{}",
            drawn(h)
        );
        // A spinner repaints without end: one frame at a time.
        wait(h, 20);
    }
}

/// A model that gives each reply in turn, and lists one model.
pub(crate) fn script_server(replies: Vec<&'static str>) -> String {
    script_server_asked(replies).0
}

/// Whether the last thing a model is told is what is missing in its work.
pub(crate) fn is_sent_back(request: &str) -> bool {
    let told = request.rfind("The editor checked your work");
    told > request.rfind("\"role\":\"assistant\"")
}

/// The requests that ask a model for something new.
pub(crate) fn asked_anew(seen: &[String]) -> Vec<&String> {
    let asks = |r: &&String| r.starts_with("POST") && !is_sent_back(r);
    seen.iter().filter(asks).collect()
}

/// The same, and the requests it received. Told what is missing in its work,
/// it stands by its answer: it gives it again.
pub(crate) fn script_server_asked(
    replies: Vec<&'static str>,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let mut replies = replies.into_iter();
    let mut last = "Nothing more.";
    model_that_says(move |request| {
        if !is_sent_back(request) {
            last = replies.next().unwrap_or("Nothing more.");
        }
        last
    })
}

/// A model that chooses each reply by the request, and the requests it
/// received.
pub(crate) fn model_that_says(
    mut say: impl FnMut(&str) -> &'static str + Send + 'static,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for mut socket in visitors(listener) {
            let mut request = Vec::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = socket.read(&mut buf) {
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&request).to_string();
            let (kind, body) = if text.starts_with("GET") {
                ("application/json", r#"{"data":[{"id":"tiny"}]}"#.to_owned())
            } else {
                let reply = say(&text);
                let content = format!(
                    "\"{}\"",
                    reply
                        .replace('\\', "\\\\")
                        .replace('"', "\\\"")
                        .replace('\n', "\\n")
                );
                (
                    "text/event-stream",
                    format!(
                        "data: {{\"choices\":[{{\"delta\":{{\"content\":{content}}}}}]}}\n\ndata: [DONE]\n\n"
                    ),
                )
            };
            log.lock().unwrap().push(text);
            let _ = socket.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    (endpoint, seen)
}

/// Draws until the command of an extension has answered.
pub(crate) fn wait_for_extension(
    h: &mut egui_kittest::Harness<'_, Workbench>,
    what: impl Fn(&Workbench) -> bool,
) {
    let start = std::time::Instant::now();
    while !what(h.state()) {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(30),
            "the extension did not answer"
        );
        wait(h, 10);
    }
    h.run();
}

/// Types in the palette and runs what comes first.
pub(crate) fn palette_run(h: &mut egui_kittest::Harness<'_, Workbench>, query: &str) {
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    h.event(Event::Text(query.into()));
    h.run();
    h.key_press(Key::Enter);
    h.step();
}

pub(crate) fn vyron_extensions_state(paths: &Paths) -> String {
    std::fs::read_to_string(paths.extensions.join("state.toml")).unwrap_or_default()
}

/// Draws until `ok`, five seconds at most: Neovim answers from another process.
pub(crate) fn until(
    h: &mut Harness<'static, Workbench>,
    what: &str,
    ok: impl Fn(&Workbench) -> bool,
) {
    let start = std::time::Instant::now();
    while !ok(h.state()) {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "{what}: {:?}",
            h.state().neovim_screen()
        );
        wait(h, 20);
    }
}

/// A small server that answers like crates.io, PyPI and OSV.
pub(crate) fn registries() -> String {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in visitors(listener) {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let answer = match first.split_whitespace().nth(1).unwrap_or_default() {
                "/crates/serde" => r#"{"crate":{"max_stable_version":"1.0.228"}}"#,
                "/crates/rand" => r#"{"crate":{"max_stable_version":"0.9.2"}}"#,
                "/pypi/requests/json" => r#"{"info":{"version":"2.32.3"}}"#,
                // rand, serde, requests: only requests is vulnerable.
                "/osv/querybatch" => {
                    r#"{"results":[{},{},{"vulns":[{"id":"GHSA-9wx4-h78v-vm56"}]}]}"#
                }
                "/osv/vulns/GHSA-9wx4-h78v-vm56" => {
                    r#"{"id":"GHSA-9wx4-h78v-vm56","summary":"Requests leaks a header","database_specific":{"severity":"MODERATE"},"affected":[{"package":{"name":"requests","ecosystem":"PyPI"},"ranges":[{"type":"ECOSYSTEM","events":[{"introduced":"0"},{"fixed":"2.32.0"}]}]}]}"#
                }
                _ => "{}",
            };
            let mut stream = stream;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    address
}

/// A server for one request after the other: each answer is made from
/// what was asked (its head, its body); what it was asked is given back.
pub(crate) fn http_server(
    answers: usize,
    answer: impl Fn(&str, &str) -> String + Send + 'static,
) -> (u16, std::thread::JoinHandle<Vec<String>>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let seen = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for stream in visitors(server) {
            let mut reader = BufReader::new(stream);
            let mut head = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                head.push_str(&line);
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body = String::from_utf8(body).unwrap();
            // The program of another test, which asks again a server that is
            // gone, can find this one at its place.
            let path = head.split(' ').nth(1).unwrap_or_default();
            if !["/login", "/me", "/x"]
                .iter()
                .any(|at| path.starts_with(at))
            {
                continue;
            }
            let reply = answer(&head, &body);
            write!(
                reader.get_mut(),
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
            seen.push(head);
            if seen.len() == answers {
                break;
            }
        }
        seen
    });
    (port, seen)
}

/// Port Monitor of another test gave up before it said a word: its visit does
/// not take the place of the one awaited, nor does that of another program.
#[test]
fn a_visit_that_says_nothing_is_not_answered() {
    use std::io::{Read, Write};
    let (port, seen) = http_server(1, |_, _| "{}".to_owned());
    let come = || std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    for _ in 0..3 {
        drop(come());
    }
    let mut other = come();
    other.write_all(b"GET /api/tags HTTP/1.1\r\n\r\n").unwrap();
    let mut stream = come();
    stream.write_all(b"GET /me HTTP/1.1\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer:?}");
    assert_eq!(seen.join().unwrap(), ["GET /me HTTP/1.1\r\n"]);
}

/// Now, as Git reads dates.
pub(crate) fn chrono_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    format!("@{secs} +0000")
}

/// Steps until the database has answered everything asked.
pub(crate) fn database_answers(h: &mut Harness<'static, Workbench>) {
    let start = std::time::Instant::now();
    h.step();
    while h.state().studios.database.busy > 0
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        wait(h, 5);
    }
    h.run_steps(4);
}

/// Waits for Database Studio to have looked for the project's databases.
pub(crate) fn databases_found(h: &mut Harness<'static, Workbench>) {
    let start = std::time::Instant::now();
    h.step();
    while h.state().studios.database.finding.is_some()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        wait(h, 5);
    }
    h.run_steps(4);
}

/// A small site of one's own, on this computer: path, body, content type.
pub(crate) fn small_site(pages: Vec<(&'static str, String, &'static str)>) -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut counter = 0u64;
        for stream in visitors(listener) {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            if reader.read_line(&mut first).is_err() {
                continue;
            }
            loop {
                let mut l = String::new();
                if reader.read_line(&mut l).is_err() || l == "\r\n" || l.is_empty() {
                    break;
                }
            }
            counter += 1;
            let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let (status, body, kind) = match pages.iter().find(|(p, ..)| *p == path) {
                Some((_, b, k)) => (200, b.clone(), *k),
                None => (404, "not found".to_owned(), "text/plain"),
            };
            let mut s = stream;
            let _ = s.write_all(
                format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\nServer: nginx/1.18.0\r\nSet-Cookie: sid={counter}; Path=/\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    format!("http://{addr}")
}

/// The bytes of the triangles of the last frame: what goes to the graphics
/// card in one buffer, which has a limit (256 MB on many cards).
pub(crate) fn frame_bytes(h: &Harness<'static, Workbench>) -> usize {
    let out = h.output();
    let shapes = out.shapes.clone();
    h.ctx
        .tessellate(shapes, out.pixels_per_point)
        .iter()
        .map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(m) => {
                m.vertices.len() * std::mem::size_of::<egui::epaint::Vertex>() + m.indices.len() * 4
            }
            _ => 0,
        })
        .sum()
}

/// An extension in a folder that logs a line, then fails or answers.
pub(crate) fn logging_extension(dir: &Path) -> PathBuf {
    let folder = dir.join("logger");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("extension.toml"),
        "id = \"test.logger\"\nname = \"Logger\"\nversion = \"1.0.0\"\nauthor = \"Nora Petit\"\nvyron = \">=0.1\"\ndescription = \"Logs.\"\npermissions = [\"notify\"]\n\n[[commands]]\nid = \"fail\"\ntitle = \"Log and fail\"\n\n[[commands]]\nid = \"ok\"\ntitle = \"Log and answer\"\n",
    )
    .unwrap();
    // The command id starts at byte 12 of the request: "f" fails.
    let wat = r#"(module
  (import "vyron" "log" (func $log (param i32 i32)))
  (memory (export "memory") 2)
  (func (export "vyron_alloc") (param i32) (result i32) (i32.const 4096))
  (data (i32.const 16) "Nora Petit was here")
  (data (i32.const 64) "{\"notify\":\"Done\"}")
  (func (export "vyron_run") (param $p i32) (param i32) (result i64)
    (call $log (i32.const 16) (i32.const 19))
    (if (i32.eq (i32.load8_u (i32.add (local.get $p) (i32.const 12))) (i32.const 102))
      (then unreachable))
    (i64.or (i64.shl (i64.const 64) (i64.const 32)) (i64.const 17))))"#;
    std::fs::write(folder.join("extension.wasm"), wat::parse_str(wat).unwrap()).unwrap();
    folder
}

/// A web server on this machine for the files of a folder, as GitHub Pages
/// serves the website: its address, and the paths it was asked for.
pub(crate) fn file_server(
    folder: std::path::PathBuf,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for mut socket in visitors(listener) {
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            while let Ok(n) = socket.read(&mut buf) {
                request.extend_from_slice(&buf[..n]);
                if n == 0 || request.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&request).to_string();
            let path = text.split(' ').nth(1).unwrap_or("/").to_owned();
            log.lock().unwrap().push(path.clone());
            let file = folder.join(path.trim_start_matches('/'));
            let (status, body) = match std::fs::read(&file) {
                Ok(bytes) if !path.contains("..") => ("200 OK", bytes),
                _ => ("404 Not Found", b"not found".to_vec()),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = socket.write_all(head.as_bytes());
            let _ = socket.write_all(&body);
        }
    });
    (address, seen)
}

/// A server of embeddings on this machine, that knows two meanings (money,
/// and people), in the words of the code and of the questions; and the
/// texts it was sent, a list a request.
pub(crate) fn embeddings_server() -> (String, std::sync::Arc<std::sync::Mutex<Vec<Vec<String>>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for mut socket in visitors(listener) {
            let mut request = Vec::new();
            let mut buf = [0u8; 8192];
            let body = loop {
                let n = socket.read(&mut buf).unwrap_or(0);
                request.extend_from_slice(&buf[..n]);
                let head = request.windows(4).position(|w| w == b"\r\n\r\n");
                if let Some(end) = head {
                    let length = String::from_utf8_lossy(&request[..end])
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if n == 0 || request.len() >= end + 4 + length {
                        break request[end + 4..].to_vec();
                    }
                }
                if n == 0 {
                    break Vec::new();
                }
            };
            let reply = if request.starts_with(b"GET ") {
                r#"{"data":[{"id":"tiny-chat"},{"id":"tiny-embed"}]}"#.to_owned()
            } else {
                let asked: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
                let texts: Vec<String> = asked["input"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|t| t.as_str().unwrap_or_default().to_owned())
                    .collect();
                let data: Vec<_> = texts
                    .iter()
                    .enumerate()
                    .map(|(i, text)| {
                        let text = text.to_lowercase();
                        let has =
                            |words: &[&str]| f64::from(words.iter().any(|w| text.contains(w)));
                        let money = has(&["cents", "price"]);
                        let people = has(&["login", "come in"]);
                        serde_json::json!({"index": i, "embedding": [money, people, 0.1]})
                    })
                    .collect();
                log.lock().unwrap().push(texts);
                serde_json::json!({ "data": data }).to_string()
            };
            let _ = socket.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
                .as_bytes(),
            );
        }
    });
    (endpoint, seen)
}
