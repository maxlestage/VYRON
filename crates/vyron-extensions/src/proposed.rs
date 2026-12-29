//! An extension someone proposes for the catalog of VYRON: what a program can
//! check of it before a person reads it. Nothing goes in without that person:
//! this only says what would be refused, and what to look at.
//!
//! A proposal is a folder of `extensions/community/`, named after the id of the
//! extension: its manifest, what it runs, its README, its license and its
//! signature. `vyron --check-extension` is made of it, and a test checks each
//! folder that is there.

use crate::author::{self, Tried};
use crate::library::{InstallError, Package};
use crate::manifest::{MANIFEST, Permission};
use crate::online::{Index, MOST_FILE};
use crate::publish::{self, Place};
use crate::sandbox::{Request, RunError, Sandbox};
use crate::signature::SIGNATURE;
use std::path::{Path, PathBuf};

/// The names a license may have.
const LICENSES: [&str; 3] = ["LICENSE", "LICENSE.md", "LICENSE.txt"];

/// The document of each extension, shown in its card.
const README: &str = "README.md";

/// What each command is tried on.
const SAMPLE: &str = "Ada King\nnora petit\n\n12;été;a_b\n";

/// What was seen of a proposal.
#[derive(Debug, Default)]
pub struct Report {
    /// The extension, when it can be read.
    pub package: Option<Package>,
    /// Why it cannot go in, each to be corrected by its author.
    pub faults: Vec<String>,
    /// What the person who accepts it has to look at.
    pub remarks: Vec<String>,
}

impl Report {
    /// Whether a person may read it now.
    pub fn is_ready(&self) -> bool {
        self.package.is_some() && self.faults.is_empty()
    }

    fn fault(&mut self, what: impl Into<String>) {
        self.faults.push(what.into());
    }
}

/// Looks at a proposal, `catalog` being where it would go.
pub fn check(sandbox: &Sandbox, folder: &Path, catalog: Option<&Path>) -> Report {
    let mut report = Report::default();
    let package = match Package::from_folder(sandbox, folder) {
        Ok(package) => package,
        Err(e @ InstallError::Signature(_)) => {
            report.fault(format!("{e}: sign it again, last of all"));
            match author::look(sandbox, folder) {
                Ok(package) => package,
                Err(_) => return report,
            }
        }
        Err(e) => {
            report.fault(e.to_string());
            return report;
        }
    };
    names(folder, &package, &mut report);
    files(folder, &package, &mut report);
    texts(folder, &package, &mut report);
    commands(sandbox, folder, &package, &mut report);
    if let Some(catalog) = catalog {
        beside_the_others(sandbox, &package, catalog, &mut report);
    }
    asks(&package, &mut report);
    report.package = Some(package);
    report
}

/// Its names are its own.
fn names(folder: &Path, package: &Package, report: &mut Report) {
    let m = &package.manifest;
    // The folder of the person, or `.`: what counts is where it goes.
    let real = folder.canonicalize().unwrap_or_else(|_| folder.to_owned());
    if real.file_name().is_none_or(|name| name != m.id.as_str()) {
        report.fault(format!("its folder is to be named {}", m.id));
    }
    if m.id.starts_with("vyron.") {
        report.fault("vyron. is for the extensions of VYRON: use a name of your own");
    }
    let mut said = m.names.values().chain([&m.name, &m.author]);
    if said.any(|name| bare(name).contains("vyron")) {
        report.fault("its name, or its author, says VYRON: it would pass for one of its own");
    }
    if m.description.trim().is_empty() {
        report.fault("it has no description");
    }
    if !folder.join(SIGNATURE).exists() {
        report.fault("it is not signed: vyron --sign-extension");
    }
}

/// A name without what only looks different.
fn bare(name: &str) -> String {
    let letters = name.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// Its folder has what is given to everybody, and nothing else.
fn files(folder: &Path, package: &Package, report: &mut Report) {
    let main = package.manifest.main.as_str();
    let known = [MANIFEST, main, README, SIGNATURE];
    let Ok(there) = std::fs::read_dir(folder) else {
        return report.fault("its folder cannot be read");
    };
    let mut licensed = false;
    let mut others = Vec::new();
    for file in there.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let kind = file.metadata();
        if !kind.as_ref().is_ok_and(std::fs::Metadata::is_file) {
            others.push(name);
            continue;
        }
        if kind.is_ok_and(|kind| kind.len() > MOST_FILE as u64) {
            report.fault(format!("{name} is too large"));
        }
        if LICENSES.contains(&name.as_str()) {
            licensed = true;
        } else if !known.contains(&name.as_str()) {
            others.push(name);
        }
    }
    others.sort();
    if !others.is_empty() {
        report.fault(format!(
            "these are not part of it: {}: put only what is given to everybody",
            others.join(", ")
        ));
    }
    if !licensed {
        report.fault("it has no LICENSE: nobody may give it to anyone else");
    }
}

/// What a person reads says what it seems to.
fn texts(folder: &Path, package: &Package, report: &mut Report) {
    let readme = package.readme.as_deref().unwrap_or_default();
    if readme.split_whitespace().count() < 10 {
        report.fault("its README.md does not say what it does, and what it needs");
    }
    let main = package.manifest.main.as_str();
    let mut read = vec![(MANIFEST, package.manifest_text.as_str()), (README, readme)];
    let program = std::fs::read_to_string(folder.join(main)).unwrap_or_default();
    if package.manifest.is_rythme() {
        read.push((main, &program));
    }
    for (name, text) in read {
        let hidden = text.lines().enumerate().find_map(|(line, text)| {
            let found = text.chars().find(|c| is_hidden(*c))?;
            Some((line + 1, found))
        });
        if let Some((line, found)) = hidden {
            report.fault(format!(
                "{name}:{line} has a character that is not seen, U+{:04X}: it reads as something else",
                found as u32
            ));
        }
    }
    if package.manifest.is_rythme() || package.wasm.is_empty() {
        return;
    }
    // Nobody reads a module.
    let sources: Vec<&str> = links(readme);
    match sources.is_empty() {
        true => report.fault(
            "it is compiled, and its README.md has no https:// link to its source: nobody could read what it does",
        ),
        false => report.remarks.push(format!(
            "it is compiled: read its source, and build it again to compare ({})",
            sources.join(", ")
        )),
    }
}

/// A character that changes how a text reads, and that nobody sees.
fn is_hidden(c: char) -> bool {
    matches!(
        c,
        '\u{ad}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{feff}'
            | '\u{ffa0}' | '\u{e0000}'..='\u{e007f}'
    ) || (c.is_control() && !matches!(c, '\t' | '\r'))
}

/// The addresses a text has, each once.
fn links(text: &str) -> Vec<&str> {
    let mut found: Vec<&str> = Vec::new();
    for (at, _) in text.match_indices("https://") {
        let rest = &text[at..];
        let end = rest.find(|c: char| c.is_whitespace() || "<>()[]\"'`".contains(c));
        let link = rest[..end.unwrap_or(rest.len())].trim_end_matches(['.', ',', ';']);
        if link.len() > "https://".len() && !found.contains(&link) {
            found.push(link);
        }
    }
    found
}

/// Each of its commands answers, on a small text.
fn commands(sandbox: &Sandbox, folder: &Path, package: &Package, report: &mut Report) {
    for command in &package.manifest.commands {
        let id = &command.id;
        let request = Request {
            command: id.clone(),
            locale: "en".into(),
            language: "plain text".into(),
            path: Some("notes.txt".into()),
            selection: Some(SAMPLE.into()),
            text: Some(SAMPLE.into()),
            ..Request::default()
        };
        let tried: Result<Tried, String> =
            author::try_out(sandbox, folder, package, folder, request);
        match tried {
            Ok((Ok(_), _)) => {}
            // It may say why it does nothing with this text.
            Ok((Err(RunError::Program(said)), _)) => report
                .remarks
                .push(format!("its command {id} did nothing here: {said}")),
            Ok((Err(why), _)) => report.fault(format!("its command {id} fails: {why}")),
            Err(why) => report.fault(format!("its command {id} was not tried: {why}")),
        }
    }
}

/// It takes the place of nobody.
fn beside_the_others(sandbox: &Sandbox, package: &Package, catalog: &Path, report: &mut Report) {
    let index = match std::fs::read(catalog.join(publish::INDEX)) {
        Ok(bytes) => Index::parse(&bytes).map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    let index = match index {
        Ok(index) => index,
        Err(e) => return report.fault(format!("{}: {e}", catalog.display())),
    };
    let m = &package.manifest;
    let same = |e: &&crate::Entry| e.id != m.id && bare(&e.name) == bare(&m.name);
    if let Some(other) = index.extensions.iter().find(same) {
        report.fault(format!("{} is called so already: {}", other.id, other.name));
    }
    match publish::place(sandbox, &index, package, catalog) {
        Ok(Place::New | Place::After) => {}
        Ok(Place::There) => report
            .remarks
            .push("this version is in the catalog already".into()),
        Err(why) => report.fault(why),
    }
    for id in m.needs.keys() {
        if !index.extensions.iter().any(|one| one.id == *id) {
            report.fault(format!("it needs {id}, which is not in the catalog"));
        }
    }
}

/// What whoever installs it agrees to.
fn asks(package: &Package, report: &mut Report) {
    let m = &package.manifest;
    let permissions = m.permissions_sorted();
    if permissions.is_empty() {
        return;
    }
    let keys: Vec<&str> = permissions.iter().map(|p| p.key()).collect();
    report.remarks.push(format!("it may: {}", keys.join(" ")));
    let has = |p: Permission| permissions.contains(&p);
    if let Some(service) = &m.service {
        report.remarks.push(format!(
            "it sends to {}: read what, and whether its README.md says so",
            service.address
        ));
    }
    if has(Permission::Service) && (has(Permission::ProjectRead) || has(Permission::EditorRead)) {
        report
            .remarks
            .push("it reads the work of the person, and sends to a service".into());
    }
}

/// The folders of the proposals in `community`, by name.
pub fn folders(community: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(community)? {
        let path = entry?.path();
        // A file there says what the folder is for.
        if path.is_dir() {
            all.push(path);
        }
    }
    all.sort();
    Ok(all)
}
