use super::*;

/// A project of its own for a test, with this description.
struct Project(PathBuf);

impl Project {
    fn new(name: &str, description: &str) -> Project {
        let folder = format!("vyron-container-{name}-{}", std::process::id());
        let root = std::env::temp_dir().join(folder).join("shop");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".devcontainer")).unwrap();
        let project = Project(root);
        project.write(".devcontainer/devcontainer.json", description);
        project
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(&self) -> Result<Description, Wrong> {
        read(&self.0, &usual(), &|name| match name {
            "HOME" => Some("/home/nora".into()),
            "TOKEN" => Some("of-nora".into()),
            _ => None,
        })
    }

    fn root(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn usual() -> PathBuf {
    PathBuf::from(".devcontainer").join("devcontainer.json")
}

fn wrong(name: &str, description: &str) -> Wrong {
    Project::new(name, description).read().unwrap_err()
}

#[test]
fn a_short_description_says_enough() {
    let project = Project::new(
        "short",
        "// The shop.\n{\n  \"image\": \"debian:stable-slim\", // small\n}\n",
    );
    let read = project.read().unwrap();
    assert_eq!(read.source, Source::Image("debian:stable-slim".into()));
    assert_eq!(read.name, "shop");
    assert_eq!(read.folder, "/workspaces/shop");
    let told = format!(
        "type=bind,source={},target=/workspaces/shop",
        project.root()
    );
    assert_eq!(read.project.as_ref().unwrap().told, told);
    assert!(read.waits && read.same_number && !read.privileged && !read.goes_on);
    assert!(read.inside.is_empty() && read.left_out.is_empty());
    // It asks nothing of the computer but the project itself.
    assert!(read.asks(&project.0).is_empty());
}

#[test]
fn all_that_is_asked_of_the_computer_is_told() {
    let project = Project::new(
        "asks",
        r#"{
          "name": "Shop",
          "build": {
            "dockerfile": "Dockerfile", "context": "..",
            "args": { "V": "1", "T": "${localEnv:TOKEN}" },
            "options": ["--network=host"], "target": "dev", "cacheFrom": "shop:old"
          },
          "initializeCommand": { "a": "make ready", "b": ["touch", "a b"] },
          "privileged": true,
          "capAdd": ["SYS_PTRACE"],
          "securityOpt": ["seccomp=unconfined"],
          "runArgs": ["--name", "shop"],
          "mounts": [
            "source=${localEnv:HOME}/.ssh,target=/root/.ssh,type=bind",
            { "type": "volume", "source": "cache-${devcontainerId}", "target": "/cache" }
          ],
          "forwardPorts": [3000, "localhost:4000", "db:5432"],
          "appPort": ["8000:80", 3000],
          "containerEnv": { "TOKEN": "${localEnv:TOKEN}", "MODE": "dev" },
          "remoteEnv": { "PATH": "${containerEnv:PATH}:/opt", "GONE": null },
          "remoteUser": "nora",
          "features": { "ghcr.io/devcontainers/features/node:1": {} },
          "shutdownAction": "none",
          "customizations": { "x": {} }
        }"#,
    );
    project.write(".devcontainer/Dockerfile", "FROM debian\n");
    let read = project.read().unwrap();
    let asks = read.asks(&project.0);
    let told = |s: &str| s.to_owned();
    assert_eq!(
        asks,
        [
            Ask::RunsHere(told("make ready")),
            Ask::RunsHere(told("touch a b")),
            Ask::AllRights,
            Ask::Folder(told("/home/nora/.ssh")),
            Ask::Option(told("--name")),
            Ask::Option(told("shop")),
            Ask::Option(told("--network=host")),
            Ask::Right(told("SYS_PTRACE")),
            Ask::Right(told("seccomp=unconfined")),
            Ask::Variable(told("TOKEN")),
            Ask::Variable(told("HOME")),
            Ask::Port(told("8000:80")),
            Ask::Port(told("127.0.0.1:3000:3000")),
            Ask::Port(told("127.0.0.1:4000:4000")),
        ]
    );
    assert!(asks[0].is_serious() && !asks[13].is_serious());
    assert_eq!(read.left_out, ["forwardPorts (db:5432)"]);
    assert_eq!(read.tools.len(), 1);
    assert_eq!(
        read.tools[0].shown(),
        "ghcr.io/devcontainers/features/node:1"
    );
    assert!(read.goes_on);
    // What comes from this computer is known: it may be a secret.
    let token = read.container_env.iter().find(|v| v.name == "TOKEN");
    let mode = read.container_env.iter().find(|v| v.name == "MODE");
    assert!(token.unwrap().from_here && !mode.unwrap().from_here);
    // What only the container knows is left for later.
    let path = read.remote_env.iter().find(|v| v.name == "PATH").unwrap();
    assert_eq!(path.value.as_deref(), Some("${containerEnv:PATH}:/opt"));
    let gone = read.remote_env.iter().find(|v| v.name == "GONE").unwrap();
    assert_eq!(gone.value, None);
    let Source::Build(build) = &read.source else {
        panic!("{:?}", read.source);
    };
    assert_eq!(
        build.file,
        project.0.join(".devcontainer").join("Dockerfile")
    );
    assert_eq!(build.context, project.0.join(".devcontainer").join(".."));
    assert_eq!(build.target.as_deref(), Some("dev"));
    assert_eq!(build.cache, ["shop:old"]);

    // Its print changes with the description, and with the file of the image.
    assert_eq!(project.read().unwrap().print, read.print);
    project.write(".devcontainer/Dockerfile", "FROM debian\nRUN id\n");
    assert_ne!(project.read().unwrap().print, read.print);
}

#[test]
fn the_folders_of_the_container_follow_each_other() {
    let project = Project::new(
        "folders",
        r#"{ "image": "x",
          "workspaceMount": "source=${localWorkspaceFolder},target=/srv/${localWorkspaceFolderBasename},type=bind",
          "postCreateCommand": "cd ${containerWorkspaceFolder} && echo ${containerWorkspaceFolderBasename} ${unknown}",
          "postStartCommand": ["echo", "$HOME"], "onCreateCommand": "" }"#,
    );
    let read = project.read().unwrap();
    assert_eq!(read.folder, "/srv/shop");
    assert_eq!(
        read.project.as_ref().unwrap().source.as_deref(),
        Some(project.root().as_str())
    );
    assert_eq!(
        read.inside,
        [
            (
                Moment::Ready,
                vec![Command::Line("cd /srv/shop && echo shop ${unknown}".into())]
            ),
            (
                Moment::Start,
                vec![Command::Words(vec!["echo".into(), "$HOME".into()])]
            ),
        ]
    );
}

#[test]
fn several_containers_are_described_together() {
    let project = Project::new(
        "several",
        r#"{ "dockerComposeFile": ["../compose.yaml", "compose.yaml"], "service": "web",
             "runServices": ["db"], "forwardPorts": [80, "db:5432", "nothing"],
             "workspaceMount": "source=/,target=/x,type=bind", "runArgs": ["--privileged"] }"#,
    );
    project.write("compose.yaml", "services:\n");
    let read = project.read().unwrap();
    let folder = project.0.join(".devcontainer");
    let files = [project.0.join("compose.yaml"), folder.join("compose.yaml")];
    let compose = Compose {
        files: files.to_vec(),
        service: "web".into(),
        run: Some(vec!["db".into()]),
        doors: vec![("db".into(), 5432)],
    };
    assert_eq!(read.source, Source::Compose(compose));
    // Its files say where the project is, and it goes on by itself.
    assert!(read.project.is_none() && read.folder.is_empty() && !read.waits);
    assert_eq!(read.left_out, ["forwardPorts (nothing)", "runArgs"]);
    let doors = ["127.0.0.1:80:80", "127.0.0.1:5432:5432"];
    assert_eq!(read.asks(&project.0), doors.map(|p| Ask::Port(p.into())));
    project.write("compose.yaml", "services: {}\n");
    assert_ne!(project.read().unwrap().print, read.print);
}

#[test]
fn what_cannot_be_followed_is_said() {
    assert_eq!(
        wrong("not", "{\n  \"image\": \"x\"\n  \"name\": 1 }"),
        Wrong::NotJson(2)
    );
    assert_eq!(wrong("list", "[1]"), Wrong::NotJson(1));
    assert_eq!(wrong("empty", "{}"), Wrong::NoImage);
    let compose = r#"{ "dockerComposeFile": "compose.yaml", "service": "--web" }"#;
    assert_eq!(wrong("compose", compose), Wrong::Shape("service"));
    let compose = r#"{ "dockerComposeFile": "a.yaml", "service": "web", "runServices": ["--x"] }"#;
    assert_eq!(wrong("others", compose), Wrong::Shape("runServices"));
    let shape = r#"{ "image": "x", "mounts": "a" }"#;
    assert_eq!(wrong("shape", shape), Wrong::Shape("mounts"));
    // Docker would read them as options.
    let option = r#"{ "image": "--privileged" }"#;
    assert_eq!(wrong("option", option), Wrong::Shape("image"));
    let option = r#"{ "image": "x", "appPort": "--privileged" }"#;
    assert_eq!(wrong("port", option), Wrong::Shape("appPort"));
    let project = Project::new("gone", "{}");
    std::fs::remove_file(project.0.join(usual())).unwrap();
    assert!(matches!(project.read(), Err(Wrong::Unreadable(_))));
}

#[test]
fn the_descriptions_of_a_project_are_found_in_order() {
    let project = Project::new("found", "{}");
    project.write(".devcontainer/web/devcontainer.json", "{}");
    project.write(".devcontainer/api/devcontainer.json", "{}");
    project.write(".devcontainer/api/deep/devcontainer.json", "{}");
    project.write(".devcontainer.json", "{}");
    let folder = |name: &str| PathBuf::from(".devcontainer").join(name);
    assert_eq!(
        found(&project.0),
        [
            usual(),
            PathBuf::from(".devcontainer.json"),
            folder("api").join("devcontainer.json"),
            folder("web").join("devcontainer.json"),
        ]
    );
    std::fs::remove_dir_all(project.0.join(".devcontainer")).unwrap();
    assert_eq!(found(&project.0), [PathBuf::from(".devcontainer.json")]);
}

#[test]
fn a_comma_in_a_folder_does_not_end_it() {
    let one = bind("/a,b \"c\"", "/d");
    assert_eq!(one.told, "type=bind,\"source=/a,b \"\"c\"\"\",target=/d");
    let again = mount(one.told.clone());
    assert_eq!(again.source.as_deref(), Some("/a,b \"c\""));
    assert_eq!(again, one);
    assert!(!mount("source=x,target=/y".into()).bound);
}

#[test]
fn an_image_gets_nothing_that_was_not_shown() {
    let project = Project::new("image", r#"{ "image": "x" }"#);
    let described = project.read().unwrap();
    let image = of_image(
        &project.0,
        &described,
        r#"[ { "remoteUser": "first", "init": true, "onCreateCommand": "one" },
             { "remoteUser": "vscode", "privileged": true, "capAdd": ["ALL"], "mounts": [],
               "onCreateCommand": "two", "remoteEnv": { "T": "${localEnv:TOKEN}" } },
             { "remoteUser": 3 }, "no" ]"#,
    );
    assert_eq!(image.remote_user.as_deref(), Some("vscode"));
    assert!(image.init);
    assert_eq!(image.left_out, ["privileged", "capAdd"]);
    let commands: Vec<_> = image.inside.iter().flat_map(|(_, c)| c).collect();
    let line = |line: &str| Command::Line(line.into());
    assert_eq!(commands, [&line("one"), &line("two")]);
    assert_eq!(image.remote_env[0].value.as_deref(), Some(""));
    assert!(of_image(&project.0, &described, "").inside.is_empty());
}

/// M-71: a folder is said to be only read when it is, and when nothing
/// listens in it.
#[cfg(unix)]
#[test]
fn a_folder_only_read_is_told_apart() {
    let closed = |told: &str| is_closed(&format!("type=bind,source=/etc,target=/x,{told}"));
    for told in [
        "readonly",
        "ro",
        "readonly=true",
        "RO=1",
        "ro=false,readonly",
    ] {
        assert!(closed(told), "{told}");
    }
    let open = ["", "readonly=false", "readonly,ro=0", "ro,rw", "ro=perhaps"];
    for told in open.into_iter().chain(["ro,bind-recursive=writable"]) {
        assert!(!closed(told), "{told}");
    }
    let asked = |source: &str, closed| Ask::folder(source.to_owned(), closed);
    assert_eq!(asked("/etc", true), Ask::Reads("/etc".into()));
    assert!(asked("/etc", true).is_serious());
    assert_eq!(asked("/etc", false), Ask::Folder("/etc".into()));
    for place in ["/", "/var/run/docker.sock", "/run", "/nowhere-to-be-seen"] {
        assert_eq!(asked(place, true), Ask::Folder(place.into()));
    }
}
