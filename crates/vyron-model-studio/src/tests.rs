//! What each tool of the Model Studio computes from the files it is given:
//! the files of a project it finds, a file of weights read, a data set
//! checked, the curves of a run, a new project and the command that builds
//! it, and the words shown.

use super::*;
use crate::stage::{Folder, Stage};
use vyron_core::Locale;
use vyron_panel::fake::Fake;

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
        s.poll(Locale::En.strings());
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
fn no_project_is_made_in_a_folder_that_is_only_online() {
    let dir = folder("new-online");
    let mut app = Fake::on_part(&dir, &["shop/train.py", "shop/README.md"]);
    let mut s = ModelStudioState {
        name: "shop".into(),
        ..Default::default()
    };
    s.create_model_project(&mut app);
    assert!(!dir.join("shop").exists());
    assert!(app.opened.is_empty());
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
    // ended the quote and ran what followed. Windows has no quote in its
    // names, but all the rest that `cmd` and PowerShell obey.
    let name = if cfg!(windows) {
        "x & echo pwned & $(id) %PATH%"
    } else {
        "x\"; touch pwned; \"$(id)"
    };
    let dir = folder("ollama").join(name);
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

#[test]
fn a_reading_that_stops_unexpectedly_says_so_and_may_start_again() {
    let mut s = ModelStudioState {
        model_job: Some(Task::spawn(
            "vyron-test-lost-reading",
            &Default::default(),
            |_| -> Result<Model, String> { panic!("a bug while reading") },
        )),
        ..Default::default()
    };
    let start = std::time::Instant::now();
    while s.reading() {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(5));
        s.poll(Locale::En.strings());
    }
    let t = Locale::En.strings();
    let Some(Err(e)) = &s.model else { panic!() };
    assert_eq!(e, &fill(t.task_lost, &[&t.ms_inspect]));
    // Not reading any more: the button reads again.
    let dir = folder("lost");
    let path = write(&dir, "model.safetensors", &safetensors());
    s.model_path = path.display().to_string();
    s.inspect_model(&Fake::default());
    assert!(s.reading());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The Model Studio, open in the window of `host`.
fn studio(mut host: Fake) -> Stage<ModelStudioState> {
    let mut view = ModelStudioState::default();
    view.show(&mut host);
    Stage::with(host, view, |ui, view, host, t, colors| {
        view.poll(t);
        window(view, host, &ui.ctx().clone(), t, colors)
    })
}

/// Clicks on a number among the lines of a fault. Its text starts at the
/// left of the row, before what comes first in it: the number is at its end.
#[track_caller]
fn click_line(stage: &mut Stage<ModelStudioState>, line: &str) {
    let placed = stage.placed();
    let (_, place) = placed.iter().find(|(text, _)| text == line).unwrap();
    stage.click_at(place.right_center() - vec2(4.0, 0.0));
}

/// Whether a text on screen is exactly `text`.
fn reads(stage: &Stage<ModelStudioState>, text: &str) -> bool {
    stage.texts().iter().any(|shown| shown == text)
}

/// A model of two layers, 4096 wide: 32 000 words and two square tensors.
fn two_layers() -> Vec<u8> {
    let header = br#"{"__metadata__":{"author":"Nora Petit"},"model.embed_tokens.weight":{"dtype":"BF16","shape":[32000,4096],"data_offsets":[0,1]},"model.layers.0.mlp.weight":{"dtype":"BF16","shape":[4096,4096],"data_offsets":[1,2]},"model.layers.1.mlp.weight":{"dtype":"F32","shape":[4096,4096],"data_offsets":[2,3]}}"#;
    let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
    bytes.extend_from_slice(header);
    bytes.extend([0u8; 3]);
    bytes
}

#[test]
fn the_model_tab_shows_what_a_file_holds_then_the_memory_it_needs() {
    let folder = Folder::with(&[]);
    write(&folder.0, "models/nora.safetensors", &two_layers());
    let mut stage = studio(Fake::on(&folder.0));
    stage.wait(|p| p.view.model.is_some());
    // 131 072 000 parameters and twice 16 777 216.
    stage.assert_shows(&[
        "models/nora.safetensors",
        "Data only: loading it runs no code.",
        "165 M",
        "148 M",
        "17 M",
        "Blocks (3)",
        "model.layers.1",
        "Nora Petit",
    ]);
    stage.click("Work out its memory");
    // Two bytes for each parameter, the cache of 8192 tokens on two layers,
    // and both with what the runtime adds.
    assert_eq!(stage.view().tab, Tab::Memory);
    stage.assert_shows(&["165m", "329 MB", "67.1 MB", "743 MB"]);
}

#[test]
fn a_file_that_would_run_a_command_is_told_and_explained_by_the_model() {
    let folder = Folder::with(&[]);
    write(&folder.0, "models/a.safetensors", &two_layers());
    write(
        &folder.0,
        "models/b.pkl",
        b"cposix\nsystem\n(S'ls'\ntR.cnora\nNet\n.",
    );
    let mut host = Fake::on(&folder.0);
    host.answer = "Do not load this file.".into();
    let mut stage = studio(host);
    stage.wait(|p| p.view.model.is_some());
    stage.assert_hides(&["Dangerous"]);
    stage.click("models/b.pkl");
    stage.wait(|p| !p.view.reading());
    stage.assert_shows(&[
        "Dangerous: loading it would run posix.system. Do not load it.",
        "What the file calls",
        "nora.Net",
    ]);
    stage.assert_hides(&["165 M"]);
    stage.click("Write the model card with AI");
    let asked = stage.host().asked.join("\n");
    assert!(asked.contains("Format: pickle"), "{asked}");
    assert!(asked.contains("would run posix.system"), "{asked}");
    stage.assert_shows(&["Do not load this file."]);
    stage.click("Open in the editor");
    assert_eq!(stage.host().scratch, ["Do not load this file."]);
    assert!(!stage.view().open);
}

#[test]
fn the_memory_tab_counts_again_for_the_size_typed_and_the_precision_chosen() {
    let mut stage = studio(Fake::default());
    stage.click("Memory");
    // 8 billion parameters of 4.5 bits.
    stage.assert_shows(&["4.5 GB", "1.1 GB", "6.3 GB"]);
    stage.write("8b", "70b");
    stage.assert_shows(&["39.4 GB", "1.1 GB", "44.0 GB"]);
    assert!(!reads(&stage, "4.5 GB") && !reads(&stage, "6.3 GB"));
    stage.click("FP16 / BF16");
    stage.assert_shows(&["140 GB", "153 GB"]);
    assert!(!reads(&stage, "39.4 GB"));
    // The table still says the other precisions.
    stage.assert_shows(&["Q4_K_M", "44.0 GB"]);
}

#[test]
fn the_memory_tab_says_what_each_way_to_train_needs() {
    let mut view = ModelStudioState::default();
    let mut host = Fake::default();
    view.show(&mut host);
    // The wheel is turned on each image: the bottom of the tab is in sight.
    let mut stage = Stage::with(host, view, |ui, view, host, t, colors| {
        view.poll(t);
        ui.input_mut(|i| i.smooth_scroll_delta.y = -200.0);
        window(view, host, &ui.ctx().clone(), t, colors)
    });
    stage.click("Memory");
    stage.click("Tokens per batch");
    // 8 billion parameters: sixteen bytes each, or adapters of 0.5 % over
    // the weights in 16 or in 4 bits, and what 2048 tokens keep in between.
    stage.assert_shows(&["143 GB", "20.7 GB", "8.0 GB"]);
}

#[test]
fn the_data_tab_leads_to_the_faulty_lines_and_to_the_leaked_examples() {
    let mut lines: Vec<String> = (1..=40)
        .map(|i| format!("{{\"text\": \"example number {i}\"}}"))
        .collect();
    lines[16] = "{broken".into();
    lines[22] = lines[2].clone();
    lines[28] = "{\"text\": \"write to nora@example.com\"}".into();
    let mut valid: Vec<String> = (1..=35)
        .map(|i| format!("{{\"text\": \"kept aside {i}\"}}"))
        .collect();
    valid[32] = lines[4].clone();
    let folder = Folder::with(&[
        ("data/train.jsonl", &lines.join("\n")),
        ("data/valid.jsonl", &valid.join("\n")),
    ]);
    // As they are in the field: as a person writes them, not as the disk does.
    let data = plain(&folder.0).join("data");
    let (train, valid) = (data.join("train.jsonl"), data.join("valid.jsonl"));
    let mut stage = studio(Fake::on(&folder.0));
    stage.click("Data");
    // The examples that can be read, each figure above its name; 39 is also
    // how many of them are short.
    for figure in [["39", "Examples"], ["2", "To fix"]] {
        assert!(
            stage.texts().windows(2).any(|w| w == figure),
            "{figure:?}: {:?}",
            stage.texts()
        );
    }
    stage.assert_shows(&[
        "Invalid line (unreadable JSON or CSV) · 1",
        "Duplicate · 1",
        "Email addresses · 1",
        "Examples also in valid.jsonl: evaluation would be too optimistic. · 1",
    ]);
    stage.assert_hides(&["No fault found."]);
    // Each line number opens its file there; the window closes.
    for (line, file) in [
        ("17", &train),
        ("23", &train),
        ("29", &train),
        ("33", &valid),
    ] {
        click_line(&mut stage, line);
        assert!(!stage.view().open);
        let row = line.parse::<usize>().unwrap() - 1;
        assert_eq!(stage.host().places.pop(), Some((file.clone(), row, 0)));
        stage.view().open = true;
        stage.draw();
    }
    // Put right, and checked again.
    std::fs::write(&train, "{\"text\": \"one\"}\n{\"text\": \"two\"}\n").unwrap();
    stage.click("Check");
    stage.assert_shows(&["No fault found.", "No example in common with valid.jsonl."]);
    stage.assert_hides(&["Duplicate"]);
}

#[test]
fn the_labels_of_a_table_are_counted_and_told_when_unbalanced() {
    let mut text = String::from("text,label\n");
    for i in 0..41 {
        text.push_str(&format!("good film {i},praise\n"));
    }
    text.push_str("dull film,blame\ndull play,blame\nno opinion,\n");
    let folder = Folder::with(&[("reviews.csv", &text)]);
    let mut host = Fake::on(&folder.0);
    host.picked = Some(folder.0.join("reviews.csv"));
    let mut stage = studio(host);
    stage.click("Data");
    stage.assert_hides(&["Labels"]);
    stage.click("Choose…");
    stage.assert_shows(&["No label · 1", "praise", "blame", "Unbalanced classes"]);
    for count in ["44", "41", "2"] {
        assert!(reads(&stage, count), "{count}: {:?}", stage.texts());
    }
    click_line(&mut stage, "45");
    assert_eq!(
        stage.host().places,
        [(plain(&folder.0).join("reviews.csv"), 44, 0)],
        "the row without a label"
    );
}

#[test]
fn the_training_tab_says_when_to_have_stopped_and_draws_the_curves_chosen() {
    let evals = [2.1, 1.4, 0.9, 1.3, 1.75];
    let log: Vec<String> = (0..5)
        .flat_map(|i| {
            let step = (i + 1) * 10;
            let loss = 2.0 - f64::from(i) * 0.4;
            [
                format!("{{\"step\": {step}, \"loss\": {loss:.1}, \"learning_rate\": 0.0002}}"),
                format!("{{\"step\": {step}, \"eval_loss\": {}}}", evals[i as usize]),
            ]
        })
        .collect();
    let state = format!("{{\"log_history\": [{}]}}", log.join(",\n"));
    let folder = Folder::with(&[("out/trainer_state.json", &state)]);
    let mut stage = studio(Fake::on(&folder.0));
    stage.click("Training");
    stage.assert_shows(&[
        "out/trainer_state.json",
        "best at step 30 (0.9000) and rises to 1.7500",
        "the loss goes from 2.0000 to 0.4000",
        "● loss",
        "● learning_rate",
        // The scale of the two losses, and the steps.
        "2.100",
        "0.400",
        "step 10",
    ]);
    assert!(reads(&stage, "50"), "the last step");
    // Without the validation loss, the scale is that of the other.
    stage.click("● eval_loss");
    assert!(reads(&stage, "2.000") && reads(&stage, "0.400"));
    assert!(!reads(&stage, "2.100"));
    // And with neither, there is no scale of losses.
    stage.click("● loss");
    assert!(!reads(&stage, "2.000") && !reads(&stage, "0.400"));
    stage.assert_hides(&["step 10"]);
    stage.click("● learning_rate");
    stage.assert_shows(&["step 10"]);
}

#[test]
fn a_new_project_is_chosen_named_and_written() {
    let folder = Folder::with(&[]);
    let mut stage = studio(Fake::on(&folder.0));
    stage.click("New project");
    let proposed = stage.view().name.clone();
    stage.write(&proposed, "Nora Film Critic");
    stage.assert_shows(&["Will be made in the project's nora-film-critic/ folder."]);
    stage.click("scikit-learn");
    stage.assert_hides(&["ollama create"]);
    stage.click("Create");
    let made = folder.0.join("nora-film-critic");
    let main = made.join("train.py");
    assert_eq!(stage.host().places, [(main.clone(), 0, 0)]);
    assert!(main.is_file() && made.join("data.csv").is_file());
    let said = stage.host().said.pop().unwrap();
    assert_eq!(
        said,
        (
            Level::Info,
            format!(
                "Project nora-film-critic (scikit-learn) made in {}.",
                readable(&made)
            )
        )
    );
    // The same name again: what is there is not written over.
    std::fs::write(&main, "mine").unwrap();
    stage.click("Create");
    assert_eq!(stage.host().said.pop().unwrap().0, Level::Error);
    assert_eq!(std::fs::read_to_string(&main).unwrap(), "mine");
    // A model of Ollama is built in the terminal.
    stage.click("Ollama Modelfile");
    stage.click("ollama create");
    assert_eq!(
        stage.host().terminal,
        [(
            "ollama create nora-film-critic".to_owned(),
            "ollama create nora-film-critic -f Modelfile".to_owned()
        )]
    );
}

/// A ZIP of these entries, stored as Keras writes them; an entry said to
/// be compressed only has its method changed.
fn zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let (mut bytes, mut directory) = (Vec::new(), Vec::new());
    for (name, data, compressed) in entries {
        let offset = bytes.len() as u32;
        // Version, flags, method, date and time, checksum, sizes, name.
        let mut entry = vec![20, 0, 0, 0, u8::from(*compressed) * 8, 0];
        entry.extend([0; 8]);
        entry.extend((data.len() as u32).to_le_bytes());
        entry.extend((data.len() as u32).to_le_bytes());
        entry.extend((name.len() as u16).to_le_bytes());
        entry.extend([0; 2]);
        bytes.extend(b"PK\x03\x04");
        bytes.extend(&entry);
        bytes.extend(name.as_bytes());
        bytes.extend(*data);
        directory.extend(b"PK\x01\x02\x14\x00");
        directory.extend(&entry);
        directory.extend([0; 10]);
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let start = bytes.len() as u32;
    let count = (entries.len() as u16).to_le_bytes();
    bytes.extend(&directory);
    bytes.extend(b"PK\x05\x06\x00\x00\x00\x00");
    bytes.extend([count, count].concat());
    bytes.extend((directory.len() as u32).to_le_bytes());
    bytes.extend(start.to_le_bytes());
    bytes.extend([0; 2]);
    bytes
}

/// What starts an HDF5 file: its signature and the version of its first
/// block.
const HDF5: &[u8] = b"\x89HDF\r\n\x1a\n\x00\x00\x00\x00\x00\x08\x08\x00";

/// A `.keras` file with one more layer in its configuration.
fn keras(layer: &str, compressed: bool) -> Vec<u8> {
    let config = format!(
        r#"{{"module": "keras", "class_name": "Sequential", "config": {{"name": "nora", "layers": [{{"module": "keras.layers", "class_name": "Dense", "config": {{"units": 3, "activation": "relu", "kernel_initializer": {{"module": "keras.initializers", "class_name": "GlorotUniform", "config": {{"seed": null}}, "registered_name": null}}}}, "registered_name": null}}{layer}]}}, "registered_name": null}}"#
    );
    zip(&[
        ("metadata.json", br#"{"keras_version": "3.16.0"}"#, false),
        ("config.json", config.as_bytes(), compressed),
        ("model.weights.h5", HDF5, false),
    ])
}

const LAMBDA: &str = r#", {"module": "keras.layers", "class_name": "Lambda", "config": {"name": "twice", "function": {"class_name": "__lambda__", "config": {"code": "4wEA"}}}, "registered_name": null}"#;

#[test]
fn a_keras_file_is_told_as_one_and_its_lambda_only_when_it_holds_one() {
    let folder = Folder::with(&[]);
    for (name, bytes) in [
        ("a.keras", keras("", false)),
        ("b.keras", keras(LAMBDA, false)),
        ("c.keras", keras(LAMBDA, true)),
        ("d.h5", HDF5.to_vec()),
    ] {
        write(&folder.0, &format!("models/{name}"), &bytes);
    }
    let mut stage = studio(Fake::on(&folder.0));
    stage.wait(|p| p.view.model.is_some());
    let not_pytorch = ["PyTorch (zip)", "A pickle", "torch.load"];
    stage.assert_shows(&["Keras (.keras)", "Data only: loading it runs no code."]);
    stage.assert_hides(&not_pytorch);
    stage.assert_hides(&["Lambda"]);
    stage.click("models/b.keras");
    stage.wait(|p| !p.view.reading());
    stage.assert_shows(&["Keras (.keras)", "uses Python code of its own: Lambda."]);
    stage.assert_hides(&not_pytorch);
    // A configuration that is not read, or an HDF5 file, may hold one: it is
    // neither said to be there nor to be absent.
    for (file, format) in [
        ("models/c.keras", "Keras (.keras)"),
        ("models/d.h5", "Keras / HDF5"),
    ] {
        stage.click(file);
        stage.wait(|p| !p.view.reading());
        stage.assert_shows(&[
            format,
            "cannot be told: a Keras model can hold a Lambda layer",
        ]);
        stage.assert_hides(&not_pytorch);
        stage.assert_hides(&["Data only"]);
    }
}

#[test]
fn what_a_keras_file_names_outside_keras_is_told() {
    let dir = folder("keras");
    let safety = |name: &str, bytes: &[u8]| {
        let model = models::inspect(&write(&dir, name, bytes))?;
        Ok::<_, String>((model.format, model.safety))
    };
    let named = |module: &str, class: &str, config: &str| {
        format!(r#", {{"module": {module}, "class_name": "{class}", "config": {config}}}"#)
    };
    // Its own class, a function of an old version (`builtins`), a file it
    // would fetch, and a command.
    for (module, class, config, expected) in [
        (
            r#""nora.layers""#,
            "Net",
            "{}",
            Safety::KerasCode(vec!["nora.layers.Net".into()]),
        ),
        ("null", "Net", "{}", Safety::Data),
        (
            r#""builtins""#,
            "__lambda__",
            "{}",
            Safety::KerasCode(vec!["Lambda".into()]),
        ),
        (r#""builtins""#, "function", r#""my_loss""#, Safety::Data),
        (
            r#""keras.utils""#,
            "function",
            r#""get_file""#,
            Safety::KerasCode(vec!["keras.utils.get_file".into()]),
        ),
        (
            r#""os""#,
            "function",
            r#""system""#,
            Safety::Dangerous(vec!["os.system".into()]),
        ),
    ] {
        let bytes = keras(&named(module, class, config), false);
        let found = safety("a.keras", &bytes);
        assert_eq!(found, Ok((models::Format::KerasZip, expected)));
    }
    // Known by what it holds, whatever its name; not when a pickle is there.
    let plain = keras("", false);
    let found = safety("a.bin", &plain);
    assert_eq!(found, Ok((models::Format::KerasZip, Safety::Data)));
    let both = zip(&[
        ("config.json", b"{}", false),
        ("a/data.pkl", b"cos\nsystem\n(S'ls'\ntR.", false),
    ]);
    let found = safety("b.bin", &both).unwrap();
    assert_eq!(found.1, Safety::Dangerous(vec!["os.system".into()]));
    // Not by its name alone: a pointer of Git LFS holds no model.
    for name in ["a.h5", "b.keras"] {
        assert!(safety(name, b"version https://git-lfs.github.com/spec/v1\n").is_err());
    }
    // An HDF5 file may start with a block of its own.
    let found = safety("b.h5", &[&[0; 1024], HDF5].concat()).unwrap();
    assert_eq!(found, (models::Format::Keras, Safety::KerasUnread));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn json_arrays_are_compared_by_example_and_lead_to_their_lines() {
    let folder = Folder::with(&[
        (
            "data/train.json",
            "[\n  {\n    \"text\": \"one\"\n  },\n  {\n    \"text\": \"two\"\n  },\n  {\n    \"text\": \"\"\n  }\n]\n",
        ),
        (
            "data/valid.json",
            "[\n  {\n    \"text\": \"three\"\n  }\n]\n",
        ),
    ]);
    let mut stage = studio(Fake::on(&folder.0));
    stage.click("Data");
    stage.assert_shows(&["Empty example · 1", "No example in common with valid.json."]);
    // The empty example starts on the eighth line.
    click_line(&mut stage, "8");
    let place = (plain(&folder.0).join("data").join("train.json"), 7, 0);
    assert_eq!(stage.host().places, [place]);
}

#[test]
fn the_lines_of_a_check_lead_to_the_file_checked_not_to_the_one_typed_since() {
    let folder = Folder::with(&[("data/train.jsonl", "{\"text\": \"one\"}\n{broken\n")]);
    let mut stage = studio(Fake::on(&folder.0));
    stage.click("Data");
    let train = plain(&folder.0).join("data").join("train.jsonl");
    let typed = folder.0.join("other.jsonl").display().to_string();
    stage.write(&train.display().to_string(), &typed);
    assert_eq!(stage.view().data_path, typed);
    click_line(&mut stage, "2");
    assert_eq!(stage.host().places, [(train, 1, 0)]);
}

#[test]
fn a_loss_that_becomes_infinite_is_not_said_to_be_nan() {
    let text = r#"{"log_history": [{"step": 1, "loss": 2.0}, {"step": 2, "loss": Infinity}]}"#;
    let folder = Folder::with(&[("out/trainer_state.json", text)]);
    let mut stage = studio(Fake::on(&folder.0));
    stage.click("Training");
    stage.assert_shows(&["loss becomes infinite at step 2"]);
    stage.assert_hides(&["NaN"]);
}

#[test]
fn the_note_on_lora_tells_the_share_of_the_weights_that_is_counted() {
    let shape = ModelStudioState::default().shape;
    // Without activations: 16 bytes for each parameter trained.
    let state = models::training(&shape, Training::Lora, 0).extra;
    let share = state / 16.0 / shape.parameters * 100.0;
    // Adapters of rank 16, as the LoRA kit makes them, on each layer of
    // Llama 3.1 8B: q, o, k, v, then the three of its feed-forward network.
    let sides = 2 * (4096 + 4096) + 2 * (4096 + 1024) + 3 * (4096 + 14336);
    let real = f64::from(16 * sides * 32) / 8.03e9 * 100.0;
    assert!((share - real).abs() < 0.05, "{share} {real}");
    for locale in LOCALES {
        let note = locale.strings().ms_memory_note.replace(',', ".");
        assert!(note.contains(&format!(" {share:.1} %")), "{note}");
    }
}

#[test]
fn examples_of_the_same_line_share_one_link() {
    // Three empty examples on the first line, then one on each of twelve
    // more: thirteen lines, of which twelve have a link.
    let mut text = r#"[{"text": ""}, {"text": ""}, {"text": ""}"#.to_owned();
    text.push_str(&",\n{\"text\": \"\"}".repeat(12));
    text.push(']');
    let folder = Folder::with(&[("data/train.json", &text)]);
    let mut stage = studio(Fake::on(&folder.0));
    stage.click("Data");
    let links = |stage: &Stage<ModelStudioState>| {
        let shown = stage.texts();
        let at = shown.iter().position(|s| s == "Empty example · 15");
        shown[at.unwrap() + 1..][..13].to_vec()
    };
    let mut expected: Vec<String> = (1..=12).map(|l| l.to_string()).collect();
    expected.push("…".into());
    assert_eq!(links(&stage), expected);
}

#[test]
fn a_report_goes_with_the_file_it_is_about() {
    let dir = folder("stale");
    let first = write(&dir, "data/first.jsonl", b"{bad\n");
    let second = write(&dir, "data/second.jsonl", b"{\"text\": \"Nora Petit\"}\n");
    let state = |loss: &str| format!(r#"{{"log_history": [{{"step": 1, "{loss}": 1.0}}]}}"#);
    let run = write(&dir, "a/trainer_state.json", state("loss").as_bytes());
    let other = write(&dir, "b/trainer_state.json", state("eval_loss").as_bytes());
    let weights = write(&dir, "nora.safetensors", &safetensors());
    let t = Locale::En.strings();
    let mut stage = studio(Fake {
        root: Some(dir.clone()),
        active: Some(first.clone()),
        ..Default::default()
    });
    let show = |stage: &mut Stage<ModelStudioState>, path: &Path| {
        stage.host().active = Some(path.to_path_buf());
        stage.wait(|p| {
            p.view.show(&mut p.host);
            true
        });
    };
    let bad = fault_text(t, Fault::Invalid);
    let told = |file: &str| format!("These results are those of {file}.");
    stage.assert_shows(&[bad]);
    stage.assert_hides(&["These results"]);
    // Another file named in the field: the report before says whose it is.
    let name = first.display().to_string();
    stage.write(&name, &second.display().to_string());
    stage.assert_shows(&[bad, &told("first.jsonl")]);
    stage.write(&second.display().to_string(), &name);
    stage.assert_hides(&["These results"]);
    // Opened again on another file, it is that one that is read.
    show(&mut stage, &second);
    stage.assert_hides(&[bad, "These results"]);
    stage.assert_shows(&[t.ms_examples, t.ms_data_clean]);

    // The curves of a run, the same.
    show(&mut stage, &run);
    assert!(
        stage
            .view()
            .run
            .as_ref()
            .is_some_and(|r| { r.as_ref().is_ok_and(|r| r.get("loss").is_some()) })
    );
    show(&mut stage, &other);
    assert!(
        stage
            .view()
            .run
            .as_ref()
            .is_some_and(|r| { r.as_ref().is_ok_and(|r| r.get("eval_loss").is_some()) })
    );
    stage.write(&other.display().to_string(), &run.display().to_string());
    stage.assert_shows(&[&told("trainer_state.json")]);
    // And what a file of weights holds.
    show(&mut stage, &weights);
    stage.wait(|p| !p.view.reading());
    stage.assert_hides(&["These results"]);
    let missing = dir.join("other.safetensors").display().to_string();
    stage.write(&weights.display().to_string(), &missing);
    stage.assert_shows(&[&told("nora.safetensors")]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_files_of_a_project_left_are_not_proposed_in_the_next_one() {
    let (first, second, elsewhere) = (folder("left"), folder("next"), folder("elsewhere"));
    write(&first, "nora.safetensors", &safetensors());
    write(&first, "data/train.jsonl", b"{\"text\": \"a\"}\n");
    write(&first, "logs/metrics.csv", b"step,loss\n1,2.0\n2,1.5\n");
    let weights = write(&second, "petit.safetensors", &safetensors());
    let mut app = Fake::on(&first);
    let mut s = ModelStudioState::default();
    s.show(&mut app);
    assert!(s.reading() && s.data.is_some() && s.run.is_some());
    s.leave(&first);
    assert!(!s.reading(), "nobody waits for it any more");
    app.root = Some(second.clone());
    s.show(&mut app);
    assert_eq!(s.model_path, weights.display().to_string());
    let name = second.file_name().unwrap().to_string_lossy();
    assert_eq!(s.name, models::model_name(&name));
    assert_eq!((s.data_path.as_str(), s.run_path.as_str()), ("", ""));
    assert!(s.data.is_none() && s.run.is_none());
    // A file picked elsewhere is the choice of the person.
    let picked = write(&elsewhere, "shared.safetensors", &safetensors());
    s.model_path = picked.display().to_string();
    s.leave(&second);
    assert_eq!(s.model_path, picked.display().to_string());
    assert!(s.found.0.is_empty());
    for dir in [first, second, elsewhere] {
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
