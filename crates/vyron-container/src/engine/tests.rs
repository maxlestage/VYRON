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
