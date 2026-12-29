//! The agents that have one work: what each starts from, that VYRON looks for
//! by itself, and what VYRON checks of what it gives back.

use super::{Change, READ_CHARS, Workspace, show};
use crate::cited::{self, Absent, absent, cited};
use crate::rule::Specialty;
use crate::verdict::{Alerts, Given, Plan, Review};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use vyron_security::security::{self, Finding, Severity};
use vyron_understand::brief::Fact;
use vyron_understand::symbols;

/// The most alerts an agent answers for in one mission: past it, its answer
/// would name more places than are looked for.
const ASKED: usize = 30;

/// How far from the line of an alert an answer may be, and still be about it:
/// a call holds on a few lines.
const NEAR: usize = 2;

/// What marks a file to make in a plan, right after its path.
const NEW: &str = "(new)";

/// What the scanner found, for the agent that answers for it.
#[derive(Debug, Clone, Default)]
pub(super) struct Alerted {
    /// The places it answers for, the gravest first; lines from 1.
    asked: Vec<(String, usize)>,
    more: usize,
}

fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Whether two paths are of the same file, one maybe told without its first
/// folders.
fn same(path: &str, named: &str) -> bool {
    let before = path.strip_suffix(named);
    before.is_some_and(|before| before.is_empty() || before.ends_with('/'))
}

/// Whether a plan says that this file is one to make.
fn is_new(said: &str, path: &str) -> bool {
    said.match_indices(path).any(|(at, _)| {
        let after = &said[at + path.len()..];
        let after = after.trim_start_matches(['`', '*', '_', '"', ' ', '\u{a0}']);
        after.starts_with(NEW)
    })
}

impl Workspace {
    /// What the agent of this mission is told first: what VYRON knows of its
    /// work. Nothing for those that have none of their own.
    pub(crate) fn starts_from(&mut self, cancel: &AtomicBool) -> String {
        let fact = |fact| self.project_fact(fact, ".", cancel).unwrap_or_default();
        match self.reach.specialty {
            Specialty::General | Specialty::Developer | Specialty::Tests => String::new(),
            Specialty::Architect => format!("The shape of the project. {}", fact(Fact::Graph)),
            Specialty::Debug | Specialty::Performance => {
                format!("The tests of the project. {}", fact(Fact::Tests))
            }
            Specialty::Documentation => {
                format!("What is written so far. {}", self.documents_told(cancel))
            }
            Specialty::Release => format!("What there is to publish. {}", self.to_release(cancel)),
            Specialty::Review => format!("Under review. {}", self.under_review()),
            Specialty::Security => {
                format!("The alerts of the scanner. {}", self.under_alert(cancel))
            }
        }
    }

    /// What VYRON saw of the work of this agent, once it ended. `said`: its
    /// answer.
    pub(super) fn given_back(
        &self,
        specialty: Specialty,
        changes: &[Change],
        said: Option<&str>,
        cancel: &AtomicBool,
    ) -> Option<Given> {
        let said = said.unwrap_or_default();
        Some(match specialty {
            Specialty::General => return None,
            Specialty::Developer | Specialty::Tests => Given::Tests(self.seen.new_tests()),
            Specialty::Debug => Given::Repair(self.seen.repair()),
            Specialty::Performance => Given::Speed(self.seen.speeds()),
            Specialty::Documentation => Given::Documents(self.documented(changes, cancel)),
            Specialty::Release => Given::Release(self.released(changes, cancel)),
            Specialty::Architect => Given::Plan(self.planned(said, cancel)),
            Specialty::Security => Given::Alerts(self.answered(said, cancel)),
            Specialty::Review => Given::Review(Review {
                files: self.reviewed.files(),
                unread: self.reviewed.unread(),
                places: cited(said).len(),
                absent: self.not_there(said, cancel),
            }),
        })
    }

    /// The places an answer names, and that are not there: what the agent
    /// proposes is.
    pub(super) fn not_there(&self, said: &str, cancel: &AtomicBool) -> Vec<Absent> {
        let proposed = self.staged.iter().flatten();
        let text = |bytes: &Option<Vec<u8>>| {
            let bytes = bytes.as_deref()?;
            Some(String::from_utf8_lossy(bytes).into_owned())
        };
        let besides: Vec<_> = proposed
            .map(|(p, bytes)| (p.clone(), text(bytes)))
            .collect();
        let place = cited::Place {
            root: &self.root,
            exclude: &self.exclude,
            away: self.away.as_ref().map(|(away, _)| &**away),
            besides: &besides,
        };
        absent(said, &place, cancel)
    }

    /// The place of a file in the project was told: what it uses, what uses
    /// it.
    pub(crate) fn was_placed(&mut self, path: &str) {
        if let Ok((_, rel)) = self.resolve(path) {
            self.placed.insert(rel);
        }
    }

    /// What a plan is worth: whether what it would change was looked at, and
    /// is there.
    fn planned(&self, said: &str, cancel: &AtomicBool) -> Plan {
        let mut plan = Plan {
            places: cited(said).len(),
            ..Plan::default()
        };
        for gone in self.not_there(said, cancel) {
            match gone {
                Absent::File(path) if is_new(said, &path) => plan.new.push(path),
                gone => plan.absent.push(gone),
            }
        }
        let mut named: Vec<String> = Vec::new();
        for place in cited(said) {
            let gone =
                |absent: &Absent| matches!(absent, Absent::File(path) if *path == place.path);
            let there = !plan.new.contains(&place.path) && !plan.absent.iter().any(gone);
            // The graph of the project knows nothing of the others.
            if there && symbols::knows(&place.path) && !named.contains(&place.path) {
                named.push(place.path);
            }
        }
        plan.files = named.len();
        named.retain(|path| !self.placed.iter().any(|placed| same(placed, path)));
        plan.unseen = named;
        plan
    }

    /// What the scanner finds under `path`, the gravest first, but for the
    /// tests: how many of them there are.
    fn scanned(&self, path: &str, cancel: &AtomicBool) -> (Vec<Finding>, usize) {
        let mut found = security::scan(&self.root, &self.exclude, cancel).findings;
        if !matches!(path, "" | ".") {
            found.retain(|f| f.file.starts_with(path));
        }
        let all = found.len();
        found.retain(|f| !f.in_tests);
        let in_tests = all - found.len();
        (found, in_tests)
    }

    /// An alert, for the model.
    fn alert(&self, finding: &Finding) -> String {
        let grave = match finding.rule.severity {
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
        };
        let path = slashed(&finding.file);
        let line = match crate::rule::may_read(self.is_private(&path)) {
            true => self.hide(&finding.context),
            false => "(a private file: its line is left out)".into(),
        };
        format!(
            "- {}:{} [{grave}] {}, CWE-{}: {line}\n",
            show(&path),
            finding.line + 1,
            finding.rule.id,
            finding.rule.cwe
        )
    }

    /// The alerts the agent answers for, told at the start.
    fn under_alert(&mut self, cancel: &AtomicBool) -> String {
        let (found, in_tests) = self.scanned(".", cancel);
        let mut places: Vec<(String, usize)> = Vec::new();
        let mut text = String::new();
        let mut more = 0;
        for finding in &found {
            let place = (slashed(&finding.file), finding.line + 1);
            let known = places.contains(&place);
            if !known && places.len() == ASKED {
                more += 1;
                continue;
            }
            if !known {
                places.push(place);
            }
            text.push_str(&self.alert(finding));
        }
        let mut out = match places.len() {
            0 => "It finds nothing in the code. Look for what it cannot see.\n".to_owned(),
            n => format!("Places to answer for: {n}\n{text}"),
        };
        if more > 0 {
            out.push_str(&format!(
                "{more} less grave ones are not for this mission: say so when you finish.\n"
            ));
        }
        if in_tests > 0 {
            out.push_str(&format!("{in_tests} others are in tests, and left out.\n"));
        }
        self.alerts = Alerted {
            asked: places,
            more,
        };
        out
    }

    /// The alerts of the scanner under `path`.
    pub(crate) fn alerts_of(&self, path: &str, cancel: &AtomicBool) -> Result<String, String> {
        let (_, rel) = self.resolve(if path.is_empty() { "." } else { path })?;
        let (found, in_tests) = self.scanned(&rel, cancel);
        let mut out = String::new();
        let mut told = 0;
        for finding in &found {
            let line = self.alert(finding);
            if out.len() + line.len() > READ_CHARS {
                break;
            }
            out.push_str(&line);
            told += 1;
        }
        if found.is_empty() {
            out.push_str("The scanner finds nothing there.\n");
        }
        if told < found.len() {
            let left = found.len() - told;
            out.push_str(&format!("({left} more: ask for a folder or a file)\n"));
        }
        if in_tests > 0 {
            out.push_str(&format!("{in_tests} others are in tests.\n"));
        }
        Ok(out)
    }

    /// What the answers to the alerts are worth: each has to name its place.
    fn answered(&self, said: &str, cancel: &AtomicBool) -> Alerts {
        let named = cited(said);
        let is_said = |(path, line): &&(String, usize)| {
            named.iter().any(|place| {
                let near = |said: usize| said.abs_diff(*line) <= NEAR;
                same(path, &place.path) && place.line.is_some_and(near)
            })
        };
        let asked = &self.alerts.asked;
        let left = asked.iter().filter(|alert| !is_said(alert));
        Alerts {
            asked: asked.len(),
            unanswered: left.map(|(path, line)| format!("{path}:{line}")).collect(),
            more: self.alerts.more,
            places: named.len(),
            absent: self.not_there(said, cancel),
        }
    }
}
