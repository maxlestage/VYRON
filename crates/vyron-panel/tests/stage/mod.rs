//! A stage for the tests of a view: it draws the view in a window of its
//! own, with the host of `vyron_panel::fake`, tells what a person would read
//! in it, and clicks and types where they would.
//!
//! A crate takes it in its own tests:
//!
//! ```ignore
//! #[cfg(test)]
//! #[path = "../../vyron-panel/tests/stage/mod.rs"]
//! mod stage;
//! ```

// Each crate uses what it needs of it.
#![allow(dead_code)]

use egui::{
    Context, Event, FontData, FontDefinitions, FontFamily, Key, Modifiers, PointerButton, Pos2,
    Rect, Shape, vec2,
};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use vyron_core::Strings;
use vyron_panel::fake::Fake;
use vyron_panel::host::Host;
use vyron_panel::look::{self, MONO_ITALIC_FAMILY, Palette, STRONG};
use vyron_panel::task::Task;
use vyron_panel::tool::Tool;

/// What is played: the view, the window around it, and whether the person
/// closed the view.
pub struct Playing<T> {
    pub view: T,
    pub host: Fake,
    pub closed: bool,
}

/// The fonts of VYRON, so that the texts have the size they have in it.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let files: [(&str, &'static [u8]); 3] = [
        (
            "inter",
            include_bytes!("../../../vyron-ui/fonts/Inter-Regular.ttf"),
        ),
        (
            "mono",
            include_bytes!("../../../vyron-ui/fonts/JetBrainsMono-Regular.ttf"),
        ),
        (
            "icons",
            include_bytes!("../../../vyron-ui/fonts/SymbolsNerdFontMono-Regular.ttf"),
        ),
    ];
    for (name, bytes) in files {
        let data = Arc::new(FontData::from_static(bytes));
        fonts.font_data.insert(name.to_owned(), data);
    }
    let family = |first: &str| [first, "mono", "icons"].map(str::to_owned).to_vec();
    for (name, first) in [
        (FontFamily::Proportional, "inter"),
        (FontFamily::Name(STRONG.into()), "inter"),
        (FontFamily::Monospace, "mono"),
        (FontFamily::Name(MONO_ITALIC_FAMILY.into()), "mono"),
    ] {
        fonts.families.insert(name, family(first));
    }
    fonts
}

/// A view on stage.
pub struct Stage<T: 'static> {
    h: Harness<'static, Playing<T>>,
}

impl<T: Tool + 'static> Stage<T> {
    /// Opens a tool in this window, and draws it.
    pub fn open(mut host: Fake) -> Stage<T> {
        let mut view = T::default();
        view.show(&mut host);
        assert!(view.is_open(), "the tool is open once shown");
        Stage::of(host, view)
    }

    /// Puts on stage a tool already filled.
    pub fn of(host: Fake, view: T) -> Stage<T> {
        Stage::with(host, view, |ui, view, host, t, colors| {
            view.poll(host);
            // As the window of VYRON does around a tool.
            let ctx = ui.ctx().clone();
            if let Some(read) = view.unread() {
                vyron_panel::unread::say(&ctx, host, read);
            }
            let closed = view.window(host, &ctx, t, colors);
            vyron_panel::modal::not_read(&ctx, None);
            closed
        })
    }

    /// The person opens the folder `root`, or closes the one open: what the
    /// window of VYRON asks of a tool then, one whose window is open being
    /// read again.
    pub fn goes_to(&mut self, root: Option<&Path>) {
        let Playing { view, host, .. } = self.h.state_mut();
        view.poll(host);
        if let Some(left) = host.root.clone() {
            view.leave(host, &left);
        }
        host.root = root.map(Path::to_path_buf);
        if view.is_open() {
            view.show(host);
        }
        self.draw();
    }
}

impl<T: 'static> Stage<T> {
    /// Puts on stage what `draw` draws; it says when the person closed it.
    pub fn with(
        host: Fake,
        view: T,
        mut draw: impl FnMut(&mut egui::Ui, &mut T, &mut Fake, &'static Strings, &Palette) -> bool
        + 'static,
    ) -> Stage<T> {
        let (t, colors) = (host.strings(), Fake::colors());
        let playing = Playing {
            view,
            host,
            closed: false,
        };
        let mut ready = false;
        let h = Harness::builder()
            .with_size(vec2(1280.0, 800.0))
            .build_ui_state(
                move |ui, p: &mut Playing<T>| {
                    if !std::mem::replace(&mut ready, true) {
                        // They are there from the next image on.
                        ui.ctx().set_fonts(fonts());
                        ui.ctx().all_styles_mut(look::style);
                        return;
                    }
                    p.closed |= draw(ui, &mut p.view, &mut p.host, t, &colors);
                },
                playing,
            );
        let mut stage = Stage { h };
        stage.draw();
        stage
    }

    /// Draws a few images: enough for what appears to be laid out.
    pub fn draw(&mut self) {
        self.h.run_steps(4);
    }

    /// Makes the window this tall, for a view longer than a screen: in
    /// VYRON, it scrolls.
    pub fn tall(&mut self, height: f32) {
        self.h.set_size(vec2(1280.0, height));
        self.draw();
    }

    /// The view.
    pub fn view(&mut self) -> &mut T {
        &mut self.h.state_mut().view
    }

    /// The window around it.
    pub fn host(&mut self) -> &mut Fake {
        &mut self.h.state_mut().host
    }

    /// Whether the person closed the view.
    pub fn closed(&self) -> bool {
        self.h.state().closed
    }

    /// The texts on screen, from the first drawn to the last, each with its
    /// place. What is scrolled out of sight is not there.
    pub fn placed(&self) -> Vec<(String, Rect)> {
        fn read(shape: &Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
            match shape {
                Shape::Vec(shapes) => shapes.iter().for_each(|s| read(s, clip, out)),
                Shape::Text(text) => {
                    let place = text.galley.rect.translate(text.pos.to_vec2());
                    let seen = place.intersect(clip);
                    if seen.is_positive() && !text.galley.text().trim().is_empty() {
                        out.push((text.galley.text().to_owned(), seen));
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for shape in &self.h.output().shapes {
            read(&shape.shape, shape.clip_rect, &mut out);
        }
        out
    }

    /// The texts on screen.
    pub fn texts(&self) -> Vec<String> {
        self.placed().into_iter().map(|(text, _)| text).collect()
    }

    /// Whether a text on screen holds `part`.
    pub fn shows(&self, part: &str) -> bool {
        self.placed().iter().any(|(text, _)| text.contains(part))
    }

    /// Fails unless each of `parts` is on screen, and says what is.
    #[track_caller]
    pub fn assert_shows(&self, parts: &[&str]) {
        for part in parts {
            assert!(
                self.shows(part),
                "{part:?} is not on screen: {:#?}",
                self.texts()
            );
        }
    }

    /// Fails if one of `parts` is on screen.
    #[track_caller]
    pub fn assert_hides(&self, parts: &[&str]) {
        for part in parts {
            assert!(!self.shows(part), "{part:?} is on screen");
        }
    }

    /// Fails if a text goes past this width: what is drawn is narrower than
    /// the window, and nothing hides what sticks out of it.
    #[track_caller]
    pub fn assert_fits(&self, width: f32) {
        let placed = self.placed();
        let left = placed
            .iter()
            .map(|(_, r)| r.left())
            .fold(f32::MAX, f32::min);
        for (text, place) in placed {
            // The margins of the window, at its left.
            assert!(
                place.right() <= left.min(16.0) + width,
                "{text:?} ends at {}",
                place.right()
            );
        }
    }

    /// Draws until `done`, for work done on a thread; fails after twenty
    /// seconds and says what is on screen.
    #[track_caller]
    pub fn wait(&mut self, mut done: impl FnMut(&mut Playing<T>) -> bool) {
        let start = Instant::now();
        while !done(self.h.state_mut()) {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "still waiting; on screen: {:#?}",
                self.texts()
            );
            std::thread::sleep(Duration::from_millis(5));
            self.h.run_steps(1);
        }
        self.draw();
    }

    /// Where the text `label` is on screen: the whole text if there is one,
    /// else the first that holds it.
    #[track_caller]
    fn place(&self, label: &str) -> Pos2 {
        let placed = self.placed();
        let whole = placed.iter().find(|(text, _)| text.trim() == label);
        let found = whole.or_else(|| placed.iter().find(|(text, _)| text.contains(label)));
        let Some((_, place)) = found else {
            panic!("{label:?} is not on screen: {:#?}", self.texts());
        };
        place.center()
    }

    /// Clicks on the text `label`, as a person does.
    #[track_caller]
    pub fn click(&mut self, label: &str) {
        let at = self.place(label);
        self.click_at(at);
    }

    /// Whether the buttons named `label` can be clicked, all of them.
    #[track_caller]
    pub fn is_enabled(&self, label: &str) -> bool {
        let mut all = self.h.query_all_by_label(label).peekable();
        assert!(all.peek().is_some(), "{label:?}: {:#?}", self.texts());
        all.all(|button| !button.accesskit_node().is_disabled())
    }

    /// Turns the wheel down over the text `label`, by this many points.
    #[track_caller]
    #[allow(dead_code, reason = "not every crate that has this stage scrolls")]
    pub fn scroll(&mut self, label: &str, points: f32) {
        let mut placed = self.placed().into_iter();
        let found = placed.find(|(text, _)| text == label);
        let (_, place) = found.unwrap_or_else(|| panic!("no {label:?} on screen"));
        self.h.event(egui::Event::PointerMoved(place.center()));
        self.h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -points),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        });
        self.h.run_steps(30);
    }

    /// Clicks at a place.
    pub fn click_at(&mut self, at: Pos2) {
        self.h.event(Event::PointerMoved(at));
        self.h.run_steps(1);
        for pressed in [true, false] {
            self.h.event(Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            self.h.run_steps(1);
        }
        self.draw();
    }

    /// Clicks on the text `label`, then at once on what bears it next: the
    /// double click of a person, where the first one changed the screen.
    #[track_caller]
    pub fn click_twice(&mut self, label: &str) {
        let mut time = self.h.ctx.input(|i| i.time);
        let mut step = |h: &mut Harness<'static, Playing<T>>| {
            time += 0.02;
            h.input_mut().time = Some(time);
            h.run_steps(1);
        };
        for _ in 0..2 {
            let at = self.place(label);
            self.h.event(Event::PointerMoved(at));
            step(&mut self.h);
            for pressed in [true, false] {
                self.h.event(Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
                step(&mut self.h);
            }
            // What it changed is drawn.
            step(&mut self.h);
        }
        self.h.input_mut().time = None;
        self.h.run_steps(1);
    }

    /// Writes `text` in the field that shows `label` (its text, or its
    /// hint), in place of what it held.
    #[track_caller]
    pub fn write(&mut self, label: &str, text: &str) {
        self.write_at(self.place(label), text);
    }

    /// Writes `text` in the field at a place, in place of what it held.
    pub fn write_at(&mut self, at: Pos2, text: &str) {
        self.click_at(at);
        self.key(Key::A, Modifiers::COMMAND);
        self.h.event(Event::Text(text.to_owned()));
        self.draw();
    }

    /// Presses a key.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.h.event(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            });
        }
        self.draw();
    }

    /// The context of the window.
    pub fn ctx(&self) -> &Context {
        &self.h.ctx
    }
}

/// A folder of its own for a test, with these files; gone with it.
pub struct Folder(pub PathBuf);

impl Folder {
    /// Writes the files, each a path and its text.
    pub fn with(files: &[(&str, &str)]) -> Folder {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("vyron-stage-{}-{n}", std::process::id());
        let root = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a folder for the test");
        // The real path: on macOS, the temporary folder is behind a link.
        let root = root.canonicalize().unwrap_or(root);
        for (path, text) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
            std::fs::write(path, text).expect("a file of the test");
        }
        Folder(root)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A task in the middle of its work: it gives `value` once [`Held::go`] lets
/// it, asked to stop or not.
pub fn held<T: Send + 'static>(value: T) -> (Task<T>, Held) {
    let (go, wait) = channel();
    let (tell, ended) = channel();
    let task = Task::spawn("vyron-held", &Default::default(), move |_| {
        let _ = wait.recv();
        let _ = tell.send(());
        value
    });
    (task, Held { go, ended })
}

/// What holds a task of a test.
pub struct Held {
    go: Sender<()>,
    ended: Receiver<()>,
}

impl Held {
    /// Lets it end, and waits for it.
    pub fn go(self) {
        let _ = self.go.send(());
        let _ = self.ended.recv_timeout(Duration::from_secs(20));
        // Its value is on its way, if somebody still waits for it.
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A program of the project `root` that writes in its file `ticks` as long
/// as it runs.
pub fn ticking() -> &'static str {
    if cfg!(windows) {
        "for /L %i in (1,1,60) do @(echo tick>>ticks& ping -n 2 127.0.0.1 >NUL)"
    } else {
        "for i in $(seq 600); do echo tick >> ticks; sleep 0.05; done"
    }
}

/// Waits until the program of [`ticking`] writes in `root`.
#[track_caller]
pub fn ticks(root: &Path) {
    let start = Instant::now();
    while written(root) == 0 {
        assert!(start.elapsed() < Duration::from_secs(20), "it never ran");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Waits until it writes in `root` again: it still runs.
#[track_caller]
pub fn ticks_again(root: &Path) {
    let (start, before) = (Instant::now(), written(root));
    while written(root) == before {
        assert!(start.elapsed() < Duration::from_secs(20), "it was stopped");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Fails unless the program of [`ticking`] ends soon in `root`.
#[track_caller]
pub fn ticks_no_more(root: &Path) {
    let quiet = Duration::from_millis(if cfg!(windows) { 3_000 } else { 600 });
    let start = Instant::now();
    loop {
        let before = written(root);
        std::thread::sleep(quiet);
        if written(root) == before {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(12), "it still runs");
    }
}

fn written(root: &Path) -> u64 {
    std::fs::metadata(root.join("ticks")).map_or(0, |m| m.len())
}
