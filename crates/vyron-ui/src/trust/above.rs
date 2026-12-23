//! What VYRON remembers of the trust given to a folder that holds others.

use super::*;
use crate::Options;

/// A home with a folder of projects, `dev`, and one of them, `dev/clone`.
fn home(name: &str) -> (Workbench, PathBuf) {
    let home = std::env::temp_dir().join(format!("vyron-far-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("dev/clone/.git")).unwrap();
    std::fs::create_dir_all(home.join("dev/other/.git")).unwrap();
    for file in ["dev/clone/a.txt", "dev/other/a.txt", "dev/note.txt"] {
        std::fs::write(home.join(file), "a\n").unwrap();
    }
    let home = canonical(&home);
    (window(&home), home)
}

fn window(home: &Path) -> Workbench {
    let mut wb = Workbench::new(Options {
        trust_folders: true,
        ..Options::default()
    });
    wb.app.opened.home = Some(home.to_path_buf());
    wb
}

#[test]
fn a_trust_given_long_ago_to_the_home_is_kept_but_goes_no_further() {
    let (mut wb, home) = home("home");
    let clone = home.join("dev/clone");
    // As the state of a version before: the home, and a project of it.
    wb.state.trust(&home);
    wb.state.trust(&home.join("dev/other"));
    wb.open_folder(home.clone());
    assert!(!wb.is_restricted(), "itself, it is still trusted");
    assert!(!wb.is_held(&home.join("dev/note.txt")));
    assert!(wb.is_held(&clone.join("a.txt")));
    assert!(!wb.is_held(&home.join("dev/other/a.txt")));
    wb.open_folder(clone.clone());
    assert!(wb.is_restricted());
    assert_eq!(wb.trusted_only_above(), Some(readable(&home)));
    assert!(!vyron_git::trust::allowed(&clone));
    // Trusting the home again does not answer for it either.
    wb.open_folder(home.clone());
    wb.trust_folder();
    assert!(wb.is_held(&clone) && !vyron_git::trust::allowed(&clone));
    // Trusted for itself, it is, wherever the person is.
    wb.open_folder(clone.clone());
    wb.trust_folder();
    assert_eq!(wb.trusted_only_above(), None);
    assert!(vyron_git::trust::allowed(&clone));
    for open in [&clone, &home] {
        wb.open_folder(open.clone());
        assert!(!wb.is_held(&clone.join("a.txt")), "{}", open.display());
    }
    // The folder between them asks: the home does not answer for it.
    wb.open_folder(home.join("dev"));
    assert!(wb.is_restricted());
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn the_file_of_a_project_apart_stays_held_once_the_folder_is_closed() {
    let (mut wb, home) = home("closed");
    let dev = home.join("dev");
    wb.state.trust(&dev);
    wb.open_folder(dev.clone());
    let file = dev.join("clone/a.txt");
    wb.open_path(file.clone());
    wb.wait_until_idle();
    wb.close_folder();
    assert!(wb.is_held(&file));
    assert!(!wb.is_held(&dev.join("note.txt")));
    assert!(!vyron_git::trust::allowed(&file));
    let _ = std::fs::remove_dir_all(home);
}

#[cfg(unix)]
#[test]
fn a_link_does_not_make_a_project_part_of_the_folder() {
    let (mut wb, home) = home("link");
    let dev = home.join("dev");
    std::fs::create_dir_all(home.join("plain")).unwrap();
    std::os::unix::fs::symlink(dev.join("clone"), home.join("plain/part")).unwrap();
    wb.state.trust(&home.join("plain"));
    wb.open_folder(home.join("plain"));
    assert!(!wb.is_held(&home.join("plain/b.txt")));
    assert!(wb.is_held(&home.join("plain/part/a.txt")));
    // Opened by the link, it is the project itself.
    wb.open_folder(home.join("plain/part"));
    assert!(wb.is_restricted());
    // The name of the folder trusted is what counts, not how it is written.
    wb.open_folder(home.join("plain/../plain"));
    assert!(!wb.is_restricted());
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn a_submodule_is_part_of_its_project() {
    let (mut wb, home) = home("part");
    let shop = home.join("dev/clone");
    let theme = shop.join("theme");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join(".git"), "gitdir: ../.git/modules/theme\n").unwrap();
    wb.state.trust(&shop);
    wb.open_folder(shop.clone());
    assert!(!wb.is_held(&theme.join("a.txt")));
    wb.open_folder(theme.clone());
    assert!(!wb.is_restricted(), "it does not ask again");
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn a_project_apart_stays_refused_once_its_tab_and_the_folder_are_closed() {
    let (mut wb, home) = home("tab");
    let dev = home.join("dev");
    let file = dev.join("clone/a.txt");
    wb.state.trust(&dev);
    wb.open_folder(dev.clone());
    wb.open_path(file.clone());
    wb.wait_until_idle();
    // Git answers no at once: it may be asked about the file itself.
    assert!(!vyron_git::trust::allowed(&file));
    let index = wb.active.unwrap();
    wb.close(index);
    assert!(wb.docs.is_empty());
    wb.close_folder();
    wb.open_path(file.clone());
    wb.wait_until_idle();
    assert!(wb.is_held(&file) && !wb.may_run_in(&file));
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn a_project_found_open_when_the_folder_above_is_trusted_is_refused() {
    let (mut wb, home) = home("then");
    let dev = home.join("dev");
    let file = dev.join("clone/a.txt");
    wb.open_folder(dev.clone());
    wb.open_path(file.clone());
    wb.wait_until_idle();
    assert!(wb.is_restricted());
    wb.trust_folder();
    let index = wb.active.unwrap();
    wb.close(index);
    wb.close_folder();
    assert!(wb.is_held(&file) && !vyron_git::trust::allowed(&file));
    assert!(!wb.is_held(&dev.join("note.txt")));
    let _ = std::fs::remove_dir_all(home);
}

/// Does what the refusal says about `file`: opens the folder it names, and
/// trusts it.
fn follow_the_advice(wb: &mut Workbench, file: &Path, wanted: &Path) {
    wb.message = None;
    assert!(!wb.may_run_in(file));
    let said = wb.message.take().map(|m| m.text).unwrap_or_default();
    let name = readable(wanted);
    let shown = wb.shown(wanted);
    let t = wb.strings();
    assert!(
        said == fill(t.trust_reopen, &[&name]) || said == fill(t.trust_apart, &[&shown]),
        "{said}\nnot of {name}"
    );
    wb.open_folder(wanted.to_path_buf());
    wb.trust_folder();
    assert!(!wb.is_held(file), "it was enough");
    wb.close_folder();
    assert!(!wb.is_held(file), "it stays so");
}

#[test]
fn the_folder_a_refusal_names_is_enough_to_unlock_the_file() {
    // Refused with the folder of projects that holds it: only its own trust
    // unlocks it.
    let (mut wb, home) = home("advice");
    let dev = home.join("dev");
    let clone = dev.join("clone");
    let file = clone.join("a.txt");
    wb.open_folder(dev.clone());
    wb.open_folder(clone.clone());
    wb.close_folder();
    follow_the_advice(&mut wb, &file, &clone);
    // The folder alone was refused, not the project.
    let other = dev.join("other/a.txt");
    follow_the_advice(&mut wb, &other, &dev.join("other"));
    // What is in no project of its own goes with the folder.
    follow_the_advice(&mut wb, &dev.join("note.txt"), &dev);
    let _ = std::fs::remove_dir_all(&home);

    // The home refused, with a folder of projects trusted inside, open.
    let (mut wb, home) = self::home("advice-home");
    let dev = home.join("dev");
    wb.open_folder(home.clone());
    wb.state.trust(&dev);
    wb.open_folder(dev.clone());
    assert!(!wb.is_restricted());
    let file = dev.join("clone/a.txt");
    follow_the_advice(&mut wb, &file, &dev.join("clone"));
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn in_the_restricted_folder_the_advice_is_the_banner_when_it_is_enough() {
    let (mut wb, home) = home("banner");
    let dev = home.join("dev");
    wb.open_folder(dev.clone());
    let t = wb.strings();
    let mut said = |file: PathBuf| {
        assert!(!wb.may_run_in(&file));
        wb.message.take().map(|m| m.text).unwrap_or_default()
    };
    assert_eq!(said(dev.join("note.txt")), t.trust_first);
    let file = dev.join("clone/a.txt");
    assert_eq!(said(file), fill(t.trust_apart, &[&"clone"]));
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn the_live_preview_asks_about_its_page() {
    let (mut wb, home) = home("page");
    let dev = home.join("dev");
    let page = dev.join("clone/index.html");
    std::fs::write(&page, "<script>alert(1)</script>").unwrap();
    wb.state.trust(&dev);
    wb.open_folder(dev.clone());
    wb.open_path(page.clone());
    wb.wait_until_idle();
    wb.run(vyron_core::CommandId::LivePreview);
    assert!(wb.files.live.is_none() && wb.app.open_url.is_none());
    // As the explorer shows it: the whole path would fill the status bar.
    let said = wb.message.take().map(|m| m.text);
    assert_eq!(said, Some(fill(wb.strings().trust_apart, &[&"clone"])));
    assert_eq!(wb.shown(&home), readable(&home), "elsewhere, all of it");
    wb.state.trust(&dev.join("clone"));
    wb.open_folder(dev);
    wb.run(vyron_core::CommandId::LivePreview);
    assert!(wb.files.live.is_some());
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn a_part_trusted_alone_says_its_repository_is_not() {
    let (mut wb, home) = home("mono");
    let mono = home.join("dev/clone");
    let part = mono.join("packages/a");
    std::fs::create_dir_all(&part).unwrap();
    wb.open_folder(mono.clone());
    assert!(wb.is_restricted());
    wb.open_folder(part.clone());
    wb.trust_folder();
    assert!(!wb.is_restricted());
    if !vyron_git::available() {
        return;
    }
    let start = Instant::now();
    while wb.git.state.held.is_none() && start.elapsed() < Duration::from_secs(20) {
        wb.git_tick(true);
        wb.git_poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(wb.git.state.held.as_deref(), Some(mono.as_path()));
    let said = wb.git_no_repo("usual");
    let mono_name = readable(&mono);
    assert_eq!(said, fill(wb.strings().git_repo_held, &[&mono_name]));
    // None is made inside the other one.
    wb.git_init();
    assert!(!part.join(".git").exists());
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn a_file_has_the_server_of_its_own_project_beside_one_not_trusted() {
    let (mut wb, home) = home("server");
    let dev = home.join("dev");
    // A repository without any file a server looks for.
    let script = dev.join("other/a.py");
    std::fs::write(&script, "x = 1\n").unwrap();
    wb.state.trust(&dev);
    wb.state.trust(&dev.join("other"));
    wb.open_folder(dev.clone());
    assert_eq!(wb.project_of(&script), Some(dev.join("other")));
    assert_eq!(wb.beside(&dev.join("other")), None);
    assert_eq!(wb.unserved(&script), None);
    // Right in the folder, the server would look into the clone.
    let loose = dev.join("a.py");
    std::fs::write(&loose, "x = 1\n").unwrap();
    assert_eq!(wb.project_of(&loose), None);
    assert_eq!(wb.beside(&dev), Some(dev.join("clone")));
    let why = fill(wb.strings().trust_beside, &[&"clone"]);
    assert_eq!(wb.unserved(&loose), Some(why.clone()));
    assert_eq!(wb.unserved(&script), None);
    wb.message = None;
    wb.tell_beside(&dev.join("clone"));
    assert_eq!(wb.message.take().map(|m| m.text), Some(why));
    wb.tell_beside(&dev.join("clone"));
    assert!(wb.message.is_none(), "said once");
    let _ = std::fs::remove_dir_all(home);
}
