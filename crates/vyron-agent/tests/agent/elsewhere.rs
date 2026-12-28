//! The commands of a mission, in the container of its project.

use super::*;

#[path = "../../../vyron-core/tests/elsewhere/mod.rs"]
mod place;

use place::Elsewhere;
use vyron_agent::aside::Store;

const WHERE: &str =
    "```json\n{\"tool\":\"run\",\"command\":\"echo in the container: $ELSEWHERE; pwd\"}\n```";
const TESTS: &str = "```json\n{\"tool\":\"run_tests\",\"path\":\"deploy.sh\"}\n```";
const END: &str = "```json\n{\"tool\":\"finish\",\"summary\":\"Done.\"}\n```";

/// What a mission did that runs a command, then checks a script.
struct Done {
    root: PathBuf,
    place: Arc<Elsewhere>,
    updates: Vec<Update>,
    /// What the model was sent.
    seen: Vec<String>,
}

fn work(name: &str, in_copy: bool) -> Done {
    let base = project(name);
    let root = base.join("shop");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("deploy.sh"), "#!/bin/sh\necho Nora\n").unwrap();
    let place = Arc::new(Elsewhere::of(&root, &base));
    let (endpoint, server) = model(vec![WHERE, TESTS, END]);
    let task = Task {
        elsewhere: Some(place.clone()),
        copy: in_copy.then(|| Store {
            folder: base.join("copies"),
            away: None,
        }),
        ..task(&endpoint, &root, "Check the script.")
    };
    let (yes, answers) = mpsc::channel();
    let mut updates = Vec::new();
    run(task, &AtomicBool::new(false), &answers, |u| {
        if matches!(u, Update::Approve { .. }) {
            yes.send(Approval::Once).unwrap();
        }
        updates.push(u);
    });
    Done {
        root,
        place,
        updates,
        seen: server.join().unwrap(),
    }
}

impl Done {
    fn asked(&self) -> Vec<String> {
        self.place.asked.lock().unwrap().clone()
    }

    /// The runs of tests, as the person sees them.
    fn tests(&self) -> Vec<(&str, Option<i32>)> {
        let mut runs = Vec::new();
        for update in &self.updates {
            if let Update::Tested(run) = update {
                runs.push((run.command.as_str(), run.exit));
            }
        }
        runs
    }
}

#[test]
fn a_mission_runs_its_commands_where_the_project_does() {
    let done = work("elsewhere", false);
    // The person is asked as for any command.
    let asked = |u: &&Update| matches!(u, Update::Approve { .. });
    assert_eq!(done.updates.iter().filter(asked).count(), 2);
    let seen = &done.seen;
    assert!(seen[0].contains("development container of the project"));
    assert!(seen[0].contains("with sh at the root, on linux"));
    // The model reads the names of the files as they are here.
    assert!(seen[1].contains("in the container: yes"), "{}", seen[1]);
    let last = seen[1].rsplit("in the container: yes").next().unwrap();
    let root = done.root.canonicalize().unwrap();
    assert!(last.contains(&*root.to_string_lossy()), "{last}");
    assert!(!last.contains(&done.place.there), "{last}");
    // The programs are those of there, and the tests too.
    assert_eq!(done.tests()[0].1, Some(0));
    let asked = done.asked();
    assert!(asked.contains(&"run command -v sh".into()), "{asked:?}");
    let tests = format!("run {}", done.tests()[0].0);
    assert!(asked.contains(&tests), "{asked:?}");
}

#[test]
fn a_mission_in_a_copy_stays_on_the_computer_and_knows_it() {
    let done = work("elsewhere-copy", true);
    assert_eq!(done.asked(), Vec::<String>::new());
    assert!(done.seen[0].contains("the commands of this copy do not run in it"));
    assert!(done.seen[1].contains("in the container: "));
    assert!(!done.seen[1].contains("in the container: yes"));
    assert_eq!(done.tests()[0].1, Some(0));
}
