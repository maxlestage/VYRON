//! Changes a workflow as a whole: its name, what starts it, how many steps go
//! at once; adds one with its first step, or takes one away. The same care as
//! for a step: nothing else of the file moves.

use super::{Edits, Refused, Sheet, block, new_id, quoted, steps, strings, table, written};
use crate::file::{Start, Workflow, read};
use toml_edit::Document;
use vyron_filesystem::tasks::Task;

/// The words changed here, in the order they are written.
const WORDS: [&str; 4] = ["id", "name", "at_once", "start"];

/// What a workflow says of itself, to be shown and changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cover {
    /// Its name for the person; empty: its id.
    pub name: String,
    /// What starts it by itself, once the person agreed.
    pub start: Vec<Start>,
    /// How many steps go at the same time at most; none: VYRON chooses.
    pub at_once: Option<u32>,
}

/// What the person changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whole {
    /// One more, after all the file says, with its first step.
    New(Cover, Box<Sheet>),
    /// The workflow of this id is as this says.
    Put(String, Cover),
    /// The workflow of this id goes away, with the comment just above it.
    Remove(String),
}

/// What the file says of a workflow.
pub fn cover(text: &str, workflow: &str) -> Option<Cover> {
    let doc = Document::parse(text).ok()?;
    let its = written(table(&doc, workflow).ok()?)?;
    let start = its.get("start").map(|said| strings(said.item));
    let start = start.unwrap_or_default();
    let name = its.get("name").and_then(|said| said.item.as_str());
    let at_once = its
        .get("at_once")
        .and_then(|said| said.item.as_integer())
        .and_then(|n| u32::try_from(n).ok());
    Some(Cover {
        name: name.unwrap_or_default().to_owned(),
        start: Start::ALL
            .into_iter()
            .filter(|one| start.iter().any(|word| word == one.word()))
            .collect(),
        at_once,
    })
}

/// What each word has to be, but the id: none when it has nothing to say.
fn words(cover: &Cover, id: &str) -> [(&'static str, Option<String>); 3] {
    let name = cover.name.trim();
    let start = (!cover.start.is_empty()).then(|| super::listed(&starts(cover)));
    [
        (
            "name",
            (!name.is_empty() && name != id).then(|| quoted(name)),
        ),
        ("at_once", cover.at_once.map(|n| n.to_string())),
        ("start", start),
    ]
}

fn starts(cover: &Cover) -> Vec<String> {
    let words = cover.start.iter().map(|one| one.word().to_owned());
    words.collect()
}

/// The text of the file once this is done, checked whole, and the id of the
/// workflow that was added or changed.
pub fn change_whole(
    text: &str,
    what: &Whole,
    tasks: &[Task],
) -> Result<(String, Option<String>), Refused> {
    let before = read(text, tasks)?;
    let doc = Document::parse(text).map_err(|_| Refused::ByHand)?;
    let mut edits = Edits::new(text);
    let end = edits.end;
    let id = match what {
        Whole::New(cover, first) => {
            let taken = |id: &str| before.iter().any(|w| w.id == id);
            let id = new_id(&cover.name, "workflow", &taken);
            let mut new = format!("{end}[[workflow]]{end}id = {}", quoted(&id));
            for (word, value) in words(cover, &id) {
                if let Some(value) = value {
                    new.push_str(&format!("{end}{word} = {value}"));
                }
            }
            let step = new_id(&first.name, "step", &|_| false);
            new.push_str(&format!("{end}{end}{}", block(first, &step, None, end)));
            if !text.is_empty() && !text.ends_with('\n') {
                new.insert_str(0, end);
            }
            new.push_str(end);
            edits.all.push((text.len()..text.len(), new));
            Some(id)
        }
        Whole::Put(id, new) => {
            let its = written(table(&doc, id)?).ok_or(Refused::ByHand)?;
            let old = cover(text, id).ok_or(Refused::Gone)?;
            for ((word, was), (_, is)) in words(&old, id).into_iter().zip(words(new, id)) {
                if was != is {
                    let all = starts(new);
                    let wants = (word == "start").then_some(&all[..]);
                    edits.word(&its, &WORDS, (word, None), is, wants);
                }
            }
            Some(id.clone())
        }
        Whole::Remove(id) => {
            let its = written(table(&doc, id)?).ok_or(Refused::ByHand)?;
            let steps = steps(&doc, id)?;
            let end = edits.after(steps.last().unwrap_or(&its));
            edits.cut(edits.with_its_comment(its.start)..end);
            None
        }
    };
    let text = edits.done();
    let after = read(&text, tasks)?;
    // Whatever was written, nothing else may have changed.
    let same = match what {
        Whole::New(..) => {
            after.len() == before.len() + 1 && bare(&after[..before.len()], "") == bare(&before, "")
        }
        Whole::Put(id, _) => bare(&after, id) == bare(&before, id),
        Whole::Remove(id) => {
            let mut left = before.clone();
            left.retain(|w| w.id != *id);
            bare(&after, "") == bare(&left, "")
        }
    };
    let done = match (what, &id) {
        (Whole::Remove(_), _) | (_, None) => true,
        (Whole::New(new, _) | Whole::Put(_, new), Some(id)) => {
            cover(&text, id).is_some_and(|now| words(&now, id) == words(new, id))
        }
    };
    match same && done {
        true => Ok((text, id)),
        false => Err(Refused::ByHand),
    }
}

/// The workflows without the places that move, nor what the one of this id
/// says of itself. Whether another one goes back to one is told by that
/// other one, which may be the one that goes.
fn bare(all: &[Workflow], id: &str) -> Vec<Workflow> {
    let mut all = all.to_vec();
    for workflow in &mut all {
        (workflow.line, workflow.goes_back) = (0, false);
        workflow.steps.iter_mut().for_each(|step| step.line = 0);
        if workflow.id == id {
            workflow.name.clear();
            workflow.start.clear();
            workflow.at_once = None;
        }
    }
    all
}

#[cfg(test)]
mod tests;
