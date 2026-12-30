//! The reports that tell which lines ran, whatever wrote them: LCOV, the
//! profile of Go, the XML of JaCoCo, of Cobertura and of Clover, and the JSON
//! of LLVM, of SimpleCov and of gcov.

use super::{Covered, LARGEST, Lines, MOST_FILES};
use crate::test_radar::reports::{placed, walk};
use quick_xml::events::{BytesStart, Event};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;
use vyron_core::process::{Room, text_here};
use vyron_filesystem::exclude::Exclude;

/// The most bytes read in all.
const MOST_BYTES: u64 = 256 * 1024 * 1024;
/// The most reports read.
const MOST_REPORTS: usize = 2_000;
/// How deep the reports a tool leaves in the project are looked for.
const DEPTH: usize = 9;

/// The folders of what the tools download or make: its lines are not those of
/// the project.
const NOT_OWN: [&str; 8] = [
    "node_modules",
    "vendor",
    "venv",
    ".venv",
    "site-packages",
    ".build",
    "target",
    ".dart_tool",
];

/// The lines found of the files, as the reports name them.
type Found = BTreeMap<String, BTreeMap<usize, bool>>;

/// Adds what is said of a line: one that ran once ran, whatever else is said.
fn add(lines: &mut BTreeMap<usize, bool>, line: usize, ran: bool) {
    if line > 0 {
        *lines.entry(line).or_default() |= ran;
    }
}

/// The reports there are in a folder of the project, by their names.
fn there(folder: &Path) -> HashMap<PathBuf, (Option<SystemTime>, u64)> {
    let mut found = HashMap::new();
    walk(folder, DEPTH, &mut |path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let name = name.to_lowercase();
        let end = Path::new(&name).extension().and_then(|e| e.to_str());
        let of_lines = match end {
            Some("xml") => ["jacoco", "cobertura", "coverage", "clover"]
                .iter()
                .any(|word| name.contains(word)),
            Some("info") => name.contains("lcov"),
            Some("json") => {
                let folder = path.parent().and_then(Path::file_name);
                name == ".resultset.json" || folder.is_some_and(|folder| folder == "codecov")
            }
            _ => false,
        };
        if of_lines
            && found.len() < MOST_REPORTS
            && let Ok(meta) = std::fs::symlink_metadata(path)
        {
            found.insert(path.to_path_buf(), (meta.modified().ok(), meta.len()));
        }
    });
    found
}

/// The reports that a tool may leave in the project, as they were before the
/// tests: those of another run say nothing of this one.
pub(crate) struct Before {
    folder: PathBuf,
    were: HashMap<PathBuf, (Option<SystemTime>, u64)>,
}

impl Before {
    /// Those of now, in this folder.
    pub fn of(folder: PathBuf) -> Before {
        Before {
            were: there(&folder),
            folder,
        }
    }

    /// Those written since.
    pub fn written(&self) -> Vec<PathBuf> {
        let now = there(&self.folder).into_iter();
        let new = now.filter(|(path, now)| self.were.get(path) != Some(now));
        new.map(|(path, _)| path).collect()
    }
}

/// The lines told by these reports, of the files of the project in `root`:
/// `folder` is where the tests ran, in this `room` when it is not on this
/// computer.
pub(crate) fn read(
    mut reports: Vec<PathBuf>,
    folder: &Path,
    root: &Path,
    room: Option<&dyn Room>,
) -> Covered {
    reports.sort();
    reports.truncate(MOST_REPORTS);
    let mut left = MOST_BYTES;
    let mut names = Names::of(folder, root);
    let mut found = Found::new();
    for report in reports {
        let Ok(meta) = std::fs::symlink_metadata(&report) else {
            continue;
        };
        if !meta.is_file() || meta.len() > left {
            continue;
        }
        let Ok(bytes) = std::fs::read(&report) else {
            continue;
        };
        left -= meta.len();
        let (told, sources) = told(&String::from_utf8_lossy(&text_here(room, bytes)));
        for (name, lines) in told {
            let Some(file) = names.file(&name, &sources, &report) else {
                continue;
            };
            let known = found.entry(file).or_default();
            for (line, ran) in lines {
                add(known, line, ran);
            }
        }
    }
    let lines = found.into_iter().filter_map(|(file, lines)| {
        let path = root.join(&file);
        let small = path.metadata().is_ok_and(|meta| meta.len() <= LARGEST);
        let text = small.then(|| std::fs::read(&path).ok()).flatten()?;
        let lines = Lines::new(&String::from_utf8_lossy(&text), &lines);
        (lines.count().1 > 0).then_some((file, lines))
    });
    Covered {
        files: lines.take(MOST_FILES).collect(),
        ..Covered::default()
    }
}

/// What a report tells, and the folders its names start from.
fn told(text: &str) -> (Found, Vec<String>) {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with("mode:") {
        return (go(text), Vec::new());
    }
    match text.chars().next() {
        Some('<') => xml(text),
        Some('{') => (json(text), Vec::new()),
        _ => (lcov(text), Vec::new()),
    }
}

fn lcov(text: &str) -> Found {
    let mut found = Found::new();
    let mut file = None;
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("SF:") {
            file = Some(found.entry(name.trim().to_owned()).or_default());
        } else if let Some(told) = line.strip_prefix("DA:")
            && let Some(lines) = &mut file
        {
            let mut told = told.trim().split(',');
            let line = told.next().and_then(|line| line.parse().ok());
            // Some write a count above what a number holds, or `1e+06`.
            let count = told.next().and_then(|count| count.parse::<f64>().ok());
            if let (Some(line), Some(count)) = (line, count) {
                add(lines, line, count > 0.0);
            }
        } else if line.starts_with("end_of_record") {
            file = None;
        }
    }
    found
}

/// `example.com/shop/cart/cart.go:3.26,4.13 1 1`: from a line and a column to
/// others, how many statements, and how many times.
fn go(text: &str) -> Found {
    let mut found = Found::new();
    for line in text.lines().skip(1) {
        let block = || {
            let (file, told) = line.rsplit_once(':')?;
            let mut told = told.split(' ');
            let (from, to) = told.next()?.split_once(',')?;
            let at = |place: &str| place.split('.').next()?.parse::<usize>().ok();
            let count: u64 = told.nth(1)?.trim().parse().ok()?;
            Some((file, at(from)?, at(to)?, count > 0))
        };
        let Some((file, from, to, ran)) = block() else {
            continue;
        };
        let lines = found.entry(file.to_owned()).or_default();
        for line in from..=to.min(from.saturating_add(100_000)) {
            add(lines, line, ran);
        }
    }
    found
}

fn json(text: &str) -> Found {
    let mut found = Found::new();
    // gcov writes one after the other, one for each file it compiled.
    let all = serde_json::Deserializer::from_str(text).into_iter::<Value>();
    for one in all.map_while(Result::ok) {
        of_json(&one, &mut found);
    }
    found
}

fn of_json(all: &Value, found: &mut Found) {
    let array = |value: &Value| value.as_array().cloned().unwrap_or_default();
    for data in array(&all["data"]) {
        for file in array(&data["files"]) {
            let name = file["filename"].as_str().unwrap_or_default();
            llvm(
                &array(&file["segments"]),
                found.entry(name.to_owned()).or_default(),
            );
        }
    }
    // Of gcov, whose names start where it was compiled.
    let place = all["current_working_directory"]
        .as_str()
        .unwrap_or_default();
    for file in array(&all["files"]) {
        let Some(name) = file["file"].as_str() else {
            continue;
        };
        let name = Path::new(place).join(name).to_string_lossy().into_owned();
        let lines = found.entry(name).or_default();
        for line in array(&file["lines"]) {
            if let (Some(at), Some(count)) = (line["line_number"].as_u64(), line["count"].as_u64())
            {
                add(lines, at as usize, count > 0);
            }
        }
    }
    // Of SimpleCov: each of its commands, then its files.
    let commands = all.as_object().into_iter().flat_map(|all| all.values());
    let files = commands.filter_map(|command| command["coverage"].as_object());
    for (name, told) in files.flatten() {
        let lines = found.entry(name.clone()).or_default();
        let told = match told.is_array() {
            true => told,
            false => &told["lines"],
        };
        for (at, count) in array(told).iter().enumerate() {
            if let Some(count) = count.as_u64() {
                add(lines, at + 1, count > 0);
            }
        }
    }
}

/// The lines of LLVM: it says the places where the count changes, as
/// `[line, column, count, has one, starts a region, is a gap]`.
fn llvm(segments: &[Value], lines: &mut BTreeMap<usize, bool>) {
    struct Segment {
        line: usize,
        count: Option<u64>,
        starts: bool,
        gap: bool,
    }
    let read = |s: &Value| {
        Some(Segment {
            line: usize::try_from(s[0].as_u64()?).ok()?,
            count: s[3].as_bool()?.then(|| s[2].as_u64()).flatten(),
            starts: s[4].as_bool()?,
            gap: s[5].as_bool().unwrap_or(false),
        })
    };
    let segments: Vec<Segment> = segments.iter().filter_map(read).collect();
    let mut before: Option<&Segment> = None;
    for here in segments.chunk_by(|a, b| a.line == b.line) {
        let line = here[0].line;
        // Those since the last one that changed anything are as it left them.
        if let Some(Segment {
            line: last,
            count: Some(count),
            ..
        }) = before
        {
            for between in last + 1..line {
                add(lines, between, *count > 0);
            }
        }
        let skipped = here[0].starts && here[0].count.is_none();
        let own = here.iter().filter(|s| s.starts && !s.gap);
        let own = own.filter_map(|s| s.count).max();
        let around = before.and_then(|s| s.count);
        if !skipped && let Some(count) = own.max(around) {
            add(lines, line, count > 0);
        }
        before = here.last();
    }
}

/// The attribute of an element.
fn attribute(element: &BytesStart, name: &str) -> Option<String> {
    let found = element.try_get_attribute(name).ok()??;
    let value = found.normalized_value(quick_xml::XmlVersion::Implicit1_0);
    Some(value.ok()?.into_owned())
}

fn xml(text: &str) -> (Found, Vec<String>) {
    let mut found = Found::new();
    let mut sources = Vec::new();
    let mut reader = quick_xml::Reader::from_str(text);
    let (mut package, mut file, mut in_source) = (String::new(), None::<String>, false);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let of = |name| attribute(&e, name);
                match e.local_name().as_ref() {
                    // Of JaCoCo: a file is said in its package.
                    "package" => package = of("name").unwrap_or_default(),
                    "sourcefile" => {
                        let name = of("name").unwrap_or_default();
                        file = Some(match package.is_empty() {
                            true => name,
                            false => format!("{package}/{name}"),
                        });
                    }
                    // Of Cobertura, which has classes, and of Clover, which has
                    // files and says classes in them.
                    "class" => file = of("filename").or(file),
                    "file" => file = of("path").or_else(|| of("name")),
                    "source" => in_source = true,
                    "line" => {
                        let number = |name| of(name).and_then(|n| n.parse::<f64>().ok());
                        let count = number("hits").or_else(|| number("count"));
                        let count = count.or_else(|| number("ci"));
                        let at = of("nr").or_else(|| of("number")).or_else(|| of("num"));
                        let at = at.and_then(|at| at.parse().ok());
                        if let (Some(file), Some(at), Some(count)) = (&file, at, count) {
                            let lines = found.entry(file.clone()).or_default();
                            add(lines, at, count > 0.0);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(text)) if in_source => {
                sources.push(text.trim().to_owned());
                in_source = false;
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "source" => in_source = false,
            Ok(Event::Eof) | Err(_) => return (found, sources),
            Ok(_) => {}
        }
    }
}

/// The files of the project that the names of the reports are.
struct Names<'a> {
    folder: &'a Path,
    root: &'a Path,
    files: HashSet<String>,
    by_name: HashMap<String, Vec<String>>,
    modules: Vec<crate::go::Module>,
    known: HashMap<(String, PathBuf), Option<String>>,
}

impl<'a> Names<'a> {
    fn of(folder: &'a Path, root: &'a Path) -> Names<'a> {
        let never = AtomicBool::new(false);
        let (files, _) = vyron_filesystem::project::list_files(root, &Exclude::default(), &never);
        let modules = crate::go::modules(root, &files);
        let own = files
            .iter()
            .map(|file| file.to_string_lossy().replace('\\', "/"));
        let files: HashSet<String> = own
            .filter(|file| !file.split('/').any(|part| NOT_OWN.contains(&part)))
            .collect();
        let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
        for file in &files {
            let name = file.rsplit('/').next().unwrap_or(file);
            by_name
                .entry(name.to_owned())
                .or_default()
                .push(file.clone());
        }
        Names {
            folder,
            root,
            files,
            by_name,
            modules,
            known: HashMap::new(),
        }
    }

    /// The file `name` of a report; none when it is not one of the project, or
    /// may be several.
    fn file(&mut self, name: &str, sources: &[String], report: &Path) -> Option<String> {
        let at = report.parent().unwrap_or(report).to_path_buf();
        let key = (name.to_owned(), at);
        if let Some(known) = self.known.get(&key) {
            return known.clone();
        }
        let found = self.find(name, sources, &key.1);
        self.known.insert(key, found.clone());
        found
    }

    fn find(&self, name: &str, sources: &[String], report: &Path) -> Option<String> {
        let own = |path: &Path| {
            let name = placed(&path.to_string_lossy(), self.root);
            let name = tidy(&name);
            self.files.contains(&name).then_some(name)
        };
        // `\` is a name like another elsewhere, but not in a report.
        let name = name.replace('\\', "/");
        let name = name.trim_start_matches("file://");
        let from = [self.folder, self.root].into_iter().map(Path::to_path_buf);
        let sources = sources.iter().map(|source| self.folder.join(source));
        let mut places = sources.chain(from).map(|place| place.join(name));
        if let Some(file) = places.find_map(|place| own(&place)) {
            return Some(file);
        }
        if name.ends_with(".go")
            && let Some((package, file)) = name.rsplit_once('/')
        {
            let folder = crate::go::folder_of(package, &self.modules)?;
            return own(&folder.join(file));
        }
        // `shop/Cart.java`, in the folder of the code: the one that ends so.
        // Only the tools of Java name a file by its package.
        let end = Path::new(name).extension().and_then(|e| e.to_str());
        if !matches!(end, Some("java" | "kt" | "scala" | "groovy")) || name.starts_with('/') {
            return None;
        }
        let last = name.rsplit('/').next()?;
        let there = self.by_name.get(last)?;
        let end = format!("/{name}");
        let mut ends: Vec<&String> = there.iter().filter(|file| file.ends_with(&end)).collect();
        if ends.is_empty() {
            // In Kotlin, the folder is not always that of the package.
            ends = there.iter().collect();
        }
        // Two modules may each have one: the nearest of the report.
        let report = placed(&report.to_string_lossy(), self.root);
        let near = |file: &str| {
            let both = file.split('/').zip(report.split('/'));
            both.take_while(|(a, b)| a == b).count()
        };
        let nearest = ends.iter().map(|file| near(file)).max()?;
        ends.retain(|file| near(file) == nearest);
        match &ends[..] {
            [only] => Some((*only).clone()),
            _ => None,
        }
    }
}

/// A path without `.` nor `..`.
fn tidy(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "." => {}
            ".." if out.last().is_some_and(|last| *last != "..") => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines of a report, as `file +1 -2`.
    fn shown(text: &str) -> Vec<String> {
        let (found, _) = told(text);
        let line = |(line, ran): (&usize, &bool)| format!("{}{line}", if *ran { '+' } else { '-' });
        found
            .iter()
            .map(|(file, lines)| {
                let lines: Vec<String> = lines.iter().map(line).collect();
                format!("{file} {}", lines.join(" "))
            })
            .collect()
    }

    #[test]
    fn reads_what_each_tool_writes() {
        let lcov = "TN:\nSF:src/cart.js\nDA:1,1\nDA:2,0\nDA:3,4.1e+06,abc\nDA:x,1\nend_of_record\n\
                    DA:9,1\nSF:src/cart.js\nDA:2,3\nend_of_record\nSF:src/tax.js\nend_of_record\n";
        assert_eq!(shown(lcov), ["src/cart.js +1 +2 +3", "src/tax.js "]);
        let go = "mode: set\nexample.com/shop/cart.go:3.26,4.13 1 1\n\
                  example.com/shop/cart.go:4.13,6.3 1 0\nnot one\n";
        assert_eq!(shown(go), ["example.com/shop/cart.go +3 +4 -5 -6"]);
        let jacoco = r#"<?xml version="1.0"?><!DOCTYPE report PUBLIC "a" "b"><report name="shop">
            <package name="shop"><class name="shop/Cart" sourcefilename="Cart.java">
            <method name="total" line="3"/></class><sourcefile name="Cart.java">
            <line nr="3" mi="0" ci="4" mb="0" cb="0"/><line nr="5" mi="2" ci="0"/>
            </sourcefile></package></report>"#;
        assert_eq!(shown(jacoco), ["shop/Cart.java +3 -5"]);
        let cobertura = r#"<coverage line-rate="0.5"><sources><source>/home/nora/shop/</source>
            </sources><packages><package name="Shop"><classes>
            <class name="Shop.Cart" filename="Cart.cs"><methods><method name="Total"><lines>
            <line number="7" hits="2"/></lines></method></methods><lines>
            <line number="7" hits="2" branch="False"/><line number="9" hits="0"/></lines>
            </class></classes></package></packages></coverage>"#;
        assert_eq!(shown(cobertura), ["Cart.cs +7 -9"]);
        assert_eq!(told(cobertura).1, ["/home/nora/shop/"]);
        let clover = r#"<coverage generated="1"><project timestamp="1">
            <file name="/home/nora/shop/src/Cart.php"><class name="Cart"/>
            <line num="6" type="method" name="total" count="1"/><line num="8" type="stmt" count="0"/>
            </file></project></coverage>"#;
        assert_eq!(shown(clover), ["/home/nora/shop/src/Cart.php +6 -8"]);
        let llvm = r#"{"data": [{"files": [{"filename": "/s/Cart.swift", "segments": [
            [2, 40, 1, true, true, false], [3, 12, 1, true, true, false],
            [3, 19, 0, true, true, true], [3, 20, 0, true, true, false],
            [5, 6, 1, true, false, false], [7, 2, 0, false, false, false]]}]}]}"#;
        assert_eq!(shown(llvm), ["/s/Cart.swift +2 +3 -4 -5 +6 +7"]);
        let simplecov = r#"{"RSpec": {"coverage": {"/s/cart.rb": {"lines": [1, null, 0]},
            "/s/old.rb": [null, 2]}, "timestamp": 1}}"#;
        assert_eq!(shown(simplecov), ["/s/cart.rb +1 -3", "/s/old.rb +2"]);
        for nothing in [
            "",
            "hello",
            "{",
            "<a",
            "<coverage><line number='1'",
            "mode:",
        ] {
            assert!(shown(nothing).is_empty(), "{nothing}");
        }
    }

    #[test]
    fn a_name_leads_to_one_file_of_the_project() {
        let root = std::env::temp_dir().join(format!("vyron-lines-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (file, text) in [
            ("web/src/cart.js", "a"),
            ("server/go.mod", "module example.com/shop\n"),
            ("server/cart/cart.go", "a"),
            ("shop/src/main/java/shop/Cart.java", "a"),
            ("back/src/main/java/shop/Cart.java", "a"),
            ("back/src/main/kotlin/Tax.kt", "a"),
            ("node_modules/x/index.js", "a"),
        ] {
            let file = root.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let web = root.join("web");
        let mut names = Names::of(&web, &root);
        let report = root.join("back/target/site/jacoco/jacoco.xml");
        let whole = root.join("web/src/cart.js");
        let sources = [web.join("src").to_string_lossy().into_owned()];
        for (name, sources, file) in [
            ("src/cart.js", &[][..], Some("web/src/cart.js")),
            ("./src/../src/cart.js", &[], Some("web/src/cart.js")),
            (r"src\cart.js", &[], Some("web/src/cart.js")),
            ("web/src/cart.js", &[], Some("web/src/cart.js")),
            (&whole.to_string_lossy(), &[], Some("web/src/cart.js")),
            ("cart.js", &sources, Some("web/src/cart.js")),
            (
                "example.com/shop/cart/cart.go",
                &[],
                Some("server/cart/cart.go"),
            ),
            (
                "shop/Cart.java",
                &[],
                Some("back/src/main/java/shop/Cart.java"),
            ),
            ("shop/Tax.kt", &[], Some("back/src/main/kotlin/Tax.kt")),
            // Not of the project, or of none known.
            ("../node_modules/x/index.js", &[], None),
            ("/usr/lib/python3/cart.js", &[], None),
            ("fmt/cart.go", &[], None),
            ("src/none.js", &[], None),
            ("other/cart.js", &[], None),
        ] {
            assert_eq!(
                names.file(name, sources, &report).as_deref(),
                file,
                "{name}"
            );
        }
        // Two of them, and nothing says which.
        let far = root.join("all/jacoco.xml");
        assert_eq!(names.file("shop/Cart.java", &[], &far), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
