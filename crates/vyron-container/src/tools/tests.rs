use super::*;
use crate::tools::bring::Found;

/// A description that wants these tools.
fn described(features: Value, more: Value) -> Description {
    let folder = format!(
        "vyron-gather-{}",
        vyron_platform_core::TaskId::random().unwrap()
    );
    let root = std::env::temp_dir().join(folder);
    std::fs::create_dir_all(&root).unwrap();
    let mut all = json!({ "image": "debian", "features": features });
    let more = more.as_object().unwrap().clone();
    all.as_object_mut().unwrap().extend(more);
    let file = Path::new(".devcontainer.json");
    std::fs::write(root.join(file), all.to_string()).unwrap();
    let read = crate::read(&root, file, &|_| Some("here".into())).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    read
}

/// Finds in a list of tools, by the last word of their name.
fn from(all: Value) -> impl FnMut(&str) -> Result<Found, Refused> {
    move |name: &str| {
        let (base, _) = bring::base_of(name);
        let id = base.rsplit('/').next().unwrap();
        let given = all.get(id).and_then(Value::as_object);
        Ok(Found {
            given: given.cloned().ok_or(Refused::Account)?,
            print: Some(id.to_owned()),
            content: Content::Archive(Arc::default()),
        })
    }
}

fn root() -> &'static Path {
    Path::new("/shop")
}

#[test]
fn tools_are_installed_after_those_they_need() {
    let all = json!({
        "web": { "dependsOn": { "x.io/t/base:2": { "small": true } }, "installsAfter": ["x.io/t/old", "x.io/t/absent"] },
        "base": {},
        "able": {},
        "new": { "legacyIds": ["old"] },
    });
    let wants = json!({ "x.io/t/web:1": {}, "x.io/t/new:1": {}, "x.io/t/able:1": "3" });
    let tools = gather(&described(wants.clone(), json!({})), &mut from(all.clone())).unwrap();
    let order = [
        "x.io/t/able:1",
        "x.io/t/base:2",
        "x.io/t/new:1",
        "x.io/t/web:1",
    ];
    assert_eq!(tools.names(), order);
    // The project can want one before the others, never before what it needs.
    let first = json!({ "overrideFeatureInstallOrder": ["x.io/t/web", "x.io/t/new"] });
    let tools = gather(&described(wants, first), &mut from(all)).unwrap();
    let order = [
        "x.io/t/new:1",
        "x.io/t/able:1",
        "x.io/t/base:2",
        "x.io/t/web:1",
    ];
    assert_eq!(tools.names(), order);
}

#[test]
fn a_tool_wanted_twice_is_installed_once_unless_it_is_told_something_else() {
    let all = json!({
        "a": { "dependsOn": { "x.io/t/c:1": {} } },
        "b": { "dependsOn": { "x.io/t/c:1": {}, "x.io/t/c": { "more": "1" } } },
        "c": {},
    });
    let wants = json!({ "x.io/t/a:1": {}, "x.io/t/b:1": {} });
    let tools = gather(&described(wants, json!({})), &mut from(all)).unwrap();
    let order = ["x.io/t/a:1", "x.io/t/c:1", "x.io/t/c", "x.io/t/b:1"];
    let mut names = tools.names();
    names.sort_unstable();
    let mut same = order;
    same.sort_unstable();
    assert_eq!(names, same);
    assert_eq!(tools.names().last(), Some(&"x.io/t/b:1"));
}

#[test]
fn tools_that_wait_for_each_other_are_refused() {
    let all = json!({
        "a": { "dependsOn": { "x.io/t/b:1": {} } },
        "b": { "dependsOn": { "x.io/t/a:1": {} } },
    });
    let wants = json!({ "x.io/t/a:1": {} });
    let wrong = gather(&described(wants, json!({})), &mut from(all)).unwrap_err();
    assert_eq!(wrong, ("x.io/t/a:1".into(), Refused::Loop));
    let wants = json!({ "x.io/t/none:1": {} });
    let wrong = gather(&described(wants, json!({})), &mut from(json!({}))).unwrap_err();
    assert_eq!(wrong, ("x.io/t/none:1".into(), Refused::Account));
}

/// M-71: what a tool asks of this computer is known before it is there.
#[test]
fn what_a_tool_asks_of_the_computer_is_told() {
    let all = json!({ "engine": {
        "privileged": true,
        "init": true,
        "capAdd": ["SYS_PTRACE"],
        "securityOpt": ["label=disable"],
        "entrypoint": "/usr/local/share/start.sh",
        "mounts": [
            { "type": "bind", "source": "/var/run/docker.sock", "target": "/var/run/docker.sock" },
            { "type": "volume", "source": "kept-${devcontainerId}", "target": "/kept" },
        ],
    } });
    let wants = json!({ "x.io/t/engine:1": {} });
    let described = described(wants, json!({ "capAdd": ["SYS_PTRACE"] }));
    let tools = gather(&described, &mut from(all)).unwrap();
    let asks = [
        Ask::AllRights,
        Ask::Folder("/var/run/docker.sock".into()),
        Ask::Right("label=disable".into()),
    ];
    // The project says itself that it wants the other right.
    assert_eq!(tools.asks(root(), &described), asks);
    let whole = tools.with(root(), &described).unwrap();
    assert!(whole.init && whole.privileged);
    assert_eq!(whole.entries, ["/usr/local/share/start.sh"]);
    let kept = whole.mounts[1].source.clone().unwrap();
    assert!(kept.len() == 37 && !kept.contains('$'), "{kept}");
}

#[test]
fn a_tool_is_told_its_options_and_who_it_is_for() {
    let all = json!({ "node": {
        "options": {
            "version": { "type": "string", "default": "lts" },
            "install-yarn": { "type": "boolean", "default": true },
            "2nd": { "type": "string", "default": "" },
        },
        "containerEnv": { "PATH": "/opt/\"node\":${PATH}" },
        "postStartCommand": "echo $HOME",
    } });
    let wants = json!({ "x.io/t/node:1": { "version": "it's ${localEnv:V}", "2nd": 3 } });
    let described = described(wants, json!({}));
    assert_eq!(described.reads, ["V"]);
    assert_eq!(
        described.tools[0].shown(),
        "x.io/t/node:1 (version it's here, 2nd 3)"
    );
    let tools = gather(&described, &mut from(all)).unwrap();
    let people = People {
        container: "root".into(),
        remote: "nora".into(),
    };
    let recipe = tools.recipe(r#"{"remoteUser":"nora"}"#, "nora", &people);
    let recipe = recipe.unwrap();
    let told = "_CONTAINER_USER='root'\n_REMOTE_USER='nora'\nINSTALL_YARN='true'\n";
    let given = "_ND='3'\nVERSION='it'\\''s here'\n";
    assert_eq!(recipe.variables, [format!("{told}{given}")]);
    let lines: Vec<&str> = recipe.file.lines().collect();
    assert_eq!(
        lines[..3],
        ["ARG VYRON_BASE", "FROM $VYRON_BASE", "USER root"]
    );
    assert_eq!(lines[3], r#"ENV PATH="/opt/\"node\":${PATH}""#);
    assert_eq!(lines[4], "ADD 0 /tmp/vyron-tools/0/");
    assert_eq!(lines[5], "COPY 0.env add /tmp/vyron-tools/");
    assert_eq!(lines[6], r#"RUN ["/bin/sh", "/tmp/vyron-tools/add", "0"]"#);
    let label = r#"[{\"remoteUser\":\"nora\"},{\"id\":\"x.io/t/node:1\",\"postStartCommand\":\"echo \$HOME\"}]"#;
    assert_eq!(lines[7], format!("LABEL devcontainer.metadata=\"{label}\""));
    assert_eq!(lines[8..], ["USER nora"]);
}

#[test]
fn a_line_cannot_be_slipped_in_what_docker_reads() {
    let people = People {
        container: "root".into(),
        remote: "root".into(),
    };
    for env in [
        json!({ "A": "1\nRUN rm" }),
        json!({ "A=1\nB": "" }),
        json!([]),
    ] {
        let all = json!({ "bad": { "containerEnv": env } });
        let wants = json!({ "x.io/t/bad:1": {} });
        let tools = gather(&described(wants, json!({})), &mut from(all)).unwrap();
        assert!(tools.recipe("", "", &people).is_err());
    }
    let tools = Tools(Vec::new());
    let recipe = tools.recipe("", "nora\nRUN rm", &people).unwrap();
    assert!(recipe.file.ends_with("\nUSER root\n"), "{}", recipe.file);
}
