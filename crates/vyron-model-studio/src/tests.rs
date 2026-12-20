//! What each tool of the Model Studio computes from the files it is given:
//! the files of a project it finds, a file of weights read, a data set
//! checked, the curves of a run, a new project and the command that builds
//! it, and the words shown.

use super::*;
use std::sync::{Arc, OnceLock};
use vyron_core::Locale;
use vyron_panel::host::{CodeView, MarkdownView};

const LOCALES: [Locale; 3] = [Locale::Fr, Locale::En, Locale::Es];

/// A folder of its own for a test, empty.
fn folder(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("vyron-model-studio-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, path: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path
}

/// A file of weights: two tensors of 16-bit floats.
fn safetensors() -> Vec<u8> {
    let header = br#"{"model.embed.weight":{"dtype":"F16","shape":[4,8],"data_offsets":[0,64]},"model.head.weight":{"dtype":"F16","shape":[8,4],"data_offsets":[64,128]}}"#;
    let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
    bytes.extend_from_slice(header);
    bytes.extend(std::iter::repeat_n(0u8, 128));
    bytes
}

/// The host of the window: a project at `root`, and what it was asked.
#[derive(Default)]
struct Fake {
    root: Option<PathBuf>,
    active: Option<PathBuf>,
    said: Vec<(Level, String)>,
    opened: Vec<PathBuf>,
    terminal: Vec<(String, String)>,
}

impl Host for Fake {
    fn strings(&self) -> &'static Strings {
        Locale::En.strings()
    }
    fn say(&mut self, level: Level, text: String) {
        self.said.push((level, text));
    }
    fn ask_ai(&mut self, _: &str, _: String) -> AiJob {
        unreachable!("no model in these tests")
    }
    fn pick_file(&mut self) -> Option<PathBuf> {
        None
    }
    fn open_scratch(&mut self, _: &str, _: Language) {}
    fn repaint(&self) -> Arc<OnceLock<egui::Context>> {
        Arc::new(OnceLock::new())
    }
    fn answer_view(&self) -> AnswerView {
        unreachable!()
    }
    fn markdown_view(&self) -> MarkdownView {
        unreachable!()
    }
    fn code_view(&self) -> CodeView {
        unreachable!()
    }
    fn root(&self) -> Option<PathBuf> {
        self.root.clone()
    }
    fn active_path(&self) -> Option<PathBuf> {
        self.active.clone()
    }
    fn kept_file(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn journal_paused(&self) -> bool {
        false
    }
    fn set_journal_paused(&mut self, _: bool) {}
    fn excluded(&self) -> Vec<String> {
        Vec::new()
    }
    fn exclude(&self) -> Arc<vyron_filesystem::Exclude> {
        unreachable!()
    }
    fn open_project(&mut self, _: PathBuf) {}
    fn open_file(&mut self, path: PathBuf, _: usize, _: usize) {
        self.opened.push(path);
    }
    fn open_path(&mut self, path: PathBuf) {
        self.opened.push(path);
    }
    fn selected_text(&self) -> Option<String> {
        None
    }
    fn document_text(&self) -> Option<String> {
        None
    }
    fn active_language(&self) -> Option<Language> {
        None
    }
    fn active_title(&self) -> Option<String> {
        None
    }
    fn find_in_file(&mut self, _: String, _: bool, _: bool) {}
    fn focus_editor(&mut self) {}
    fn document_version(&self, _: &Path) -> Option<(u64, u64)> {
        None
    }
    fn document_text_of(&self, _: &Path) -> Option<String> {
        None
    }
    fn replace_document_text(&mut self, _: &Path, _: &str) -> bool {
        false
    }
    fn git_repo(&self) -> Option<vyron_git::Repo> {
        None
    }
    fn history_dir(&self) -> Option<PathBuf> {
        None
    }
    fn is_unsaved(&self, _: &Path) -> bool {
        false
    }
    fn reload_from_disk(&mut self, _: &Path) {}
    fn refresh_explorer(&mut self) {}
    fn run_in_terminal(&mut self, title: String, command: String) {
        self.terminal.push((title, command));
    }
    fn send_http_at_caret(&mut self) {}
}

#[test]
fn the_files_of_a_project_are_found_and_sorted_by_kind() {
    let dir = folder("discover");
    let weights = write(&dir, "models/nora.safetensors", &safetensors());
    let data = write(&dir, "data/train.jsonl", b"{\"text\": \"Nora Petit\"}\n");
    let run = write(&dir, "runs/trainer_state.json", b"{\"log_history\": []}");
    // Not a data set: a JSON file that is neither in `data/` nor named so.
    write(&dir, "package.json", b"{}");
    // Where a project keeps what is not its own.
    write(&dir, "node_modules/x/model.safetensors", &safetensors());
    write(&dir, ".git/model.gguf", b"GGUF");
    write(&dir, "a/b/c/d/e/f/deep.safetensors", &safetensors());
    let (w, d, r) = discover(&dir);
    assert_eq!(w, [weights], "the weights, not those of others or too deep");
    assert_eq!(d, [data]);
    assert_eq!(r, [run]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn opening_the_window_reads_what_the_project_holds() {
    let dir = folder("show");
    let weights = write(&dir, "nora.safetensors", &safetensors());
    write(
        &dir,
        "data/train.jsonl",
        b"{\"text\": \"a\"}\n{\"text\": \"a\"}\n{bad\n",
    );
    write(&dir, "data/valid.jsonl", b"{\"text\": \"a\"}\n");
    write(
        &dir,
        "logs/metrics.csv",
        b"step,loss,eval_loss,learning_rate\n1,2.0,2.1,0.001\n2,1.5,1.7,0.001\n3,1.2,1.6,0.0005\n",
    );
    let mut app = Fake {
        root: Some(dir.clone()),
        ..Default::default()
    };
    let mut s = ModelStudioState::default();
    s.show(&mut app);
    assert!(s.open);
    assert_eq!(
        s.name,
        models::model_name(&dir.file_name().unwrap().to_string_lossy())
    );
    assert_eq!(s.model_path, weights.display().to_string());
    // The data set, its faults and the examples it shares with its
    // validation set.
    let Some(Ok((report, shared))) = &s.data else {
        panic!("{:?}", s.data.is_some())
    };
    assert_eq!(
        report.examples, 2,
        "the line that cannot be read is not one"
    );
    assert_eq!(report.faults.get(&Fault::Invalid), Some(&vec![3]));
    assert_eq!(report.faults.get(&Fault::Duplicate), Some(&vec![2]));
    let (other, lines) = shared.as_ref().unwrap();
    assert!(other.ends_with("data/valid.jsonl"));
    assert_eq!(lines, &[1], "its copy on line 2 is told as a duplicate");
    // The run: its losses shown, the learning rate hidden at first.
    let Some(Ok(run)) = &s.run else { panic!() };
    assert!(run.get("loss").is_some() && run.get("eval_loss").is_some());
    assert!(s.hidden.contains("learning_rate"));
    assert!(!s.hidden.contains("loss"));
    // The weights are read in the background, then taken.
    let start = std::time::Instant::now();
    while s.reading() {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(5));
        s.poll();
    }
    let Some(Ok(model)) = &s.model else { panic!() };
    assert_eq!(model.parameters(), 64);
    assert_eq!(s.precision, Precision::of_dtype("F16").unwrap());
    // The memory tab counts with what the file holds, not the 8 billion
    // parameters it starts with.
    assert_eq!(s.shape.parameters, 64.0);
    assert_eq!(
        s.params,
        models::count(64.0).replace(' ', "").to_ascii_lowercase()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_file_shown_in_the_editor_chooses_the_tab() {
    let dir = folder("active");
    let run = write(
        &dir,
        "trainer_state.json",
        br#"{"log_history": [{"step": 1, "loss": 1.0}]}"#,
    );
    let mut app = Fake {
        active: Some(run.clone()),
        ..Default::default()
    };
    let mut s = ModelStudioState::default();
    s.show(&mut app);
    assert_eq!(s.tab, Tab::Runs);
    assert_eq!(s.run_path, run.display().to_string());
    // A file of weights of a few bytes (a pointer of Git LFS) is not taken.
    let pointer = write(
        &dir,
        "pointer.bin",
        b"version https://git-lfs.github.com/spec/v1\n",
    );
    let mut s = ModelStudioState::default();
    app.active = Some(pointer);
    s.show(&mut app);
    assert_eq!(s.tab, Tab::Model);
    assert!(s.model_path.is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_new_project_is_made_and_opened() {
    let dir = folder("new");
    let mut app = Fake {
        root: Some(dir.clone()),
        ..Default::default()
    };
    let mut s = ModelStudioState {
        name: "Nora Petit's model".into(),
        kit: Kit::Lora,
        ..Default::default()
    };
    s.create_model_project(&mut app);
    assert_eq!(s.name, "nora-petit-s-model");
    let made = dir.join("nora-petit-s-model");
    assert!(made.is_dir());
    assert_eq!(app.opened.len(), 1, "{:?}", app.said);
    assert!(app.opened[0].ends_with(Kit::Lora.main()));
    assert!(s.data_path.ends_with("data/train.jsonl"));
    assert_eq!(app.said[0].0, Level::Info);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_ollama_model_is_built_without_typing_the_path_of_the_project() {
    // A folder named so that its path, typed in the shell between quotes,
    // ended the quote and ran what followed.
    let dir = folder("ollama").join("x\"; touch pwned; \"$(id)");
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = Fake {
        root: Some(dir.clone()),
        ..Default::default()
    };
    let mut s = ModelStudioState {
        name: "nora".into(),
        ..Default::default()
    };
    s.ollama_create(&mut app);
    assert_eq!(
        app.terminal,
        [(
            "ollama create nora".to_owned(),
            "ollama create nora -f Modelfile".to_owned()
        )]
    );
    // The Modelfile of the project made, when there is one.
    write(&dir, "nora/Modelfile", b"FROM llama3.2\n");
    app.terminal.clear();
    s.ollama_create(&mut app);
    assert_eq!(app.terminal[0].1, "ollama create nora -f nora/Modelfile");
    // No name, no command.
    s.name = "!!!".into();
    app.terminal.clear();
    s.ollama_create(&mut app);
    assert!(app.terminal.is_empty());
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn faults_personal_data_and_curves_are_worded() {
    let faults = [
        Fault::Invalid,
        Fault::OtherShape,
        Fault::Empty,
        Fault::Duplicate,
        Fault::BadRole,
        Fault::NoAnswer,
        Fault::Order,
        Fault::TooLong,
        Fault::NoLabel,
    ];
    let personal = [
        Personal::Email,
        Personal::Phone,
        Personal::Card,
        Personal::Iban,
        Personal::Secret,
    ];
    for locale in LOCALES {
        let t = locale.strings();
        for f in faults {
            assert!(!fault_text(t, f).is_empty(), "{f:?} {locale:?}");
        }
        for p in personal {
            assert!(!personal_text(t, p).is_empty(), "{p:?} {locale:?}");
        }
        for safety in [
            Safety::Data,
            Safety::Usual,
            Safety::Unread,
            Safety::Unknown(vec!["torch.nn".into()]),
            Safety::Dangerous(vec!["os.system".into()]),
        ] {
            assert!(!safety_text(t, &safety).is_empty(), "{safety:?} {locale:?}");
        }
    }
    let t = Locale::En.strings();
    assert!(
        safety_text(
            t,
            &Safety::Dangerous(vec!["os.system".into(), "eval".into()])
        )
        .contains("os.system, eval")
    );
    let over = Finding::Overfitting {
        best_step: 120.0,
        best: 0.84321,
        last: 1.2,
    };
    let text = finding_text(t, &over);
    assert!(
        text.contains("120") && text.contains("0.8432") && text.contains("1.2000"),
        "{text}"
    );
    let nan = finding_text(
        t,
        &Finding::NotANumber {
            series: "loss".into(),
            step: 7.0,
        },
    );
    assert!(nan.contains("loss") && nan.contains('7'), "{nan}");
}
