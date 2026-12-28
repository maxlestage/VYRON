//! A debugger that runs in the container of the project speaks of the files
//! of there, and VYRON of those of here.
//!
//! This test program is also the debugger: it runs without the test harness,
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
    use vyron_dap::adapters::{Adapter, Kind, Plan};
    use vyron_dap::{Incoming, Session, Value, json};

    pub const ROLE: &str = "--debugger";

    /// Answers with what `answer.json` holds, then tells what it was asked.
    pub fn serve() {
        let mut from = BufReader::new(std::io::stdin());
        let mut to = std::io::stdout();
        let words: Vec<String> = std::env::args().skip(2).collect();
        while let Some(message) = read_message(&mut from) {
            let answer = std::fs::read_to_string("answer.json").unwrap();
            let answer: Value = serde_json::from_str(&answer).unwrap();
            let answer = json!({
                "type": "response", "request_seq": message["seq"], "success": true,
                "command": message["command"], "body": answer,
            });
            write_frame(&mut to, &answer).unwrap();
            let asked = json!({
                "type": "event", "event": "asked",
                "body": {
                    "raw": message.to_string(), "words": words,
                    "place": std::env::var("ELSEWHERE").unwrap_or_default(),
                },
            });
            write_frame(&mut to, &asked).unwrap();
            if message["command"] == "disconnect" {
                return;
            }
        }
    }

    struct Bench {
        base: PathBuf,
        root: PathBuf,
        room: Arc<Elsewhere>,
        sides: Arc<Sides>,
        session: Session,
    }

    /// What a word of a command must not become there.
    const ODD: &str = "it's \"$HOME\" `x`\nand more";

    impl Bench {
        fn new(name: &str) -> Bench {
            let base =
                std::env::temp_dir().join(format!("vyron-dap-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join("the shop")).unwrap();
            let base = base.canonicalize().unwrap();
            let root = base.join("the shop");
            let room = Arc::new(Elsewhere::of(&root, &base));
            let sides = Arc::new(Sides::new(room.clone(), base.join("shelf")));
            let plan = Plan {
                adapter: Adapter {
                    kind: Kind::Debugpy,
                    program: std::env::current_exe().unwrap(),
                    args: vec![ROLE.to_owned(), ODD.to_owned()],
                },
                launch: json!({}),
                cwd: root.clone(),
                built: None,
                attached: false,
                there: Some(sides.clone()),
            };
            let session = Session::start_for(&plan, || {}).unwrap();
            Bench {
                base,
                root,
                room,
                sides,
                session,
            }
        }

        fn next(&mut self) -> Incoming {
            let came = self.session.wait(Duration::from_secs(30));
            came.expect("the debugger says nothing")
        }

        /// What the debugger was asked, in its own words, and what came back.
        fn asks(&mut self, command: &str, asked: Value, answer: &Value) -> (Value, Value) {
            std::fs::write(self.root.join("answer.json"), answer.to_string()).unwrap();
            self.session.request(command, asked);
            let came = match self.next() {
                Incoming::Response { result, .. } => result.unwrap(),
                other => panic!("{other:?}"),
            };
            let Incoming::Event { body, .. } = self.next() else {
                panic!("not what it was asked");
            };
            assert_eq!(body["place"], "yes");
            assert_eq!(body["words"], json!([ODD]));
            let asked: Value = serde_json::from_str(body["raw"].as_str().unwrap()).unwrap();
            (asked["arguments"].clone(), came)
        }
    }

    /// Both ways; what the person wrote, and what the program holds, whole.
    pub fn names_are_those_of_the_other_side() {
        let mut b = Bench::new("names");
        let (here, there) = (b.root.to_str().unwrap().to_owned(), b.room.there.clone());
        let launch = |at: &str| {
            json!({
                "program": format!("{at}/till.py"), "cwd": at, "python": ["python3"],
                "args": ["-v", format!("{at}/a b.csv"), "/etc/hosts"],
                "initCommands": ["x"],
            })
        };
        let (asked, _) = b.asks("launch", launch(&here), &json!({}));
        assert_eq!(asked, launch(&there));

        let condition = format!("path == '{here}/a'");
        let marks = |at: &str| {
            json!({
                "source": { "path": format!("{at}/till.py"), "name": "till.py" },
                "breakpoints": [{ "line": 1, "condition": condition }],
            })
        };
        let answer = |at: &str| {
            json!({
                "breakpoints": [{
                    "source": { "path": format!("{at}/till.py") },
                    "message": format!("nothing in {at}/till.py"),
                }],
                "variables": [{ "name": "file", "value": format!("'{there}/a'") }],
                "result": format!("{there}/a"),
            })
        };
        let (asked, came) = b.asks("setBreakpoints", marks(&here), &answer(&there));
        assert_eq!(asked, marks(&there));
        assert_eq!(came, answer(&here));

        let whole = json!({ "expression": format!("{here}/till.py"), "frameId": 1 });
        let (asked, _) = b.asks("evaluate", whole.clone(), &json!({}));
        assert_eq!(asked, whole);
        let room = b.room.asked.lock().unwrap().clone();
        assert!(room.iter().all(|a| !a.starts_with("copy")), "{room:?}");
        std::fs::remove_dir_all(b.base).unwrap();
    }

    /// The source of a library in the call stack is brought to be read; a
    /// breakpoint there is one of the file of there.
    pub fn the_libraries_of_the_call_stack_are_brought() {
        let mut b = Bench::new("stack");
        let library = b.base.join("json.py");
        std::fs::write(&library, "def loads(): ...\n").unwrap();
        let library = library.to_str().unwrap();
        let frames = json!({ "stackFrames": [
            { "id": 1, "name": "loads", "source": { "path": library } },
            { "id": 2, "name": "main", "source": { "path": format!("{}/till.py", b.room.there) } },
            { "id": 3, "name": "start", "source": { "path": "./csu/start.c" } },
        ]});
        let (_, came) = b.asks("stackTrace", json!({ "threadId": 1 }), &frames);
        let path = |i: usize| came["stackFrames"][i]["source"]["path"].as_str().unwrap();
        assert!(b.sides.is_brought(Path::new(path(0))), "{came}");
        let text = std::fs::read_to_string(path(0)).unwrap();
        assert_eq!(text, "def loads(): ...\n");
        assert_eq!(Path::new(path(1)), b.root.join("till.py"));
        assert_eq!(path(2), "./csu/start.c");

        let sent = json!({ "source": { "path": path(0) } });
        let (asked, _) = b.asks("setBreakpoints", sent, &json!({}));
        assert_eq!(asked["source"]["path"], library);

        // What was started there ends with the session.
        let Bench {
            base,
            room,
            session,
            ..
        } = b;
        drop(session);
        let start = Instant::now();
        while !room.asked.lock().unwrap().iter().any(|a| a == "end") {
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
        unix::the_libraries_of_the_call_stack_are_brought();
        println!("test result: ok. 2 passed; 0 failed;");
    }
}
