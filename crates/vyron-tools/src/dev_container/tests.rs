use super::*;
use crate::stage::{Folder, Stage};
use vyron_container::Rooms;
use vyron_panel::fake::Fake;

const DESCRIBED: &str = r#"{
    "name": "Shop",
    "image": "shop:1",
    "workspaceFolder": "/workspaces/shop",
    "initializeCommand": "echo from here",
    "postCreateCommand": "echo inside=$IN_THE_CONTAINER",
    "runArgs": ["--cap-add=SYS_PTRACE"],
    "remoteEnv": { "TOKEN": "${localEnv:VYRON_TEST_NO_TOKEN}" },
    "forwardPorts": [3000],
    "secrets": { "SHOP_KEY": {} }
}"#;

const FILE: &str = ".devcontainer/devcontainer.json";

/// The window on this project, with this `docker`.
fn open(folder: &Folder, docker: PathBuf) -> Stage<DevContainerState> {
    let host = Fake {
        rooms: Some(Rooms::of_docker(Docker::at(docker))),
        ..Fake::on(&folder.0)
    };
    let mut stage = Stage::<DevContainerState>::open(host);
    stage.tall(1200.0);
    stage.wait(|p| !p.view.is_busy());
    stage
}

#[test]
fn what_it_asks_is_shown_before_anything_runs() {
    let folder = Folder::with(&[(FILE, DESCRIBED)]);
    // Docker is not on this computer.
    let mut stage = open(&folder, folder.0.join("no-docker"));
    stage.assert_shows(&[
        "Shop",
        "From the image shop:1 · the project is in /workspaces/shop there",
        "Docker (or Podman) does not answer. Start it, then try again.",
        "Run on your computer, outside the container: echo from here",
        "Option given to Docker or Podman: --cap-add=SYS_PTRACE",
        "Read your variable VYRON_TEST_NO_TOKEN",
        "Open this port: 3000",
        "echo inside=$IN_THE_CONTAINER",
        "secrets (SHOP_KEY)",
    ]);
    stage.assert_hides(&["  Start", "Open a terminal in it"]);
    stage.click("See the description");
    let opened = &stage.host().opened;
    assert_eq!(opened, &[folder.0.join(FILE)]);
}

#[test]
fn a_project_without_one_says_so_and_a_wrong_one_why() {
    let folder = Folder::with(&[("till.py", "")]);
    let stage = open(&folder, folder.0.join("no-docker"));
    stage.assert_shows(&["This project describes no container."]);

    let folder = Folder::with(&[(FILE, "{\n  \"image\" 1\n}")]);
    let stage = open(&folder, folder.0.join("no-docker"));
    stage.assert_shows(&["The description is not valid JSON: see line 2."]);

    let folder = Folder::with(&[(FILE, r#"{ "dockerComposeFile": "a.yml" }"#)]);
    let stage = open(&folder, folder.0.join("no-docker"));
    stage.assert_shows(&["In the description, “service” does not have the expected shape."]);
}

#[test]
fn a_project_that_is_not_whole_here_has_none() {
    let folder = Folder::with(&[(FILE, DESCRIBED)]);
    let mut stage = Stage::<DevContainerState>::open(Fake::on(&folder.0));
    stage.draw();
    stage.assert_shows(&["This project is not whole on this computer"]);
    assert!(!stage.view().describes(&folder.0));
}

#[cfg(unix)]
mod run {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A project, and the `docker` made up for it.
    struct Bench {
        project: Folder,
        docker: Folder,
    }

    impl Bench {
        fn new(files: &[(&str, &str)]) -> Bench {
            let script = include_str!("../../../vyron-container/tests/fake-docker.sh");
            let project = Folder::with(files);
            let root = project.0.display().to_string();
            let docker = Folder::with(&[("docker", script), ("root", &root)]);
            let runs = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(docker.0.join("docker"), runs).unwrap();
            Bench { project, docker }
        }

        fn open(&self) -> Stage<DevContainerState> {
            open(&self.project, self.docker.0.join("docker"))
        }

        fn asked(&self) -> String {
            std::fs::read_to_string(self.docker.0.join("asked")).unwrap()
        }

        /// What Compose says of the files.
        fn answers(&self, model: &str) {
            std::fs::write(self.docker.0.join("model"), model).unwrap();
        }

        fn fails(&self, command: &str, said: &str) {
            let file = self.docker.0.join(format!("no-{command}"));
            std::fs::write(file, said).unwrap();
        }
    }

    fn room(stage: &mut Stage<DevContainerState>, root: &Path) -> Option<std::sync::Arc<Joined>> {
        stage.host().rooms.clone().unwrap().of(root)
    }

    #[test]
    fn it_starts_stops_and_goes() {
        let bench = Bench::new(&[(FILE, DESCRIBED)]);
        let root = &bench.project.0;
        let mut stage = bench.open();
        assert!(stage.view().describes(root));
        stage.assert_shows(&["Not made yet"]);
        // Nothing of the project ran, nor anything that changes Docker.
        assert!(!bench.asked().contains("run "));
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        let said = std::mem::take(&mut stage.host().said);
        assert_eq!(said, [(Level::Info, "Container ready: Shop".to_owned())]);
        let used_by = stage.host().strings().cn_used_by;
        stage.assert_shows(&["Running", used_by]);
        let joined = room(&mut stage, root).unwrap();
        assert_eq!(joined.inside.user, "nora");
        assert_eq!(joined.name, "Shop");
        stage.click("Open a terminal in it");
        assert_eq!(stage.host().windows, [Window::Terminal]);
        assert!(stage.closed());

        let mut stage = bench.open();
        stage.assert_shows(&["Running, not joined yet", "  Join"]);
        stage.click("  Join");
        stage.wait(|p| !p.view.is_busy());
        assert!(room(&mut stage, root).is_some());
        // What runs once does not run again.
        assert_eq!(bench.asked().matches("echo inside=").count(), 1);
        stage.click("Stop");
        assert!(room(&mut stage, root).is_none());
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&["Stopped", "  Start"]);

        // What is lost is asked twice.
        stage.click("Delete");
        assert!(!bench.asked().contains("rm "));
        stage.assert_shows(&["Deletes the container and what was installed in it."]);
        stage.click("Delete : Really?");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&["Not made yet"]);
    }

    #[test]
    fn a_failure_says_at_which_moment_and_what_was_written() {
        let bench = Bench::new(&[(FILE, DESCRIBED)]);
        bench.fails("pull", "manifest for shop:1 is unknown\n");
        let mut stage = bench.open();
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&[
            "Failed: The image is being downloaded (code 1)",
            "manifest for shop:1 is unknown",
            "Not made yet",
        ]);
        assert!(room(&mut stage, &bench.project.0).is_none());
    }

    /// A project that adds a tool of its own.
    const WITH_TOOL: &str = r#"{
        "name": "Shop", "image": "shop:1", "workspaceFolder": "/workspaces/shop",
        "initializeCommand": "echo from here",
        "features": { "./till": { "size": "2" } }
    }"#;

    const TOOL: &str = ".devcontainer/till/devcontainer-feature.json";
    const INSTALL: (&str, &str) = (".devcontainer/till/install.sh", "true");

    #[test]
    fn a_tool_that_asks_for_more_waits_for_a_second_yes() {
        let tool = r#"{ "id": "till", "privileged": true, "capAdd": ["SYS_PTRACE"] }"#;
        let bench = Bench::new(&[(FILE, WITH_TOOL), (TOOL, tool), INSTALL]);
        let mut stage = bench.open();
        stage.assert_shows(&["The tools added to the image", "./till (size 2)"]);
        stage.assert_hides(&["Have all rights"]);
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        let ask = stage.host().strings().cn_tools_ask;
        stage.assert_shows(&[
            ask,
            stage_text(|t| t.cn_all_rights),
            "SYS_PTRACE",
            "Not made yet",
        ]);
        // Nothing was made, nor run on this computer.
        assert!(!bench.asked().contains("pull"));
        assert!(!bench.asked().contains("build"));
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&["Running", stage_text(|t| t.cn_all_rights)]);
        stage.assert_hides(&[ask]);
        let asked = bench.asked();
        let made = asked.lines().find(|l| l.starts_with("build ")).unwrap();
        assert!(made.contains("--build-arg VYRON_BASE=shop:1"), "{made}");
        let run = asked.lines().find(|l| l.starts_with("run ")).unwrap();
        assert!(run.contains("--privileged --cap-add=SYS_PTRACE"), "{run}");
        assert!(run.contains("-tools "), "{run}");
    }

    #[test]
    fn a_tool_that_asks_nothing_is_added_at_once_and_a_wrong_one_is_named() {
        let bench = Bench::new(&[(FILE, WITH_TOOL), (TOOL, r#"{ "id": "till" }"#), INSTALL]);
        let mut stage = bench.open();
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&["Running"]);

        let bench = Bench::new(&[(FILE, WITH_TOOL), (TOOL, "till"), INSTALL]);
        let mut stage = bench.open();
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&[
            "“./till” cannot be added: it is not a valid tool (devcontainer-feature.json).",
            "Not made yet",
        ]);
    }

    fn stage_text(of: fn(&Strings) -> &'static str) -> &'static str {
        of(Fake::default().strings())
    }

    /// A project of two containers, and what Compose says of them.
    const SEVERAL: &str = r#"{
        "name": "Shop", "dockerComposeFile": "../compose.yaml", "service": "web",
        "initializeCommand": "echo from here", "forwardPorts": ["db:5432"]
    }"#;

    const MODEL: &str = r#"{ "services": {
        "web": { "image": "shop:1", "environment": { "A": "1" },
                 "volumes": [{ "type": "bind", "source": "ROOT", "target": "/workspaces/shop" }] },
        "db": { "image": "db:1", "cap_add": ["SYS_ADMIN"] },
        "mail": { "profiles": ["later"], "privileged": true }
    } }"#;

    fn several(model: &str) -> Bench {
        let bench = Bench::new(&[(FILE, SEVERAL), ("compose.yaml", "services:")]);
        bench.answers(model);
        bench
    }

    #[test]
    fn several_containers_show_what_they_ask_and_start_together() {
        let bench = several(MODEL);
        let mut stage = bench.open();
        stage.assert_shows(&[
            "With Compose (compose.yaml), in the container “web” · \
             the project is in /workspaces/shop there",
            "Other containers start with it: db",
            "Run on your computer, outside the container: echo from here",
            "SYS_ADMIN",
            "Open this port: 5432",
            "Not made yet",
        ]);
        stage.assert_hides(&["Have all rights"]);
        for word in [" up ", " build ", "pull"] {
            assert!(!bench.asked().contains(word), "{word}");
        }
        // All was shown: one press is enough.
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&["Running"]);
        let root = &bench.project.0;
        let joined = room(&mut stage, root).unwrap();
        assert_eq!(joined.inside.folder, "/workspaces/shop");
        let made = std::fs::read_to_string(bench.docker.0.join("made")).unwrap();
        assert!(made.contains("127.0.0.1:5432:5432"), "{made}");
        let asked = bench.asked();
        let up = asked.lines().find(|l| l.contains(" up ")).unwrap();
        assert!(up.ends_with(" web db"), "{up}");

        stage.click("Stop");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&["Stopped"]);
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&["Running"]);
        assert_eq!(bench.asked().matches(" up ").count(), 1);
        stage.click("Delete");
        stage.click("Delete : Really?");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&["Not made yet"]);
        assert!(bench.asked().contains(" down "));
    }

    #[test]
    fn what_the_compose_files_ask_since_waits_for_a_second_yes() {
        let bench = several(MODEL);
        let mut stage = bench.open();
        bench.answers(&MODEL.replace("SYS_ADMIN", "SYS_RAWIO"));
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        let ask = stage_text(|t| t.cn_compose_asks);
        stage.assert_shows(&[ask, "SYS_RAWIO", "Not made yet"]);
        assert!(!bench.asked().contains(" up "));
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&["Running"]);
        stage.assert_hides(&[ask]);
    }

    #[test]
    fn compose_files_that_cannot_be_read_say_why() {
        // Nothing of a folder that is not trusted is read by Docker.
        let bench = several(MODEL);
        let mut stage = bench.open();
        std::fs::remove_file(bench.docker.0.join("asked")).unwrap();
        stage.host().held = vec![bench.project.0.clone()];
        stage.click(vyron_panel::icons::REFRESH);
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&[stage_text(|t| t.cn_compose_unread)]);
        assert!(!bench.asked().contains("compose -p"));

        let bench = several(&MODEL.replace("ROOT", "ROOT/src"));
        let mut stage = bench.open();
        let why = "The container “web” does not see the files of the project";
        stage.assert_shows(&[why]);
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&[why, "Not made yet"]);

        let bench = several(MODEL);
        std::fs::remove_file(bench.project.0.join("compose.yaml")).unwrap();
        let mut stage = bench.open();
        stage.assert_shows(&[stage_text(|t| t.cn_compose_unread), "compose.yaml"]);
        bench.fails("compose", "unknown command: compose\n");
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_shows(&[stage_text(|t| t.cn_no_compose), "Not made yet"]);
    }

    #[test]
    fn a_folder_that_is_not_trusted_starts_nothing() {
        let bench = Bench::new(&[(FILE, DESCRIBED)]);
        let mut stage = bench.open();
        stage.host().held = vec![bench.project.0.clone()];
        stage.click("  Start");
        assert!(!stage.view().is_busy());
        assert!(!bench.asked().contains("pull"));
    }

    #[test]
    fn a_description_that_changed_is_said() {
        let bench = Bench::new(&[(FILE, DESCRIBED), ("made/till.txt", "")]);
        let mut stage = bench.open();
        stage.click("  Start");
        stage.wait(|p| !p.view.is_busy());
        let file = bench.project.0.join(FILE);
        std::fs::write(file, DESCRIBED.replace("shop:1", "shop:2")).unwrap();
        let mut stage = bench.open();
        stage.assert_shows(&["The description changed since this container was made."]);
        stage.click("Make again");
        stage.click("Make again : Really?");
        stage.wait(|p| !p.view.is_busy());
        stage.assert_hides(&["The description changed"]);
        assert!(bench.asked().contains("pull shop:2"));
    }

    #[test]
    fn a_start_is_stopped_and_one_left_behind_goes_on() {
        let slow = DESCRIBED.replace("echo inside=$IN_THE_CONTAINER", "sleep 60");
        let bench = Bench::new(&[(FILE, &slow)]);
        let mut stage = bench.open();
        stage.click("  Start");
        stage.wait(|p| {
            let mut going = p.view.going.values();
            going.any(|g| g.command.as_deref() == Some("sleep 60"))
        });
        stage.assert_shows(&["The container is getting ready (postCreateCommand)"]);
        let other = Folder::with(&[]);
        stage.host().goes_on = true;
        stage.goes_to(Some(&other.0));
        let left = stage.view().away(&bench.project.0);
        assert_eq!(left.as_deref(), Some("sleep 60"));
        stage.goes_to(Some(&bench.project.0));
        stage.wait(|p| p.view.looked.is_some());
        stage.click("Stop");
        stage.wait(|p| !p.view.is_busy());
        // Never ready, it is taken away.
        stage.assert_shows(&["Not made yet"]);
        assert!(stage.host().said.is_empty());
    }
}
