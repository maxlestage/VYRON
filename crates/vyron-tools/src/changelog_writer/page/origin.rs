//! Where the files of the page come from: the ones VYRON saw a workflow make
//! are known by their content, whatever they are called now.

use super::files::Joined;
use super::sums;
use crate::workflows::shelf::{Place, shelf};
use egui::{RichText, Ui};
use std::collections::HashMap;
use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering};
use vyron_artifacts::{Made, Origin, PROVENANCE, Release, Version, provenance};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_panel::look::Palette;
use vyron_security::secrets::mask;

/// A file, and what is known of its making.
pub(super) type Looked = (Joined, Option<Seen>);

/// How a file was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Seen {
    pub(super) print: String,
    made: Made,
    origin: Origin,
    /// Whether it was made from the commit of the tag.
    tagged: bool,
}

impl Seen {
    /// Whether the tag alone is enough to make it again.
    pub(super) fn is_sure(&self) -> bool {
        self.tagged && self.origin.unsaved_in_all == 0
    }
}

/// Whether this name is the one of the file that says it.
pub(super) fn is_ours(name: &str) -> bool {
    name.eq_ignore_ascii_case(PROVENANCE)
}

/// The making that says the most: from the commit of the tag, with nothing
/// else, the last one.
fn best(versions: &[Version], print: &str, tag: Option<&str>) -> Option<Seen> {
    let holds = |version: &&Version| version.files.iter().any(|file| file.print == print);
    let made = versions.iter().filter(holds).flat_map(|v| &v.made);
    let known = made.filter_map(|made| Some((made, made.origin.as_ref()?)));
    let tagged = |origin: &Origin| origin.commit.is_some() && origin.commit.as_deref() == tag;
    let (made, origin) =
        known.max_by_key(|(made, origin)| (tagged(origin), origin.unsaved_in_all == 0, made.at))?;
    Some(Seen {
        print: print.to_owned(),
        made: made.clone(),
        origin: origin.clone(),
        tagged: tagged(origin),
    })
}

/// How each of these files was made, `tag` being the commit of the release.
pub(super) fn look(
    files: Vec<Joined>,
    place: Option<Place>,
    tag: Option<&str>,
    stop: &AtomicBool,
) -> Vec<Looked> {
    let versions = place.and_then(shelf).map(|shelf| shelf.all().0);
    let versions = versions.unwrap_or_default();
    let seen = |file: &Joined| {
        // Most were not made here: their size says so, without reading them.
        let mut pieces = versions.iter().flat_map(|version| &version.files);
        pieces.find(|piece| piece.size == file.size)?;
        let mut from = File::open(&file.path).ok()?;
        let going = |_| !stop.load(Ordering::Relaxed);
        let print = sums::print(&mut from, file.size, &going).ok()??;
        best(&versions, &print, tag)
    };
    let with = |file: Joined| {
        let seen = seen(&file);
        (file, seen)
    };
    files.into_iter().map(with).collect()
}

/// The commit, as people read it.
fn short(commit: &str) -> &str {
    commit.get(..8).unwrap_or(commit)
}

/// Says under a file where it comes from.
pub(super) fn draw(ui: &mut Ui, seen: &Seen, tag: &str, t: &Strings, colors: &Palette) {
    let step = &seen.made.step;
    let mut text = match &seen.origin.commit {
        None => fill(t.nv_page_from_unknown, &[step]),
        Some(commit) if seen.tagged => fill(t.nv_page_from, &[step, &short(commit)]),
        Some(commit) => fill(t.nv_page_from_other, &[step, &short(commit), &tag]),
    };
    if seen.origin.unsaved_in_all > 0 {
        let more = fill(t.nv_page_from_more, &[&t.count(seen.origin.unsaved_in_all)]);
        text = format!("{text} {more}");
    }
    let color = if seen.is_sure() {
        colors.text_muted
    } else {
        colors.warning
    };
    ui.indent("vyron-release-from", |ui| {
        ui.label(RichText::new(text).size(12.0).color(color));
    });
}

/// What is hidden of a command: its secrets, and the folder of the person.
fn hides(command: &str) -> String {
    let command = mask(command);
    match std::env::home_dir().map(|home| home.to_string_lossy().into_owned()) {
        Some(home) if home.len() > 3 => command.replace(&home, "~"),
        _ => command,
    }
}

/// What others will read of it, before it is sent.
pub(super) fn shown(files: &[Joined]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for seen in files.iter().filter_map(Joined::seen) {
        let commands = seen.origin.commands.iter();
        let tools = seen.origin.tools.iter().map(|tool| {
            let name = tool.name.rsplit(['/', '\\']).next().unwrap_or(&tool.name);
            format!("{name} {}", tool.version.as_deref().unwrap_or(""))
        });
        let commands = commands.map(|ran| hides(&ran.command));
        let all = commands.chain(tools).chain([seen.origin.system.clone()]);
        for line in all {
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
    }
    lines.join("\n")
}

/// The file that says it of all those that are known: a line for each time
/// something was made.
pub(super) fn written(files: &[Joined], project: &str) -> Vec<u8> {
    let release = Release {
        project,
        vyron: env!("CARGO_PKG_VERSION"),
        hides: &hides,
    };
    let mut makings: Vec<&Made> = Vec::new();
    let mut of: HashMap<usize, Vec<(&str, &str)>> = HashMap::new();
    for file in files {
        let Some(seen) = file.seen() else { continue };
        let known = makings.iter().position(|made| **made == seen.made);
        let at = known.unwrap_or_else(|| {
            makings.push(&seen.made);
            makings.len() - 1
        });
        let files = of.entry(at).or_default();
        files.push((&file.name, &seen.print));
    }
    let line = |(at, made): (usize, &&Made)| {
        let origin = made.origin.as_ref()?;
        let when = jiff::Timestamp::from_millisecond(made.at).ok()?;
        // To the second: the format of the dates there.
        let when = when.strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
        Some(provenance(&of[&at], (made, origin), &when, &release))
    };
    let lines: String = makings.iter().enumerate().filter_map(line).collect();
    lines.into_bytes()
}
