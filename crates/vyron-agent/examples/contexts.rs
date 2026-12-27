//! The old context of a question and the new one, on the same questions:
//! how many of the definitions its lines use each gives the model.
//!
//! A question is a function of the project. The old context was the file
//! around it; the new one adds what `context::used` finds in the others.
//!
//! `cargo run --release -p vyron-agent --example contexts <folder> [questions]`

use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use vyron_agent::context::{BESIDE, Project, beside, used};
use vyron_agent::index::Index;
use vyron_agent::symbols;
use vyron_filesystem::Exclude;

/// The most of its file that goes with a question.
const AROUND: usize = 24_000;
/// The most lines of a question.
const LINES: usize = 40;

/// The bytes of so many lines of a text, from a line on (from 0).
fn lines(text: &str, from: usize, most: usize) -> std::ops::Range<usize> {
    let mut at = 0;
    let (mut start, mut end) = (text.len(), text.len());
    for (n, line) in text.split_inclusive('\n').enumerate() {
        if n == from {
            start = at;
        }
        at += line.len();
        if n + 1 == from + most {
            end = at;
            break;
        }
    }
    start..end.max(start)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(root) = args.first().map(Path::new) else {
        eprintln!("contexts <folder> [questions]");
        return;
    };
    let most: usize = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(500);
    let exclude = Exclude::new(&["target", "node_modules", ".git"]);
    let go = AtomicBool::new(false);
    // Every definition of the project, and every function as a question.
    let mut places: HashMap<String, Vec<(String, usize)>> = HashMap::new();
    let mut asked = Vec::new();
    let mut texts: HashMap<String, Arc<str>> = HashMap::new();
    for f in vyron_filesystem::project::list_files(root, &exclude, &go).0 {
        let rel = f.to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(root.join(&f)).ok();
        let Some(text) = text.filter(|_| symbols::knows(&rel)) else {
            continue;
        };
        let defined = symbols::definitions(&rel, &text);
        for (i, s) in defined.iter().enumerate() {
            let next = defined.get(i + 1).map_or(usize::MAX, |n| n.line);
            places
                .entry(s.name.clone())
                .or_default()
                .push((rel.clone(), s.line));
            if ["fn", "def", "func", "function"]
                .iter()
                .any(|k| s.kind.contains(k))
            {
                asked.push((rel.clone(), s.line, (next - s.line).min(LINES)));
            }
        }
        texts.insert(rel, text.into());
    }
    let index = Index::new(root);
    index.refresh(&exclude, &go);
    let open = HashMap::new();
    let project = Project {
        exclude: &exclude,
        open: &open,
        index: &index,
        quick: true,
    };
    // A call by its name, a type, a constant: not the method of an unknown
    // thing, nor a variable that has the name of a function.
    let word = Regex::new(r"(?:^|[^.\w])(?:(\w{3,})(?:::|!?\()|([A-Z]\w{2,}))").expect("a pattern");
    let step = (asked.len() / most).max(1);
    let (mut needed, mut before, mut after) = (0, 0, 0);
    let (mut questions, mut full, mut full_before, mut more) = (0, 0, 0, 0);
    let mut other = 0;
    for (file, line, long) in asked.iter().step_by(step) {
        let text = &texts[file];
        let code = lines(text, line - 1, *long);
        let around = code.start.saturating_sub(AROUND / 2)..(code.end + AROUND / 2).min(text.len());
        // What the lines use, defined in one place only, but themselves.
        let named = word.captures_iter(&text[code.clone()]);
        let words: HashSet<&str> = named
            .filter_map(|m| Some(m.get(1).or(m.get(2))?.as_str()))
            .collect();
        let uses: Vec<&(String, usize)> = words
            .iter()
            .filter_map(|w| match places.get(*w).map(Vec::as_slice) {
                Some([one]) if symbols::alike(file, &one.0) => Some(one),
                _ => None,
            })
            .filter(|(f, l)| !(f == file && *l >= *line && *l < line + long))
            .collect();
        if uses.is_empty() {
            continue;
        }
        let near =
            |(f, l): &(String, usize)| f == file && around.contains(&lines(text, l - 1, 1).start);
        let found = used(&project, &text[code], (file, text, around.clone()), &go);
        let chosen = beside(found, BESIDE);
        let went: HashSet<&str> = (chosen.sent.iter().filter(|s| s.lines > 0))
            .map(|s| s.path.as_str())
            .collect();
        let old = uses.iter().filter(|u| near(u)).count();
        let new = (uses.iter())
            .filter(|u| near(u) || went.contains(format!("{}:{}", u.0, u.1).as_str()))
            .count();
        questions += 1;
        needed += uses.len();
        before += old;
        after += new;
        full_before += usize::from(old == uses.len());
        full += usize::from(new == uses.len());
        more += chosen.sent.iter().map(|s| s.lines).sum::<usize>();
        other += went
            .iter()
            .filter(|w| !uses.iter().any(|(f, l)| **w == format!("{f}:{l}")))
            .count();
    }
    println!("{questions} questions, {needed} definitions used");
    println!("before: {before} given, {full_before} questions with all of them");
    println!("after: {after} given, {full} questions with all of them");
    println!(
        "{} more lines a question, {other} definitions of a name defined twice",
        more / questions.max(1)
    );
}
