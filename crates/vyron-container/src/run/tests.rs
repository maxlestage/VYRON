use super::*;
use crate::description::Variable;

fn joined() -> Joined {
    let variable = |name: &str, value: Option<&str>, from_here| Variable {
        name: name.into(),
        value: value.map(str::to_owned),
        from_here,
    };
    Joined {
        docker: Docker::at("/usr/bin/docker".into()),
        inside: Inside {
            group: None,
            id: "abc".into(),
            user: "nora".into(),
            folder: "/workspaces/shop".into(),
            shell: "/bin/bash".into(),
            env: vec![
                variable("TOKEN", Some("of-nora"), true),
                variable("GONE", None, false),
                variable("a;b", None, false),
            ],
            shell_env: vec![variable("FROM_SHELL", Some("yes"), false)],
            goes_on: false,
            left_out: Vec::new(),
        },
        name: "Shop".into(),
        root: PathBuf::from("/home/nora/shop"),
    }
}

#[test]
fn a_place_is_the_same_here_and_there() {
    let shop = joined();
    let there = |folder: &str| shop.there(Path::new(folder));
    assert_eq!(
        there("/home/nora/shop").as_deref(),
        Some("/workspaces/shop")
    );
    assert_eq!(
        there("/home/nora/shop/src/a b").as_deref(),
        Some("/workspaces/shop/src/a b")
    );
    assert_eq!(there("/home/nora"), None);
    let root = &shop.root;
    assert_eq!(
        shop.here("/workspaces/shop/src/./a.rs"),
        Some(root.join("src").join("a.rs"))
    );
    for out in [
        "/workspaces/shopping/a",
        "/workspaces/shop/../x",
        "/workspaces/shop/a\\..\\..\\b",
        "/etc/passwd",
        "src/a.rs",
    ] {
        assert_eq!(shop.here(out), None, "{out}");
    }
    let said = "/workspaces/shop/src/a.rs:1:2: error, see /usr/include/a.h";
    let here = format!(
        "{}/src/a.rs:1:2: error, see /usr/include/a.h",
        root.display()
    );
    assert_eq!(shop.text_here(said), here);
}

#[test]
fn a_terminal_there_is_docker_here() {
    let shop = Arc::new(joined());
    assert!(Run::new(shop.clone(), Path::new("/home/nora")).is_none());
    let folder = shop.root.join("src");
    let run = Run::new(shop, &folder).unwrap();
    let (program, args, env) = run.start("/bin/bash", &["-l".into()]);
    assert_eq!(program, "/usr/bin/docker");
    assert_eq!(env, [("TOKEN".to_owned(), "of-nora".to_owned())]);
    let said = args.join(" ").replace(&run.mark, "MARK");
    assert_eq!(
        said,
        "exec -u nora -w /workspaces/shop/src -i -t -e TERM -e COLORTERM -e TOKEN \
         -e VYRON_RUN=MARK abc /bin/sh -c unset GONE; exec \"$0\" \"$@\" /bin/bash -l"
    );
}
