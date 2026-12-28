//! The tools a description adds to its image, that containers.dev calls
//! *features*: each is a folder with `devcontainer-feature.json`, that says
//! what it is, and `install.sh`, run as the administrator while the image is
//! made.
//!
//! They come from where they are published ([`bring`]); what they ask of this
//! computer is known only then, and is told before anything of them runs.

pub(crate) mod bring;

use crate::description::{self, Ask, Description, Moment};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The most tools of one container, those they ask for among them.
const MOST: usize = 100;

/// Where a tool is while it is installed, in the image.
const FOLDER: &str = "/tmp/vyron-tools";

/// A tool, as the description writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// Where it is published, and its version; or a folder of the project.
    pub name: String,
    /// What it is told, by name.
    pub options: Vec<(String, String)>,
}

impl Wanted {
    /// As it is shown: `ghcr.io/devcontainers/features/node:1 (version 22)`.
    pub fn shown(&self) -> String {
        if self.options.is_empty() {
            return self.name.clone();
        }
        let options = self.options.iter().map(|(n, v)| format!("{n} {v}"));
        format!("{} ({})", self.name, options.collect::<Vec<_>>().join(", "))
    }
}

/// Why a tool cannot be added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Its name is not one that can be followed.
    Name,
    /// Where it is published asks for an account.
    Account,
    /// It could not come: what was answered.
    Answer(String),
    /// What came is not a tool: what is wrong in it.
    Broken(String),
    /// It is not the one that the project expects any more.
    Changed,
    /// Tools that all wait for each other, or too many of them.
    Loop,
}

/// What a tool is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Content {
    /// What was published, as it came.
    Archive(Arc<Vec<u8>>),
    /// A folder of the project.
    Folder(PathBuf),
}

/// A tool that came.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Tool {
    /// As the project, or another tool, writes it.
    name: String,
    /// Where it is published, without its version.
    base: String,
    /// The version asked.
    tag: String,
    /// What it is told by those who want it.
    options: Vec<(String, String)>,
    found: bring::Found,
}

/// The tools of a container, in the order they are installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tools(Vec<Tool>);

/// Puts the tools of a description, and those they need, in order. `find`
/// brings one from its name.
pub(crate) fn gather(
    described: &Description,
    find: &mut dyn FnMut(&str) -> Result<bring::Found, Refused>,
) -> Result<Tools, (String, Refused)> {
    let mut all: Vec<Tool> = Vec::new();
    // For each, those that come before it, by their place.
    let mut needs: Vec<Vec<usize>> = Vec::new();
    let mut left: Vec<(Wanted, Option<usize>)> = described
        .tools
        .iter()
        .rev()
        .map(|wanted| (wanted.clone(), None))
        .collect();
    while let Some((wanted, by)) = left.pop() {
        let wrong = |why| (wanted.name.clone(), why);
        let found = find(&wanted.name).map_err(wrong)?;
        let (base, tag) = bring::base_of(&wanted.name);
        let mut options = wanted.options.clone();
        options.sort();
        // One of the project is like no other.
        let same = |t: &Tool| {
            t.found.print.is_some() && t.found.print == found.print && t.options == options
        };
        let at = match all.iter().position(same) {
            Some(at) => at,
            None => {
                if all.len() == MOST {
                    return Err(wrong(Refused::Loop));
                }
                let more = described_in(found.given.get("dependsOn")).ok_or_else(|| {
                    let why = "dependsOn".to_owned();
                    wrong(Refused::Broken(why))
                })?;
                let at = all.len();
                left.extend(more.into_iter().map(|more| (more, Some(at))));
                all.push(Tool {
                    name: wanted.name,
                    base,
                    tag,
                    options,
                    found,
                });
                needs.push(Vec::new());
                at
            }
        };
        if let Some(by) = by {
            needs[by].push(at);
        }
    }
    for (at, tool) in all.iter().enumerate() {
        let after = tool.found.given.get("installsAfter");
        let after = after.and_then(Value::as_array).into_iter().flatten();
        for name in after.filter_map(Value::as_str) {
            let (name, _) = bring::base_of(name);
            let others = all.iter().enumerate();
            let others = others.filter(|(i, t)| *i != at && t.is_called(&name));
            needs[at].extend(others.map(|(i, _)| i));
        }
    }
    let first = |tool: &Tool| {
        let names = described.first.iter().map(|name| bring::base_of(name).0);
        let place = names.rev().position(|name| tool.is_called(&name));
        place.map_or(0, |place| place + 1)
    };
    let mut order: Vec<usize> = Vec::new();
    while order.len() < all.len() {
        let ready = (0..all.len()).filter(|at| {
            !order.contains(at) && needs[*at].iter().all(|before| order.contains(before))
        });
        let ready: Vec<usize> = ready.collect();
        let Some(most) = ready.iter().map(|at| first(&all[*at])).max() else {
            let stuck = (0..all.len()).find(|at| !order.contains(at));
            let name = stuck.map_or_else(String::new, |at| all[at].name.clone());
            return Err((name, Refused::Loop));
        };
        let mut now: Vec<usize> = ready
            .into_iter()
            .filter(|at| first(&all[*at]) == most)
            .collect();
        now.sort_by(|a, b| all[*a].sorted().cmp(&all[*b].sorted()));
        order.extend(now);
    }
    let mut all: Vec<Option<Tool>> = all.into_iter().map(Some).collect();
    Ok(Tools(
        order.into_iter().filter_map(|at| all[at].take()).collect(),
    ))
}

/// The tools an object of names and options asks for; none when it is not
/// one.
pub(crate) fn described_in(value: Option<&Value>) -> Option<Vec<Wanted>> {
    let all = match value {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(Value::Object(all)) => all,
        Some(_) => return None,
    };
    all.iter()
        .map(|(name, told)| {
            let options = match told {
                // The version alone.
                Value::String(version) => vec![("version".to_owned(), version.clone())],
                Value::Null | Value::Bool(_) => Vec::new(),
                Value::Object(options) => {
                    let options = options.iter().map(|(n, v)| Some((n.clone(), plain(v)?)));
                    options.collect::<Option<Vec<_>>>()?
                }
                _ => return None,
            };
            Some(Wanted {
                name: name.clone(),
                options,
            })
        })
        .collect()
}

fn plain(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

impl Tool {
    /// Whether this name, without a version, is this tool's, or one it had.
    fn is_called(&self, name: &str) -> bool {
        if self.base == name {
            return true;
        }
        let Some((place, id)) = name.rsplit_once('/') else {
            return false;
        };
        let old = self.found.given.get("legacyIds").and_then(Value::as_array);
        self.base.rsplit_once('/').map(|(place, _)| place) == Some(place)
            && old.into_iter().flatten().any(|old| old == id)
    }

    /// What puts two tools in order when nothing else does.
    fn sorted(&self) -> impl Ord {
        let numbers: Vec<u64> = match self.tag.as_str() {
            "latest" => vec![u64::MAX],
            tag => tag.split('.').map(|n| n.parse().unwrap_or(0)).collect(),
        };
        let names: Vec<String> = self.options.iter().map(|(n, _)| n.clone()).collect();
        let values: Vec<String> = self.options.iter().map(|(_, v)| v.clone()).collect();
        (
            self.base.clone(),
            numbers,
            std::cmp::Reverse(self.options.len()),
            names,
            values,
        )
    }

    /// What its `install.sh` is told: its usual options, then those given.
    fn variables(&self) -> Vec<(String, String)> {
        let usual = self.found.given.get("options").and_then(Value::as_object);
        let usual = usual.into_iter().flatten().filter_map(|(name, option)| {
            let value = match option.get("default") {
                Some(value) => plain(value)?,
                None => String::new(),
            };
            Some((variable(name), value))
        });
        let mut all: Vec<(String, String)> = usual.collect();
        for (name, value) in &self.options {
            let name = variable(name);
            all.retain(|(n, _)| *n != name);
            all.push((name, value.clone()));
        }
        all
    }
}

/// The variable of an option: `my-option` is `MY_OPTION`.
fn variable(option: &str) -> String {
    let good = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let name: String = option
        .chars()
        .map(|c| if good(c) { c } else { '_' })
        .collect();
    let rest = name.trim_start_matches(|c: char| c.is_ascii_digit() || c == '_');
    let name = match rest.len() == name.len() {
        true => name,
        false => format!("_{rest}"),
    };
    name.to_ascii_uppercase()
}

/// The people of the container, for whom tools are installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct People {
    /// Who runs the container.
    pub container: String,
    /// Who runs the commands.
    pub remote: String,
}

/// What Docker is given to add the tools: the file that says how, and those
/// beside it.
pub(crate) struct Recipe<'a> {
    pub file: String,
    /// The variables of each tool, `0.env`, `1.env`…
    pub variables: Vec<String>,
    /// What each tool is made of, `0`, `1`…
    pub contents: Vec<&'a Content>,
}

impl Tools {
    /// The names of all of them, in order.
    pub fn names(&self) -> Vec<&str> {
        self.0.iter().map(|tool| tool.name.as_str()).collect()
    }

    /// The description, with what the tools ask for the container.
    pub(crate) fn with(
        &self,
        root: &Path,
        described: &Description,
    ) -> Result<Description, (String, Refused)> {
        let mut all = described.clone();
        for tool in &self.0 {
            description::add_tool(root, &mut all, &tool.found.given)
                .map_err(|what| (tool.name.clone(), Refused::Broken(what.to_owned())))?;
        }
        Ok(all)
    }

    /// What they ask of this computer that the description does not.
    pub fn asks(&self, root: &Path, described: &Description) -> Vec<Ask> {
        let known = described.asks(root);
        let all = self.with(root, described).map(|all| all.asks(root));
        let all = all.unwrap_or_default().into_iter();
        all.filter(|ask| !known.contains(ask)).collect()
    }

    /// How they are added to an image. `metadata` is what the image says of
    /// itself, and `user` who runs it.
    pub(crate) fn recipe(
        &self,
        metadata: &str,
        user: &str,
        people: &People,
    ) -> Result<Recipe<'_>, (String, Refused)> {
        let mut file = String::from("ARG VYRON_BASE\nFROM $VYRON_BASE\nUSER root\n");
        let mut said = match serde_json::from_str(metadata) {
            Ok(Value::Array(all)) => all,
            Ok(one @ Value::Object(_)) => vec![one],
            _ => Vec::new(),
        };
        let mut variables = Vec::new();
        let mut contents = Vec::new();
        for (at, tool) in self.0.iter().enumerate() {
            let given = &tool.found.given;
            let broken = |what: &str| (tool.name.clone(), Refused::Broken(what.to_owned()));
            let env = match given.get("containerEnv") {
                None | Some(Value::Null) => Map::new(),
                Some(Value::Object(env)) => env.clone(),
                Some(_) => return Err(broken("containerEnv")),
            };
            for (name, value) in &env {
                let value = plain(value).filter(|v| !v.contains(['\n', '\r']));
                let (true, Some(value)) = (is_variable(name), value) else {
                    return Err(broken("containerEnv"));
                };
                file.push_str(&format!("ENV {name}=\"{}\"\n", escaped(&value)));
            }
            let copied = match &tool.found.content {
                Content::Archive(_) => "ADD",
                Content::Folder(_) => "COPY",
            };
            let from = match &tool.found.content {
                Content::Archive(_) => at.to_string(),
                Content::Folder(_) => format!("{at}/"),
            };
            // By name: Docker shows the whole of a command that fails.
            file.push_str(&format!(
                "{copied} {from} {FOLDER}/{at}/\nCOPY {at}.env add {FOLDER}/\n\
                 RUN [\"/bin/sh\", \"{FOLDER}/add\", \"{at}\"]\n"
            ));
            let mut told = vec![
                ("_CONTAINER_USER".to_owned(), people.container.clone()),
                ("_REMOTE_USER".to_owned(), people.remote.clone()),
            ];
            told.extend(tool.variables());
            variables.push(
                told.iter()
                    .map(|(name, value)| format!("{name}={}\n", quoted(value)))
                    .collect(),
            );
            contents.push(&tool.found.content);
            // Its commands are read from the image each time it starts.
            let mut entry = Map::from_iter([("id".to_owned(), json!(tool.name))]);
            for (_, moment) in Moment::ALL {
                if let Some(command) = given.get(moment) {
                    entry.insert(moment.to_owned(), command.clone());
                }
            }
            said.push(Value::Object(entry));
        }
        let said = Value::Array(said).to_string();
        let said = escaped(&said).replace('$', "\\$");
        file.push_str(&format!("LABEL devcontainer.metadata=\"{said}\"\n"));
        let good = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':');
        let user = Some(user).filter(|u| !u.is_empty() && u.chars().all(good));
        file.push_str(&format!("USER {}\n", user.unwrap_or("root")));
        Ok(Recipe {
            file,
            variables,
            contents,
        })
    }
}

fn is_variable(name: &str) -> bool {
    let good = |c: char| c.is_ascii_alphanumeric() || c == '_';
    !name.starts_with(|c: char| c.is_ascii_digit()) && !name.is_empty() && name.chars().all(good)
}

/// Between the quotes of a file for Docker; `${PATH}` is still replaced.
fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// A word for the shell of the image.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Installs the tool of this number, and leaves nothing of what installed it:
/// the file `add`, beside the others.
pub(crate) const ADD: &str = r#"set -e
cd "${0%/*}"
home() {
  while IFS=: read -r name _ number _ _ where _; do
    if [ "$name" = "$1" ] || [ "$number" = "$1" ]; then echo "$where"; break; fi
  done < /etc/passwd
}
set -a
. "./$1.env"
_CONTAINER_USER_HOME=$(home "$_CONTAINER_USER")
_REMOTE_USER_HOME=$(home "$_REMOTE_USER")
set +a
cd "./$1"
chmod +x install.sh
./install.sh
cd /
rm -rf "${0%/*}"
"#;

#[cfg(test)]
mod tests;
