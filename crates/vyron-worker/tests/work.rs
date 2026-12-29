//! A worker for real: a server, a repository of Git, and the program itself.

#[path = "../../vyron-server/tests/up/mod.rs"]
mod up;

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use up::{One, Up};
use vyron_collaboration::wire::*;
use vyron_platform_core::{JobId, WorkspaceId};

/// A key, made up here.
const KEY: &str = "made-up-7fK2qz";

struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        Folder(up::folder())
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(root: &Path, args: &[&str]) -> String {
    let mut git = Command::new("git");
    git.current_dir(root).args(args);
    for (name, value) in [
        ("GIT_AUTHOR_NAME", "Nora Petit"),
        ("GIT_AUTHOR_EMAIL", "nora@example.com"),
        ("GIT_COMMITTER_NAME", "Nora Petit"),
        ("GIT_COMMITTER_EMAIL", "nora@example.com"),
    ] {
        git.env(name, value);
    }
    let done = git.output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{args:?}: {said}");
    String::from_utf8_lossy(&done.stdout).trim().to_owned()
}

/// Steps that every shell runs.
const WORKFLOWS: &str = r#"format = 1

[[workflow]]
id = "package"
name = "Package"

[[workflow.step]]
id = "make"
name = "Make it"
run = "echo made here>made.txt"
keep = ["made.txt"]

[[workflow]]
id = "keys"

[[workflow.step]]
id = "says"
run = "KEYCOMMAND"
keys = ["SHOP_TOKEN"]

[[workflow]]
id = "breaks"

[[workflow.step]]
id = "first"
run = "exit 3"

[[workflow.step]]
id = "second"
run = "echo never"

[[workflow]]
id = "long"

[[workflow.step]]
id = "sleeps"
run = "SLEEPCOMMAND"

[[workflow]]
id = "asks"

[[workflow.step]]
id = "sure"
run = "echo never"
ask = "Sure?"

[[workflow]]
id = "live"
target = "production"

[[workflow.step]]
id = "goes"
run = "echo never"
"#;

struct Working(Child);

impl Drop for Working {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Scene {
    up: Up,
    nora: One,
    shop: WorkspaceId,
    repo: Folder,
    place: Folder,
}

impl Scene {
    fn new() -> Scene {
        let repo = Folder::new();
        let (keys, sleeps) = match cfg!(windows) {
            true => ("echo with %SHOP_TOKEN%", "ping -n 100 127.0.0.1"),
            false => ("echo with $SHOP_TOKEN", "sleep 100"),
        };
        let text = WORKFLOWS.replace("KEYCOMMAND", keys);
        let text = text.replace("SLEEPCOMMAND", sleeps);
        git(&repo.0, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.file("vyron.workflow.toml"), text).unwrap();
        git(&repo.0, &["add", "."]);
        git(&repo.0, &["commit", "-q", "-m", "One"]);
        let up = Up::new();
        let nora = up.admin("Nora");
        let (team, _) = nora.makes("Friends");
        let make = Make {
            name: "shop".into(),
            remote: Some(address(&repo)),
        };
        let path = format!("/v1/teams/{team}/workspaces");
        let made: Made = nora.post(&path, &make).unwrap();
        let place = Folder::new();
        let invitation = nora.invites(team, Role::Worker);
        let web = format!("http://{}", up.at);
        let there = place.file("worker");
        let there = there.to_str().unwrap();
        // An invitation may start with a dash: it is one argument all the same.
        let done = Command::new(env!("CARGO_BIN_EXE_vyron-worker"))
            .args(["join", there, &web, &invitation, "builder"])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stderr).into_owned();
        assert!(done.status.success(), "{said}");
        #[cfg(unix)]
        for file in ["worker/place.json", "worker/worker.toml"] {
            use std::os::unix::fs::PermissionsExt;
            let there = place.file(file).metadata().unwrap();
            assert_eq!(there.permissions().mode() & 0o777, 0o600, "{file}");
        }
        Scene {
            shop: made.id.parse().unwrap(),
            up,
            nora,
            repo,
            place,
        }
    }

    /// Its owner lets it work for the project.
    fn lets(&self) {
        let text = format!(
            "[[project]]\naddress = \"{}\"\n[project.keys]\nSHOP_TOKEN = \"{KEY}\"\n",
            address(&self.repo)
        );
        std::fs::write(self.place.file("worker/worker.toml"), text).unwrap();
    }

    fn works(&self) -> Working {
        let mut program = Command::new(env!("CARGO_BIN_EXE_vyron-worker"));
        program.arg("work").arg(self.place.file("worker"));
        Working(program.spawn().unwrap())
    }

    fn asks(&self, workflow: &str) -> JobId {
        let ask = AskJob {
            workflow: workflow.into(),
            commit: git(&self.repo.0, &["rev-parse", "HEAD"]),
            branch: "main".into(),
        };
        let path = format!("/v1/workspaces/{}/jobs", self.shop);
        let made: Made = self.nora.post(&path, &ask).unwrap();
        made.id.parse().unwrap()
    }

    fn until(&self, job: JobId, like: impl Fn(&Job) -> bool) -> Job {
        let path = format!("/v1/workspaces/{}/jobs/{job}", self.shop);
        let end = Instant::now() + Duration::from_secs(90);
        loop {
            let job: Job = self.nora.get(&path).unwrap();
            if like(&job) {
                return job;
            }
            assert!(Instant::now() < end, "still waiting: {job:?}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn over(&self, job: JobId) -> Job {
        self.until(job, |job| {
            !matches!(job.state, WorkState::Waits | WorkState::Runs)
        })
    }
}

fn address(repo: &Folder) -> String {
    let path = repo.0.canonicalize().unwrap();
    let path = path.to_string_lossy().replace('\\', "/");
    let path = path.trim_start_matches("//?/").trim_start_matches('/');
    format!("file:///{path}")
}

#[test]
fn it_runs_what_the_project_says_and_gives_back_what_it_made() {
    let scene = Scene::new();
    // Not before its owner names the project.
    let _working = scene.works();
    let refused = scene.over(scene.asks("package"));
    assert_eq!(refused.state, WorkState::Failed);
    assert_eq!(refused.why, Some(NotRun::Stranger));
    scene.lets();

    let done = scene.over(scene.asks("package"));
    assert_eq!((done.state, done.why), (WorkState::Done, None));
    assert_eq!(done.worker, "builder");
    let step = &done.steps[0];
    assert_eq!(
        (step.name.as_str(), step.state),
        ("Make it", WorkState::Done)
    );
    let path = format!("/v1/workspaces/{}/artifacts", scene.shop);
    let all: Artifacts = scene.nora.get(&path).unwrap();
    assert_eq!(all.artifacts[0].by, "builder");
    assert_eq!(all.artifacts[0].files[0].path, "made.txt");
    assert!(all.artifacts[0].made.contains("\"commit\""));

    // A key is given to the step that asks for it, and is not in its lines.
    let keys = scene.over(scene.asks("keys"));
    assert_eq!(keys.state, WorkState::Done, "{keys:?}");
    assert!(keys.lines.contains("with "), "{}", keys.lines);
    assert!(!keys.lines.contains("\n\n"), "{:?}", keys.lines);
    assert!(!keys.lines.contains(KEY), "{}", keys.lines);

    let broken = scene.over(scene.asks("breaks"));
    let states: Vec<WorkState> = broken.steps.iter().map(|step| step.state).collect();
    assert_eq!(states, [WorkState::Failed, WorkState::Stopped]);
    assert_eq!(broken.state, WorkState::Failed);

    // What needs a person is not done without one.
    let asks = scene.over(scene.asks("asks"));
    assert_eq!(asks.state, WorkState::Failed);
    assert!(asks.lines.contains("nobody is there"), "{}", asks.lines);
    let live = scene.over(scene.asks("live"));
    assert_eq!(live.why, Some(NotRun::Delivers));
    let none = scene.over(scene.asks("nothing"));
    assert_eq!(none.why, Some(NotRun::Unknown));
    // Nothing of the project stays between two jobs.
    let work = scene.place.file("worker/work");
    let end = Instant::now() + Duration::from_secs(20);
    while std::fs::read_dir(&work).unwrap().count() > 0 {
        assert!(Instant::now() < end, "a folder stays");
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(scene.up);
}

#[test]
fn it_stops_when_someone_says_so_and_does_not_run_another_commit() {
    let scene = Scene::new();
    scene.lets();
    let _working = scene.works();
    let long = scene.asks("long");
    scene.until(long, |job| {
        job.steps
            .first()
            .is_some_and(|s| s.state == WorkState::Runs)
    });
    let path = format!("/v1/workspaces/{}/jobs/{long}", scene.shop);
    scene.nora.delete(&path).unwrap();
    let start = Instant::now();
    assert_eq!(scene.over(long).state, WorkState::Stopped);
    assert!(start.elapsed() < Duration::from_secs(60));

    // A commit nobody pushed is not taken for another one.
    let ask = AskJob {
        workflow: "package".into(),
        commit: "0123456789abcdef0123456789abcdef01234567".into(),
        branch: "main".into(),
    };
    let path = format!("/v1/workspaces/{}/jobs", scene.shop);
    let made: Made = scene.nora.post(&path, &ask).unwrap();
    let job = scene.over(made.id.parse().unwrap());
    assert_eq!(job.state, WorkState::Failed);
    assert_eq!(job.why, Some(NotRun::Unpushed));
}
