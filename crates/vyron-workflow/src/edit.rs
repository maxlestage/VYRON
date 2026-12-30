//! Changes the steps of a workflow in the text of its file, without anybody
//! writing it. Only the words that change are touched: all the rest, comments
//! and blank lines included, stays as the person wrote it, to the byte.
//!
//! A step that says no `needs` waits for the one just above. When a change
//! would give it another, it is said: no step ever waits for something else
//! than before without the person asking for it.

use crate::file::{Check, Fault, System, When, Workflow, Wrong, read};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use toml_edit::{Array, Document, Item, Table};
use vyron_filesystem::tasks::Task;

mod whole;

pub use whole::{Cover, Whole, change_whole, cover};

/// The words of a step, in the order they are written.
const WORDS: [&str; 18] = [
    "id",
    "name",
    "needs",
    "when",
    "on",
    "run",
    "task",
    "check",
    "extension",
    "limit",
    "tries",
    "ask",
    "keys",
    "files",
    "makes",
    "writes",
    "internet",
    "keep",
];

/// A step as its file says it, to be shown and changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    /// Its name for the person; empty: its id.
    pub name: String,
    /// What it does.
    pub work: Work,
    /// The ids of the steps it waits for.
    pub needs: Vec<String>,
    /// Whether it wants them to have passed.
    pub when: When,
    /// The systems it is for: all of them when empty.
    pub on: Vec<System>,
    /// The longest one try lasts, as the person writes it; empty: no limit.
    pub limit: String,
    /// How many times its command is tried at most, from 1.
    pub tries: u32,
    /// What the person has to agree to; empty: nothing.
    pub ask: String,
    /// The names of the keys it is given.
    pub keys: Vec<String>,
    /// All that its command reads.
    pub files: Vec<String>,
    /// What its command makes.
    pub makes: Vec<String>,
    /// What is kept of it.
    pub keep: Vec<String>,
    /// Where it writes, behind a wall; none without a wall.
    pub writes: Option<Vec<String>>,
    /// Whether it reaches the Internet from behind its wall.
    pub internet: bool,
}

/// What a step does, as its file says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    /// This command.
    Run(String),
    /// This task of the project.
    Task(String),
    /// This check.
    Check(Check),
    /// This command of an extension.
    Extension(String),
}

impl Default for Sheet {
    fn default() -> Sheet {
        Sheet {
            name: String::new(),
            work: Work::Run(String::new()),
            needs: Vec::new(),
            when: When::Passed,
            on: Vec::new(),
            limit: String::new(),
            tries: 1,
            ask: String::new(),
            keys: Vec::new(),
            files: Vec::new(),
            makes: Vec::new(),
            keep: Vec::new(),
            writes: None,
            internet: false,
        }
    }
}

/// What the person changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A step more, at the end of the workflow.
    Add(Sheet),
    /// The step of this id is as this sheet says.
    Put(String, Sheet),
    /// The step of this id goes away, with the comment just above it. Those
    /// that waited for it wait for what it waited for.
    Remove(String),
}

/// A file once it is changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// All its text.
    pub text: String,
    /// The id of the step that was added or changed.
    pub step: Option<String>,
}

/// Why nothing was changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The file would be wrong, or is already.
    Wrong(Vec<Wrong>),
    /// It has no such workflow or step any more.
    Gone,
    /// It is written in a way that only a person can change: its steps are
    /// not under `[[workflow.step]]`.
    ByHand,
}

impl From<Vec<Fault>> for Refused {
    fn from(faults: Vec<Fault>) -> Refused {
        // Their lines are those of a text that nobody will see.
        Refused::Wrong(faults.into_iter().map(|fault| fault.what).collect())
    }
}

/// What the file says of a step.
pub fn sheet(text: &str, workflow: &str, step: &str) -> Option<Sheet> {
    let doc = Document::parse(text).ok()?;
    let steps = steps(&doc, workflow).ok()?;
    let at = steps.iter().position(|its| its.id == step)?;
    Some(steps[at].sheet(at.checked_sub(1).map(|before| &*steps[before].id)))
}

/// Whether a step says nothing of what it waits for: it comes after the one
/// above it, that may have nothing to do with it.
pub(crate) fn goes_without_saying(text: &str, workflow: &str, step: &str) -> bool {
    let Ok(doc) = Document::parse(text) else {
        return false;
    };
    let steps = steps(&doc, workflow).unwrap_or_default();
    let its = steps.iter().find(|its| its.id == step);
    its.is_some_and(|its| its.get("needs").is_none())
}

/// The text of the file once this is changed in a workflow; checked whole, as
/// it is before anything runs.
pub fn change(
    text: &str,
    workflow: &str,
    change: Change,
    tasks: &[Task],
) -> Result<Changed, Refused> {
    let find = |text: &str| {
        let all = read(text, tasks)?;
        let found = all.iter().position(|w| w.id == workflow);
        found.map(|at| (all, at)).ok_or(Refused::Gone)
    };
    let (before, at) = find(text)?;
    let mut waits = waits(&before[at]);
    let doc = Document::parse(text).map_err(|_| Refused::ByHand)?;
    let steps = steps(&doc, workflow)?;
    let place = |id: &str| steps.iter().position(|its| its.id == id);
    let mut edits = Edits::new(text);
    let step = match &change {
        Change::Add(sheet) => {
            let last = steps.last().ok_or(Refused::Gone)?;
            let id = new_id(&sheet.name, "step", &|id| place(id).is_some());
            let end = edits.end;
            let block = block(sheet, &id, Some(&last.id), end);
            edits.lines(edits.after(last), &format!("{end}{block}"));
            waits.insert(id.clone(), sheet.needs.iter().cloned().collect());
            Some(id)
        }
        Change::Put(id, sheet) => {
            let at = place(id).ok_or(Refused::Gone)?;
            let above = at.checked_sub(1).map(|above| &*steps[above].id);
            let old = steps[at].sheet(above);
            edits.put(&steps[at], &old, sheet, id);
            waits.insert(id.clone(), sheet.needs.iter().cloned().collect());
            Some(id.clone())
        }
        Change::Remove(id) => {
            let its = &steps[place(id).ok_or(Refused::Gone)?];
            if steps.len() == 1 {
                let empty = Wrong::NoStep(workflow.to_owned());
                return Err(Refused::Wrong(vec![empty]));
            }
            let end = edits.after(its);
            edits.cut(edits.with_its_comment(its.start)..end);
            let instead = waits.remove(id).unwrap_or_default();
            for other in waits.values_mut() {
                if other.remove(id) {
                    other.extend(instead.iter().cloned());
                }
            }
            None
        }
    };
    let text = settled(&edits.done(), workflow, &waits)?;
    let (after, now) = find(&text)?;
    // Whatever was written, nothing else may have changed.
    let touched = match &change {
        Change::Put(id, _) | Change::Remove(id) => Some(id.as_str()),
        Change::Add(_) => step.as_deref(),
    };
    if !same_but(&before, &after, at, touched) || self::waits(&after[now]) != waits {
        return Err(Refused::ByHand);
    }
    Ok(Changed { text, step })
}

/// Whether two files say the same of all, but of a step; what each waits for
/// apart.
fn same_but(before: &[Workflow], after: &[Workflow], at: usize, step: Option<&str>) -> bool {
    let bare = |all: &[Workflow]| -> Vec<Workflow> {
        let mut all = all.to_vec();
        for (place, workflow) in all.iter_mut().enumerate() {
            workflow.line = 0;
            for step in &mut workflow.steps {
                step.line = 0;
            }
            if place == at {
                workflow.steps.retain(|its| Some(&*its.id) != step);
                workflow.steps.sort_by(|a, b| a.id.cmp(&b.id));
                workflow.steps.iter_mut().for_each(|its| its.needs.clear());
            }
        }
        all
    };
    bare(before) == bare(after)
}

/// A step as it is written for the first time; `above`: the id of the one
/// just above it, which it waits for without a word.
fn block(sheet: &Sheet, id: &str, above: Option<&str>, end: &str) -> String {
    let mut block = format!("[[workflow.step]]{end}id = {}", quoted(id));
    let implied = match above {
        Some(above) => sheet.needs == [above],
        None => sheet.needs.is_empty(),
    };
    for (word, value) in words(sheet, id) {
        if let Some(value) = value.filter(|_| word != "needs" || !implied) {
            block.push_str(&format!("{end}{word} = {value}"));
        }
    }
    block
}

type Waits = HashMap<String, BTreeSet<String>>;

/// The ids each step waits for.
fn waits(workflow: &Workflow) -> Waits {
    let ids = |needs: &[usize]| {
        let ids = needs.iter().map(|need| workflow.steps[*need].id.clone());
        ids.collect()
    };
    let steps = workflow.steps.iter();
    steps
        .map(|step| (step.id.clone(), ids(&step.needs)))
        .collect()
}

/// The text where each step waits for these: it is said when the one above is
/// not the right one any more.
fn settled(text: &str, workflow: &str, waits: &Waits) -> Result<String, Refused> {
    // What was typed may not be TOML any more only by a fault of this file.
    let doc = Document::parse(text).map_err(|_| Refused::ByHand)?;
    let steps = steps(&doc, workflow)?;
    let mut edits = Edits::new(text);
    let mut above = None;
    for step in &steps {
        let old = step.sheet(above);
        above = Some(&*step.id);
        let Some(wants) = waits.get(&step.id) else {
            continue;
        };
        if old.needs.iter().collect::<BTreeSet<_>>() != wants.iter().collect() {
            let mut new = old.clone();
            new.needs.retain(|id| wants.contains(id));
            let more = wants.iter().filter(|id| !old.needs.contains(id));
            new.needs.extend(more.cloned());
            edits.put(step, &old, &new, &step.id);
        }
    }
    Ok(edits.done())
}

/// A word of a step, and where it is.
struct Said<'a> {
    word: &'a str,
    key: Range<usize>,
    value: Range<usize>,
    item: &'a Item,
}

/// A step, and where it is.
struct Written<'a> {
    id: String,
    /// Where its `[[workflow.step]]` starts.
    start: usize,
    said: Vec<Said<'a>>,
}

/// The workflow of this id in the file.
fn table<'a>(doc: &'a Document<&str>, workflow: &str) -> Result<&'a Table, Refused> {
    let all = doc.get("workflow").and_then(Item::as_array_of_tables);
    let mut all = all.ok_or(Refused::ByHand)?.iter();
    let found = all.find(|table| id_of(table).as_deref() == Some(workflow));
    found.ok_or(Refused::Gone)
}

fn id_of(table: &Table) -> Option<String> {
    table.get("id").and_then(Item::as_str).map(str::to_owned)
}

/// What a table says by itself, and where; none when that cannot be told.
fn written(table: &Table) -> Option<Written<'_>> {
    let own = table.iter().filter(|(_, item)| item.is_value());
    let said = own.map(|(word, item)| {
        Some(Said {
            word,
            key: table.key(word)?.span()?,
            value: item.span()?,
            item,
        })
    });
    let mut said: Vec<Said> = said.collect::<Option<_>>()?;
    said.sort_by_key(|said| said.value.start);
    Some(Written {
        id: id_of(table)?,
        start: table.span()?.start,
        said,
    })
}

/// The steps of a workflow, as they follow each other in the file.
fn steps<'a>(doc: &'a Document<&str>, workflow: &str) -> Result<Vec<Written<'a>>, Refused> {
    let steps = table(doc, workflow)?.get("step");
    let steps = steps.and_then(Item::as_array_of_tables);
    let steps = steps.ok_or(Refused::ByHand)?.iter().map(written);
    steps.collect::<Option<_>>().ok_or(Refused::ByHand)
}

impl Written<'_> {
    fn get(&self, word: &str) -> Option<&Said<'_>> {
        self.said.iter().find(|said| said.word == word)
    }

    /// What it says; `above`: the id of the step it waits for when it does
    /// not say it.
    fn sheet(&self, above: Option<&str>) -> Sheet {
        let text = |word: &str| self.get(word).and_then(|said| said.item.as_str());
        let owned = |word: &str| text(word).unwrap_or_default().to_owned();
        let list = |word: &str| self.get(word).map(|said| strings(said.item));
        let all = |word: &str| list(word).unwrap_or_default();
        let one = |word: &str| text(word).unwrap_or_default();
        let work = if let Some(task) = text("task") {
            Work::Task(task.to_owned())
        } else if let Some(word) = text("check") {
            let check = Check::ALL.into_iter().find(|check| check.word() == word);
            Work::Check(check.unwrap_or(Check::Secrets))
        } else if let Some(command) = text("extension") {
            Work::Extension(command.to_owned())
        } else {
            Work::Run(owned("run"))
        };
        let when = When::ALL.into_iter().find(|w| w.word() == one("when"));
        let on = all("on");
        let tries = self.get("tries").and_then(|said| said.item.as_integer());
        Sheet {
            name: owned("name"),
            work,
            needs: list("needs").unwrap_or_else(|| above.map(str::to_owned).into_iter().collect()),
            when: when.unwrap_or(When::Passed),
            on: System::ALL
                .into_iter()
                .filter(|system| on.iter().any(|word| word == system.word()))
                .collect(),
            limit: owned("limit"),
            tries: tries.and_then(|n| u32::try_from(n).ok()).unwrap_or(1),
            ask: owned("ask"),
            keys: all("keys"),
            files: all("files"),
            makes: all("makes"),
            keep: all("keep"),
            writes: list("writes"),
            internet: self
                .get("internet")
                .is_some_and(|said| said.item.as_bool() == Some(true)),
        }
    }
}

/// The texts of a list.
fn strings(item: &Item) -> Vec<String> {
    let all = item.as_array().into_iter().flat_map(Array::iter);
    all.filter_map(|one| one.as_str().map(str::to_owned))
        .collect()
}

/// A text as TOML writes it.
pub(crate) fn quoted(text: &str) -> String {
    toml::Value::from(text).to_string()
}

fn listed(all: &[String]) -> String {
    let all: Vec<String> = all.iter().map(|one| quoted(one)).collect();
    format!("[{}]", all.join(", "))
}

/// What each word of a step has to be, but its id: none when it has nothing
/// to say.
fn words(sheet: &Sheet, id: &str) -> Vec<(&'static str, Option<String>)> {
    let text = |text: &str| (!text.trim().is_empty()).then(|| quoted(text.trim()));
    let list = |all: &[String]| (!all.is_empty()).then(|| listed(all));
    let (work, does) = match &sheet.work {
        // Even empty: the reader of the file says what is missing.
        Work::Run(command) => ("run", quoted(command.trim())),
        Work::Task(task) => ("task", quoted(task)),
        Work::Check(check) => ("check", quoted(check.word())),
        Work::Extension(command) => ("extension", quoted(command)),
    };
    let on: Vec<String> = sheet.on.iter().map(|one| one.word().to_owned()).collect();
    let of = |word: &'static str| {
        let value = match word {
            "name" => text(&sheet.name).filter(|_| sheet.name.trim() != id),
            "needs" => Some(listed(&sheet.needs)),
            "when" => (sheet.when != When::Passed).then(|| quoted(sheet.when.word())),
            "on" => list(&on),
            "limit" => text(&sheet.limit),
            "tries" => (sheet.tries != 1).then(|| sheet.tries.to_string()),
            "ask" => text(&sheet.ask),
            "keys" => list(&sheet.keys),
            "files" => list(&sheet.files),
            "makes" => list(&sheet.makes),
            "keep" => list(&sheet.keep),
            // Even empty, it puts the step behind a wall.
            "writes" => sheet.writes.as_deref().map(listed),
            "internet" => (sheet.internet && sheet.writes.is_some()).then(|| "true".to_owned()),
            word => (word == work).then(|| does.clone()),
        };
        (word, value)
    };
    WORDS.into_iter().skip(1).map(of).collect()
}

/// An id from a name: what the file calls it; `or`: for a name that gives
/// none.
fn new_id(name: &str, or: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let mut id = String::new();
    for c in name.to_lowercase().chars() {
        let plain = match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => "a",
            'ç' => "c",
            'è' | 'é' | 'ê' | 'ë' => "e",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'ñ' => "n",
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => "o",
            'ù' | 'ú' | 'û' | 'ü' => "u",
            'æ' => "ae",
            'œ' => "oe",
            c if c.is_ascii_alphanumeric() => {
                id.push(c);
                continue;
            }
            _ if id.ends_with('-') || id.is_empty() => "",
            _ => "-",
        };
        id.push_str(plain);
    }
    id.truncate(40);
    let id = match id.trim_end_matches('-') {
        "" => or,
        id => id,
    };
    free(id, taken)
}

/// This name, or the first one with a number that is not taken.
pub(crate) fn free(name: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let numbered = (2..).map(|n| format!("{name}-{n}"));
    let mut all = std::iter::once(name.to_owned()).chain(numbered);
    all.find(|name| !taken(name)).unwrap_or_default()
}

/// What changes in a text, all told by its places before any of it.
struct Edits<'a> {
    text: &'a str,
    /// How its lines end.
    end: &'static str,
    all: Vec<(Range<usize>, String)>,
}

impl<'a> Edits<'a> {
    fn new(text: &'a str) -> Edits<'a> {
        let line = text.split_inclusive('\n').next().unwrap_or_default();
        Edits {
            text,
            end: if line.ends_with("\r\n") { "\r\n" } else { "\n" },
            all: Vec::new(),
        }
    }

    fn done(mut self) -> String {
        // What is put at a place stays in the order it was told.
        self.all.sort_by_key(|(range, _)| range.start);
        let mut out = String::new();
        let mut at = 0;
        for (range, new) in self.all {
            out.push_str(self.text.get(at..range.start).unwrap_or_default());
            out.push_str(&new);
            at = at.max(range.end);
        }
        out.push_str(&self.text[at..]);
        out
    }

    /// Where the line of this place starts.
    fn line(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |end| end + 1)
    }

    /// Where the line after this place starts; the end of the text without
    /// any.
    fn next(&self, at: usize) -> usize {
        let end = self.text[at..].find('\n');
        end.map_or(self.text.len(), |end| at + end + 1)
    }

    /// Puts lines at a place where a line starts, or at the end of the text.
    fn lines(&mut self, at: usize, lines: &str) {
        let starts = at == 0 || self.text[..at].ends_with('\n');
        let new = match starts {
            true => format!("{lines}{}", self.end),
            false => format!("{}{lines}", self.end),
        };
        self.all.push((at..at, new));
    }

    /// Where a step ends: after its last word, and the comments right under
    /// it that do not lead to something else.
    fn after(&self, step: &Written) -> usize {
        let last = step.said.last().map_or(step.start, |said| said.value.end);
        let end = self.next(last);
        let mut at = end;
        while self.text[at..]
            .trim_start_matches([' ', '\t'])
            .starts_with('#')
        {
            at = self.next(at);
        }
        let led = self.text[at..].trim_start_matches([' ', '\t']);
        if led.starts_with('[') { end } else { at }
    }

    /// Where the comment just above a place starts, or its line.
    fn with_its_comment(&self, at: usize) -> usize {
        let mut start = self.line(at);
        while start > 0 {
            let above = self.line(start - 1);
            if !self.text[above..start].trim_start().starts_with('#') {
                break;
            }
            start = above;
        }
        start
    }

    /// Takes whole lines away, and the blank ones before them.
    fn cut(&mut self, lines: Range<usize>) {
        let mut start = lines.start;
        while start > 0 {
            let above = self.line(start - 1);
            if !self.text[above..start].trim().is_empty() {
                break;
            }
            start = above;
        }
        self.all.push((start..lines.end, String::new()));
    }

    /// Writes what changes from a sheet to another.
    fn put(&mut self, step: &Written, old: &Sheet, new: &Sheet, id: &str) {
        let (was, is) = (words(old, id), words(new, id));
        let work = |all: &[(&'static str, Option<String>)]| {
            let word = |(word, value): &(&'static str, Option<String>)| {
                (["run", "task", "check", "extension"].contains(word) && value.is_some())
                    .then_some(*word)
            };
            all.iter().find_map(word)
        };
        let (left, taken) = (work(&was), work(&is));
        for ((word, was), (_, is)) in was.iter().zip(is) {
            if *was == is {
                continue;
            }
            // Another work takes the place of the one before.
            let instead = left.filter(|_| taken == Some(word) && left != taken);
            if left == Some(word) && left != taken {
                continue;
            }
            self.word(step, &WORDS, (word, instead), is, list_of(new, word));
        }
    }

    /// Writes what a word is now, or takes it away; `instead`: the word whose
    /// place it takes, `wants`: what its list holds, `order`: that of the
    /// words of such a thing.
    fn word(
        &mut self,
        its: &Written,
        order: &[&str],
        (word, instead): (&str, Option<&str>),
        is: Option<String>,
        wants: Option<&[String]>,
    ) {
        match (its.get(instead.unwrap_or(word)), is) {
            (Some(said), Some(value)) => {
                if let Some(all) = said.item.as_array().filter(|_| instead.is_none())
                    && let Some(wants) = wants
                    && self.list(all, wants)
                {
                    return;
                }
                self.keep_comments(said);
                if instead.is_some() {
                    self.all.push((said.key.clone(), word.to_owned()));
                }
                self.all.push((said.value.clone(), value));
            }
            (Some(said), None) => {
                self.keep_comments(said);
                let line = self.line(said.key.start);
                let end = self.next(said.value.end);
                let after = comments(&self.text[said.value.end..end]);
                let after = after.iter().map(|text| self.own_line(said, text));
                let after = after.collect();
                self.all.push((line..end, after));
            }
            (None, Some(value)) => self.say(its, order, word, &value),
            (None, None) => {}
        }
    }

    /// A comment on a line of its own, where a word is.
    fn own_line(&self, said: &Said, comment: &str) -> String {
        format!("{}{comment}{}", self.indent(said), self.end)
    }

    fn indent(&self, said: &Said) -> &'a str {
        let line = &self.text[self.line(said.key.start)..said.key.start];
        &line[..line.len() - line.trim_start().len()]
    }

    /// The comments inside a value that goes away, over it.
    fn keep_comments(&mut self, said: &Said) {
        let line = self.line(said.key.start);
        for comment in comments(&self.text[said.value.clone()]) {
            self.all.push((line..line, self.own_line(said, comment)));
        }
    }

    /// Says a word that it did not.
    fn say(&mut self, its: &Written, order: &[&str], word: &str, value: &str) {
        let rank = |word: &str| order.iter().position(|known| *known == word);
        let before = its.said.iter().filter(|said| rank(said.word) < rank(word));
        let Some(said) = before.max_by_key(|said| rank(said.word)) else {
            return;
        };
        let line = format!("{}{word} = {value}", self.indent(said));
        self.lines(self.next(said.value.end), &line);
    }

    /// Takes some away from a list and puts some at its end, without touching
    /// the others; whether it could.
    fn list(&mut self, all: &Array, wants: &[String]) -> bool {
        let spans: Option<Vec<Range<usize>>> = all.iter().map(|one| one.span()).collect();
        let Some(spans) = spans else {
            return false;
        };
        let had: Vec<&str> = all.iter().filter_map(|one| one.as_str()).collect();
        let stays: Vec<usize> = (0..had.len())
            .filter(|at| wants.iter().any(|want| want == had[*at]))
            .collect();
        let kept = stays.iter().map(|at| had[*at]);
        // Something of it stays, in the same order.
        if stays.is_empty() || !kept.eq(wants.iter().take(stays.len()).map(String::as_str)) {
            return false;
        }
        let last = stays[stays.len() - 1];
        for at in 0..had.len() {
            if stays.contains(&at) {
                continue;
            }
            let gone = if at < last {
                spans[at].start..spans[at + 1].start
            } else {
                spans[at - 1].end..spans[at].end
            };
            let mut left = String::new();
            for comment in comments(&self.text[gone.clone()]) {
                left.push_str(&format!("{comment}{}", self.end));
            }
            if at > last && !left.is_empty() {
                left.insert(0, ' ');
            }
            self.all.push((gone, left));
        }
        let more = wants[stays.len()..].iter();
        let more: String = more.map(|one| format!(", {}", quoted(one))).collect();
        if !more.is_empty() {
            self.all.push((spans[last].end..spans[last].end, more));
        }
        true
    }
}

fn list_of<'s>(sheet: &'s Sheet, word: &str) -> Option<&'s [String]> {
    match word {
        "needs" => Some(&sheet.needs),
        "keys" => Some(&sheet.keys),
        "files" => Some(&sheet.files),
        "makes" => Some(&sheet.makes),
        "keep" => Some(&sheet.keep),
        "writes" => sheet.writes.as_deref(),
        _ => None,
    }
}

/// The comments of a piece of TOML that starts out of any text.
fn comments(piece: &str) -> Vec<&str> {
    let mut all = Vec::new();
    let mut rest = piece;
    while let Some(at) = rest.find(['#', '"', '\'']) {
        rest = &rest[at..];
        if rest.starts_with('#') {
            let end = rest.find('\n').unwrap_or(rest.len());
            all.push(rest[..end].trim_end());
            rest = &rest[end..];
            continue;
        }
        let mark = &rest[..1];
        let three = mark.repeat(3);
        let mark = if rest.starts_with(&three) {
            &three
        } else {
            mark
        };
        rest = &rest[mark.len()..];
        // Up to what closes it.
        loop {
            let slash = (!mark.starts_with('\'')).then(|| rest.find('\\')).flatten();
            let close = rest.find(mark).unwrap_or(rest.len());
            match slash.filter(|slash| *slash < close) {
                Some(slash) => {
                    let after = rest[slash + 1..].chars().next().map_or(0, char::len_utf8);
                    rest = &rest[slash + 1 + after..];
                }
                None => {
                    rest = rest.get(close + mark.len()..).unwrap_or_default();
                    break;
                }
            }
        }
        // Up to two more quotes may end a long text.
        if mark.len() == 3 {
            rest = rest.trim_start_matches(&mark[..1]);
        }
    }
    all
}

#[cfg(test)]
mod tests;
