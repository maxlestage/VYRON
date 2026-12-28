use super::*;

fn variable(name: &str, value: Option<&str>, from_here: bool) -> Variable {
    Variable {
        name: name.into(),
        value: value.map(str::to_owned),
        from_here,
    }
}

#[test]
fn what_may_be_a_secret_is_not_in_the_words() {
    let all = [
        variable("TOKEN", Some("of-nora"), true),
        variable("MODE", Some("dev"), false),
        variable("GONE", None, false),
        // `docker` itself would follow these.
        variable("DOCKER_HOST", Some("tcp://x"), true),
        variable("Path", Some("/x"), true),
        variable("https_proxy", Some("http://x"), true),
    ];
    let (mut args, mut env) = (Vec::new(), Vec::new());
    give(&all, "-e", &mut args, &mut env);
    assert_eq!(
        args.join(" "),
        "-e TOKEN -e MODE=dev -e GONE -e DOCKER_HOST=tcp://x -e Path=/x -e https_proxy=http://x"
    );
    let given = [("TOKEN", Some("of-nora")), ("GONE", None)];
    let given = given.map(|(n, v)| (n.to_owned(), v.map(str::to_owned)));
    assert_eq!(env, given);
}

#[test]
fn a_mark_is_no_script() {
    assert!(is_mark("0a1b-2c"));
    for bad in ["", "a'b", "a b", "$(id)", "é"] {
        assert!(!is_mark(bad), "{bad}");
    }
}

#[test]
fn a_name_is_not_a_number_nor_a_pattern() {
    assert!(is_name("nora") && is_name("_www-data"));
    for bad in ["1000", "", "nora:users", "a/b", "a*"] {
        assert!(!is_name(bad), "{bad}");
    }
}

#[test]
fn only_the_last_lines_of_a_failure_are_kept() {
    assert_eq!(last_lines("1\n2\n\n3\n4\n5\n6\n"), "2\n3\n4\n5\n6");
    assert_eq!(last_lines(""), "");
}

#[test]
fn podman_is_known_under_the_name_of_docker_too() {
    assert!(is_podman(Path::new("/nowhere/podman")));
    assert!(is_podman(Path::new("/nowhere/Podman.exe")));
    assert!(!is_podman(Path::new("/nowhere/docker")));
    let folder = std::env::temp_dir().join(format!("vyron-podman-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let docker = folder.join("docker");
    std::fs::write(&docker, "#!/bin/sh\nexec /usr/bin/podman \"$@\"\n").unwrap();
    assert!(is_podman(&docker), "the script of some systems");
    std::fs::write(&docker, "#!/bin/sh\n# not podman\nexec real \"$@\"\n").unwrap();
    assert!(!is_podman(&docker));
    #[cfg(unix)]
    {
        std::fs::write(folder.join("podman"), "").unwrap();
        let link = folder.join("linked");
        std::os::unix::fs::symlink(folder.join("podman"), &link).unwrap();
        assert!(is_podman(&link));
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_short_name_of_an_image_is_that_of_docker() {
    for (image, full) in [
        ("node", "docker.io/library/node"),
        ("node:24-alpine", "docker.io/library/node:24-alpine"),
        ("nora/shop", "docker.io/nora/shop"),
        ("ghcr.io/nora/shop:2", "ghcr.io/nora/shop:2"),
        ("localhost/shop", "localhost/shop"),
        ("localhost:5000/shop", "localhost:5000/shop"),
        ("sha256:0a1b", "sha256:0a1b"),
    ] {
        assert_eq!(in_full(image), full);
    }
}

#[test]
fn podman_gives_the_project_to_who_works_there() {
    let text = r#"{ "image": "node", "runArgs": ["--userns=host"] }"#;
    let folder = std::env::temp_dir().join(format!("vyron-people-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(".devcontainer.json"), text).unwrap();
    let file = Path::new(".devcontainer.json");
    let described = crate::read(&folder, file, &|_| None).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let ran = |of_podman: Option<&OfPodman>| {
        run_words(&folder, &described, &Config::default(), "node", of_podman).0
    };
    let mut told = OfPodman {
        user: "node".into(),
        numbers: Some((1000, 1001)),
    };
    let words = ran(Some(&told));
    assert_eq!(
        words[2..5],
        [
            "--security-opt=label=disable",
            "--userns=keep-id:uid=1000,gid=1001",
            "--user=node"
        ]
    );
    // What the description says comes after: it wins.
    let theirs = words.iter().position(|w| w == "--userns=host");
    assert!(theirs.is_some_and(|at| at > 5), "{words:?}");
    // The administrator there is already the person here.
    told.numbers = None;
    let words = ran(Some(&told));
    assert!(words[2] == "--security-opt=label=disable" && words[3] == "--label");
    assert_eq!(ran(None)[2], "--label");
}

#[test]
fn a_file_is_one_even_with_a_comma() {
    assert_eq!(one_of_a_list("/a b/Dockerfile"), "/a b/Dockerfile");
    assert_eq!(one_of_a_list("/a, \"b\"/D"), "\"/a, \"\"b\"\"/D\"");
}

#[cfg(unix)]
#[test]
fn what_podman_says_of_itself_is_not_in_the_answer() {
    let said = |script: &str| {
        let stop = AtomicBool::new(false);
        let mut lines = Vec::new();
        let mut say = |line: &str| lines.push(line.to_owned());
        let here = Path::new("/");
        let through = Vec::new();
        let done = follow(
            script.into(),
            through,
            Vec::new(),
            here,
            None,
            &stop,
            &mut say,
        );
        (String::from_utf8(done.unwrap().1).unwrap(), lines)
    };
    let banner = r"printf '\033[4m>>>> Executing external compose provider. <<<<\n\n\033[0m' >&2";
    // Its last line has no end, nor has that of the answer.
    let (all, lines) = said(&format!("{banner}; printf '{{\\n}}'"));
    let answer: Vec<&str> = all.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(answer, ["{", "}"]);
    assert!(lines.iter().all(|line| !line.contains('\x1b')), "{lines:?}");
}

#[test]
fn a_variable_that_goes_is_taken_away_by_podman_too() {
    let mut inside = Inside {
        id: "abc".into(),
        group: None,
        user: "nora".into(),
        folder: "/work".into(),
        shell: "/bin/sh".into(),
        env: vec![variable("GONE", None, false)],
        shell_env: Vec::new(),
        goes_on: false,
        left_out: Vec::new(),
    };
    let podman = Docker::at("/nowhere/podman".into());
    let args = podman.exec(&inside, false, None).args;
    assert_eq!(args[args.len() - 4..], ["abc", "env", "-u", "GONE"]);
    let docker = Docker::at("/nowhere/docker".into());
    assert!(
        docker
            .exec(&inside, false, None)
            .args
            .ends_with(&["abc".into()])
    );
    inside.env.clear();
    assert!(
        podman
            .exec(&inside, false, None)
            .args
            .ends_with(&["abc".into()])
    );
}
