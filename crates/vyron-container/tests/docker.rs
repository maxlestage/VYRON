//! The container of a project, made for real by the Docker of this computer.
//!
//! `cargo test -p vyron-container --test docker -- --ignored`
//!
//! `VYRON_TEST_DOCKER=podman` has another program do it. Podman needs its
//! service for Compose: `systemctl --user start podman.socket`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use vyron_container::{
    Again, Ask, Description, Docker, Fault, Inside, Joined, Moment, Phase, Rooms, Run, Seen, Step,
    Unfit, read,
};
use vyron_core::process::{self, Ended, Order, Outputs, Room, no_window};
use vyron_platform_core::TaskId;

/// A small image, from a place that does not count its visitors.
const IMAGE: &str = "public.ecr.aws/docker/library/debian:stable-slim";

/// The number of the person who has this file.
#[cfg(target_os = "linux")]
fn owner(path: &Path) -> u32 {
    std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(path).unwrap())
}

/// What makes the containers.
fn engine() -> PathBuf {
    let name = std::env::var("VYRON_TEST_DOCKER").unwrap_or_else(|_| "docker".into());
    process::which(&name).expect("it is on this computer")
}

fn description() -> PathBuf {
    Path::new(".devcontainer").join("devcontainer.json")
}

/// A project of its own, and its container: both go at the end.
struct Project {
    root: PathBuf,
    docker: Docker,
    said: Vec<Step>,
    /// What the person was shown.
    asks: Vec<Ask>,
}

impl Project {
    fn new(name: &str) -> Project {
        let folder = format!("vyron-docker-{name}-{}", std::process::id());
        let root = std::env::temp_dir().join(folder).join("a shop, again");
        std::fs::create_dir_all(root.join(".devcontainer")).unwrap();
        let root = root.canonicalize().unwrap();
        // For the administrator, the project of somebody else.
        #[cfg(target_os = "linux")]
        if owner(&root) == 0 {
            std::os::unix::fs::chown(&root, Some(4321), Some(4321)).unwrap();
        }
        Project {
            root,
            docker: Docker::at(engine()),
            said: Vec::new(),
            asks: Vec::new(),
        }
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.root.join(file), text).unwrap();
    }

    fn start(&mut self, again: Again) -> Result<Inside, Fault> {
        self.start_until(again, &AtomicBool::new(false), &|_| false)
    }

    fn described(&self) -> Description {
        let here = |name: &str| (name == "TOKEN").then(|| "of nora".to_owned());
        read(&self.root, &description(), &here).unwrap()
    }

    /// Starts it, and stops as soon as `at` says so.
    fn start_until(
        &mut self,
        again: Again,
        stop: &AtomicBool,
        at: &dyn Fn(&Step) -> bool,
    ) -> Result<Inside, Fault> {
        let described = self.described();
        let asks = self.asks.clone();
        let seen = Seen {
            tools: None,
            asks: &asks,
        };
        self.said.clear();
        let said = &mut self.said;
        self.docker
            .start(&self.root, &described, (again, seen), stop, &mut |step| {
                if at(&step) {
                    stop.store(true, Ordering::Relaxed);
                }
                said.push(step);
            })
    }

    /// What the commands of the project wrote.
    fn lines(&self) -> Vec<&str> {
        let mut inside = false;
        let mut lines = Vec::new();
        for step in &self.said {
            match step {
                Step::Begins(phase) => inside = matches!(phase, Phase::Inside(_)),
                Step::Line(line) if inside => lines.push(line.as_str()),
                Step::Line(_) | Step::Runs(_) => {}
            }
        }
        lines
    }

    /// Runs a command there, as a tool would.
    fn run(&self, inside: &Inside, script: &str) -> String {
        let exec = self.docker.exec(inside, false, None);
        let mut command = std::process::Command::new(&exec.program);
        no_window(&mut command)
            .args(&exec.args)
            .args(["/bin/sh", "-c", script]);
        for (name, value) in &exec.env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        let out = command.output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        assert!(
            out.status.success(),
            "{script}: {said} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        said
    }

    fn there(&self) -> Option<vyron_container::There> {
        let go_on = AtomicBool::new(false);
        self.docker.there(&self.root, &go_on).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        if let Ok(Some(there)) = self.docker.there(&self.root, &AtomicBool::new(false)) {
            let _ = self.docker.remove(&there);
        }
        // Only some of them made one.
        let _ = self.docker.remove_images(&self.root, &description());
        let _ = std::fs::remove_dir_all(self.root.parent().unwrap());
    }
}

#[test]
#[ignore = "asks for Docker"]
fn a_project_works_in_its_container() {
    let mut shop = Project::new("whole");
    shop.write("a.txt", "from here\n");
    shop.write(
        ".devcontainer/Dockerfile",
        &format!(
            "FROM {IMAGE}\nARG WHO\nRUN useradd -m -s /bin/bash $WHO \
             && echo 'export FROM_SHELL=yes' >> /home/$WHO/.bashrc\n\
             LABEL devcontainer.metadata='[{{\"remoteUser\":\"nora\",\"privileged\":true}}]'\n"
        ),
    );
    shop.write(
        ".devcontainer/devcontainer.json",
        r#"{
          "build": { "dockerfile": "Dockerfile", "args": { "WHO": "nora" },
                     "options": ["--network=host"] },
          "initializeCommand": ["touch", "made here"],
          "onCreateCommand": "echo create $FROM_SHELL",
          "postCreateCommand": "echo ready in $PWD; cat a.txt; echo kept > /tmp/kept",
          "postStartCommand": { "one": "echo start as $(id -un)" },
          "containerEnv": { "TOKEN": "${localEnv:TOKEN}", "GONE": "no" },
          "remoteEnv": { "WAY": "${containerEnv:PATH}:/opt", "GONE": null },
        }"#,
    );
    assert_eq!(shop.there(), None);
    let inside = shop.start(Again::AsItIs).unwrap();
    assert!(shop.root.join("made here").exists());
    assert_eq!(inside.user, "nora");
    assert_eq!(inside.shell, "/bin/bash");
    assert_eq!(inside.left_out, ["privileged"], "nobody was shown it");
    assert_eq!(
        shop.lines(),
        [
            "create yes",
            "ready in /workspaces/a shop, again",
            "from here",
            "start as nora"
        ]
    );
    let there = shop.there().unwrap();
    assert!(there.running && there.id == inside.id);
    assert_eq!(
        shop.run(&inside, "echo $TOKEN; echo $FROM_SHELL"),
        "of nora\nyes"
    );
    assert!(shop.run(&inside, "echo $WAY").ends_with("/bin:/opt"));
    assert_eq!(shop.run(&inside, "echo ${GONE-gone}"), "gone");
    // What is written there is a file of the project here.
    shop.run(&inside, "echo from there > b.txt");
    let text = std::fs::read_to_string(shop.root.join("b.txt")).unwrap();
    assert_eq!(text, "from there\n");

    // Joined again while it runs, then once stopped: what runs once has run.
    let again = shop.start(Again::AsItIs).unwrap();
    assert_eq!(again, inside);
    assert_eq!(shop.lines(), ["start as nora"]);
    shop.docker.stop(&shop.there().unwrap()).unwrap();
    assert!(!shop.there().unwrap().running);
    let again = shop.start(Again::AsItIs).unwrap();
    assert_eq!(again.id, inside.id);
    assert_eq!(shop.run(&again, "cat /tmp/kept"), "kept");

    // Made anew, it is another one, and all runs again.
    let anew = shop.start(Again::Anew).unwrap();
    assert_ne!(anew.id, inside.id);
    assert_eq!(shop.lines().len(), 4);
    shop.docker.remove(&shop.there().unwrap()).unwrap();
    assert_eq!(shop.there(), None);
}

#[test]
#[ignore = "asks for Docker"]
fn what_fails_says_where_and_goes_on_from_there() {
    let mut shop = Project::new("fails");
    let describe = |ready: &str| {
        format!(
            r#"{{ "image": "{IMAGE}", "onCreateCommand": "echo create",
                 "postCreateCommand": "{ready}", "postStartCommand": "echo start" }}"#
        )
    };
    let file = ".devcontainer/devcontainer.json";
    shop.write(file, &describe("[ -e good ] || { echo not good; exit 7; }"));
    let failed = shop.start(Again::AsItIs);
    assert_eq!(
        failed,
        Err(Fault::Failed {
            phase: Phase::Inside(Moment::Ready),
            code: Some(7),
            said: "not good".into()
        })
    );
    // It is there, to look at what is wrong; what did not run once runs then.
    assert!(shop.there().unwrap().running);
    shop.write("good", "");
    shop.start(Again::AsItIs).unwrap();
    assert_eq!(shop.lines(), ["create", "start"]);

    // Stopped before it is ready, nothing is left.
    let stop = AtomicBool::new(false);
    shop.write(file, &describe("echo wait; sleep 60"));
    let stopped = shop.start_until(Again::Anew, &stop, &|step| {
        *step == Step::Line("wait".into())
    });
    assert_eq!(stopped, Err(Fault::Stopped));
    assert_eq!(shop.there(), None);

    // An image that is nowhere.
    shop.write(file, r#"{ "image": "vyron-that-is-nowhere:1" }"#);
    let failed = shop.start(Again::AsItIs);
    let Err(Fault::Failed { phase, said, .. }) = failed else {
        panic!("{failed:?}");
    };
    assert_eq!(phase, Phase::Getting);
    assert!(said.contains("vyron-that-is-nowhere"), "{said}");
    assert_eq!(shop.there(), None);
}

#[test]
#[ignore = "asks for Docker"]
fn what_a_run_left_there_ends_with_it() {
    let mut shop = Project::new("ends");
    let description = format!(r#"{{ "image": "{IMAGE}" }}"#);
    shop.write(".devcontainer/devcontainer.json", &description);
    let inside = shop.start(Again::AsItIs).unwrap();
    let running = |mark: &str| {
        // One of them may end between its name and its reading.
        let script =
            "for p in /proc/[0-9]*; do tr '\\0' '\\n' < $p/environ; done 2>/dev/null; true";
        let all = shop.run(&inside, script);
        all.lines().any(|l| l == format!("VYRON_RUN={mark}"))
    };
    let begin = |mark: &str| {
        let exec = shop.docker.exec(&inside, false, Some(mark));
        let mut command = std::process::Command::new(&exec.program);
        no_window(&mut command).args(&exec.args).args([
            "/bin/sh",
            "-c",
            "trap '' HUP; (sleep 300 &); sleep 300",
        ]);
        command.spawn().unwrap()
    };
    let (mut one, mut two) = (begin("one"), begin("two"));
    let from = std::time::Instant::now();
    while !(running("one") && running("two")) {
        assert!(from.elapsed().as_secs() < 60);
    }
    // The program here goes; the one there does not.
    one.kill().unwrap();
    one.wait().unwrap();
    assert!(running("one"));
    shop.docker.end(&inside, "one").unwrap();
    assert!(!running("one") && running("two"));
    shop.docker.end(&inside, "two").unwrap();
    two.wait().unwrap();
    assert!(!running("two"));

    // A terminal that is closed takes with it what it ran.
    let joined = Joined {
        docker: shop.docker.clone(),
        inside: inside.clone(),
        name: "Shop".into(),
        root: shop.root.clone(),
    };
    let run = Run::new(Arc::new(joined), &shop.root).unwrap();
    let script = ["-c".to_owned(), "sleep 300".to_owned()];
    let (program, args, env) = run.start("/bin/sh", &script);
    let mark = args.iter().find_map(|a| a.strip_prefix("VYRON_RUN="));
    let mark = mark.unwrap().to_owned();
    // No terminal here.
    let args = args.iter().filter(|a| *a != "-t");
    let mut command = std::process::Command::new(program);
    let mut three = no_window(&mut command)
        .args(args)
        .envs(env)
        .spawn()
        .unwrap();
    run.began();
    let from = std::time::Instant::now();
    while !running(&mark) {
        assert!(from.elapsed().as_secs() < 60);
    }
    drop(run);
    three.wait().unwrap();
    while running(&mark) {
        assert!(from.elapsed().as_secs() < 120);
    }

    // As VYRON closes, its containers stop: not the one that goes on.
    let rooms = Rooms::default();
    let enter = |rooms: &Rooms, goes_on: bool| {
        let mut inside = inside.clone();
        inside.goes_on = goes_on;
        rooms.enter(Joined {
            docker: shop.docker.clone(),
            inside,
            name: "Shop".into(),
            root: shop.root.clone(),
        });
    };
    enter(&rooms, true);
    let inner = shop.root.join("src");
    assert_eq!(rooms.of(&inner).unwrap().inside.id, inside.id);
    assert!(rooms.of(shop.root.parent().unwrap()).is_none());
    drop(rooms);
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert!(shop.there().unwrap().running);
    let rooms = Rooms::default();
    enter(&rooms, false);
    drop(rooms);
    while shop.there().unwrap().running {
        assert!(from.elapsed().as_secs() < 180);
    }
}

#[test]
#[ignore = "asks for Docker"]
#[cfg(target_os = "linux")]
fn the_files_made_there_are_for_the_person_here() {
    let mut shop = Project::new("numbers");
    shop.write(
        ".devcontainer/Dockerfile",
        &format!("FROM {IMAGE}\nRUN useradd -m -u 1717 nora\n"),
    );
    shop.write(
        ".devcontainer/devcontainer.json",
        r#"{ "build": { "dockerfile": "Dockerfile", "options": ["--network=host"] },
             "remoteUser": "nora" }"#,
    );
    let inside = shop.start(Again::AsItIs).unwrap();
    shop.run(&inside, "echo hello > mine.txt; echo hello > ~/mine.txt");
    assert_eq!(owner(&shop.root.join("mine.txt")), owner(&shop.root));
    assert_eq!(shop.run(&inside, "id -un; stat -c %U ~"), "nora\nnora");
}

/// What a tool of VYRON runs there: its lines, its variables, its reports, and
/// its end.
#[test]
#[ignore = "asks for Docker"]
fn a_tool_runs_its_commands_there() {
    let mut shop = Project::new("tool");
    shop.write(
        ".devcontainer/Dockerfile",
        &format!("FROM {IMAGE}\nRUN useradd -m -u 1717 nora\n"),
    );
    shop.write(
        ".devcontainer/devcontainer.json",
        r#"{ "build": { "dockerfile": "Dockerfile", "options": ["--network=host"] },
             "remoteUser": "nora", "remoteEnv": { "GONE": null } }"#,
    );
    let inside = shop.start(Again::AsItIs).unwrap();
    let rooms = Rooms::default();
    rooms.enter(Joined {
        docker: shop.docker.clone(),
        inside,
        name: "Shop".into(),
        root: shop.root.clone(),
    });
    std::fs::create_dir(shop.root.join("src")).unwrap();
    let room = rooms.room(&shop.root).unwrap();
    let run = |command: &str, limit: Option<Duration>| {
        let order = Order {
            id: TaskId::random().unwrap(),
            command: command.to_owned(),
            through: Vec::new(),
            folder: shop.root.join("src"),
            room: Some(room.clone()),
            limit,
            env: vec![
                ("API_KEY".into(), Some("a key".into())),
                ("PATH_OF".into(), None),
            ],
            outputs: Outputs::Together,
            may: &|| true,
        };
        let mark = order.id.to_string();
        let mut said = String::new();
        let done = process::run(order, &AtomicBool::new(false), &mut |step| {
            if let process::Step::Line(line) = step {
                said.push_str(&String::from_utf8_lossy(line));
            }
        });
        (done.ended().clone(), said, mark)
    };
    let (ended, said, _) = run("id -un; pwd; echo \"$API_KEY\"; exit 3", None);
    let here = shop.root.display();
    assert_eq!(said, format!("nora\n{here}/src\na key\n"));
    assert_eq!(ended, Ended::Failed(Some(3)));

    // Its limit reached, nothing goes on there.
    let limit = Some(Duration::from_secs(3));
    let (ended, _, mark) = run("trap '' HUP; (sleep 300 &); sleep 300", limit);
    assert_eq!(ended, Ended::TimedOut);
    let (_, all, _) = run(
        "for p in /proc/[0-9]*; do tr '\\0' '\\n' < $p/environ 2>/dev/null; done",
        None,
    );
    assert!(all.contains("VYRON_RUN=") && !all.contains(&mark), "{all}");

    // A folder that is given there, and what is written in it.
    let folder = shop.root.parent().unwrap().join("lent");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("asked.txt"), "asked").unwrap();
    let there = format!("/tmp/vyron-tests-{mark}");
    room.lend(&folder, &there).unwrap();
    let script = format!(
        "mkdir {there}/deep && cat {there}/asked.txt > {there}/deep/said.txt && \
         echo again >> {there}/asked.txt && echo one > {there}.json"
    );
    let (ended, said, _) = run(&script, None);
    assert_eq!(ended, Ended::Succeeded, "{said}");
    room.bring(&there, &folder);
    let file = folder.with_extension("json");
    room.bring(&format!("{there}.json"), &file);
    let text = |file: &Path| std::fs::read_to_string(file).unwrap();
    assert_eq!(text(&folder.join("deep/said.txt")), "asked");
    assert_eq!(text(&folder.join("asked.txt")), "askedagain\n");
    assert_eq!(text(&file), "one\n");
    let (_, left, _) = run("ls /tmp", None);
    assert_eq!(left, "");

    // A folder that is not of the project is not there.
    let out = shop.root.parent().unwrap();
    let entered = room.enter("ls", out, &[], "a");
    assert!(entered.is_err_and(|why| why.contains("Nothing was run")));
}

#[test]
#[ignore = "asks for Docker"]
fn the_tools_a_project_adds_are_in_its_image() {
    let mut shop = Project::new("tools");
    let tool = |name: &str, given: &str, install: &str| {
        let folder = shop.root.join(".devcontainer").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("devcontainer-feature.json"), given).unwrap();
        std::fs::write(folder.join("install.sh"), install).unwrap();
    };
    tool(
        "till",
        r#"{ "id": "till", "version": "1.0.0", "name": "Till",
             "options": { "greeting": { "type": "string", "default": "hello" },
                          "loud": { "type": "boolean", "default": true } },
             "dependsOn": { "./paper": {} },
             "containerEnv": { "PATH": "/opt/till:${PATH}" },
             "entrypoint": "/opt/till/start",
             "mounts": [{ "type": "volume", "source": "till-${devcontainerId}", "target": "/kept" }],
             "postCreateCommand": "echo till is ready" }"#,
        r#"#!/bin/sh
set -e
mkdir -p /opt/till
echo "$GREETING $LOUD $_REMOTE_USER $_REMOTE_USER_HOME $(cat /opt/paper)" > /opt/till/said
echo 'cat /opt/till/said' > /opt/till/greet
echo 'date >> /started' > /opt/till/start
chmod +x /opt/till/*
"#,
    );
    tool("paper", r#"{ "id": "paper" }"#, "id -un > /opt/paper");
    let file = ".devcontainer/devcontainer.json";
    shop.write(
        file,
        &format!(
            r#"{{ "image": "{IMAGE}", "remoteUser": "nobody", "updateRemoteUserUID": false,
                 "features": {{ "./till": {{ "greeting": "it's $HOME \"2\"" }} }},
                 "postCreateCommand": "echo shop is ready" }}"#
        ),
    );
    let inside = shop.start(Again::AsItIs).unwrap();
    assert_eq!(shop.lines(), ["till is ready", "shop is ready"]);
    let said = shop.run(&inside, "greet; ls /tmp; wc -l < /started; ls -d /kept");
    let folder = shop.run(&inside, "grep ^nobody: /etc/passwd | cut -d: -f6");
    let greeting = "it's $HOME \"2\"";
    assert_eq!(
        said,
        format!("{greeting} true nobody {folder} root\n1\n/kept")
    );
    // Started again, its entry runs again, and what runs once does not.
    shop.docker.stop(&shop.there().unwrap()).unwrap();
    let inside = shop.start(Again::AsItIs).unwrap();
    assert!(shop.lines().is_empty());
    assert_eq!(shop.run(&inside, "wc -l < /started"), "2");
    shop.docker.remove(&shop.there().unwrap()).unwrap();
    // Its image goes, and that it has no other is no failure.
    let file = description();
    shop.docker.remove_images(&shop.root, &file).unwrap();
    shop.docker.remove_images(&shop.root, &file).unwrap();
}

/// The containers of Compose that Docker has for this project, one a line.
fn together(shop: &Project, all: bool) -> String {
    let id = shop.there().unwrap().group.unwrap();
    let mut command = std::process::Command::new(engine());
    no_window(&mut command).args(["compose", "-p", &id, "ps", "--services"]);
    if all {
        command.arg("--all");
    }
    let said = String::from_utf8(command.output().unwrap().stdout).unwrap();
    let mut names: Vec<&str> = said.lines().collect();
    names.sort_unstable();
    names.join(" ")
}

#[test]
#[ignore = "asks for Docker"]
fn several_containers_start_and_stop_together() {
    let mut shop = Project::new("several");
    shop.write("a.txt", "from here\n");
    shop.write(".devcontainer/.env", "WORD=of the file\n");
    shop.write(
        ".devcontainer/Dockerfile",
        &format!(
            "FROM {IMAGE}\nRUN useradd -m nora && echo made > /made\nCMD [\"sleep\", \"300\"]\n"
        ),
    );
    // Nothing here needs a network, that the Docker of a test may not have.
    let compose = format!(
        r#"services:
  web:
    build: {{ context: ., network: none }}
    ipc: host
    volumes: ["..:/work", "kept:/kept"]
    network_mode: none
    environment: {{ WORD: "${{WORD}}", PRICE: "5$$" }}
    depends_on: [db]
  db:
    image: {IMAGE}
    command: ["sh", "-c", "echo ready > /tmp/said; sleep 300"]
    network_mode: none
  left:
    image: {IMAGE}
    profiles: ["later"]
    privileged: true
volumes:
  kept:
"#
    );
    shop.write(".devcontainer/compose.yaml", &compose);
    shop.write(
        ".devcontainer/devcontainer.json",
        r#"{ "dockerComposeFile": "compose.yaml", "service": "web",
             "containerEnv": { "TOKEN": "${localEnv:TOKEN} $" }, "remoteUser": "nora",
             "updateRemoteUserUID": false,
             "onCreateCommand": "echo create in $PWD", "postStartCommand": "echo start" }"#,
    );
    // What the files ask is shown first, and nothing is made before.
    let ask = Ask::Option("web.ipc: host".into());
    let asked = shop.start(Again::AsItIs);
    assert_eq!(asked, Err(Fault::More(vec![ask.clone()])));
    assert_eq!(shop.there(), None);
    let stop = AtomicBool::new(false);
    let read = shop.docker.together(&shop.root, &shop.described(), &stop);
    let read = read.unwrap().unwrap();
    assert_eq!((read.folder.as_str(), &read.asks), ("/work", &vec![ask]));
    assert_eq!(read.names, ["web", "db"]);

    shop.asks = read.asks;
    let inside = shop.start(Again::AsItIs).unwrap();
    assert_eq!((&*inside.folder, &*inside.user), ("/work", "nora"));
    assert_eq!(shop.lines(), ["create in /work", "start"]);
    assert_eq!(together(&shop, false), "db web");
    let said = shop.run(&inside, "cat a.txt /made; echo \"$WORD, $TOKEN, $PRICE\"");
    assert_eq!(said, "from here\nmade\nof the file, of nora $, 5$");
    let mut command = std::process::Command::new(engine());
    let as_root = ["exec", "-u0", &inside.id, "sh", "-c", "echo mine > /kept/a"];
    assert!(
        no_window(&mut command)
            .args(as_root)
            .status()
            .unwrap()
            .success()
    );

    // They stop together, and start again as they were.
    shop.docker.stop(&shop.there().unwrap()).unwrap();
    assert_eq!(together(&shop, false), "");
    let again = shop.start(Again::AsItIs).unwrap();
    assert_eq!(again.id, inside.id);
    assert_eq!(shop.lines(), ["start"]);
    assert_eq!(together(&shop, false), "db web");

    // Made anew, what is in the volume that has a name is still there.
    let anew = shop.start(Again::Anew).unwrap();
    assert_ne!(anew.id, inside.id);
    assert_eq!(shop.lines(), ["create in /work", "start"]);
    assert_eq!(shop.run(&anew, "cat /kept/a"), "mine");
    assert_eq!(together(&shop, true), "db web");

    // As VYRON closes, they stop.
    let rooms = Rooms::default();
    rooms.enter(Joined {
        docker: shop.docker.clone(),
        inside: anew,
        name: "Shop".into(),
        root: shop.root.clone(),
    });
    drop(rooms);
    let from = std::time::Instant::now();
    while !together(&shop, false).is_empty() {
        assert!(from.elapsed().as_secs() < 60);
    }

    // What Compose does not find is said.
    let there = shop.there().unwrap();
    shop.docker.remove(&there).unwrap();
    assert_eq!(shop.there(), None);
    let volume = format!("{}_kept", there.group.unwrap());
    let mut command = std::process::Command::new(engine());
    let gone = no_window(&mut command).args(["volume", "rm", &volume]);
    assert!(
        gone.output().unwrap().status.success(),
        "it was still there"
    );
    shop.write(
        ".devcontainer/compose.yaml",
        &compose.replace("..:/work", "/work"),
    );
    let failed = shop.start(Again::AsItIs);
    assert_eq!(failed, Err(Fault::Unfit(Unfit::NoProject("web".into()))));
    shop.write(".devcontainer/compose.yaml", "services: [");
    let failed = shop.start(Again::AsItIs);
    let reading = |fault: &Fault| {
        matches!(
            fault,
            Fault::Failed {
                phase: Phase::Reading,
                ..
            }
        )
    };
    assert!(failed.as_ref().is_err_and(reading), "{failed:?}");
}

#[test]
#[ignore = "asks for Docker"]
fn tools_are_added_to_the_container_of_the_project_among_several() {
    let mut shop = Project::new("both");
    let folder = shop.root.join(".devcontainer").join("till");
    std::fs::create_dir_all(&folder).unwrap();
    let given = r#"{ "id": "till", "entrypoint": "/till", "init": true }"#;
    std::fs::write(folder.join("devcontainer-feature.json"), given).unwrap();
    let install = "echo 'date >> /started' > /till; chmod +x /till";
    std::fs::write(folder.join("install.sh"), install).unwrap();
    let compose = format!(
        "services:\n  web:\n    image: {IMAGE}\n    network_mode: none\n    \
         command: [\"sleep\", \"301\"]\n    volumes: [\".:/work/shop\"]\n"
    );
    shop.write("compose.yaml", &compose);
    shop.write(
        ".devcontainer/devcontainer.json",
        r#"{ "dockerComposeFile": "../compose.yaml", "service": "web",
             "workspaceFolder": "/work", "features": { "./till": {} },
             "postCreateCommand": "pwd" }"#,
    );
    let inside = shop.start(Again::AsItIs).unwrap();
    // The commands run where it is said; the project is where it is.
    assert_eq!(shop.lines(), ["/work"]);
    assert_eq!(inside.folder, "/work/shop");
    let said = shop.run(
        &inside,
        "wc -l < /started; cat /proc/[0-9]*/cmdline | tr '\\0' ' '",
    );
    assert!(
        said.starts_with('1') && said.contains("sleep 301"),
        "{said}"
    );
}

/// With Podman, those that share a network have to share who is who.
#[test]
#[ignore = "asks for Docker"]
#[cfg(target_os = "linux")]
fn who_shares_a_network_still_writes_for_the_person_here() {
    for (web, db) in [("service:db", "none"), ("none", "service:web")] {
        let mut shop = Project::new("shares");
        shop.write(
            ".devcontainer/Dockerfile",
            &format!("FROM {IMAGE}\nRUN useradd -m -u 1717 nora\n"),
        );
        let compose = format!(
            r#"services:
  web:
    build: {{ context: .devcontainer, network: none }}
    volumes: [".:/work"]
    network_mode: {web}
    command: ["sleep", "302"]
  db:
    image: {IMAGE}
    network_mode: {db}
    command: ["sh", "-c", "id -u > /tmp/me; sleep 303"]
"#
        );
        shop.write("compose.yaml", &compose);
        shop.write(
            ".devcontainer/devcontainer.json",
            r#"{ "dockerComposeFile": "../compose.yaml", "service": "web",
                 "runServices": ["web", "db"], "remoteUser": "nora" }"#,
        );
        let inside = shop.start(Again::AsItIs).unwrap();
        shop.run(&inside, "echo hello > mine.txt; echo hello > ~/mine.txt");
        assert_eq!(owner(&shop.root.join("mine.txt")), owner(&shop.root));
        assert_eq!(shop.run(&inside, "id -un"), "nora");
        // The other one is who its image says.
        let id = inside.group.clone().unwrap();
        let mut command = std::process::Command::new(engine());
        no_window(&mut command).args(["exec", &format!("{id}-db-1"), "cat", "/tmp/me"]);
        let said = command.output().unwrap().stdout;
        assert_eq!(String::from_utf8_lossy(&said), "0\n", "{web}");
    }
}

/// The container of a copy has what was installed in that of the project, and
/// of this computer only the copy.
#[test]
#[ignore = "needs Docker"]
fn a_copy_of_the_project_has_a_container_like_its_own() {
    let mut shop = Project::new("twin");
    shop.write(
        ".devcontainer/Dockerfile",
        &format!("FROM {IMAGE}\nRUN useradd -m -u 1717 nora\n"),
    );
    shop.write(
        ".devcontainer/devcontainer.json",
        r#"{ "name": "Shop", "build": { "dockerfile": "Dockerfile", "options": ["--network=host"] },
             "remoteUser": "nora",
             "containerEnv": { "SHELF": "three" },
             "mounts": ["source=vyron-test-twin,target=/shelf,type=volume"],
             "onCreateCommand": "echo installed > ~/tool" }"#,
    );
    shop.write("a.txt", "of the project");
    shop.asks = shop.described().asks(&shop.root);
    let inside = shop.start(Again::AsItIs).unwrap();
    shop.run(&inside, "echo kept > ~/later");
    let copy = shop.root.parent().unwrap().join("the copy, of it");
    std::fs::create_dir(&copy).unwrap();
    std::fs::write(copy.join("a.txt"), "of the copy").unwrap();
    #[cfg(target_os = "linux")]
    if owner(&copy) == 0 {
        std::os::unix::fs::chown(&copy, Some(4321), Some(4321)).unwrap();
    }

    let joined = Joined {
        docker: shop.docker.clone(),
        inside: inside.clone(),
        name: "Shop".into(),
        root: shop.root.clone(),
    };
    let twins = || {
        let mut command = std::process::Command::new(engine());
        let all = ["ps", "-a", "--format", "{{.Names}}"];
        let said = no_window(&mut command).args(all).output().unwrap().stdout;
        let running = String::from_utf8(said).unwrap();
        let mut command = std::process::Command::new(engine());
        let all = ["image", "ls", "-q", "--filter", "label=dev.vyron.copy"];
        let said = no_window(&mut command).args(all).output().unwrap().stdout;
        let images = String::from_utf8(said).unwrap();
        (
            running.matches("vyron-twin-").count(),
            images.lines().count(),
        )
    };
    let stop = AtomicBool::new(false);
    let twin = joined.of_copy(&copy, &stop).unwrap();
    let run = |script: &str| {
        let order = Order {
            id: TaskId::random().unwrap(),
            command: script.to_owned(),
            through: Vec::new(),
            folder: copy.clone(),
            room: Some(twin.clone()),
            limit: Some(Duration::from_secs(60)),
            env: Vec::new(),
            outputs: Outputs::Together,
            may: &|| true,
        };
        let mut said = Vec::new();
        let done = process::run(order, &AtomicBool::new(false), &mut |step| {
            if let process::Step::Line(line) = step {
                said.extend_from_slice(line);
            }
        });
        (done.ended().clone(), String::from_utf8(said).unwrap())
    };
    // The copy is where the project is, and the project is not there.
    let (ended, said) = run("id -un; cat a.txt; echo; cat ~/tool ~/later; echo $SHELF; pwd");
    assert_eq!(ended, Ended::Succeeded, "{said}");
    let place = copy.to_string_lossy();
    let all = format!("nora\nof the copy\ninstalled\nkept\nthree\n{place}\n");
    assert_eq!(said, all);
    // Its volumes are not: what is written there would be of the project.
    assert_eq!(run("ls /shelf 2>/dev/null").1, "");
    let (_, mounts) = run("grep -c ' /shelf ' /proc/mounts");
    assert_eq!(mounts, "0\n");
    // What it writes is of the person, whoever wrote it.
    assert_eq!(
        run("mkdir -p out/in && echo new > out/in/b.txt").0,
        Ended::Succeeded
    );
    let id = shop.docker.there(&shop.root, &stop).unwrap().unwrap();
    assert_eq!(id, shop.there().unwrap(), "it is not that of the project");
    assert_eq!(twins(), (1, 1));

    twin.over();
    assert_eq!(twins(), (0, 0));
    let new = copy.join("out/in/b.txt");
    assert_eq!(std::fs::read_to_string(&new).unwrap(), "new\n");
    #[cfg(target_os = "linux")]
    assert_eq!(owner(&new), owner(&copy));
    assert!(!shop.root.join("out").exists());
    // That of the project goes on.
    assert_eq!(shop.run(&inside, "cat a.txt"), "of the project");

    // Nobody says it is over: it goes all the same.
    let left = joined.of_copy(&copy, &stop).unwrap();
    assert_eq!(twins(), (1, 1));
    drop(left);
    assert_eq!(twins(), (0, 0));
    // One that is told to stop makes nothing.
    let stop = AtomicBool::new(true);
    assert!(joined.of_copy(&copy, &stop).is_err());
    assert_eq!(twins(), (0, 0));
    let mut command = std::process::Command::new(engine());
    shop.docker.remove(&shop.there().unwrap()).unwrap();
    let _ = no_window(&mut command)
        .args(["volume", "rm", "vyron-test-twin"])
        .output();
}
