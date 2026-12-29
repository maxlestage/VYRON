//! What only shows with time, or when VYRON is not let to end:
//!
//! - a long day: files, searches, tools, terminals and projects opened and
//!   closed, many times over, leave nothing behind;
//! - VYRON killed at any moment, over and over: what it said it kept is
//!   there, and a file it was saving is whole.

use super::{active, launch, settle, shows, text, until};
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use vyron_core::{CommandId, Language};
use vyron_ui::Workbench;

type Window = Harness<'static, Workbench>;

/// A folder of its own, for a journey.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-long-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

// ---- A long day ----

/// Rounds before anything is counted: what is made once and kept (threads,
/// fonts, colours, what was read of the project) is there by then.
const WARM: usize = 12;
const ROUNDS: usize = 48;

/// A tool for each round, opened and closed.
const TOOLS: [CommandId; 12] = [
    CommandId::ShowRadar,
    CommandId::ShowHotspots,
    CommandId::ShowGraph,
    CommandId::ShowDependencies,
    CommandId::ShowRegexLab,
    CommandId::ShowKnowledgeMap,
    CommandId::ShowRepoWeight,
    CommandId::ShowEnvInspector,
    CommandId::ShowUnicodeGuard,
    CommandId::ShowTestRadar,
    CommandId::ShowWorkflows,
    CommandId::ShowGitHistory,
];

/// What this program holds: its threads, its open files, its memory (MiB).
#[derive(Debug, Clone, Copy)]
struct Held {
    threads: usize,
    files: usize,
    memory: usize,
}

/// Linux says it; elsewhere the journey is made without counting.
fn held() -> Option<Held> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let number = |name: &str| {
        let line = status.lines().find_map(|l| l.strip_prefix(name))?;
        line.split_whitespace().next()?.parse::<usize>().ok()
    };
    Some(Held {
        threads: number("Threads:")?,
        files: std::fs::read_dir("/proc/self/fd").ok()?.count(),
        memory: number("RssAnon:")? / 1024,
    })
}

/// A project of `count` files, each with enough to colour and to search.
fn many_files(name: &str, count: usize) -> PathBuf {
    let dir = folder(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    for i in 0..count {
        let mut file = format!("//! The part {i} of the shop of Nora.\n\n");
        for j in 0..120 {
            file += &format!(
                "/// Counts what is in the basket {j}.\npub fn total_{j}(items: &[u32]) -> u32 {{\n    items.iter().sum::<u32>() + {j} // \"{i}\"\n}}\n\n"
            );
        }
        std::fs::write(dir.join(format!("src/part{i}.rs")), file).unwrap();
    }
    dir
}

/// One round of a day.
fn round(h: &mut Window, shop: &Path, other: &Path, i: usize) {
    // Another project, now and then, and back.
    if i % 4 == 3 {
        for dir in [other, shop] {
            h.state_mut().open_folder(dir.to_path_buf());
            until(h, "the project", |h| {
                h.state().tree().is_some_and(|t| t.root() == dir)
            });
        }
    }
    // Four files; something typed in the last one, and undone.
    for j in 0..4 {
        let path = shop.join(format!("src/part{}.rs", (i * 4 + j) % 24));
        h.state_mut().open_path(path.clone());
        until(h, "the file", |h| active(h).as_deref() == Some(&*path));
    }
    let was = text(h);
    h.event(Event::Text("let one = 1;".into()));
    h.run();
    assert_ne!(text(h), was);
    while h.state().dirty_count() > 0 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run();
    }
    assert_eq!(text(h), was);
    // The whole project searched.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text(format!("total_{}(", i % 100)));
    h.run();
    until(h, "the results", |h| shows(h, "24 results in 24 files"));
    // A terminal, on the systems where the journeys have one.
    if cfg!(unix) {
        h.state_mut().run(CommandId::NewTerminal);
        settle(h, 60);
        h.state_mut().run(CommandId::KillTerminal);
    }
    // A tool, and the tabs closed.
    h.state_mut().run(TOOLS[i % TOOLS.len()]);
    settle(h, 60);
    for _ in 0..3 {
        h.key_press(Key::Escape);
        h.run();
    }
    h.state_mut().run(CommandId::CloseAllTabs);
    until(h, "all closed and done", |h| {
        h.state().documents().is_empty() && !h.state().is_busy()
    });
}

pub fn a_long_day_leaves_nothing_behind() {
    let (shop, other) = (many_files("shop", 24), many_files("other", 6));
    let config = folder("config");
    let mut h = launch(&config, vec![], |wb| {
        wb.use_no_language_server(Language::Rust)
    });
    h.state_mut().open_folder(shop.clone());
    let mut seen = Vec::new();
    for i in 0..ROUNDS {
        round(&mut h, &shop, &other, i);
        seen.extend(held());
    }
    if let (Some(warm), Some(last)) = (seen.get(WARM - 1), seen.last()) {
        println!("  after {WARM} rounds {warm:?}, after {ROUNDS} {last:?}");
        let all = || format!("{seen:#?}");
        assert!(last.threads <= warm.threads + 2, "threads left: {}", all());
        assert!(last.files <= warm.files + 2, "files left open: {}", all());
        assert!(last.memory <= warm.memory + MORE, "memory: {}", all());
    }
    drop(h);
    for dir in [shop, other, config] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The MiB that may come between the first count and the last.
const MORE: usize = 40;

// ---- Killed at any moment ----

/// Given to the program that is to be killed: where it works.
const WORK: &str = "VYRON_TEST_WORKS_IN";
const TIMES: usize = 10;
/// The lines of the file that is saved: writing it takes a moment.
const LINES: usize = 100_000;

/// Always as long.
fn the_file(number: usize) -> String {
    format!("{number:07}\n").repeat(LINES)
}

/// Waits until the file is being written, there or beside its place.
fn being_written(dir: &Path) {
    // What those killed before left there is not of this one.
    let names = || std::fs::read_dir(dir).unwrap().map(|e| e.unwrap());
    let before: Vec<_> = names().map(|e| e.file_name()).collect();
    let calm = |entry: std::io::Result<std::fs::DirEntry>| {
        let Ok(entry) = entry else { return true };
        let name = entry.file_name();
        let size = || entry.metadata().map(|m| m.len());
        before.contains(&name) && name != "numbers.txt"
            || name == "numbers.txt" && size().is_ok_and(|n| n == 8 * LINES as u64)
    };
    let start = Instant::now();
    while std::fs::read_dir(dir).unwrap().all(calm) {
        assert!(start.elapsed() < Duration::from_secs(20), "nothing written");
    }
}

/// `w0 w1 w2 …`: how many words there are, each at its place.
fn words(text: &str) -> usize {
    let count = text.split_whitespace().count();
    let all: String = (0..count).map(|i| format!("w{i} ")).collect();
    assert_eq!(text, all, "a text nobody typed");
    count
}

/// The number the file was saved with, the same in each of its lines.
fn saved(dir: &Path) -> usize {
    let there = std::fs::read_to_string(dir.join("numbers.txt")).unwrap();
    let number = there.lines().next().unwrap_or_default();
    let number = number.parse().unwrap_or_else(|_| panic!("{number:?}"));
    assert!(there == the_file(number), "a file cut or mixed: {number}");
    number
}

/// The words of the texts kept aside in `config`, as they are on the disk.
fn kept(config: &Path) -> usize {
    let files = std::fs::read_dir(config).unwrap().flatten();
    let texts = files.filter(|f| f.file_name().to_string_lossy().starts_with("unsaved-"));
    let texts = texts.filter_map(|f| std::fs::read_to_string(f.path()).ok());
    let last = |t: String| {
        let words = t.split(['"', ' ']).filter_map(|w| w.strip_prefix('w'));
        words.filter_map(|w| w.parse::<usize>().ok()).max()
    };
    texts.filter_map(last).max().map_or(0, |last| last + 1)
}

/// The document without a file: the text typed.
fn typed(h: &Window) -> Option<(usize, String)> {
    let mut all = h.state().documents().iter().enumerate();
    let (i, one) = all.find(|(_, d)| d.path.is_none())?;
    Some((i, one.buffer.text()))
}

/// VYRON as a person uses it, until somebody kills it: a word more, the
/// file saved with another number, and so on. It says what is safe.
pub fn work_if_asked() {
    let Some(dir) = std::env::var_os(WORK).map(PathBuf::from) else {
        return;
    };
    let (config, numbers) = (dir.join("config"), dir.join("numbers.txt"));
    let mut h = launch(&config, vec![], |wb| {
        wb.use_no_language_server(Language::Rust)
    });
    settle(&mut h, 200);
    if typed(&h).is_none() {
        h.state_mut().run(CommandId::NewFile);
        h.run();
    }
    let mut next = words(&typed(&h).unwrap().1);
    let mut number = saved(&dir);
    let mut out = std::io::stdout();
    loop {
        let at = typed(&h).unwrap().0;
        h.state_mut().activate(at);
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::End);
        h.event(Event::Text(format!("w{next} ")));
        h.run();
        next += 1;
        h.state_mut().open_path(numbers.clone());
        until(&mut h, "the file", |h| active(h).as_ref() == Some(&numbers));
        number += 1;
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(Event::Paste(the_file(number)));
        h.run();
        h.key_press_modifiers(Modifiers::COMMAND, Key::S);
        until(&mut h, "saved", |h| h.state().dirty_count() == 1);
        // Said once it is on the disk, whatever is being written after.
        writeln!(out, "safe {} {}", kept(&config), saved(&dir)).unwrap();
        out.flush().unwrap();
    }
}

pub fn killed_at_any_moment_it_finds_its_work() {
    let dir = folder("killed");
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(dir.join("numbers.txt"), the_file(0)).unwrap();
    let mut before = (0, 0);
    for time in 0..TIMES {
        let mut vyron = Command::new(std::env::current_exe().unwrap());
        vyron.env(WORK, &dir).stdin(Stdio::null());
        vyron.stdout(Stdio::piped());
        let mut vyron = vyron.spawn().unwrap();
        let lines = BufReader::new(vyron.stdout.take().unwrap()).lines();
        let mut said = lines.map_while(Result::ok).filter_map(|line| {
            let mut words = line.strip_prefix("safe ")?.split(' ');
            let mut number = || words.next()?.parse::<usize>().ok();
            Some((number()?, number()?))
        });
        // It works a while, then is killed: every other time while it writes
        // the file, else never at the same moment.
        let mut safe = said.nth(3 + time % 3).expect("it works");
        if time % 2 == 0 {
            being_written(&dir);
        } else {
            std::thread::sleep(Duration::from_millis(time as u64 * 7));
        }
        vyron.kill().unwrap();
        vyron.wait().unwrap();
        safe = said.last().unwrap_or(safe);
        assert!(safe >= before, "{time}: {safe:?} after {before:?}");
        // The file is whole, and what was said to be saved is there.
        let number = saved(&dir);
        assert!(number >= safe.1, "{time}: {number} for {safe:?}");
        assert!(kept(&config) >= safe.0, "{time}: {safe:?}");
        before = (safe.0, number);
    }
    // The person opens it again: every word that was safe is there.
    let mut h = launch(&config, vec![], |wb| {
        wb.use_no_language_server(Language::Rust)
    });
    until(&mut h, "the text again", |h| typed(h).is_some());
    let found = words(&typed(&h).unwrap().1);
    println!("  {TIMES} times, {found} words, {} saved", before.1);
    assert!(found >= before.0, "{found} for {before:?}");
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
}
