//! The steps of the workflows that an extension does. It is given the files the
//! step names one after the other, as it would be the document open, and what
//! it finds wrong makes the step fail. Nothing it answers is written: a file it
//! would change is one more thing found.
//!
//! It has no other right than those the person agreed to when they installed
//! it, and a file that keeps secrets is not given to it.

use super::service::Caller;
use super::{code, reason};
use crate::workbench::Workbench;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_core::checks::{Checked, Checks, Problem, named};
use vyron_core::i18n::{Strings, fill};
use vyron_core::language::Language;
use vyron_extensions::{Kind, Permission, Reply, Request, RunError, Runner};
use vyron_filesystem::io::{ReadError, read_bytes};
use vyron_filesystem::projects::Known;
use vyron_filesystem::text::decode;
use vyron_panels::extensions::MOST_TEXT;

/// The most problems kept for a step: past them, the files left are not looked
/// at.
const ENOUGH: usize = 1_000;

/// The commands that a step can run on the project at `root`, as they are now.
pub(crate) fn checks(wb: &mut Workbench, root: &Path) -> Option<Arc<dyn Checks>> {
    let library = wb.app.extensions.library.as_ref()?;
    let services = &wb.app.extensions.services;
    let one = |e: &vyron_extensions::Installed| Extension {
        runner: (e.runner(&library.sandbox)).leaving_out(wb.excluded_files()),
        on: e.enabled || e.modified,
        caller: services.caller(&e.manifest, || wb.extension_keys()),
    };
    let all: Vec<Extension> = library.list.iter().map(one).collect();
    let keeps = |e: &Extension| e.runner.manifest().may(Permission::Storage);
    let project = all.iter().any(keeps).then(|| wb.identity_now(root));
    Some(Arc::new(Step {
        all,
        root: root.to_path_buf(),
        project,
        locale: code(wb.config.settings.locale()),
        t: wb.strings(),
    }))
}

/// An extension of the person.
struct Extension {
    runner: Runner,
    /// Whether it is turned on. One that was modified is turned off by VYRON,
    /// and says why itself.
    on: bool,
    /// What it needs to talk to its service, if it has one: the person started
    /// the workflow, or ticked that it starts by itself.
    caller: Option<Caller>,
}

struct Step {
    all: Vec<Extension>,
    root: PathBuf,
    /// Which project this is, for what an extension keeps of it.
    project: Option<Known>,
    locale: &'static str,
    t: &'static Strings,
}

/// Why a file is not given to an extension.
enum Aside {
    Private,
    NotText,
    TooBig,
}

impl Step {
    /// Who runs this command, and its own id; or why nobody does.
    fn who<'a>(&self, command: &'a str) -> Result<(&Extension, &'a str), String> {
        let t = self.t;
        let Some((extension, id)) = named(command) else {
            return Err(fill(t.wf_bad_extension, &[&command]));
        };
        let its = |e: &&Extension| e.runner.manifest().id == extension;
        let Some(found) = self.all.iter().find(its) else {
            return Err(fill(t.wf_x_absent, &[&extension]));
        };
        if !found.on {
            return Err(fill(t.wf_x_off, &[&extension]));
        }
        let commands = &found.runner.manifest().commands;
        if !commands.iter().any(|c| c.id == id) {
            return Err(fill(t.wf_x_no_command, &[&extension, &id]));
        }
        Ok((found, id))
    }

    /// The text of a file, when it can be given.
    fn read(&self, file: &Path) -> Result<String, Aside> {
        let path = self.root.join(file);
        if !crate::rule::may_give(crate::ai_private::is_private(&path)) {
            return Err(Aside::Private);
        }
        let bytes = read_bytes(&path, MOST_TEXT as u64).map_err(|why| match why {
            ReadError::TooLarge { .. } => Aside::TooBig,
            ReadError::Binary | ReadError::Io(_) => Aside::NotText,
        })?;
        match decode(&bytes) {
            Ok(read) if !read.lossy => Ok(read.text),
            _ => Err(Aside::NotText),
        }
    }

    /// What an answer finds wrong in the project; in `file`, whose text was
    /// `text`, when it was given one.
    fn found(&self, command: &str, given: Option<(&Path, &str)>, reply: Reply) -> Vec<Problem> {
        let here = given.map_or_else(PathBuf::new, |(file, _)| file.to_path_buf());
        let mut found: Vec<Problem> = (reply.problems.into_iter())
            .map(|problem| {
                let said = Path::new(&problem.path);
                let inside = said.components().all(|c| matches!(c, Component::Normal(_)));
                match (problem.path.is_empty(), inside) {
                    (true, _) => Problem {
                        file: here.clone(),
                        line: problem.line,
                        what: problem.what,
                    },
                    (false, true) => Problem {
                        file: said.components().collect(),
                        line: problem.line,
                        what: problem.what,
                    },
                    // Nothing leads out of the project.
                    (false, false) => Problem {
                        file: here.clone(),
                        line: 1,
                        what: format!("{}:{} {}", problem.path, problem.line, problem.what),
                    },
                }
            })
            .collect();
        if let (Some((_, text)), Some(new)) = (given, reply.replace_selection)
            && new != text
        {
            let same = |(a, b): &(&str, &str)| a == b;
            let line = text.split('\n').zip(new.split('\n')).take_while(same);
            found.push(Problem {
                file: here,
                line: line.count() + 1,
                what: fill(self.t.wf_x_changes, &[&command]),
            });
        }
        found
    }
}

impl Checks for Step {
    fn all(&self) -> Vec<(String, String)> {
        let on = self.all.iter().filter(|e| e.on && e.runner.is_whole());
        on.flat_map(|e| {
            let its = e.runner.manifest();
            let name = its.name_in(self.locale);
            its.commands.iter().map(move |c| {
                let title = format!("{name} · {}", c.title_in(self.locale));
                (format!("{}/{}", its.id, c.id), title)
            })
        })
        .collect()
    }

    fn print(&self, command: &str) -> Option<String> {
        self.who(command).ok()?.0.runner.print()
    }

    fn check(
        &self,
        command: &str,
        files: Option<&[PathBuf]>,
        stop: &AtomicBool,
        say: &mut dyn FnMut(String),
    ) -> Checked {
        let t = self.t;
        let (extension, id) = match self.who(command) {
            Ok(found) => found,
            Err(why) => return Checked::Unable(why),
        };
        let may = |permission| extension.runner.manifest().may(permission);
        if files.is_some() && !may(Permission::EditorRead) {
            let why = RunError::Refused(Permission::EditorRead);
            return Checked::Unable(reason(&why, t));
        }
        let known = self.project.clone().filter(|_| may(Permission::Storage));
        let known = known.and_then(|known| known.wait());
        let runner = extension.runner.clone().looking();
        let runner = runner.in_project(known.map(|project| project.id.to_string()));
        let runner = match extension.caller.clone() {
            Some(caller) => runner.talking(caller.talk()),
            None => runner,
        };
        // Runs it once; what it found, or why it says nothing.
        let mut once = |given: Option<(&Path, &str)>| -> Result<Vec<Problem>, String> {
            let mut request = Request {
                command: id.to_owned(),
                locale: self.locale.into(),
                ..Request::default()
            };
            if let Some((file, text)) = given {
                let path = vyron_core::paths::readable(file);
                request.language = Language::from_path(file).name().to_lowercase();
                request.selection = Some(text.to_owned());
                request.text = Some(text.to_owned());
                request.path = Some(path.replace('\\', "/"));
            }
            let (reply, logs) = runner.run_logged(Some(&self.root), request);
            logs.into_iter().for_each(&mut *say);
            match reply {
                Ok(mut reply) => {
                    if let Some(message) = reply.notify.take() {
                        say(message);
                    }
                    // What is only to know is said, and nothing is wrong.
                    let (known, wrong): (Vec<_>, Vec<_>) = (reply.problems.into_iter())
                        .partition(|problem| problem.kind == Kind::Info);
                    reply.problems = wrong;
                    for one in known {
                        let file = match (one.path.as_str(), given) {
                            ("", Some((file, _))) => vyron_core::paths::readable(file),
                            (path, _) => path.to_owned(),
                        };
                        say(format!("{file}:{} {}", one.line, one.what));
                    }
                    Ok(self.found(command, given, reply))
                }
                // What it says itself is about what it was given.
                Err(RunError::Program(what)) => Ok(vec![Problem {
                    file: given.map_or_else(PathBuf::new, |(file, _)| file.to_path_buf()),
                    line: 1,
                    what,
                }]),
                Err(why) => Err(reason(&why, t)),
            }
        };
        let Some(files) = files else {
            return match once(None) {
                _ if stop.load(Ordering::Relaxed) => Checked::Stopped,
                Ok(found) => Checked::Over(found),
                Err(why) => Checked::Unable(why),
            };
        };
        let (mut found, mut looked, mut left) = (Vec::new(), 0, Vec::new());
        for file in files {
            if stop.load(Ordering::Relaxed) {
                return Checked::Stopped;
            }
            let text = match self.read(file) {
                Ok(text) => text,
                Err(why) => {
                    let why = match why {
                        Aside::Private => t.wf_x_private,
                        Aside::NotText => t.wf_x_not_text,
                        Aside::TooBig => t.wf_x_too_big,
                    };
                    left.push(fill(why, &[&vyron_core::paths::readable(file)]));
                    continue;
                }
            };
            looked += 1;
            match once(Some((file, &text))) {
                Ok(its) => found.extend(its),
                Err(why) => return Checked::Unable(why),
            }
            if found.len() >= ENOUGH {
                left.push(fill(t.wf_x_enough, &[&t.count(found.len())]));
                break;
            }
        }
        left.into_iter().for_each(&mut *say);
        match looked {
            0 => Checked::Unable(t.wf_x_nothing.to_owned()),
            _ => Checked::Over(found),
        }
    }
}

#[cfg(test)]
mod tests;
