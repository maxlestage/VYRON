//! The tools on a project of which some files are only online: none says
//! "nothing found" of what it did not read.

use crate::stage::{Folder, Stage};
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;
use vyron_core::log::Level;
use vyron_filesystem::Away;
use vyron_panel::fake::Fake;
use vyron_panel::tool::Tool;

const LEFT_OUT: &str =
    "2 files of the project are not on this computer: they are not included here.";
const SINCE: &str = "Files were downloaded or taken away since: this result does not count them.";

fn list(folder: &Folder, files: &[&str]) -> Option<Arc<Away>> {
    let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    let away = Away::new(&folder.0, &files, false, |name| Cow::Borrowed(name));
    Some(Arc::new(away))
}

/// The window of a project, these files being only online.
fn in_part(folder: &Folder, files: &[&str]) -> Fake {
    Fake {
        away: list(folder, files),
        ..Fake::on(&folder.0)
    }
}

fn project() -> Folder {
    Folder::with(&[
        ("Cargo.toml", "[dependencies]\nserde = \"1\"\n"),
        ("src/main.rs", "fn main() {}\n"),
        ("src/server.py", "def load(text):\n    return eval(text)\n"),
        (".env", "HOST=here\n"),
        ("run.log", "2026-01-01 ERROR lost\n"),
        ("data.csv", "a,b\n1,2\n"),
        ("style.css", "a { color: #ff0000; }\n"),
        (
            ".github/workflows/ci.yml",
            "on: push\njobs:\n  test:\n    runs-on: ubuntu-latest\n    steps:\n      - run: make\n",
        ),
    ])
}

/// This tool says it, and says it no more once all is there.
#[track_caller]
fn says<T: Tool + 'static>(folder: &Folder) {
    let what = std::any::type_name::<T>();
    let stage = Stage::<T>::open(in_part(folder, &["web/a.js", "web/b.js"]));
    assert!(stage.shows(LEFT_OUT), "{what}: {:#?}", stage.texts());
    for whole in [Fake::on(&folder.0), in_part(folder, &[])] {
        let stage = Stage::<T>::open(whole);
        assert!(!stage.shows("on this computer"), "{what}");
        assert!(!stage.shows(SINCE), "{what}");
    }
}

#[test]
fn each_tool_that_reads_the_project_says_what_it_did_not_read() {
    let folder = project();
    says::<crate::code_radar::RadarState>(&folder);
    says::<crate::color_studio::ColorStudioState>(&folder);
    says::<crate::data_viewer::DataViewerState>(&folder);
    says::<crate::env_inspector::EnvInspectorState>(&folder);
    says::<crate::guardian::GuardianState>(&folder);
    says::<crate::hotspots::HotspotsState>(&folder);
    says::<crate::log_lens::LogLensState>(&folder);
    says::<crate::pipeline::PipelineState>(&folder);
    says::<crate::project_graph::GraphState>(&folder);
    says::<crate::security_scanner::SecurityScannerState>(&folder);
    says::<crate::test_radar::TestRadarState>(&folder);
    says::<crate::threat_model::ThreatModelState>(&folder);
    says::<crate::unicode_guard::UnicodeGuardState>(&folder);
}

#[test]
fn a_result_older_than_a_download_says_so() {
    let folder = project();
    let mut stage =
        Stage::<crate::unicode_guard::UnicodeGuardState>::open(in_part(&folder, &["a.rs", "b.rs"]));
    stage.wait(|p| p.view.data.is_some());
    stage.assert_shows(&[LEFT_OUT]);
    stage.host().away = list(&folder, &["b.rs"]);
    stage.draw();
    stage.assert_shows(&[SINCE]);
    stage.assert_hides(&[LEFT_OUT]);
}

#[test]
fn a_security_report_says_what_was_not_read() {
    let folder = project();
    type Scanner = crate::security_scanner::SecurityScannerState;
    let report = |host: Fake| {
        let mut stage = Stage::<Scanner>::open(host);
        stage.wait(|p| p.view.data.is_some());
        stage.click("Save as SARIF");
        let sarif = std::fs::read_to_string(folder.0.join("security.sarif")).unwrap();
        serde_json::from_str::<serde_json::Value>(&sarif).unwrap()
    };
    let sarif = report(in_part(&folder, &["web/a.js", "web/b.js"]));
    let run = &sarif["runs"][0];
    let notice = &run["invocations"][0]["toolExecutionNotifications"][0];
    assert_eq!(notice["message"]["text"], LEFT_OUT);
    assert!(run["results"].as_array().is_some_and(|r| !r.is_empty()));
    let whole = report(Fake::on(&folder.0));
    assert!(whole["runs"][0].get("invocations").is_none(), "{whole}");
}

#[test]
fn the_page_of_the_scanner_says_what_was_not_read() {
    use vyron_panel::unread::Unread;
    let t = vyron_core::Locale::En.strings();
    let folder = project();
    let away = list(&folder, &["web/a.js", "web/b.js"]).unwrap();
    let data = Default::default();
    let page = |read: &Unread| crate::security_scanner::markdown(&data, read, t);
    let part = page(&Unread::of(&away, &folder.0));
    assert!(part.contains(&format!("\n> {LEFT_OUT}\n\n| ")), "{part}");
    assert!(!page(&Unread::Nothing).contains("on this computer"));
}

#[test]
fn a_bill_of_materials_of_a_part_says_it_is_not_complete() {
    let folder = project();
    let bill = |host: Fake| {
        let mut stage = Stage::<crate::guardian::GuardianState>::open(host);
        stage.click("Export the SBOM");
        let text = std::fs::read_to_string(folder.0.join("sbom.cdx.json")).unwrap();
        let said = stage.host().said.last().cloned().unwrap();
        (
            serde_json::from_str::<serde_json::Value>(&text).unwrap(),
            said,
        )
    };
    let (part, (level, said)) = bill(in_part(&folder, &["web/a.json", "web/package.json"]));
    assert_eq!(part["compositions"][0]["aggregate"], "incomplete");
    assert!(part["components"].as_array().is_some_and(|c| c.len() == 1));
    assert_eq!(level, Level::Warn);
    assert!(said.ends_with(LEFT_OUT), "{said}");
    let (whole, (_, said)) = bill(Fake::on(&folder.0));
    assert!(whole.get("compositions").is_none());
    assert!(!said.contains(LEFT_OUT), "{said}");
}

#[test]
fn the_model_of_the_threats_is_told_what_was_not_read() {
    let folder = project();
    let mut host = in_part(&folder, &["web/a.js", "web/b.js"]);
    host.answer = "- [S] [high] login — tried again — limit the tries\n".to_owned();
    let mut stage = Stage::<crate::threat_model::ThreatModelState>::open(host);
    stage.click("Build the threat model");
    stage.wait(|p| !p.view.threats.is_empty());
    assert!(stage.host().asked[0].contains(LEFT_OUT));
    // What was sent is shown as it was.
    let sent = stage.view().brief.clone().unwrap().text;
    assert!(sent.contains(LEFT_OUT), "{sent}");
    stage.click("Save THREAT_MODEL.md");
    let saved = std::fs::read_to_string(folder.0.join("THREAT_MODEL.md")).unwrap();
    assert!(saved.contains(&format!("> {LEFT_OUT}")), "{saved}");
}

#[test]
fn no_example_is_made_where_one_is_only_online() {
    let folder = project();
    let host = in_part(&folder, &[".env.example"]);
    let mut stage = Stage::<crate::env_inspector::EnvInspectorState>::open(host);
    stage.wait(|p| !p.view.reading());
    stage.click("Make .env.example");
    stage.wait(|p| !p.view.reading());
    assert!(!folder.0.join(".env.example").exists());
    assert_eq!(stage.host().said, [], "nothing is said to be written");
}

#[test]
fn no_report_takes_the_place_of_one_that_is_only_online() {
    let folder = project();
    let there = |file: &str| folder.0.join(file).exists();
    type Scanner = crate::security_scanner::SecurityScannerState;
    let mut stage = Stage::<Scanner>::open(in_part(&folder, &["security.sarif"]));
    stage.wait(|p| p.view.data.is_some());
    stage.click("Save as SARIF");
    assert!(!there("security.sarif"));

    let host = in_part(&folder, &["sbom.cdx.json"]);
    let mut stage = Stage::<crate::guardian::GuardianState>::open(host);
    stage.click("Export the SBOM");
    assert!(!there("sbom.cdx.json"));

    let mut host = in_part(&folder, &["THREAT_MODEL.md"]);
    host.answer = "- [S] [high] login — tried again — limit the tries\n".to_owned();
    let mut stage = Stage::<crate::threat_model::ThreatModelState>::open(host);
    stage.click("Build the threat model");
    stage.wait(|p| !p.view.threats.is_empty());
    stage.click("Save THREAT_MODEL.md");
    assert!(!there("THREAT_MODEL.md"));
}
