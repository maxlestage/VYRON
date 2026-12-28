//! Where files come from, as far as VYRON saw them being made.

use serde::{Deserialize, Serialize};

/// How many files that are in no commit are named: the others are counted.
pub const MOST_NAMED: usize = 50;

/// What there was when a step made some files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    /// The whole id of the commit the project was at; none outside of a
    /// repository, before the first commit, or when it changed meanwhile.
    pub commit: Option<String>,
    /// The first files of the project that were not as in this commit, but
    /// for what the step makes: [`MOST_NAMED`] at most.
    pub unsaved: Vec<String>,
    /// How many there were in all.
    pub unsaved_in_all: usize,
    /// The commands that led there, in their order: the last one made the
    /// files.
    pub commands: Vec<Ran>,
    /// The programs of the computer these commands name.
    pub tools: Vec<Tool>,
    /// The system, and what computer it is on: `linux x86_64`.
    pub system: String,
}

/// A command of a workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    /// The id of its step.
    pub step: String,
    /// As it was given to the shell.
    pub command: String,
}

/// A program of the computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    /// As a command calls it.
    pub name: String,
    /// What it says of its version, or else what its file is; none when
    /// neither is known.
    pub version: Option<String>,
}

/// Something that was not the same when files were made twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Other {
    /// The first time, this many files were in no commit.
    Unsaved(usize),
    /// The command of this step: before, and now. None when it did not run.
    Command(String, Option<String>, Option<String>),
    /// This program: its version before, and now.
    Tool(String, Option<String>, Option<String>),
    /// The system: before, and now.
    System(String, String),
}

/// What was not the same from an origin to another. Where the files were
/// made, and when, never is.
pub fn differs(old: &Origin, new: &Origin) -> Vec<Other> {
    let mut all = Vec::new();
    if old.unsaved_in_all > 0 {
        all.push(Other::Unsaved(old.unsaved_in_all));
    }
    if old.system != new.system {
        all.push(Other::System(old.system.clone(), new.system.clone()));
    }
    let of = |origin: &Origin, step: &str| {
        let mut commands = origin.commands.iter();
        let ran = commands.find(|ran| ran.step == step);
        ran.map(|ran| ran.command.clone())
    };
    for step in names(old, new, |o| o.commands.iter().map(|ran| &*ran.step)) {
        let (then, now) = (of(old, step), of(new, step));
        if then != now {
            all.push(Other::Command(step.to_owned(), then, now));
        }
    }
    let of = |origin: &Origin, name: &str| {
        let mut tools = origin.tools.iter();
        tools
            .find(|tool| tool.name == name)
            .and_then(|tool| tool.version.clone())
    };
    // One that is called now and was not is told by its command.
    for tool in &old.tools {
        let (then, now) = (tool.version.clone(), of(new, &tool.name));
        let called = new.tools.iter().any(|other| other.name == tool.name);
        if called && then != now {
            all.push(Other::Tool(tool.name.clone(), then, now));
        }
    }
    all
}

/// The names in both, each once, in their order.
fn names<'a, I: Iterator<Item = &'a str>>(
    old: &'a Origin,
    new: &'a Origin,
    of: impl Fn(&'a Origin) -> I,
) -> Vec<&'a str> {
    let mut all: Vec<&str> = Vec::new();
    for name in of(old).chain(of(new)) {
        if !all.contains(&name) {
            all.push(name);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin() -> Origin {
        let ran = |step: &str, command: &str| Ran {
            step: step.into(),
            command: command.into(),
        };
        let tool = |name: &str, version: &str| Tool {
            name: name.into(),
            version: Some(version.into()),
        };
        Origin {
            commit: Some("a".repeat(40)),
            unsaved: Vec::new(),
            unsaved_in_all: 0,
            commands: vec![ran("get", "npm ci"), ran("build", "npm run build")],
            tools: vec![tool("node", "v24.1.0"), tool("npm", "11.0.0")],
            system: "linux x86_64".into(),
        }
    }

    #[test]
    fn what_was_not_the_same_is_told() {
        let old = origin();
        assert_eq!(differs(&old, &old), []);
        let mut new = origin();
        new.commit = None;
        new.system = "macos aarch64".into();
        new.commands.remove(0);
        new.commands[0].command = "npm run build -- --fast".into();
        new.tools[0].version = Some("v26.0.0".into());
        new.tools.remove(1);
        let (one, two) = ("npm run build", "npm run build -- --fast");
        assert_eq!(
            differs(&old, &new),
            [
                Other::System("linux x86_64".into(), "macos aarch64".into()),
                Other::Command("get".into(), Some("npm ci".into()), None),
                Other::Command("build".into(), Some(one.into()), Some(two.into())),
                Other::Tool(
                    "node".into(),
                    Some("v24.1.0".into()),
                    Some("v26.0.0".into())
                ),
            ]
        );
        // What was in no commit then is missing now, not the other way.
        let mut old = origin();
        (old.unsaved, old.unsaved_in_all) = (vec!["a".into()], 60);
        assert_eq!(differs(&old, &origin()), [Other::Unsaved(60)]);
        assert_eq!(differs(&origin(), &old), []);
    }
}
