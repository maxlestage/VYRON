//! What the CI does by itself every day: the check of the dependencies, and
//! nothing else. A job that builds, merges or publishes on that day would
//! do it without anyone having pushed.

use std::collections::BTreeMap;
use std::path::Path;

/// The only job of the day.
const DAILY: &str = "deny";

/// What a job says of when it runs.
#[derive(Debug, Default)]
struct Job {
    needs: Vec<String>,
    condition: String,
}

/// The jobs of a workflow, read from its lines: a job is two spaces in,
/// what it says four.
fn jobs(workflow: &str) -> BTreeMap<String, Job> {
    let mut jobs: BTreeMap<String, Job> = BTreeMap::new();
    let mut current = String::new();
    let lines = workflow.lines().skip_while(|l| *l != "jobs:").skip(1);
    for line in lines.filter(|l| !l.trim_start().starts_with('#')) {
        let depth = line.len() - line.trim_start().len();
        let Some((key, value)) = line.trim().split_once(':') else {
            continue;
        };
        if depth == 2 {
            current = key.to_owned();
            jobs.insert(current.clone(), Job::default());
        }
        let Some(job) = jobs.get_mut(&current).filter(|_| depth == 4) else {
            continue;
        };
        match key {
            "needs" => {
                let names = value.trim().trim_matches(['[', ']']).split(',');
                job.needs = names.map(|n| n.trim().to_owned()).collect();
            }
            "if" => job.condition = value.trim().to_owned(),
            _ => {}
        }
    }
    jobs
}

/// Whether a job never runs on the schedule: it says so, it wants a push or
/// a tag, or it needs a job that never does.
fn kept_out(jobs: &BTreeMap<String, Job>, name: &str) -> bool {
    const SAID: [&str; 3] = [
        "github.event_name != 'schedule'",
        "github.event_name == 'push' &&",
        "startsWith(github.ref, 'refs/tags/v')",
    ];
    let job = &jobs[name];
    // `||` could let it in by another way, but between brackets.
    let first = job.condition.split('(').next().unwrap_or_default();
    if !first.contains("||") && SAID.iter().any(|s| job.condition.contains(s)) {
        return true;
    }
    // With these, a job runs even after one it needs was skipped.
    let anyway = ["cancelled()", "always()", "failure()"];
    !anyway.iter().any(|a| job.condition.contains(a))
        && job.needs.iter().any(|needed| kept_out(jobs, needed))
}

fn workflow(name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(".github/workflows").join(name)).unwrap()
}

#[test]
fn only_the_dependencies_are_checked_every_day() {
    let text = workflow("ci.yml");
    assert!(text.contains("\n  schedule:\n    - cron: "), "every day");
    let jobs = jobs(&text);
    assert!(jobs.len() >= 11, "{jobs:?}");
    for name in jobs.keys() {
        assert_eq!(kept_out(&jobs, name), name != DAILY, "{name}: {jobs:?}");
    }
    assert!(jobs[DAILY].needs.is_empty());
    // It does not cancel what a push started on master.
    let group = text.lines().find(|l| l.starts_with("  group: ")).unwrap();
    assert!(group.contains("github.event_name == 'schedule'"), "{group}");
}

/// Two trial packages of the same version are of two commits: each
/// artifact of the CI that holds a program says which.
#[test]
fn every_package_is_named_after_its_version_and_commit() {
    let text = workflow("ci.yml");
    let names: Vec<&str> = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("name: vyron-"))
        .collect();
    // Two sent, two taken back.
    assert_eq!(names.len(), 4, "{names:?}");
    for name in names {
        assert!(
            name.starts_with("${{ steps.packages.outputs.version }}-"),
            "{name}"
        );
    }
}

#[test]
fn a_job_that_would_run_every_day_is_seen() {
    let jobs = jobs(
        "on:\njobs:\n  a:\n    runs-on: x\n  b:\n    if: github.event_name != 'schedule'\n  \
         c:\n    needs: b\n  d:\n    needs: [a, b]\n    if: ${{ !cancelled() }}\n",
    );
    let out: Vec<&str> = jobs.keys().map(String::as_str).collect();
    assert_eq!(out, ["a", "b", "c", "d"]);
    let kept: Vec<bool> = out.iter().map(|name| kept_out(&jobs, name)).collect();
    assert_eq!(kept, [false, true, true, false]);
}
