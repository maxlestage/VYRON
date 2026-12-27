//! The large files kept apart (Git LFS) of an online project: the page in
//! place of the small text that stands for one, and its download, against a
//! host and a storage on this computer.

use super::online::{
    Bench, Window, click, close, drawn, host, made_up_token, message, press, sees, with_token,
};
use super::online_parts::{caret_at, go_to_file, row, run, text, unfold};
use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::kittest::Queryable;
use files::{Files, Reply, http};
use host::{Folder, Host, Server, can_serve, told};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};
use vyron_core::CommandId;
use vyron_git::online::{Access, Address, Pointer, Secret};
use vyron_settings::MemoryVault;

#[path = "../../../vyron-forge/tests/lfs/files.rs"]
#[allow(dead_code)]
mod files;

const FILM: &str = "media/film.bin";
const PHOTO: &str = "media/photo.png";
const PLAN: &str = "media/plan.bin";
const PAGE: &str = "Large file kept apart (Git LFS)";
/// In the address of the storage: whoever has it has the file.
const SIGNED: &str = "signature-5b2e";
/// In the header the host gives for the storage.
const GIVEN: &str = "given-71ac";
const BATCH: &str = "/info/lfs/objects/batch";

// ── The log ─────────────────────────────────────────────────────────────

static LOG: Mutex<String> = Mutex::new(String::new());

/// Keeps what VYRON, and the HTTP client, write to the log.
struct Log;

impl tracing::field::Visit for Log {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
        log.push_str(&format!("{}={value:?}\n", field.name()));
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, of: &tracing::Metadata<'_>) -> bool {
        let level = *of.level() <= tracing::Level::DEBUG;
        level && (of.target().starts_with("vyron") || of.target().starts_with("ureq"))
    }

    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        span.record(&mut Log);
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, values: &tracing::span::Record<'_>) {
        values.record(&mut Log);
    }

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        event.record(&mut Log);
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

// ── The project ─────────────────────────────────────────────────────────

/// A project with large files, its host, and the storage it sends to.
struct Large {
    bench: Bench,
    server: Server,
    storage: Files,
    token: String,
}

fn film() -> Vec<u8> {
    (0..300_000_u32).map(|n| (n * 7 % 251) as u8).collect()
}

/// A picture of four red points, longer than a pointer can be.
fn photo() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let picture = image::RgbImage::from_fn(40, 40, |x, y| {
        image::Rgb([200, (x * 37 + y * 101) as u8, (x * y) as u8])
    });
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn plan() -> Vec<u8> {
    b"First line\nSecond line\nThird line\n".to_vec()
}

fn pointer(content: &[u8]) -> Pointer {
    Pointer::new(&vyron_update::sha256(content), content.len() as u64).unwrap()
}

impl Large {
    fn new(name: &str) -> Large {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            let _ = tracing::subscriber::set_global_default(Log);
        });
        let texts = [film(), photo(), plan()].map(|content| pointer(&content).text());
        let transformed = texts[0].replacen("\noid", "\next-0-pack sha256:4d7a\noid", 1);
        let files: [(&str, &[u8]); 8] = [
            (
                ".gitattributes",
                b"*.bin filter=lfs -text\n*.png filter=lfs -text\n",
            ),
            ("START.md", b"# App\n\n[film](media/film.bin)\n"),
            ("src/lib.rs", b"// See media/film.bin:1:1.\n// And media/plan.bin:2:4.\n// And src/long.rs:2:4.\n"),
            (FILM, texts[0].as_bytes()),
            (PHOTO, texts[1].as_bytes()),
            (PLAN, texts[2].as_bytes()),
            ("media/packed.bin", transformed.as_bytes()),
            // As long as a pointer, and an ordinary file.
            ("src/long.rs", LONG.as_bytes()),
        ];
        let bench = Bench {
            host: Host::new(name, &files),
            place: Folder::new(name),
            vault: Arc::new(MemoryVault::default()),
            watched: None,
        };
        let token = made_up_token();
        Large {
            server: Server::new(&bench.host, "git", &token),
            storage: Files::new(),
            token,
            bench,
        }
    }

    /// A window with the whole project.
    fn opened(&self) -> Window {
        with_token(&self.bench, &self.server, &self.token)
    }

    fn at(&self, file: &str) -> PathBuf {
        self.bench.folder().join(file)
    }

    /// The host answers this to those who ask where a file is.
    fn batch(&self, answer: impl Fn() -> Vec<u8> + Send + 'static) {
        self.server.also(move |head| {
            let line = head.lines().next().unwrap();
            (line.starts_with("POST ") && line.contains(BATCH)).then(&answer)
        });
    }

    /// The host sends to the storage for this content.
    fn sends(&self, content: &[u8]) {
        let pointer = pointer(content);
        let href = self.storage.url(&format!("film?{SIGNED}"));
        let link = json!({ "href": href, "header": { "X-Given": GIVEN } });
        let object = json!({
            "oid": pointer.oid(), "size": pointer.size(), "authenticated": true,
            "actions": { "download": link },
        });
        let answer = json!({ "transfer": "basic", "objects": [object] }).to_string();
        let kind = "Content-Type: application/vnd.git-lfs+json\r\n";
        self.batch(move || http(200, kind, answer.as_bytes()));
    }

    /// The same, and the storage has it.
    fn gives(&self, content: &[u8]) {
        self.sends(content);
        self.storage.gives(http(200, "", content));
    }

    /// The storage gives the beginning, and nothing more.
    fn stalls(&self, content: &[u8]) {
        self.sends(content);
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            content.len()
        );
        let start = [head.as_bytes(), &content[..content.len() / 2]].concat();
        self.storage.set(move |_| Reply::Stalls(start.clone()));
    }

    /// How many times the host was asked where a file is.
    fn asked(&self) -> usize {
        let seen = self.server.seen();
        seen.iter().filter(|s| s.line.contains(BATCH)).count()
    }

    /// Nothing that opens a door is on the screen, in a message or in the log.
    #[track_caller]
    fn quiet(&self, h: &Window) {
        let log = LOG.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let shown = format!("{}{}{log}", drawn(h), message(h));
        let storage = self.storage.address.to_string();
        for secret in [&*self.token, SIGNED, GIVEN, &storage] {
            assert!(!shown.contains(secret), "{secret}");
        }
    }

    /// What stands for this file is as it was, nothing else is left, and
    /// nothing seems changed.
    #[track_caller]
    fn untouched(&self, file: &str, content: &[u8]) {
        let there = std::fs::read(self.at(file)).unwrap();
        assert_eq!(String::from_utf8_lossy(&there), pointer(content).text());
        self.clean();
    }

    #[track_caller]
    fn clean(&self) {
        let folder = self.bench.folder();
        let status = told(&self.bench.host.home.0, &folder, &["status", "--short"]);
        assert_eq!(status, "");
        let kept = folder.parent().unwrap().join("vyron-git/vyron-large/tmp");
        let left = std::fs::read_dir(kept).map_or(0, |dir| dir.count());
        assert_eq!(left, 0, "what was received in part");
    }
}

const LONG: &str = "// As many bytes as the small text of a large file can have, to be looked at.\n\
                    // The second line is here for the length, and the caret.\npub fn long() {}\n";

/// The page is there in place of an editor and of a picture.
#[track_caller]
fn on_page(h: &Window, name: &str, how: &str) {
    assert!(sees(h, PAGE), "{how}: {} {}", message(h), drawn(h));
    assert!(sees(h, name), "{how}");
    assert!(h.state().active_document().is_none(), "{how}");
    assert!(h.state().files.image.path.is_none(), "{how}");
    let of_it = |d: &vyron_ui::Document| d.path.as_ref().is_some_and(|p| p.ends_with(name));
    assert!(!h.state().documents().iter().any(of_it), "{how}");
    assert!(!drawn(h).contains("oid sha256"), "{how}");
}

fn open(h: &mut Window, path: &Path) {
    h.state_mut().open_path(path.to_path_buf());
    settle(h);
}

fn starts(h: &mut Window) {
    h.get_by_role_and_label(Role::Button, "Download").click();
    h.run_steps(2);
}

fn download(h: &mut Window) {
    starts(h);
    settle(h);
}

/// Follows the path on a line of `src/lib.rs`: it leads to a place in a file.
fn follow(h: &mut Window, large: &Large, line: usize) {
    open(h, &large.at("src/lib.rs"));
    caret_at(h, line, 12);
    run(h, CommandId::OpenLink);
}

/// Waits while something is held.
#[track_caller]
fn until_sees(h: &mut Window, text: &str) {
    let start = Instant::now();
    while !sees(h, text) {
        assert!(start.elapsed() < Duration::from_secs(20), "{}", drawn(h));
        wait(h, 20);
    }
}

// ── The page ────────────────────────────────────────────────────────────

#[test]
fn what_stands_for_a_large_file_is_never_shown_as_the_file() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-page");
    let mut h = large.opened();
    let path = large.at(FILM);

    // A click on its row, then two.
    unfold(&mut h, "media");
    for how in ["a click", "two clicks"] {
        row(&h, "film.bin").click();
        settle(&mut h);
        on_page(&h, "film.bin", how);
    }
    // Its size, and what brings it.
    let size = h.state().strings().size(300_000);
    let sentence = format!("{PAGE}: {size}. It has not been downloaded yet.");
    assert!(sees(&h, &sentence), "{}", drawn(&h));
    assert!(sees(&h, "media/film.bin"));
    assert!(
        h.query_by_role_and_label(Role::Button, "Download")
            .is_some()
    );
    assert!(!sees(&h, "Download its folder"));
    run(&mut h, CommandId::Save);
    on_page(&h, "film.bin", "saved");
    run(&mut h, CommandId::CloseTab);
    assert!(!sees(&h, PAGE));

    // As the palette or a tool do; a picture is not in the viewer.
    open(&mut h, &path);
    on_page(&h, "film.bin", "opened by its path");
    open(&mut h, &large.at(PHOTO));
    on_page(&h, "photo.png", "a picture");
    // Both have a tab.
    assert!(sees(&h, "film.bin · Online only"), "{}", drawn(&h));
    run(&mut h, CommandId::PreviousTab);
    on_page(&h, "film.bin", "the tab before");
    run(&mut h, CommandId::CloseAllTabs);
    assert!(!sees(&h, PAGE));

    go_to_file(&mut h, "film");
    h.key_press(Key::Enter);
    h.run_steps(2);
    settle(&mut h);
    on_page(&h, "film.bin", "Go to File");
    run(&mut h, CommandId::CloseTab);

    // A link of a page, and a path in the code.
    for (file, line, column, command) in [
        ("START.md", 2, 3, CommandId::GoToDefinition),
        ("src/lib.rs", 0, 12, CommandId::OpenLink),
    ] {
        open(&mut h, &large.at(file));
        caret_at(&mut h, line, column);
        run(&mut h, command);
        on_page(&h, "film.bin", file);
        run(&mut h, CommandId::CloseTab);
        let shown = h.state().active_document().unwrap();
        assert!(shown.path.as_ref().unwrap().ends_with(file), "{file}");
    }

    // A result of the search, that reads what is on the disk.
    run(&mut h, CommandId::FindInProject);
    h.event(Event::Text("size 300000".into()));
    h.run_steps(2);
    settle(&mut h);
    let stands = pointer(&film()).text();
    let line = stands.lines().last().unwrap();
    (h.query_all_by_label_contains(line).last().unwrap()).click();
    settle(&mut h);
    on_page(&h, "film.bin", "a result of the search");
    run(&mut h, CommandId::ShowExplorer);

    run(&mut h, CommandId::CloseAllTabs);

    // An ordinary file of that length is opened as the others are, where a
    // search or a link leads.
    follow(&mut h, &large, 2);
    assert_eq!(text(&h), LONG);
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.caret_position(), (1, 3));
    run(&mut h, CommandId::CloseAllTabs);
    h.state_mut().open_path_preview(large.at("src/lib.rs"));
    settle(&mut h);
    assert!(h.state().active_document().unwrap().preview);
    h.state_mut().open_path_preview(large.at("src/long.rs"));
    settle(&mut h);
    assert!(!sees(&h, PAGE));
    large.untouched(FILM, &film());
    large.quiet(&h);
}

#[test]
fn a_page_is_a_preview_as_a_document_is() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-preview");
    let mut h = large.opened();
    h.state_mut().open_path_preview(large.at("src/lib.rs"));
    settle(&mut h);
    h.state_mut().open_path_preview(large.at(FILM));
    settle(&mut h);
    on_page(&h, "film.bin", "a preview");
    assert!(h.state().documents().is_empty(), "one preview at a time");
    h.state_mut().open_path_preview(large.at(PHOTO));
    settle(&mut h);
    on_page(&h, "photo.png", "another");
    assert!(!sees(&h, "film.bin · Online only"));
    h.state_mut().open_path_preview(large.at("src/long.rs"));
    settle(&mut h);
    assert_eq!(text(&h), LONG);
    assert!(!sees(&h, "photo.png · Online only"));
}

#[test]
fn the_arrows_of_the_viewer_do_not_show_what_stands_for_a_picture() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-arrows");
    let mut h = large.opened();
    std::fs::write(large.at("media/mine.png"), photo()).unwrap();
    open(&mut h, &large.at("media/mine.png"));
    assert!(h.state().files.image.image.is_some());
    h.key_press(Key::ArrowRight);
    h.run_steps(2);
    settle(&mut h);
    on_page(&h, "photo.png", "the next picture");
}

#[test]
fn a_large_file_a_program_transforms_has_no_button() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-program");
    let mut h = large.opened();
    open(&mut h, &large.at("media/packed.bin"));
    on_page(&h, "packed.bin", "opened");
    assert!(sees(&h, "A program must transform this large file"));
    assert!(
        h.query_by_role_and_label(Role::Button, "Download")
            .is_none()
    );
}

#[test]
fn the_pages_of_last_time_come_back_and_so_does_the_split() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-session");
    let mut h = large.opened();
    open(&mut h, &large.at("src/lib.rs"));
    open(&mut h, &large.at("src/long.rs"));
    caret_at(&mut h, 1, 4);
    run(&mut h, CommandId::SplitEditor);
    open(&mut h, &large.at(PHOTO));
    open(&mut h, &large.at(FILM));
    on_page(&h, "film.bin", "opened");
    h.state_mut().quit();
    h.run_steps(2);
    drop(h);

    let mut h = large.bench.again();
    on_page(&h, "film.bin", "the session of last time");
    assert!(sees(&h, "photo.png · Online only"));
    let names: Vec<String> = h.state().documents().iter().map(|d| d.title()).collect();
    assert_eq!(names, ["lib.rs", "long.rs"]);
    assert_eq!(h.state().documents()[1].buffer.caret_position(), (1, 4));
    // Closed, the documents are there again.
    run(&mut h, CommandId::CloseAllTabs);
    assert!(!sees(&h, PAGE));
}

// ── Once here ───────────────────────────────────────────────────────────

#[test]
fn a_file_takes_the_place_of_its_page_once_it_is_here() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-here");
    let mut h = large.opened();
    // The Git view counts those that are not here.
    let to_download = |h: &mut Window, count: usize| {
        run(h, CommandId::ShowGit);
        let says = format!("Large files to download when needed (Git LFS): {count}");
        assert!(sees(h, &says), "{}", drawn(h));
        run(h, CommandId::ShowExplorer);
    };
    to_download(&mut h, 4);

    // A picture is shown.
    large.gives(&photo());
    open(&mut h, &large.at(PHOTO));
    download(&mut h);
    let shown = h.state().files.image.path.clone();
    assert!(shown.is_some_and(|p| p.ends_with(PHOTO)), "{}", message(&h));
    let read = h.state().files.image.image.as_ref();
    assert_eq!(read.map(|i| (i.width, i.height)), Some((40, 40)));
    assert!(!sees(&h, PAGE));
    assert!(std::fs::read(large.at(PHOTO)).unwrap() == photo());
    large.quiet(&h);
    close(&mut h);

    // A text is edited, the caret where a link led.
    large.gives(&plan());
    follow(&mut h, &large, 1);
    on_page(&h, "plan.bin", "opened");
    download(&mut h);
    assert_eq!(text(&h), String::from_utf8(plan()).unwrap());
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.caret_position(), (1, 3));
    assert_eq!(h.state().dirty_count(), 0);

    // One too large for the editor, as VYRON says today; the page goes.
    large.gives(&film());
    open(&mut h, &large.at(FILM));
    download(&mut h);
    assert!(!sees(&h, PAGE), "{}", message(&h));
    assert!(std::fs::read(large.at(FILM)).unwrap() == film());
    close(&mut h);

    // Only the one that needs a program is left.
    to_download(&mut h, 1);
    // The project has nothing to publish for it.
    large.clean();
    let title = h.state().title().to_owned();
    assert!(!title.contains("unpublished"), "{title}");
    // Opened again, nothing is asked any more.
    let asked = large.asked();
    open(&mut h, &large.at(PHOTO));
    assert!(h.state().files.image.path.is_some());
    assert_eq!(large.asked(), asked);
    large.quiet(&h);
}

#[test]
fn a_large_file_of_a_folder_not_downloaded_comes_in_two_steps() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-light");
    let mut h = large.bench.window();
    let address = Address::parse(&large.server.url("app.git")).unwrap();
    let access = Access::token(&address, None, Secret::new(&large.token).unwrap()).unwrap();
    large.server.open_to_all();
    (h.state_mut())
        .open_online_light(&address, "main", &["src".into()], &access)
        .unwrap();
    settle(&mut h);
    large.gives(&plan());
    let plan_file = large.at(PLAN);
    open(&mut h, &plan_file);
    assert!(sees(&h, "Its content is not on this computer yet."));
    // Only what stands for it is in the project: its size is known then.
    download(&mut h);
    on_page(&h, "plan.bin", "the first step");
    assert_eq!(large.asked(), 0);
    download(&mut h);
    assert_eq!(text(&h), String::from_utf8(plan()).unwrap());
    assert!(!large.at(FILM).exists(), "nothing else came");
    large.quiet(&h);
}

// ── While it comes ──────────────────────────────────────────────────────

#[test]
fn a_download_says_where_it_is_and_stops_at_once() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-stop");
    let mut h = large.opened();
    large.stalls(&film());
    open(&mut h, &large.at(FILM));
    starts(&mut h);
    let t = h.state().strings();
    let whole = t.size(300_000);
    until_sees(&mut h, &format!(" of {whole}"));
    let half = format!("{} of {whole}", t.size(150_000));
    until_sees(&mut h, &half);
    large.quiet(&h);
    assert!(
        h.query_by_role_and_label(Role::Button, "Download")
            .is_none()
    );

    // The same file asked again, and another one: a single request.
    run_steps_open(&mut h, &large.at(PHOTO));
    on_page(&h, "photo.png", "meanwhile");
    // Above the explorer, while its page is not shown.
    assert!(
        sees(&h, &format!("media/film.bin · {half}")),
        "{}",
        drawn(&h)
    );
    starts(&mut h);
    assert!(message(&h).contains("still working"), "{}", message(&h));
    run_steps_open(&mut h, &large.at(FILM));
    until_sees(&mut h, &half);
    assert_eq!(large.asked(), 1);

    let start = Instant::now();
    press(&mut h, "Stop");
    settle(&mut h);
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    on_page(&h, "film.bin", "stopped");
    assert!(!sees(&h, "stopped before the end"), "asked for: no fault");
    large.untouched(FILM, &film());

    // And once more, to the end.
    large.gives(&film());
    download(&mut h);
    // Shown as VYRON shows such a file; the page before is under it.
    assert!(!sees(&h, &format!("{PAGE}: {whole}")), "{}", message(&h));
    assert!(sees(&h, "300000 bytes"), "{}", message(&h));
    assert!(std::fs::read(large.at(FILM)).unwrap() == film());
}

/// Opens a file while a download runs: the window is not at rest.
fn run_steps_open(h: &mut Window, path: &Path) {
    h.state_mut().open_path(path.to_path_buf());
    for _ in 0..20 {
        wait(h, 10);
    }
}

#[test]
fn a_page_closed_during_its_download_does_not_stop_it() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-closed");
    let mut h = large.opened();
    large.sends(&plan());
    let go = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let waits = go.clone();
    large.storage.set(move |_| {
        let (open, told) = &*waits;
        let limit = Duration::from_secs(20);
        drop(told.wait_timeout_while(open.lock().unwrap(), limit, |o| !*o));
        Reply::Whole(http(200, "", &plan()))
    });
    open(&mut h, &large.at(PLAN));
    starts(&mut h);
    h.state_mut().run(CommandId::CloseTab);
    h.run_steps(2);
    assert!(!sees(&h, PAGE));
    assert!(sees(&h, "media/plan.bin · "), "{}", drawn(&h));
    *go.0.lock().unwrap() = true;
    go.1.notify_all();
    settle(&mut h);
    assert!(
        message(&h).contains("Downloaded: media/plan.bin."),
        "{}",
        message(&h)
    );
    assert!(h.state().documents().is_empty(), "only downloaded");
    assert_eq!(std::fs::read(large.at(PLAN)).unwrap(), plan());
}

#[test]
fn a_project_or_a_window_closed_during_a_download_leaves_the_file_as_it_was() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-left");
    let mut h = large.opened();
    large.stalls(&film());
    let half = h.state().strings().size(150_000);
    for how in ["the project", "the window"] {
        open(&mut h, &large.at(FILM));
        starts(&mut h);
        until_sees(&mut h, &format!("{half} of "));
        if how == "the project" {
            h.state_mut().close_folder();
            settle(&mut h);
            assert!(!h.state().is_online());
            // It ends a moment after.
            std::thread::sleep(Duration::from_millis(600));
            large.untouched(FILM, &film());
            h.state_mut().open_folder(large.bench.folder());
            settle(&mut h);
        } else {
            h.state_mut().quit();
            h.run_steps(2);
            drop(h);
            std::thread::sleep(Duration::from_millis(600));
            large.untouched(FILM, &film());
            // Opened again, nothing goes on by itself.
            let asked = large.asked();
            let mut h = large.bench.again();
            on_page(&h, "film.bin", "the next window");
            assert_eq!(large.asked(), asked);
            large.gives(&film());
            download(&mut h);
            assert!(std::fs::read(large.at(FILM)).unwrap() == film());
            return;
        }
    }
}

// ── What goes wrong ─────────────────────────────────────────────────────

#[test]
fn each_fault_has_its_sentence_and_a_way_to_try_again() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-faults");
    let mut h = large.opened();
    open(&mut h, &large.at(PLAN));
    let status = |status: u16| {
        let secret = format!("X-Said: {SIGNED}\r\n");
        move || http(status, &secret, GIVEN.as_bytes())
    };
    let mut fails = |set: &dyn Fn(), says: &str| {
        set();
        download(&mut h);
        on_page(&h, "plan.bin", says);
        assert!(sees(&h, says), "{says}: {}", drawn(&h));
        large.untouched(PLAN, &plan());
        large.quiet(&h);
        // The button is still there, to try again.
        assert!(
            h.query_by_role_and_label(Role::Button, "Download")
                .is_some()
        );
    };
    fails(
        &|| large.batch(status(404)),
        "The server does not have this large file.",
    );
    // It is not about publishing.
    fails(
        &|| large.batch(status(403)),
        "does not let you download this file",
    );
    fails(&|| large.batch(status(509)), "limit of large files");
    fails(&|| large.batch(status(500)), "500");
    fails(
        &|| {
            large.sends(&plan());
            large.storage.gives(http(404, "", b""));
        },
        "The server does not have this large file.",
    );
    fails(
        &|| {
            large.sends(&plan());
            let mut other = plan();
            other[0] = b'f';
            large.storage.gives(http(200, "", &other));
        },
        "The file received is not the one of the project.",
    );
    large.gives(&plan());
    download(&mut h);
    assert_eq!(text(&h), String::from_utf8(plan()).unwrap());
}

#[test]
fn the_host_that_wants_to_know_who_asks_is_given_a_token() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-token");
    // Opened with a token the window does not have.
    let mut h = large.bench.window();
    let address = Address::parse(&large.server.url("app.git")).unwrap();
    let access = Access::token(&address, None, Secret::new(&large.token).unwrap()).unwrap();
    (h.state_mut())
        .open_online_light(&address, "main", &["media".into(), "src".into()], &access)
        .unwrap();
    settle(&mut h);
    large.batch(|| http(401, "", b""));
    open(&mut h, &large.at(PLAN));
    download(&mut h);
    on_page(&h, "plan.bin", "refused");
    assert!(sees(&h, "This server asks who you are."), "{}", drawn(&h));
    large.untouched(PLAN, &plan());
    click(&mut h, "Give a token…");
    super::online::write(&mut h, "Token", &large.token);
    super::online::do_not_keep(&mut h);
    click(&mut h, "See the branches");
    close(&mut h);
    on_page(&h, "plan.bin", "back");
    assert!(!sees(&h, "This server asks who you are."));
    large.gives(&plan());
    download(&mut h);
    assert_eq!(
        text(&h),
        String::from_utf8(plan()).unwrap(),
        "{}",
        message(&h)
    );
    // The host was told, and the storage was not.
    let seen = large.server.seen();
    let batch = seen.iter().rfind(|s| s.line.contains(BATCH)).unwrap();
    assert!(batch.authorization.is_some());
    let stored = large.storage.seen();
    assert!(!stored[0].to_lowercase().contains("authorization"));
    large.quiet(&h);
}

// ── What changes on the disk ────────────────────────────────────────────

#[test]
fn a_document_whose_content_goes_away_becomes_the_page_unless_it_was_changed() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-again");
    let mut h = large.opened();
    large.gives(&plan());
    let file = large.at(PLAN);
    open(&mut h, &file);
    download(&mut h);
    caret_at(&mut h, 2, 1);
    // A command took the content away, as `git checkout` does.
    std::fs::write(&file, pointer(&plan()).text()).unwrap();
    run(&mut h, CommandId::RevertFile);
    on_page(&h, "plan.bin", "its content went away");
    // Brought by a command: it opens by itself, where it was.
    std::fs::write(&file, plan()).unwrap();
    run(&mut h, CommandId::GitRefresh);
    let start = Instant::now();
    while sees(&h, PAGE) {
        assert!(start.elapsed() < Duration::from_secs(20), "{}", drawn(&h));
        let now = h.ctx.input(|i| i.time);
        h.input_mut().time = Some(now + 20.0);
        h.step();
        h.input_mut().time = None;
        settle(&mut h);
    }
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.buffer.caret_position(), (2, 1));

    // Changed by the person, the text stays, and is what a click shows.
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("Mine: ");
    let mine = text(&h);
    std::fs::remove_file(&file).unwrap();
    let home = &large.bench.host.home.0;
    told(home, &large.bench.folder(), &["checkout", "--", PLAN]);
    run(&mut h, CommandId::RevertFile);
    assert_eq!(text(&h), mine, "{}", message(&h));
    assert!(message(&h).contains(PAGE), "{}", message(&h));
    run(&mut h, CommandId::NewFile);
    open(&mut h, &file);
    assert_eq!(text(&h), mine);
    let button = h.query_by_role_and_label(Role::Button, "Download");
    assert!(button.is_none(), "no page over the text");
    large.untouched(PLAN, &plan());

    // Kept aside by the window that closes, it comes back too.
    h.state_mut().quit();
    h.run_steps(2);
    drop(h);
    let h = large.bench.again();
    let texts: Vec<String> = h
        .state()
        .documents()
        .iter()
        .map(|d| d.buffer.text())
        .collect();
    assert!(texts.contains(&mine), "{texts:?}");
    large.untouched(PLAN, &plan());
}

#[test]
fn an_update_tells_which_large_files_have_a_new_version() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-update");
    let mut h = large.opened();
    large.gives(&plan());
    open(&mut h, &large.at(PLAN));
    download(&mut h);
    assert_eq!(text(&h), String::from_utf8(plan()).unwrap());
    let new = b"First line\nChanged by others\n";
    let stands = pointer(new).text();
    (large.bench.host).change("New plan", &[(PLAN, Some(stands.as_bytes()))]);
    run(&mut h, CommandId::GitPull);
    let says = "Large files with a new version to download: media/plan.bin";
    assert!(sees(&h, says), "{} {}", message(&h), drawn(&h));
    close(&mut h);
    on_page(&h, "plan.bin", "the version before is not shown");
    large.gives(new);
    download(&mut h);
    assert_eq!(text(&h).as_bytes(), new);
    large.clean();

    // Its content goes away once its tab is closed: "back" leads to the page.
    open(&mut h, &large.at("START.md"));
    run(&mut h, CommandId::CloseOtherTabs);
    std::fs::remove_file(large.at(PLAN)).unwrap();
    let home = &large.bench.host.home.0;
    told(home, &large.bench.folder(), &["checkout", "--", PLAN]);
    run(&mut h, CommandId::GoBack);
    on_page(&h, "plan.bin", "back");
    large.clean();
    large.quiet(&h);
}

// ── What the person does with them ──────────────────────────────────────

fn titles(h: &Window) -> Vec<String> {
    h.state().documents().iter().map(|d| d.title()).collect()
}

/// Chooses in the menu of a row of the explorer.
#[track_caller]
fn choose(h: &mut Window, of: &str, what: &str) {
    row(h, of).click_secondary();
    h.run_steps(2);
    let items = h.query_all_by_label(what);
    items.last().unwrap_or_else(|| panic!("no {what}")).click();
    h.run_steps(2);
}

#[track_caller]
fn rename(h: &mut Window, from: &str, to: &str) {
    choose(h, from, "Rename…");
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text(to.into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    settle(h);
}

#[test]
fn files_come_in_the_order_they_were_asked() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-order");
    let mut h = large.opened();
    // Only the first is looked at before it is opened.
    let files = ["src/long.rs", "src/lib.rs", "START.md"];
    for file in files {
        h.state_mut().open_path(large.at(file));
    }
    settle(&mut h);
    let names = ["long.rs", "lib.rs", "START.md"];
    assert_eq!(titles(&h), names);
    assert_eq!(h.state().active_document().unwrap().title(), "START.md");
    for turn in ["once", "twice"] {
        h.state_mut().quit();
        h.run_steps(2);
        drop(h);
        h = large.bench.again();
        assert_eq!(titles(&h), names, "{turn}");
    }
    run(&mut h, CommandId::CloseAllTabs);

    // The last one asked is shown, whatever each of them is.
    let small = large.at("media/small.png");
    let picture = image::RgbImage::from_fn(8, 8, |x, y| {
        image::Rgb([(x * 37 + y * 101) as u8, (x * y) as u8, 9])
    });
    picture.save(&small).unwrap();
    assert!(Pointer::fits(small.metadata().unwrap().len()));
    // One that is not in the project is what it is.
    let outside = large.bench.place.0.join("alone.bin");
    std::fs::write(&outside, pointer(&plan()).text()).unwrap();
    for first in [large.at(FILM), small, large.at("src/long.rs")] {
        h.state_mut().open_path(first.clone());
        h.state_mut().open_path(large.at("src/lib.rs"));
        settle(&mut h);
        let shown = h.state().active_document().map(|d| d.title());
        assert_eq!(shown.as_deref(), Some("lib.rs"), "{first:?}");
        run(&mut h, CommandId::CloseAllTabs);
        h.state_mut().open_path(first.clone());
        h.state_mut().open_path(outside.clone());
        settle(&mut h);
        assert_eq!(text(&h), pointer(&plan()).text(), "{first:?}");
        run(&mut h, CommandId::CloseAllTabs);
        // The picture is over the documents.
        if h.state().files.image.path.is_some() {
            close(&mut h);
        }
    }
    h.state_mut().open_path(large.at("src/long.rs"));
    h.state_mut().open_path(large.at("src/lib.rs"));
    h.state_mut().open_path(large.at(FILM));
    settle(&mut h);
    on_page(&h, "film.bin", "the last one");
}

#[test]
fn a_large_file_that_was_renamed_or_copied_can_be_downloaded() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-renamed");
    let mut h = large.opened();
    large.gives(&plan());
    open(&mut h, &large.at(FILM));
    open(&mut h, &large.at(PLAN));
    // Its page follows it, and those of its folder too.
    rename(&mut h, "plan.bin", "drawing.bin");
    on_page(&h, "drawing.bin", "renamed");
    assert!(!sees(&h, "plan.bin · Online only"), "{}", drawn(&h));
    assert!(!message(&h).contains("not found"), "{}", message(&h));
    rename(&mut h, "▾ media", "films");
    on_page(&h, "drawing.bin", "its folder renamed");
    assert!(sees(&h, "films/drawing.bin"), "{}", drawn(&h));
    assert!(sees(&h, "film.bin · Online only"), "{}", drawn(&h));
    let copy = large.at("films/copy.bin");
    std::fs::copy(large.at("films/drawing.bin"), &copy).unwrap();
    download(&mut h);
    assert_eq!(
        text(&h),
        String::from_utf8(plan()).unwrap(),
        "{}",
        drawn(&h)
    );
    assert_eq!(h.state().dirty_count(), 0);
    open(&mut h, &copy);
    on_page(&h, "copy.bin", "a copy");
    download(&mut h);
    assert_eq!(std::fs::read(&copy).unwrap(), plan());
    assert_eq!(large.asked(), 2);

    // A text of the person, that only looks like one: nothing is asked, and
    // it is not said to have changed.
    let mine = large.at("src/mine.txt");
    std::fs::write(&mine, pointer(b"Mine").text()).unwrap();
    open(&mut h, &mine);
    on_page(&h, "mine.txt", "a text");
    download(&mut h);
    let says = "The online project does not have this large file";
    assert!(sees(&h, says), "{}", drawn(&h));
    assert!(!sees(&h, "changed during the download"));
    assert_eq!(large.asked(), 2);
    assert_eq!(
        std::fs::read_to_string(&mine).unwrap(),
        pointer(b"Mine").text()
    );
    large.quiet(&h);
}

#[test]
fn a_file_renamed_during_its_download_says_why_it_did_not_come() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-renaming");
    let mut h = large.opened();
    large.sends(&plan());
    let go = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let waits = go.clone();
    large.storage.set(move |_| {
        let (open, told) = &*waits;
        let limit = Duration::from_secs(20);
        drop(told.wait_timeout_while(open.lock().unwrap(), limit, |o| !*o));
        Reply::Whole(http(200, "", &plan()))
    });
    open(&mut h, &large.at(PLAN));
    starts(&mut h);
    // The download is under way: it read what stands for the file.
    let start = Instant::now();
    while large.storage.seen().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(20), "{}", drawn(&h));
        wait(&mut h, 20);
    }
    row(&h, "plan.bin").click_secondary();
    h.run_steps(2);
    h.query_all_by_label("Rename…").last().unwrap().click();
    h.run_steps(2);
    h.event(Event::Text("drawing".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
    // The page still tells of the download.
    assert!(sees(&h, "media/drawing.bin"), "{}", drawn(&h));
    assert!(sees(&h, "Stop"), "{}", drawn(&h));
    *go.0.lock().unwrap() = true;
    go.1.notify_all();
    settle(&mut h);
    on_page(&h, "drawing.bin", "renamed");
    let says = "media/plan.bin changed during the download: it was not replaced.";
    assert!(sees(&h, says), "{}", drawn(&h));
    assert!(!large.at(PLAN).exists());
    download(&mut h);
    assert_eq!(text(&h), String::from_utf8(plan()).unwrap());
}

#[test]
fn a_large_file_put_in_the_trash_takes_its_page_with_it() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-trash");
    let mut h = large.opened();
    open(&mut h, &large.at("src/lib.rs"));
    open(&mut h, &large.at(FILM));
    choose(&mut h, "film.bin", "Move to Trash");
    click(&mut h, "Move to Trash");
    settle(&mut h);
    assert!(!large.at(FILM).exists(), "{}", message(&h));
    assert!(!sees(&h, PAGE), "{}", drawn(&h));
    assert!(message(&h).contains("trash"), "{}", message(&h));
    assert_eq!(h.state().active_document().unwrap().title(), "lib.rs");
}

#[test]
fn replacing_in_the_project_leaves_what_stands_for_the_large_files() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-replace");
    let mut h = large.opened();
    let notes = large.at("src/notes.txt");
    std::fs::write(&notes, "The first version.\n").unwrap();
    run(&mut h, CommandId::ReplaceInProject);
    h.event(Event::Text("version".into()));
    h.run_steps(2);
    settle(&mut h);
    (h.get_all_by_role(Role::TextInput).nth(1).unwrap()).click();
    h.run_steps(2);
    h.event(Event::Text("release".into()));
    h.run_steps(2);
    for button in ["Replace all", "Replace"] {
        h.get_by_role_and_label(Role::Button, button).click();
        h.run_steps(2);
        settle(&mut h);
    }
    assert_eq!(
        std::fs::read_to_string(&notes).unwrap(),
        "The first release.\n"
    );
    let says = message(&h);
    assert!(says.contains("1 matches replaced in 1 files"), "{says}");
    // The person is told of the others.
    assert!(says.contains(&native(FILM)), "{says}");
    assert!(says.contains(PAGE), "{says}");
    std::fs::remove_file(&notes).unwrap();
    for (file, content) in [(FILM, film()), (PHOTO, photo()), (PLAN, plan())] {
        large.untouched(file, &content);
    }
    open(&mut h, &large.at(FILM));
    on_page(&h, "film.bin", "after");
}

#[test]
fn reverting_a_changed_document_never_has_it_saved_by_itself() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-revert");
    let mut h = large.opened();
    large.gives(&plan());
    let file = large.at(PLAN);
    open(&mut h, &file);
    download(&mut h);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("Mine: ");
    let mine = text(&h);
    // `git checkout` takes the content away.
    std::fs::remove_file(&file).unwrap();
    let home = &large.bench.host.home.0;
    told(home, &large.bench.folder(), &["checkout", "--", PLAN]);
    run(&mut h, CommandId::RevertFile);
    let said = message(&h);
    assert!(said.contains(PAGE), "{said}");
    h.state_mut().change_settings(|s| {
        s.files.auto_save = vyron_settings::AutoSave::AfterDelay;
        s.files.auto_save_delay_ms = 50;
    });
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&mut h);
    large.untouched(PLAN, &plan());
    assert_eq!(text(&h), mine);
    // The person still can, and was told what it does.
    assert!(said.contains("saving keeps yours"), "{said}");
    run(&mut h, CommandId::Save);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), mine);
}

#[test]
fn what_stands_for_a_large_file_is_not_compared() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-compare");
    let mut h = large.opened();
    for picks in [["src/lib.rs", PLAN], [PLAN, "src/lib.rs"]] {
        for file in picks {
            h.state_mut().compare_pick(large.at(file));
        }
        settle(&mut h);
        assert!(!h.state().files.compare.open, "{picks:?}");
        // Its page is there to download it.
        on_page(&h, "plan.bin", "compared");
        assert!(message(&h).contains(&native(PLAN)), "{}", message(&h));
        run(&mut h, CommandId::CloseAllTabs);
    }
    // Here, it is compared as any other.
    large.gives(&plan());
    open(&mut h, &large.at(PLAN));
    download(&mut h);
    for file in ["src/lib.rs", PLAN] {
        h.state_mut().compare_pick(large.at(file));
    }
    settle(&mut h);
    assert!(h.state().files.compare.open);
    assert!(drawn(&h).contains("+3"), "{}", drawn(&h));
    close(&mut h);

    // Nor taken for what was saved, once its content went away.
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.insert("Mine: ");
    std::fs::write(large.at(PLAN), pointer(&plan()).text()).unwrap();
    h.state_mut().run(CommandId::CompareWithSaved);
    assert!(!h.state().files.compare.open);
    assert!(message(&h).contains(PAGE), "{}", message(&h));
}

#[test]
fn a_download_is_stopped_by_the_same_word_everywhere() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-words");
    let mut h = large.bench.window();
    let address = Address::parse(&large.server.url("app.git")).unwrap();
    let access = Access::token(&address, None, Secret::new(&large.token).unwrap()).unwrap();
    large.server.open_to_all();
    (h.state_mut())
        .open_online_light(&address, "main", &["media".into()], &access)
        .unwrap();
    settle(&mut h);
    large.stalls(&film());
    open(&mut h, &large.at(FILM));
    starts(&mut h);
    until_sees(&mut h, " of ");
    let count = |h: &Window, name: &str| h.query_all_by_label(name).count();
    let names = |h: &Window| drawn(h).matches("media/film.bin · ").count();
    h.state_mut().run(CommandId::ShowGit);
    h.run_steps(4);
    assert_eq!((count(&h, "Stop"), count(&h, "Cancel")), (2, 0));
    assert_eq!(names(&h), 1, "{}", drawn(&h));
    h.state_mut().run(CommandId::OnlineFolders);
    h.run_steps(4);
    // The page, the view and the window, that has a button to close it.
    assert_eq!(count(&h, "Stop"), 3, "{}", drawn(&h));
    assert_eq!(names(&h), 2, "{}", drawn(&h));
    (h.query_all_by_label("Stop").last().unwrap()).click();
    h.run_steps(2);
    settle(&mut h);
    large.untouched(FILM, &film());
}

// ── Neovim, and the assistant ───────────────────────────────────────────

#[test]
fn neovim_does_not_edit_what_stands_for_a_large_file() {
    if !can_serve() {
        return;
    }
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let large = Large::new("large-nvim");
    let mut h = large.opened();
    h.state_mut()
        .change_settings(|s| s.neovim.args = vec!["--clean".into(), "-n".into()]);
    h.state_mut().run(CommandId::TrustFolder);
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "Neovim starts", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains('~'))
    });
    // An ordinary file of that length goes through.
    h.state_mut().open_path(large.at("src/long.rs"));
    until(&mut h, "the first file", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains("As many"))
    });
    // Asked by the window.
    open(&mut h, &large.at(PLAN));
    assert!(sees(&h, PAGE), "{}", drawn(&h));
    close(&mut h);
    assert!(!sees(&h, PAGE));
    // Asked in Neovim.
    h.get_by_role_and_label(Role::MultilineTextInput, "Neovim")
        .click();
    h.step();
    h.key_press(Key::Escape);
    h.step();
    h.event(Event::Text(format!(":e {PLAN}")));
    h.key_press(Key::Enter);
    until_sees(&mut h, PAGE);
    settle(&mut h);
    until(&mut h, "the buffer is left", |wb| {
        wb.neovim_screen()
            .is_some_and(|s| !s.contains("oid sha256"))
    });
    large.untouched(PLAN, &plan());
    large.gives(&plan());
    download(&mut h);
    until(&mut h, "the content", |wb| {
        wb.neovim_screen()
            .is_some_and(|s| s.contains("Second line"))
    });
    assert!(!sees(&h, PAGE));
}

#[test]
fn the_agent_is_told_that_a_large_file_is_not_here() {
    if !can_serve() {
        return;
    }
    let large = Large::new("large-agent");
    let mut h = large.opened();
    let (endpoint, asked) = script_server_asked(vec![
        "```json\n{\"tool\":\"read_file\",\"path\":\"media/film.bin\"}\n```",
        "```json\n{\"tool\":\"write_file\",\"path\":\"media/film.bin\",\"content\":\"mine\"}\n```",
        "```json\n{\"tool\":\"finish\",\"summary\":\"It must be downloaded.\"}\n```",
    ]);
    h.state_mut().change_settings(|s| {
        s.ai.provider = "custom".into();
        s.ai.addresses.insert("custom".into(), endpoint);
    });
    h.state_mut().run(CommandId::AskAgent);
    h.run_steps(4);
    h.event(Event::Text("What does the film show?".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    wait_for(&mut h, "It must be downloaded.");
    settle(&mut h);
    let asked = asked.lock().unwrap();
    let posts: Vec<&String> = asked.iter().filter(|r| r.starts_with("POST")).collect();
    let refused = "media/film.bin is a large file kept apart (Git LFS";
    assert_eq!(posts[1].matches(refused).count(), 1, "read");
    assert_eq!(posts[2].matches(refused).count(), 2, "written");
    assert!(!posts[2].contains("oid sha256"));
    large.untouched(FILM, &film());
}
