use super::*;
use crate::description::{Source, read};

/// A project with these files, gone at the end.
struct Project(PathBuf);

impl Project {
    fn new(name: &str, description: &Value) -> Project {
        let folder = format!("vyron-compose-{name}-{}", std::process::id());
        let root = std::env::temp_dir().join(folder).join("shop");
        std::fs::create_dir_all(root.join(".devcontainer")).unwrap();
        let project = Project(root.canonicalize().unwrap());
        let file = project.0.join(".devcontainer").join("devcontainer.json");
        std::fs::write(file, description.to_string()).unwrap();
        project
    }

    fn described(&self) -> (Description, Compose) {
        let file = Path::new(".devcontainer").join("devcontainer.json");
        let described = read(&self.0, &file, &|_| None).unwrap();
        let Source::Compose(compose) = described.source.clone() else {
            panic!("{:?}", described.source);
        };
        (described, compose)
    }

    fn at(&self, path: &str) -> String {
        self.0.join(path).to_str().unwrap().to_owned()
    }

    fn model(&self, whole: &Value) -> Result<Model, Unfit> {
        let (described, compose) = self.described();
        let said = serde_json::to_string_pretty(whole).unwrap();
        let said = format!("time=\"now\" level=warning msg=\"{{ not this }}\"\n{said}");
        Model::read(&self.0, &described, &compose, &said)
    }

    fn asks(&self, whole: &Value) -> Vec<Ask> {
        let model = self.model(whole).unwrap();
        model.asks(&self.0, &whole.to_string(), &|_| None)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn web() -> Value {
    json!({ "dockerComposeFile": "compose.yaml", "service": "web" })
}

/// The project seen from its container.
fn seen(source: &str) -> Value {
    json!([{ "type": "bind", "source": source, "target": "/work" }])
}

#[test]
fn only_what_is_wanted_starts() {
    let project = Project::new("names", &web());
    let whole = json!({ "services": {
        "db": {},
        "mail": { "profiles": ["later"] },
        "net": { "profiles": ["later"] },
        "web": {
            "depends_on": { "db": {} },
            "network_mode": "service:net",
            "volumes": seen(project.0.to_str().unwrap()),
        },
        "worker": {},
    } });
    let names = |model: &Model| model.names().map(str::to_owned).collect::<Vec<_>>();
    let model = project.model(&whole).unwrap();
    assert_eq!(names(&model), ["web", "db", "worker", "net"]);
    assert_eq!(model.place, "/work");
    drop(project);

    let mut told = web();
    told["runServices"] = json!(["mail"]);
    let project = Project::new("chosen", &told);
    let mut whole = whole;
    whole["services"]["web"]["volumes"] = seen(project.0.to_str().unwrap());
    let model = project.model(&whole).unwrap();
    assert_eq!(names(&model), ["web", "mail", "db", "net"]);
    drop(project);

    told["runServices"] = json!(["post"]);
    let project = Project::new("unknown", &told);
    let wrong = project.model(&whole).unwrap_err();
    assert_eq!(wrong, Unfit::NoService("post".into()));
}

#[test]
fn the_project_is_found_in_its_container() {
    let mut told = web();
    told["workspaceFolder"] = "/two/shop/app".into();
    let project = Project::new("place", &told);
    let above = project.0.parent().unwrap().to_str().unwrap();
    let whole = |volumes: Value| json!({ "services": { "web": { "volumes": volumes } } });
    let place = |volumes: Value| project.model(&whole(volumes)).map(|model| model.place);

    // A folder that holds it, twice: where commands run decides.
    let twice = json!([
        { "type": "bind", "source": above, "target": "/one" },
        { "type": "bind", "source": above, "target": "/two/" },
        { "type": "bind", "source": above, "target": "/three" },
    ]);
    assert_eq!(place(twice).unwrap(), "/two/shop");
    let mut nearer = seen(project.0.to_str().unwrap());
    let more = json!({ "type": "bind", "source": above, "target": "/two" });
    nearer.as_array_mut().unwrap().push(more);
    assert_eq!(place(nearer).unwrap(), "/work");

    let inside = seen(&project.at(".devcontainer"));
    for volumes in [json!([]), inside] {
        assert_eq!(place(volumes), Err(Unfit::NoProject("web".into())));
    }
}

#[test]
fn what_the_containers_ask_of_the_computer_is_told() {
    let project = Project::new("asks", &web());
    let own = project.0.to_str().unwrap();
    let out = std::env::temp_dir().join("vyron-compose-out");
    let out = out.to_str().unwrap();
    let whole = json!({
        "name": "x",
        "services": {
            "web": {
                "volumes": seen(own),
                "environment": { "A": "1" },
                "network_mode": "service:db",
                "privileged": false,
                "devices": [],
                "build": { "context": own, "args": { "A": "1" } },
            },
            "db": {
                "image": "db",
                "privileged": true,
                "cap_add": ["SYS_ADMIN"],
                "security_opt": ["seccomp=unconfined"],
                "pid": "host",
                "ipc": "shareable",
                "devices": [{ "source": "/dev/kvm" }],
                "volumes": [
                    { "type": "bind", "source": out, "target": "/out" },
                    { "type": "bind", "source": project.at("data"), "target": "/data" },
                    { "type": "volume", "source": "kept", "target": "/kept" },
                ],
                "ports": [
                    { "target": 5432, "published": "5432", "protocol": "tcp" },
                    { "target": 53, "published": "53", "host_ip": "127.0.0.1", "protocol": "udp" },
                ],
                "build": { "context": out, "network": "host", "entitlements": ["x"] },
                "provider": { "type": "helper" },
                "use_api_socket": true,
                "learned_later": "everything",
            },
            "left": { "profiles": ["no"], "privileged": true, "pid": "container:x" },
        },
        "volumes": {
            "kept": {},
            "etc": { "driver_opts": { "type": "none", "o": "bind", "device": out } },
            "far": { "driver": "sshfs", "external": true, "name": "theirs" },
        },
        "networks": { "default": { "name": "x_default", "ipam": {} } },
        "secrets": { "key": { "file": out }, "own": { "file": project.at("a.txt") } },
        "x-ours": { "privileged": true },
        "models": { "small": {} },
    });
    let asks = project.asks(&whole);
    let option = |text: &str| Ask::Option(text.to_owned());
    let wanted = [
        Ask::AllRights,
        Ask::RunsHere(r#"db.provider: {"type":"helper"}"#.into()),
        Ask::Folder(out.into()),
        Ask::Right("SYS_ADMIN".into()),
        Ask::Right("seccomp=unconfined".into()),
        Ask::Port("5432:5432".into()),
        Ask::Port("127.0.0.1:53:53/udp".into()),
        option("db.pid: host"),
        option(r#"db.devices: [{"source":"/dev/kvm"}]"#),
        option("db.build.network: host"),
        option(r#"db.build.entitlements: ["x"]"#),
        option("db.use_api_socket: true"),
        option("db.learned_later: everything"),
        option("volumes.far.external: theirs"),
        option("volumes.far.driver: sshfs"),
        option(&format!("secrets.key.file: {out}")),
        option(r#"models: {"small":{}}"#),
    ];
    for ask in &wanted {
        assert!(asks.contains(ask), "{ask:?} is not in {asks:#?}");
    }
    assert_eq!(asks.len(), wanted.len(), "{asks:#?}");
}

#[cfg(unix)]
#[test]
fn a_link_of_the_project_does_not_hide_where_it_leads() {
    let project = Project::new("link", &web());
    std::os::unix::fs::symlink("/etc", project.0.join("data")).unwrap();
    let mut volumes = seen(project.0.to_str().unwrap());
    let link = project.at("data/ssl");
    let more = json!({ "type": "bind", "source": link, "target": "/data" });
    volumes.as_array_mut().unwrap().push(more);
    let whole = |volumes: &Value| json!({ "services": { "web": { "volumes": volumes } } });
    assert_eq!(project.asks(&whole(&volumes)), [Ask::Folder(link.clone())]);
    // Only read, except where another folder is mounted in it.
    let last = volumes.as_array_mut().unwrap().last_mut().unwrap();
    last["read_only"] = true.into();
    let closed = volumes.clone();
    assert_eq!(project.asks(&whole(&closed)), [Ask::Reads(link.clone())]);
    let last = volumes.as_array_mut().unwrap().last_mut().unwrap();
    last["bind"] = json!({ "recursive": "writable" });
    assert_eq!(project.asks(&whole(&volumes)), [Ask::Folder(link)]);
}

#[test]
fn the_variables_read_on_the_computer_are_told() {
    let project = Project::new("reads", &web());
    let whole = json!({ "services": { "web": { "volumes": seen(project.0.to_str().unwrap()) } } });
    let model = project.model(&whole).unwrap();
    let here = |name: &str| (name != "ABSENT").then(String::new);
    let written = json!({ "services": { "web": {
        "image": "${IMAGE:-x:${TAG}}$ABSENT",
        "command": "echo $$NOT $LAST",
        "environment": { "TOKEN": null, "GIVEN": "1" },
        "env_file": [{ "path": "/etc/passwd" }],
    } } });
    let asks = model.asks(&project.0, &written.to_string(), &here);
    let variable = |name: &str| Ask::Variable(name.into());
    let file = Ask::Option("web.env_file: /etc/passwd".into());
    let names = ["IMAGE", "LAST", "TAG", "TOKEN"].map(variable);
    assert_eq!(asks[0], file);
    assert_eq!(asks[1..], names);

    let table = "NAME   REQUIRED   DEFAULT VALUE\nPORT   false   80\nABSENT false\n";
    let asks = model.asks(&project.0, table, &here);
    assert_eq!(asks, [variable("PORT")]);
}

#[test]
fn the_description_completes_its_container_alone() {
    let mut told = web();
    told["containerEnv"] = json!({ "PRICE": "5$", "GONE": null });
    told["containerUser"] = "nora".into();
    told["capAdd"] = json!(["SYS_PTRACE"]);
    told["mounts"] = json!(["type=volume,source=kept,target=/kept,readonly"]);
    told["forwardPorts"] = json!([3000, 3001, "db:5432"]);
    told["runArgs"] = json!(["--gpus=all"]);
    let project = Project::new("complete", &told);
    let whole = json!({ "services": {
        "web": {
            "volumes": seen(project.0.to_str().unwrap()),
            "network_mode": "service:db",
            "environment": { "GONE": "1", "KEPT": "a$$b" },
            "command": ["serve"],
            "scale": 3,
        },
        "db": { "ports": [{ "target": 3001, "published": "80" }] },
    } });
    let mut model = project.model(&whole).unwrap();
    let (mut described, compose) = project.described();
    assert_eq!(described.left_out, ["runArgs"]);
    let doors = ["3000", "3001", "5432"].map(|p| Ask::Port(format!("127.0.0.1:{p}:{p}")));
    assert!(
        doors
            .iter()
            .all(|door| described.asks(&project.0).contains(door))
    );
    described.entries = vec!["/start $1".into()];
    let starts = [&["/entry".to_owned()][..], &["usual".to_owned()][..]];
    let labels = [("of", "a$".to_owned())];
    model.complete(
        &described,
        &compose,
        &OfImage::default(),
        starts,
        &labels,
        "WAIT",
    );

    let done: Value = serde_json::from_str(&model.text()).unwrap();
    let web = &done["services"]["web"];
    assert_eq!(
        web["environment"],
        json!({ "KEPT": "a$$b", "PRICE": "5$$" })
    );
    assert_eq!(web["labels"], json!({ "of": "a$$" }));
    assert_eq!(web["user"], "nora");
    assert_eq!(web["cap_add"], json!(["SYS_PTRACE"]));
    let kept = json!({
        "type": "volume", "source": "kept", "target": "/kept", "read_only": true,
    });
    assert_eq!(web["volumes"][1], kept);
    assert_eq!(done["volumes"]["kept"], json!({ "name": "kept" }));
    let script = "/start $$1\nexec \"$$@\"";
    assert_eq!(web["entrypoint"], json!(["/bin/sh", "-c", script]));
    // Its own command, after the entry of its image.
    assert_eq!(web["command"], json!(["vyron", "/entry", "serve"]));
    assert!(web["scale"].is_null() && web["ports"].is_null());
    // They share the network of the other one.
    let ports = &done["services"]["db"]["ports"];
    let opened = json!([
        { "target": 3001, "published": "80" },
        "127.0.0.1:3000:3000",
        "127.0.0.1:5432:5432",
    ]);
    assert_eq!(*ports, opened);

    described.waits = true;
    model.complete(
        &described,
        &compose,
        &OfImage::default(),
        starts,
        &labels,
        "WAIT",
    );
    let done: Value = serde_json::from_str(&model.text()).unwrap();
    let web = &done["services"]["web"];
    assert_eq!(web["entrypoint"][2], "/start $$1\nWAIT");
    assert_eq!(web["command"], json!([]));
}

#[test]
fn podman_is_told_who_is_who_in_those_that_share_a_network() {
    let shop = Project::new("podman", &web());
    let root = shop.0.to_str().unwrap();
    let whole = json!({ "services": {
        "web": { "image": "node", "network_mode": "service:db", "volumes": seen(root) },
        "db": { "image": "postgres", "network_mode": "service:way" },
        "way": { "image": "caddy" },
        "alone": { "image": "caddy" },
    }});
    let mut model = shop.model(&whole).unwrap();
    assert_eq!(model.host("shop"), Some(("caddy".into(), None)));
    let mut told = OfPodman {
        user: "node".into(),
        numbers: Some((1000, 1000)),
    };
    let as_written: Value = serde_json::from_str(&model.text()).unwrap();
    model.of_podman(&told, "shop", Some("0"));
    let made: Value = serde_json::from_str(&model.text()).unwrap();
    let services = &made["services"];
    assert_eq!(services["way"]["userns_mode"], "keep-id:uid=1000,gid=1000");
    assert_eq!(services["way"]["user"], "0");
    for name in ["web", "db"] {
        assert_eq!(services[name]["userns_mode"], "container:shop-way-1");
    }
    assert_eq!(services["web"]["user"], "node");
    assert_eq!(services["web"]["security_opt"], json!(["label=disable"]));
    assert_eq!(services["db"]["user"], Value::Null, "that of its image");
    assert_eq!(services["alone"], as_written["services"]["alone"]);

    // The administrator there is already the person here.
    told.numbers = None;
    let mut model = shop.model(&whole).unwrap();
    model.of_podman(&told, "shop", None);
    let made: Value = serde_json::from_str(&model.text()).unwrap();
    assert_eq!(made["services"]["web"]["userns_mode"], Value::Null);
}
