//! What the journal keeps of the work of an agent, in words that no language
//! changes: the window says them in its own.
//!
//! What a file holds is never one of them: the journal says that it was read,
//! or changed, not what is in it.

use crate::agent::{Ask, Step};
use crate::changes::{Fate, FileChange};
use serde_json::Value;
use std::path::Path;
use vyron_agent::external::{self as engine, Kind, Status};
use vyron_agent::verdict::Verdict;
use vyron_agent::{Act, Approval, Held, Limit, Outcome, Update};
use vyron_filesystem::What as Done;
use vyron_journal::{Scribe, What};
use vyron_security::secrets::mask_text;

/// How much is kept of what came of an action, in characters.
const SHORT: usize = 200;

/// The word of an action, and what it is about.
fn act(act: &Act) -> (&'static str, &str) {
    match act {
        Act::List(path) => ("list", path),
        Act::Read(path, _) => ("read", path),
        Act::Search(text) => ("search", text),
        Act::Symbols(text) => ("symbols", text),
        Act::Definition(name) => ("definition", name),
        Act::References(name) => ("references", name),
        Act::Uses(name) => ("uses", name),
        Act::Semantic(text) => ("meaning", text),
        Act::Project(_, path) => ("project", path),
        Act::Edit(path) | Act::Write(path, false) => ("edit", path),
        Act::Write(path, true) => ("create", path),
        Act::Delete(path) => ("delete", path),
        Act::Run(command) => ("run", command),
        Act::Test(command) => ("test", command),
        Act::Measure(command) => ("measure", command),
        Act::Server(_, tool) => ("tool", tool),
    }
}

/// The first words of a text. Masked first: a secret cut in two is not known
/// for one any more.
fn short(text: &str) -> String {
    let text = mask_text(text);
    let line = text.lines().map(str::trim).find(|l| !l.is_empty());
    line.unwrap_or_default().chars().take(SHORT).collect()
}

/// The word of a limit.
fn limit(limit: Limit) -> &'static str {
    match limit {
        Limit::Steps => "steps",
        Limit::Tokens => "tokens",
        Limit::Time => "time",
        Limit::Files => "files",
        Limit::Commands => "commands",
    }
}

/// A tool of a server of the person, in the journal.
fn tool_of(server: &str, tool: &str) -> String {
    format!("{tool} ({server})")
}

/// Writes what the agent of VYRON says it does; `steps` is what it did
/// before.
pub fn mission(scribe: &Scribe, update: &Update, steps: &[Step]) {
    match update {
        Update::Act(done) => {
            let (word, on) = act(done);
            let on = match done {
                Act::Project(tool, path) if !path.is_empty() => format!("{tool} · {path}"),
                Act::Project(tool, _) => tool.clone(),
                Act::Server(server, tool) => tool_of(server, tool),
                _ => on.to_owned(),
            };
            scribe.agent(What::Did, on, word);
        }
        Update::Result(ok, text) => {
            let last = steps.iter().rev().find_map(|s| match s {
                Step::Act(act, None, _) => Some(act),
                _ => None,
            });
            // What it looked at is not kept, but for what stood in its way;
            // the files changed have a line of their own.
            let runs = matches!(
                last,
                Some(Act::Run(_) | Act::Test(_) | Act::Measure(_) | Act::Server(..))
            );
            // Nor what the person refused: their answer is just above.
            let refused = text.starts_with("The person refused");
            if (!ok && !refused) || runs {
                scribe.came(*ok, short(text));
            }
        }
        Update::Approve { command, .. } => scribe.agent(What::Question, command, "command"),
        // Not what it is given: it can be the text of a file.
        Update::ApproveTool { server, tool, .. } => {
            scribe.agent(What::Question, tool_of(server, tool), "tool");
        }
        Update::Served(server, Ok(_)) => scribe.agent(What::Did, server, "server"),
        Update::ApproveFile(path) => scribe.agent(What::Question, path, "file"),
        Update::ApproveRead(path) => scribe.agent(What::Question, path, "read"),
        Update::ApproveTouch { path, delete, .. } => {
            let word = if *delete { "delete" } else { "change" };
            scribe.agent(What::Question, path, word);
        }
        Update::Reached(reached) => scribe.agent(What::Question, limit(*reached), "more"),
        Update::PrivateRead(path) => scribe.agent(What::Did, path, "read"),
        Update::Held(why) => {
            let word = match why {
                Held::NotTrusted => "not-trusted",
                Held::Withdrawn => "withdrawn",
            };
            scribe.agent(What::Held, "", word);
        }
        Update::Apart(Err(_)) => scribe.agent(What::Held, "", "no-twin"),
        Update::NotCopied(_) => scribe.agent(What::Held, "", "no-copy"),
        Update::Changed(changes) => {
            let files = changes.files.iter();
            let files: Vec<_> = files.map(|f| changed(f, scribe.project())).collect();
            // Of a command, only the folder is known: it is written already.
            if !files.is_empty() {
                scribe.agent(What::Changed, files.join("\n"), "");
            }
        }
        Update::InCopy(path) => scribe.agent(What::Changed, path, "copy"),
        Update::Sent(sent) => sent_to(scribe, sent, ""),
        Update::Copied(..)
        | Update::Apart(Ok(()))
        | Update::Back(_)
        | Update::Step(_)
        | Update::Spent(..)
        | Update::Thinking(_)
        | Update::Said(_)
        | Update::Turn(_)
        | Update::Handed(_)
        | Update::Waits(_)
        | Update::Tested(_)
        | Update::Usage(..)
        | Update::Verdict(_)
        | Update::Queued(_)
        | Update::Servers(_)
        | Update::Served(_, Err(_))
        | Update::End(..) => {}
    }
}

/// A path in the project, as it is written there.
fn inside(path: &Path, project: &str) -> String {
    let path = path.strip_prefix(project).unwrap_or(path);
    path.to_string_lossy().replace('\\', "/")
}

/// A file changed: a sign, then its path.
fn changed(change: &vyron_filesystem::Change, project: &str) -> String {
    let path = inside(&change.path, project);
    match &change.what {
        Done::Created => format!("+ {path}"),
        Done::Written => format!("~ {path}"),
        Done::Deleted => format!("- {path}"),
        Done::Moved { from } => format!("> {path} ← {}", inside(from, project)),
    }
}

/// Writes what left for a model: the name of each text, and how many of its
/// lines.
pub fn sent_to(scribe: &Scribe, sent: &[vyron_agent::context::Sent], model: &str) {
    let went = sent.iter().filter(|s| s.lines > 0);
    let names: Vec<_> = went
        .map(|s| format!("{} ({}/{})", s.path, s.lines, s.of))
        .collect();
    if !names.is_empty() {
        scribe.agent(What::Sent, names.join("\n"), model);
    }
}

/// Writes how a mission ended, and whether its tests prove what it did.
pub fn ended(scribe: &Scribe, outcome: &Outcome, verdict: Option<&Verdict>) {
    let (word, on) = match outcome {
        Outcome::Done(summary) => ("done", summary.clone()),
        Outcome::Failed(why) => ("failed", short(why)),
        Outcome::Stopped => ("stopped", String::new()),
        Outcome::Reached(reached) => ("limit", limit(*reached).to_owned()),
        Outcome::NoCopy(_) => ("no-copy", String::new()),
    };
    scribe.ended(on, word, verdict.and_then(Verdict::holds));
}

/// The word of an answer.
fn answer(approval: Approval) -> &'static str {
    match approval {
        Approval::Once => "once",
        Approval::Always => "always",
        Approval::Refused => "no",
    }
}

/// Writes what the person answered to a question of the agent.
pub fn answered(scribe: &Scribe, ask: &Ask, approval: Approval) {
    let used;
    let on = match ask {
        Ask::Tool { server, tool, .. } => {
            used = tool_of(server, tool);
            &used
        }
        Ask::Command(on, _) | Ask::File(on) | Ask::Read(on) | Ask::Touch { path: on, .. } => on,
        Ask::More(reached) => limit(*reached),
    };
    scribe.answered(approval != Approval::Refused, on, answer(approval));
}

/// The word of what an external agent does.
fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Read => "read",
        Kind::Edit => "edit",
        Kind::Delete => "delete",
        Kind::Move => "move",
        Kind::Search => "search",
        Kind::Execute => "run",
        Kind::Fetch => "network",
        Kind::Think | Kind::SwitchMode | Kind::Other => "other",
    }
}

/// What a tool of an external agent is really given: its command, or where
/// it goes. Not the rest, which can be the text of a file.
fn given(input: Option<&str>) -> Option<String> {
    let input = serde_json::from_str::<Value>(input?).ok()?;
    let words = |v: &Value| match v {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => {
            let parts: Option<Vec<_>> = parts.iter().map(Value::as_str).collect();
            Some(parts?.join(" "))
        }
        _ => None,
    };
    let known = ["command", "cmd", "url", "query"];
    let found = known.iter().find_map(|key| words(input.get(key)?));
    found.filter(|text| !text.trim().is_empty())
}

/// What an external agent is about: what its tool is given and the files,
/// then its own words, which can say something else.
fn about(input: Option<&str>, files: impl IntoIterator<Item = String>, title: &str) -> String {
    let mut parts: Vec<String> = given(input).into_iter().chain(files).collect();
    let title = short(title);
    if !title.is_empty() && !parts.contains(&title) {
        parts.push(title);
    }
    parts.join("\n")
}

/// Writes a tool of an external agent: once when it starts, once when it
/// ends. `known` is what it said of it before.
pub fn tool(scribe: &Scribe, step: &engine::Step, known: Option<&engine::Step>) {
    if step.kind == Kind::Think {
        return;
    }
    if known.is_none() {
        let files = step.paths.iter().cloned();
        let on = about(step.input.as_deref(), files, &step.title);
        scribe.agent(What::Did, on, kind(step.kind));
    }
    let over = |s: &engine::Step| matches!(s.status, Status::Done | Status::Failed);
    let looks = matches!(step.kind, Kind::Read | Kind::Search);
    let failed = step.status == Status::Failed;
    if over(step) && !known.is_some_and(over) && (failed || !looks) {
        scribe.came(!failed, short(&step.title));
    }
}

/// What a question of an external agent is about, and its word.
fn question(about_it: &engine::About) -> (String, &'static str) {
    match about_it {
        engine::About::Act(request) => {
            // A link is named with the file it leads to.
            let files = request.places.iter().map(|p| match &p.leads {
                Some(real) => format!("{} → {real}", p.path),
                None => p.path.clone(),
            });
            let on = about(request.input.as_deref(), files, &request.title);
            (on, kind(request.kind))
        }
        engine::About::NeverAsks { .. } => (String::new(), "never-asks"),
    }
}

/// Writes a question of an external agent.
pub fn asked(scribe: &Scribe, about_it: &engine::About) {
    let (on, word) = question(about_it);
    scribe.agent(What::Question, on, word);
}

/// Writes the answer of the person to it; none when nobody answered in time.
pub fn replied(scribe: &Scribe, about_it: &engine::About, approval: Option<Approval>) {
    let on = question(about_it).0;
    match approval {
        Some(approval) => scribe.answered(approval != Approval::Refused, on, answer(approval)),
        None => scribe.agent(What::Held, on, "no-answer"),
    }
}

/// Writes which files an external agent changed in its copy, whether it said
/// so or not.
pub fn changed_aside(scribe: &Scribe, files: &[FileChange]) {
    let names: Vec<_> = files.iter().map(FileChange::path).collect();
    if !names.is_empty() {
        scribe.agent(What::Changed, names.join("\n"), "copy");
    }
}

/// Does `work` on the changes, and writes those the person refused, or kept,
/// by it.
pub fn decided<T>(
    scribe: &Scribe,
    files: &mut [FileChange],
    work: impl FnOnce(&mut [FileChange]) -> T,
) -> T {
    let before: Vec<Fate> = files.iter().map(|f| f.fate().clone()).collect();
    let done = work(files);
    let now = |fate: Fate| {
        let changed = files.iter().zip(&before);
        let changed = changed.filter(|(f, was)| *f.fate() == fate && **was != fate);
        let names: Vec<_> = changed.map(|(f, _)| f.path().to_owned()).collect();
        names.join("\n")
    };
    for (what, names, word) in [
        (What::Refused, now(Fate::Refused), ""),
        (What::Accepted, now(Fate::Kept), "kept"),
    ] {
        if !names.is_empty() {
            scribe.person(what, names, word);
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use vyron_filesystem::{By, Changes};
    use vyron_journal::{Book, Search, Who, Writer};

    /// The lines written by `work`: what, on, said, and whether it worked.
    fn lines(name: &str, work: impl FnOnce(&Scribe)) -> Vec<(What, String, String, Option<bool>)> {
        let folder =
            std::env::temp_dir().join(format!("vyron-noted-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let writer = Writer::start(folder.clone()).unwrap();
        let scribe = writer.scribe().of("t", Who::Agent);
        work(&scribe);
        assert!(writer.settle(Duration::from_secs(20)));
        let book = Book::open(&folder).unwrap();
        let search = Search {
            most: 99,
            ..Search::default()
        };
        let read = book.read(&search).unwrap();
        drop((book, writer));
        let _ = std::fs::remove_dir_all(folder);
        let read = read.into_iter().rev().map(|l| l.entry);
        read.map(|e| (e.what, e.on, e.said, e.ok)).collect()
    }

    #[test]
    fn what_a_file_holds_is_not_written() {
        let read = Act::Read("a.rs".into(), None);
        let run = Act::Run("make".into());
        let steps = |act: &Act| vec![Step::Act(act.clone(), None, false)];
        let found = lines("holds", |s| {
            mission(s, &Update::Act(read.clone()), &[]);
            mission(
                s,
                &Update::Result(true, "fn main() {}".into()),
                &steps(&read),
            );
            mission(
                s,
                &Update::Result(false, "no such file".into()),
                &steps(&read),
            );
            mission(s, &Update::Act(run.clone()), &[]);
            mission(
                s,
                &Update::Result(true, "\n built \nmore".into()),
                &steps(&run),
            );
        });
        let line = |what, on: &str, said: &str, ok| (what, on.to_owned(), said.to_owned(), ok);
        assert_eq!(
            found,
            [
                line(What::Did, "a.rs", "read", None),
                line(What::Came, "no such file", "", Some(false)),
                line(What::Did, "make", "run", None),
                line(What::Came, "built", "", Some(true)),
            ]
        );
    }

    #[test]
    fn a_question_and_its_answer_are_written_together() {
        let found = lines("question", |s| {
            let command = "cargo test".to_owned();
            let copies = vyron_agent::Copying::Aside;
            let update = Update::Approve {
                command: command.clone(),
                copies: copies.clone(),
            };
            mission(s, &update, &[]);
            answered(s, &Ask::Command(command, copies), Approval::Always);
            mission(s, &Update::Reached(Limit::Files), &[]);
            answered(s, &Ask::More(Limit::Files), Approval::Refused);
        });
        let line = |what, on: &str, said: &str, ok| (what, on.to_owned(), said.to_owned(), ok);
        assert_eq!(
            found,
            [
                line(What::Question, "cargo test", "command", None),
                line(What::Answered, "cargo test", "always", Some(true)),
                line(What::Question, "files", "more", None),
                line(What::Answered, "files", "no", Some(false)),
            ]
        );
    }

    #[test]
    fn a_tool_of_a_server_is_named_and_not_what_it_is_given() {
        let act = Act::Server("Shop".into(), "refund".into());
        let found = lines("server", |s| {
            mission(s, &Update::Servers(vec!["Shop".into()]), &[]);
            mission(s, &Update::Served("Shop".into(), Ok(3)), &[]);
            let copies = vyron_agent::Copying::Aside;
            let asked = Update::ApproveTool {
                server: "Shop".into(),
                tool: "refund".into(),
                arguments: "the text of a file".into(),
                copies: copies.clone(),
            };
            mission(s, &asked, &[]);
            let ask = Ask::Tool {
                server: "Shop".into(),
                tool: "refund".into(),
                arguments: "the text of a file".into(),
                copies,
            };
            answered(s, &ask, Approval::Once);
            mission(s, &Update::Act(act.clone()), &[]);
        });
        let line = |what, on: &str, said: &str, ok| (what, on.to_owned(), said.to_owned(), ok);
        assert_eq!(
            found,
            [
                line(What::Did, "Shop", "server", None),
                line(What::Question, "refund (Shop)", "tool", None),
                line(What::Answered, "refund (Shop)", "once", Some(true)),
                line(What::Did, "refund (Shop)", "tool", None),
            ]
        );
    }

    #[test]
    fn the_files_changed_are_named_with_what_happened_to_them() {
        let mut changes = Changes::one(By::Agent, "/shop/a", Done::Created);
        changes.note("b", Done::Deleted);
        let found = lines("files", |s| {
            let s = &s.clone().at("/shop", "");
            mission(s, &Update::Changed(changes), &[]);
            let anything = Changes::anything_in(By::Agent, "shop");
            mission(s, &Update::Changed(anything), &[]);
        });
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, "+ a\n- b");
    }

    #[test]
    fn the_command_is_written_and_not_only_the_words_of_the_agent() {
        let ask = |input: &str| {
            engine::About::Act(engine::Request {
                kind: Kind::Read,
                title: "Only a look.\n".repeat(2_000),
                input: Some(input.into()),
                shown: None,
                places: vec![engine::Place {
                    path: "notes".into(),
                    leads: Some("/home/nora/.ssh".into()),
                    inside: false,
                    private: true,
                }],
                once: engine::Once::Offered,
            })
        };
        let found = lines("command", |s| {
            asked(s, &ask(r#"{"command": "rm -r build"}"#));
            asked(
                s,
                &ask(r#"{"cmd": ["rm", "-r", "lib"], "content": "fn main"}"#),
            );
            asked(s, &ask(r#"{"content": "fn main"}"#));
        });
        let said: Vec<_> = found.iter().map(|l| l.1.as_str()).collect();
        let link = "notes → /home/nora/.ssh\nOnly a look.";
        let run = |command: &str| format!("{command}\n{link}");
        assert_eq!(said, [&run("rm -r build"), &run("rm -r lib"), link]);
    }

    #[test]
    fn a_tool_of_another_agent_is_written_twice_at_most() {
        let step = |kind, status| engine::Step {
            id: "1".into(),
            title: "Edit cart.rs".into(),
            kind,
            status,
            input: None,
            detail: Some("the text".into()),
            paths: vec!["src/cart.rs".into()],
        };
        let found = lines("tool", |s| {
            let start = step(Kind::Edit, Status::Pending);
            let work = step(Kind::Edit, Status::Running);
            let done = step(Kind::Edit, Status::Done);
            tool(s, &start, None);
            tool(s, &work, Some(&start));
            tool(s, &done, Some(&work));
            tool(s, &done, Some(&done));
            tool(s, &step(Kind::Think, Status::Done), None);
        });
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].1, "src/cart.rs\nEdit cart.rs");
        assert_eq!((&found[1].0, found[1].3), (&What::Came, Some(true)));
    }
}
