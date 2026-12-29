//! Where the files of a release come from, for whoever downloads them.
//!
//! What [`Origin`] says is written in the form others read too: a statement of
//! in-toto that holds the provenance of SLSA, a line for each making. It
//! proves nothing alone: the list of the prints has it, and is signed.

use crate::{Made, Origin};
use serde_json::{Map, Value, json};

/// The file next to those of the release.
pub const PROVENANCE: &str = "provenance.jsonl";

const STATEMENT: &str = "https://in-toto.io/Statement/v1";
const PREDICATE: &str = "https://slsa.dev/provenance/v1";
/// Where what VYRON writes there is explained. What is published names it: it
/// is never to be changed.
const PAGE: &str = "https://github.com/maxlestage/VYRON/blob/master/docs/platform/provenance.md";
/// More than anyone looks at: a statement may come from anywhere.
const MOST_COMMANDS: usize = 20;
const LONGEST: usize = 300;

/// The project, and how what is said of it is written.
pub struct Release<'a> {
    /// The address of its repository, without any account:
    /// `https://example.com/nora/shop`.
    pub project: &'a str,
    /// The version of VYRON.
    pub vyron: &'a str,
    /// What hides, in a command, what is not for others.
    pub hides: &'a dyn Fn(&str) -> String,
}

/// A line: these files, by the name and the SHA-256 they have in the release,
/// were made `at` this time, as the date is written there.
pub fn provenance(
    files: &[(&str, &str)],
    (made, origin): (&Made, &Origin),
    at: &str,
    release: &Release<'_>,
) -> String {
    let subject: Vec<Value> = files
        .iter()
        .map(|(name, print)| json!({"name": name, "digest": {"sha256": print}}))
        .collect();
    let ran = origin.commands.iter();
    let commands: Vec<Value> = ran
        .map(|ran| json!({"step": ran.step, "command": (release.hides)(&ran.command)}))
        .collect();
    let mut tools = Map::from_iter([("vyron".to_owned(), Value::from(release.vyron))]);
    for tool in &origin.tools {
        // Its folder is of this computer only.
        let name = tool.name.rsplit(['/', '\\']).next().unwrap_or(&tool.name);
        let version = tool.version.as_deref().unwrap_or("");
        tools.insert(name.to_owned(), version.into());
    }
    let sources: Vec<Value> = origin
        .commit
        .iter()
        .map(|commit| {
            json!({
                "uri": format!("git+{}", release.project),
                "digest": {"gitCommit": commit},
            })
        })
        .collect();
    let said = json!({
        "_type": STATEMENT,
        "subject": subject,
        "predicateType": PREDICATE,
        "predicate": {
            "buildDefinition": {
                "buildType": format!("{PAGE}#construction-v1"),
                "externalParameters": {
                    "workflow": made.workflow,
                    "step": made.step,
                    "commands": commands,
                },
                "internalParameters": {
                    "system": origin.system,
                    // How many: their names are not for others.
                    "uncommittedFiles": origin.unsaved_in_all,
                },
                "resolvedDependencies": sources,
            },
            "runDetails": {
                "builder": {"id": format!("{PAGE}#constructeur-local"), "version": tools},
                "metadata": {"finishedOn": at},
            },
        },
    });
    format!("{said}\n")
}

/// What a provenance says of a file. Its author wrote it: it is worth what
/// they are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Told {
    /// The address of the repository.
    pub project: Option<String>,
    /// The commit the files were made from.
    pub commit: Option<String>,
    /// The commands that made them.
    pub commands: Vec<String>,
    /// The computer: `linux x86_64`.
    pub system: Option<String>,
    /// How many files of the project were in no commit.
    pub unsaved: u64,
}

/// A text of someone else, on one line and not too long.
fn plain(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = text
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(LONGEST)
        .collect();
    if short.len() < text.len() && text.chars().count() > LONGEST {
        short.push('…');
    }
    short
}

/// What `text`, a line for each making, says of the file of this SHA-256.
/// None when it does not know it.
pub fn told(text: &str, sha256: &str) -> Option<Told> {
    let lines = text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok());
    // Written on several lines by another tool.
    let whole = serde_json::from_str(text).ok();
    let knows = |said: &Value| {
        let its = |file: &Value| {
            let print = file.pointer("/digest/sha256").and_then(Value::as_str);
            print.is_some_and(|print| print.eq_ignore_ascii_case(sha256))
        };
        let files = said["subject"].as_array();
        said["predicateType"] == PREDICATE && files.is_some_and(|files| files.iter().any(its))
    };
    let said: Value = lines.chain(whole).find(knows)?;
    let built = said.pointer("/predicate/buildDefinition")?;
    let source = built["resolvedDependencies"].as_array().and_then(|all| {
        let commit = |one: &&Value| {
            one.pointer("/digest/gitCommit")
                .is_some_and(Value::is_string)
        };
        all.iter().find(commit)
    });
    let word = |value: Option<&Value>| value.and_then(Value::as_str).map(plain);
    let commands = built.pointer("/externalParameters/commands");
    let commands = commands.and_then(Value::as_array).into_iter().flatten();
    let project = word(source.map(|source| &source["uri"]));
    Some(Told {
        project: project.map(|uri| uri.strip_prefix("git+").unwrap_or(&uri).to_owned()),
        commit: word(source.and_then(|source| source.pointer("/digest/gitCommit"))),
        commands: commands
            .filter_map(|ran| word(Some(&ran["command"])))
            .take(MOST_COMMANDS)
            .collect(),
        system: word(built.pointer("/internalParameters/system")),
        unsaved: built
            .pointer("/internalParameters/uncommittedFiles")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Ran, Tool};

    const PRINT: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn line() -> String {
        let origin = Origin {
            commit: Some("a".repeat(40)),
            unsaved: vec!["notes/of-nora.txt".into()],
            unsaved_in_all: 1,
            commands: vec![Ran {
                step: "build".into(),
                command: "make shop KEY=made-up".into(),
            }],
            tools: vec![
                Tool {
                    name: "make".into(),
                    version: Some("GNU Make 4.4".into()),
                },
                Tool {
                    name: "/home/nora/bin/pack".into(),
                    version: None,
                },
            ],
            system: "linux x86_64".into(),
        };
        let made = Made {
            at: 0,
            workflow: "release".into(),
            step: "build".into(),
            origin: Some(origin.clone()),
        };
        let release = Release {
            project: "https://example.com/nora/shop",
            vyron: "0.1.0",
            hides: &|command| command.replace("made-up", "•••"),
        };
        let files = [("shop.zip", PRINT)];
        provenance(&files, (&made, &origin), "2026-12-29T05:00:00Z", &release)
    }

    /// The names the specifications give: <https://slsa.dev/spec/v1.2/> and
    /// <https://github.com/in-toto/attestation>.
    #[test]
    fn it_is_the_provenance_of_slsa_in_a_statement_of_in_toto() {
        let line = line();
        assert_eq!(line.lines().count(), 1);
        let said: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(said["_type"], "https://in-toto.io/Statement/v1");
        assert_eq!(said["predicateType"], "https://slsa.dev/provenance/v1");
        assert_eq!(said["subject"][0]["digest"]["sha256"], PRINT);
        let built = &said["predicate"]["buildDefinition"];
        assert!(built["buildType"].as_str().unwrap().starts_with("https://"));
        assert_eq!(built["externalParameters"]["step"], "build");
        let source = &built["resolvedDependencies"][0];
        assert_eq!(source["uri"], "git+https://example.com/nora/shop");
        assert_eq!(source["digest"]["gitCommit"], "a".repeat(40));
        let run = &said["predicate"]["runDetails"];
        assert!(run["builder"]["id"].as_str().unwrap().starts_with("https"));
        assert_eq!(run["builder"]["version"]["make"], "GNU Make 4.4");
        assert_eq!(run["metadata"]["finishedOn"], "2026-12-29T05:00:00Z");
    }

    #[test]
    fn what_is_of_the_person_only_stays_here() {
        let line = line();
        assert!(!line.contains("made-up"), "{line}");
        assert!(!line.contains("of-nora"), "{line}");
        assert!(!line.contains("/home/nora"), "{line}");
        assert!(line.contains("\"pack\""), "{line}");
    }

    #[test]
    fn it_is_read_again_for_its_files_only() {
        let text = format!("not a line of it\n{}", line());
        let told = told(&text, &PRINT.to_uppercase()).unwrap();
        assert_eq!(
            told.project.as_deref(),
            Some("https://example.com/nora/shop")
        );
        assert_eq!(told.commit, Some("a".repeat(40)));
        assert_eq!(told.commands, ["make shop KEY=•••"]);
        assert_eq!(
            (told.system.as_deref(), told.unsaved),
            (Some("linux x86_64"), 1)
        );
        assert_eq!(super::told(&text, &"0".repeat(64)), None);
    }

    #[test]
    fn one_that_was_written_by_another_tool_is_read_too() {
        let said = json!({
            "_type": STATEMENT,
            "subject": [{"digest": {"sha256": PRINT}}],
            "predicateType": PREDICATE,
            "predicate": {"buildDefinition": {
                "buildType": "https://example.com/build",
                "externalParameters": {"source": "main"},
                "resolvedDependencies": [
                    {"uri": "https://example.com/image", "digest": {"sha256": "00"}},
                    {"uri": "git+https://example.com/shop\u{202e}\n@main", "digest": {"gitCommit": "b"}},
                ],
            }},
        });
        let text = serde_json::to_string_pretty(&said).unwrap();
        let told = told(&text, PRINT).unwrap();
        // Nothing that turns a line around, or makes another.
        assert_eq!(
            told.project.as_deref(),
            Some("https://example.com/shop @main")
        );
        assert_eq!(told.commit.as_deref(), Some("b"));
        assert!(told.commands.is_empty());
    }
}
