//! The tests of Visual Pipeline.

mod followed;

use super::*;
use crate::stage::{self, Folder, Stage};
use std::sync::Arc;
use vyron_forge::{Address, Kind};
use vyron_panel::fake::Fake;
use vyron_panel::servers::Server;
use vyron_understand::pipeline::Provider;

#[test]
fn cards_go_in_columns_without_overlapping() {
    let source =
        "jobs:\n  a:\n    steps: []\n  b:\n    steps: []\n  c:\n    needs: [a, b]\n    steps: []\n";
    let w = vyron_understand::pipeline::actions(source, PathBuf::from("ci.yml"));
    let p = places(&w);
    assert_eq!((w.provider, p.len()), (Provider::Actions, 3));
    assert_eq!(p[0].min.x, p[1].min.x, "a and b in the first column");
    assert!(p[1].min.y >= p[0].max.y, "one under the other");
    assert!(p[2].min.x > p[0].max.x, "c after them");
    assert_eq!(short("abcdef", 4), "abc…");
    assert_eq!(
        pretty("Build ${{ matrix.name }} on ${{matrix.os}}"),
        "Build ‹matrix.name› on ‹matrix.os›"
    );
    assert_eq!(pretty("${{ broken"), "${{ broken");
    assert_eq!(duration(45), "45s");
    assert_eq!(duration(150), "2m 30s");
    assert_eq!(duration(3900), "1h 05m");
}

pub(super) const CI: &str = "\
name: Shop checks
on: [push, pull_request]
jobs:
  lint:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - name: Check the style
        run: cargo fmt --check
  test:
    name: Unit tests
    needs: lint
    runs-on: ${{ matrix.os }}
    strategy:
      matrix:
        os: [ubuntu-latest, macos-latest, windows-latest]
    steps:
      - run: cargo test --workspace
  release:
    needs: [lint, test]
    if: github.ref == 'refs/heads/main'
    uses: ./.github/workflows/publish.yml
";

const GITLAB: &str = "\
stages: [build, ship]
compile:
  stage: build
  image: rust:1.90
  script:
    - cargo build --release
deliver:
  stage: ship
  script:
    - ./deliver.sh
";

/// A project with a workflow of GitHub and a pipeline of GitLab.
fn shop() -> (Folder, Stage<PipelineState>) {
    let folder = Folder::with(&[(".github/workflows/ci.yml", CI), (".gitlab-ci.yml", GITLAB)]);
    let stage = Stage::open(Fake::on(&folder.0));
    (folder, stage)
}

#[test]
fn the_jobs_are_drawn_and_a_job_leads_to_its_line() {
    let (folder, mut stage) = shop();
    stage.assert_shows(&[
        "2 workflows · 5 jobs",
        "Shop checks",
        "push",
        "pull_request",
    ]);
    // The cards: where each runs, how many times, its steps.
    stage.assert_shows(&["2 steps", "‹matrix.os›  ×3", "1 step"]);
    stage.assert_shows(&["→ ./.github/workflows/publi…"]);
    stage.click("Unit tests");
    stage.assert_shows(&["3 runs (matrix)", "Waits for", "Steps (1)"]);
    // On its card, and at the top of the panel.
    let named = |stage: &Stage<PipelineState>| {
        let texts = stage.texts().into_iter();
        texts.filter(|text| text == "Unit tests").count()
    };
    assert_eq!(named(&stage), 2);
    stage.assert_shows(&["cargo test --workspace"]);
    stage.assert_hides(&["Check the style"]);
    // The job it waits for, in the panel: drawn after the cards.
    let placed = stage.placed();
    let need = placed.iter().rfind(|(text, _)| text == "lint");
    stage.click_at(need.expect("the job it waits for").1.center());
    stage.assert_shows(&["Steps (2)", "Check the style", "cargo fmt --check"]);
    stage.assert_hides(&["3 runs (matrix)"]);
    stage.click("Open in the file");
    let file = folder.0.join(".github").join("workflows").join("ci.yml");
    assert_eq!(stage.host().places, [(file, 3, 0)]);
    assert!(!stage.view().open);
}

/// One being written: its name is there, its jobs are not yet.
#[test]
fn a_workflow_without_a_job_says_so() {
    let begun = (
        ".github/workflows/begun.yml",
        "name: Begun\non: push\njobs:\n",
    );
    let folder = Folder::with(&[begun, (".github/workflows/ci.yml", CI)]);
    let mut stage = Stage::<PipelineState>::open(Fake::on(&folder.0));
    let said = "Nothing to draw: this file has no job yet.";
    stage.assert_shows(&["Begun", said]);
    stage.click("Shop checks");
    stage.assert_hides(&[said]);
    stage.assert_shows(&["Unit tests"]);
}

#[test]
fn a_pipeline_of_gitlab_shows_its_stages() {
    let (folder, mut stage) = shop();
    stage.click("GitLab CI");
    stage.assert_shows(&["STAGE · BUILD", "STAGE · SHIP", "compile", "rust:1.90"]);
    stage.assert_hides(&["Unit tests"]);
    stage.click("deliver");
    stage.assert_shows(&["./deliver.sh", "Waits for"]);
    stage.click("Open in the file");
    let file = folder.0.join(".gitlab-ci.yml");
    assert_eq!(stage.host().places, [(file, 6, 0)]);
}

/// The project of Nora on github.com, seen without an account: nothing of it
/// is asked there while its runs are known.
fn on_github() -> Server {
    Server {
        kind: Some(Kind::GitHub),
        address: Address::parse("https://github.com").unwrap(),
        path: "nora/shop".into(),
        login: None,
        token: Arc::new(|| Ok(None)),
    }
}

#[test]
fn the_last_run_tells_the_job_that_failed() {
    let (_folder, mut stage) = shop();
    let went = |name: &str, state: State, seconds: i64| RunJob {
        id: 0,
        name: name.to_owned(),
        state,
        page: None,
        seconds: Some(seconds),
    };
    let run = Run {
        id: 1,
        number: 42,
        state: State::Failure,
        page: Some("https://github.com/nora/shop/actions/runs/1".into()),
        branch: "main".into(),
        sha: "0123456789abcdef".into(),
        event: "push".into(),
        started: jiff::Timestamp::now().as_second() - 2 * 3600 - 60,
        jobs: vec![
            went("lint", State::Success, 12),
            went("Unit tests (ubuntu-latest)", State::Success, 95),
            went("Unit tests (macos-latest)", State::Failure, 150),
        ],
    };
    // As once read on GitHub.
    let view = stage.view();
    view.follow.server = Some(on_github());
    let file = view.workflows[0].file.clone();
    view.follow.read.insert(file, Read::now(vec![run]));
    stage.draw();
    let t = vyron_core::i18n::Locale::En.strings();
    let ago = vyron_panel::ago(t, 2 * 3600 + 60);
    stage.assert_shows(&[&format!("Run #42 on main · {ago}"), "failed", "0123456"]);
    // The matrix is as its worst run, and as long as its longest.
    stage.assert_shows(&["12s", "2m 30s"]);
    stage.assert_hides(&["1m 35s"]);
    let texts = stage.texts();
    let count = |icon: &str| texts.iter().filter(|text| *text == icon).count();
    assert_eq!(count(vyron_panel::icons::ERROR), 2, "the run, and one job");
    assert_eq!(count(vyron_panel::icons::PASS_FILLED), 1, "lint");
    stage.click("Unit tests");
    stage.assert_shows(&["Unit tests (ubuntu-latest)", "1m 35s"]);
    stage.assert_shows(&["Unit tests (macos-latest)"]);
}

#[test]
fn the_run_of_a_project_is_not_that_of_the_next_one() {
    // The same file in both, of two repositories.
    let project = || {
        let folder = Folder::with(&[(".github/workflows/ci.yml", CI)]);
        let mut git = std::process::Command::new("git");
        vyron_core::process::no_window(&mut git);
        git.current_dir(vyron_core::process::plain(&folder.0));
        assert!(git.args(["init", "-q"]).status().unwrap().success());
        folder
    };
    let (first, second) = (project(), project());
    let mut stage = Stage::<PipelineState>::open(Fake::on(&first.0));
    let file = stage.view().workflows[0].file.clone();
    let (job, held) = stage::held((
        None,
        Ok((
            vec![Run {
                id: 7,
                number: 7,
                state: State::Failure,
                page: None,
                branch: "main".into(),
                sha: String::new(),
                event: "push".into(),
                started: 0,
                jobs: Vec::new(),
            }],
            None,
        )),
    ));
    stage.view().follow.fetch = Some((file, job));
    stage.goes_to(Some(&second.0));
    // Its own can be asked for.
    assert!(stage.view().follow.fetch.is_none());
    held.go();
    stage.draw();
    assert!(stage.view().run().is_none());
    // No folder.
    stage.goes_to(None);
    stage.assert_hides(&["Shop checks", "Unit tests"]);
}
