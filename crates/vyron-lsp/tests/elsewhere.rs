//! A server that runs in the container of the project speaks of the files of
//! there, and VYRON of those of here.
//!
//! This test program is also the server: it runs without the test harness,
//! and starts itself with a role. The container is made up.

#[cfg(unix)]
#[path = "../../vyron-core/tests/elsewhere/mod.rs"]
mod elsewhere;

#[cfg(unix)]
mod unix {
    use super::elsewhere::Elsewhere;
    use std::io::BufReader;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use vyron_core::messages::{read_message, write_frame};
    use vyron_core::process::Sides;
    use vyron_lsp::{Client, Incoming, Value, json, proto};

    pub const ROLE: &str = "--server";

    /// Answers with what it was asked, and what `answer.json` holds.
    pub fn serve() {
        let mut from = BufReader::new(std::io::stdin());
        let mut to = std::io::stdout();
        while let Some(message) = read_message(&mut from) {
            if message["method"] == "exit" {
                return;
            }
            if let Some(id) = message.get("id") {
                let answer = std::fs::read_to_string("answer.json").unwrap();
                let answer: Value = serde_json::from_str(&answer).unwrap();
                let result = json!({
                    "asked": message.to_string(),
                    "place": std::env::var("ELSEWHERE").unwrap_or_default(),
                    "answer": answer,
                });
                let answer = json!({ "jsonrpc": "2.0", "id": id, "result": result });
                write_frame(&mut to, &answer).unwrap();
            }
        }
    }

    struct Bench {
        base: PathBuf,
        root: PathBuf,
        room: Arc<Elsewhere>,
        client: Client,
    }

    impl Bench {
        fn new(name: &str) -> Bench {
            let base =
                std::env::temp_dir().join(format!("vyron-lsp-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            let root = base.join("the shop");
            std::fs::create_dir_all(&root).unwrap();
            let base = base.canonicalize().unwrap();
            let root = base.join("the shop");
            let room = Arc::new(Elsewhere::of(&root, &base));
            let place = Arc::new(Sides::new(room.clone(), base.join("shelf")));
            let me = std::env::current_exe().unwrap();
            let me = me.to_str().unwrap();
            let client = Client::start_there(place, me, &[ROLE], &root, |_| {}).unwrap();
            Bench {
                base,
                root,
                room,
                client,
            }
        }

        /// What the server was asked, in its own words, and what came back.
        fn asks(&mut self, method: &str, params: Value, answer: &Value) -> (Value, Value) {
            std::fs::write(self.root.join("answer.json"), answer.to_string()).unwrap();
            self.client.request(method, params);
            let start = Instant::now();
            loop {
                assert!(start.elapsed() < Duration::from_secs(30));
                if let Some(came) = self.client.poll().pop() {
                    let Incoming::Response { result, .. } = came else {
                        panic!("{came:?}");
                    };
                    let mut result = result.unwrap();
                    assert_eq!(result["place"], "yes");
                    let asked = serde_json::from_str(result["asked"].as_str().unwrap()).unwrap();
                    return (asked, result["answer"].take());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        fn copied(&self) -> Vec<String> {
            let asked = self.room.asked.lock().unwrap();
            asked
                .iter()
                .filter(|a| a.starts_with("copy"))
                .cloned()
                .collect()
        }
    }

    fn address(path: &str) -> String {
        proto::uri(Path::new(path))
    }

    /// Both ways; a text of a document, and what is the server's, whole.
    pub fn names_are_those_of_the_other_side() {
        let mut b = Bench::new("names");
        let (here, there) = (b.root.to_str().unwrap().to_owned(), b.room.there.clone());
        let (asked, _) = b.asks(
            "initialize",
            proto::initialize(&b.root.clone(), "en"),
            &json!([]),
        );
        assert_eq!(asked["params"]["processId"], Value::Null);
        assert_eq!(asked["params"]["rootUri"], address(&there));
        assert_eq!(asked["params"]["rootPath"], there.as_str());

        let text = format!("{here}/a.py is not {there}/a.py");
        let file = |root: &str| address(&format!("{root}/src/a b.py"));
        let sent = json!({
            "textDocument": { "uri": file(&here), "text": text },
            "changes": { file(&here): [{ "newText": text }] },
            "data": file(&here),
        });
        let answer = json!({
            "changes": { file(&there): [{ "newText": text }] },
            "uri": file(&there),
            "data": file(&there),
            "cwd": format!("{there}/src"),
            "near": format!("{there}-old/src"),
            "contents": [{ "value": format!("in `{there}/src/a.py`") }],
        });
        let (asked, came) = b.asks("x", sent, &answer);
        assert_eq!(
            asked["params"],
            json!({
                "textDocument": { "uri": file(&there), "text": text },
                "changes": { file(&there): [{ "newText": text }] },
                "data": file(&here),
            })
        );
        assert_eq!(
            came,
            json!({
                "changes": { file(&here): [{ "newText": text }] },
                "uri": file(&here),
                "data": file(&there),
                "cwd": format!("{here}/src"),
                "near": format!("{there}-old/src"),
                "contents": [{ "value": format!("in `{here}/src/a.py`") }],
            })
        );
        assert_eq!(b.copied(), Vec::<String>::new());
        std::fs::remove_dir_all(b.base).unwrap();
    }

    /// The source of a library is brought, once, and only to be read; asked
    /// about, it has its name of there again.
    pub fn the_file_of_a_library_is_brought() {
        let mut b = Bench::new("library");
        let library = b.base.join("lib/json.py");
        std::fs::create_dir(b.base.join("lib")).unwrap();
        std::fs::write(&library, "def loads(): ...\n").unwrap();
        let library = library.to_str().unwrap();
        let answer = json!([{ "uri": address(library) }, { "uri": address("/nowhere/a.py") }]);
        let (_, came) = b.asks("textDocument/definition", json!({}), &answer);
        let on_shelf = proto::path(came[0]["uri"].as_str().unwrap()).unwrap();
        assert!(on_shelf.starts_with(b.base.join("shelf")), "{on_shelf:?}");
        assert!(on_shelf.ends_with(library.trim_start_matches('/')));
        let text = std::fs::read_to_string(&on_shelf).unwrap();
        assert_eq!(text, "def loads(): ...\n");
        assert!(on_shelf.metadata().unwrap().permissions().readonly());
        // Never one of this computer under the same name.
        let missing = proto::path(came[1]["uri"].as_str().unwrap()).unwrap();
        assert_eq!(missing, b.base.join("shelf/nowhere/a.py"));
        assert!(!missing.exists());

        let sent = json!({ "textDocument": { "uri": proto::uri(&on_shelf) } });
        let (asked, _) = b.asks("textDocument/hover", sent, &answer);
        assert_eq!(asked["params"]["textDocument"]["uri"], address(library));
        assert_eq!(b.copied().len(), 2);

        // It goes with the servers of the place.
        let Bench { base, client, .. } = b;
        drop(client);
        let start = Instant::now();
        while base.join("shelf").exists() {
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_dir_all(base).unwrap();
    }
}

fn main() {
    #[cfg(unix)]
    {
        if std::env::args().any(|a| a == unix::ROLE) {
            return unix::serve();
        }
        unix::names_are_those_of_the_other_side();
        unix::the_file_of_a_library_is_brought();
        println!("test result: ok. 2 passed; 0 failed;");
    }
}
