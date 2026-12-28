//! A project cloned in a folder of the person.

use super::*;
use vyron_git::Repo;
use vyron_git::online::clone_in;

/// Where the person keeps their projects.
fn projects(bench: &Bench) -> PathBuf {
    let folder = bench.place.0.join("projects");
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// A file of a clone, its lines ended as in the project: the Git of Windows
/// ends them as its person set it.
fn written(folder: &Path, name: &str) -> String {
    let text = std::fs::read_to_string(folder.join(name)).unwrap();
    match cfg!(windows) {
        true => text.replace("\r\n", "\n"),
        false => text,
    }
}

fn cloned(bench: &Bench, branch: &str) -> Result<PathBuf, Fault> {
    let address = bench.address();
    clone_in(&projects(bench), &address, branch, &Access::Own, &mut on)
}

/// What is in the folder where the projects are cloned.
fn there(bench: &Bench) -> Vec<String> {
    let list = std::fs::read_dir(projects(bench)).unwrap();
    let name = |e: std::io::Result<std::fs::DirEntry>| e.unwrap().file_name();
    let mut list: Vec<String> = list
        .map(|e| name(e).to_string_lossy().into_owned())
        .collect();
    list.sort();
    list
}

#[test]
fn a_clone_is_an_ordinary_folder_with_everything() {
    let bench = Bench::new("clone", &[("a.txt", b"one\n")]);
    bench.host.change("Two", &[("a.txt", Some(b"two\n"))]);
    bench.host.git(&["switch", "-q", "-c", "fix/login"]);
    bench.host.write("login.txt", Some(b"here\n"));
    bench.host.commit("The login");
    bench.host.send("fix/login");
    bench.host.git(&["tag", "v1"]);
    bench.host.send("v1");

    let mut steps = Vec::new();
    let folder = clone_in(
        &projects(&bench),
        &bench.address(),
        "fix/login",
        &Access::Own,
        &mut |p| {
            steps.push(p.step);
            true
        },
    )
    .unwrap();
    assert!(steps.contains(&Step::Asking));
    assert_eq!(there(&bench), ["app"], "nothing beside it");
    assert_eq!(folder.file_name().unwrap(), "app");
    assert_eq!(written(&folder, "a.txt"), "two\n");
    assert_eq!(written(&folder, "login.txt"), "here\n");
    let git = |args: &[&str]| told(&bench.host.home.0, &folder, args);
    assert_eq!(git(&["branch", "--show-current"]), "fix/login");
    assert_eq!(git(&["rev-parse", "--is-shallow-repository"]), "false");
    assert_eq!(git(&["log", "-1", "--format=%s", "HEAD~1"]), "Two");
    assert_eq!(git(&["tag"]), "v1");
    // The person's own Git, which wrote these lines, knows how it ends them;
    // this one is not told what the Git of Windows sets for everybody.
    let ends = match cfg!(windows) {
        true => "core.autocrlf=true",
        false => "core.autocrlf=false",
    };
    assert_eq!(git(&["-c", ends, "status", "--short"]), "");
    assert!(folder.join(".git").is_dir());
    // It follows its branch, and knows the others.
    let repo = Repo::discover(&folder).unwrap();
    let all = repo.branches().unwrap();
    let here = all.iter().find(|b| b.current).unwrap();
    assert_eq!(here.upstream.as_deref(), Some("origin/fix/login"));
    assert!(all.iter().any(|b| b.name == "origin/main"), "{all:?}");
}

#[test]
fn a_clone_replaces_nothing_and_leaves_nothing_half_done() {
    let bench = Bench::new("clone-no", &[("a.txt", b"one\n")]);
    let mine = projects(&bench).join("app");
    std::fs::create_dir(&mine).unwrap();
    assert_eq!(cloned(&bench, "main"), Err(Fault::InTheWay(mine.clone())));
    std::fs::write(mine.join("mine.txt"), "mine\n").unwrap();
    assert_eq!(cloned(&bench, "main"), Err(Fault::InTheWay(mine.clone())));
    assert_eq!(there(&bench), ["app"]);
    std::fs::remove_dir_all(&mine).unwrap();

    let missing = cloned(&bench, "nowhere");
    assert_eq!(missing, Err(Fault::NoBranch("nowhere".into())));
    let option = cloned(&bench, "--upload-pack=x");
    assert!(matches!(option, Err(Fault::BadBranch(_))), "{option:?}");
    assert!(there(&bench).is_empty());

    // Stopped at each moment there is.
    for most in 0..40 {
        let mut asked = 0;
        let stopped = clone_in(
            &projects(&bench),
            &bench.address(),
            "main",
            &Access::Own,
            &mut |_| {
                asked += 1;
                asked <= most
            },
        );
        if stopped.is_ok() {
            assert_eq!(there(&bench), ["app"]);
            return;
        }
        assert_eq!(stopped, Err(Fault::Cancelled));
        assert!(there(&bench).is_empty(), "stopped at {most}");
    }
    panic!("it never ended");
}

#[test]
fn a_private_project_is_cloned_without_the_token_in_it() {
    if !can_serve() {
        return;
    }
    let bench = Bench::new("clone-token", &[("a.txt", b"one\n")]);
    let (_server, address, access) = served(&bench.host);
    // The sign-in of the person can open a window on the other systems.
    if cfg!(target_os = "linux") {
        let refused = clone_in(&projects(&bench), &address, "main", &Access::Own, &mut on);
        assert_eq!(refused, Err(Fault::SignIn));
    }
    assert!(there(&bench).is_empty());
    let folder = clone_in(&projects(&bench), &address, "main", &access, &mut on).unwrap();
    assert_eq!(written(&folder, "a.txt"), "one\n");
    no_token_in(&projects(&bench));
    let url = told(
        &bench.host.home.0,
        &folder,
        &["remote", "get-url", "origin"],
    );
    assert_eq!(url, address.url());
}
