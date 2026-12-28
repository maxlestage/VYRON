//! With a real Neovim, when one is installed (skipped otherwise).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vyron_nvim::{
    Config, LayerKind, MemoryClipboard, MouseButton, NeovideConfig, Neovim, find_program,
};

fn wait(nvim: &mut Neovim, what: &str, ok: impl Fn(&Neovim) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        nvim.poll();
        if ok(nvim) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!(
        "{what}: timed out; the screen is:\n{}",
        nvim.screen().text()
    );
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-nvim-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn start(dir: &std::path::Path, init: &str, clipboard: Option<MemoryClipboard>) -> Neovim {
    let program = find_program("", &NeovideConfig::default()).unwrap();
    let init_file = dir.join("init.lua");
    std::fs::write(&init_file, init).unwrap();
    Neovim::start(
        Config {
            program,
            args: vec![
                "-u".into(),
                init_file.display().to_string(),
                "-i".into(),
                "NONE".into(),
            ],
            cwd: Some(dir.to_path_buf()),
            neovide: true,
            size: (40, 12),
            clipboard: clipboard.map(|c| Box::new(c) as Box<dyn vyron_nvim::Clipboard>),
            // Its own folders: two Neovims creating ~/.local/share at once
            // stop at a question.
            env: ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"]
                .iter()
                .map(|k| (k.to_string(), dir.join(k).display().to_string()))
                .collect(),
            ..Default::default()
        },
        || {},
    )
    .expect("nvim starts")
}

/// A hidden buffer is a file Neovim has, until it is let go.
#[test]
fn all_the_files_of_the_buffers_are_told() {
    if find_program("", &NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let dir = folder("files");
    for name in ["one.txt", "two.txt"] {
        std::fs::write(dir.join(name), "text\n").unwrap();
    }
    let mut nvim = start(&dir, "vim.o.swapfile = false\nvim.o.hidden = true\n", None);
    let has = |n: &Neovim, names: &[&str]| {
        let mut files: Vec<_> = n.files().iter().filter_map(|f| f.file_name()).collect();
        files.sort();
        files == names
    };
    nvim.open(&dir.join("one.txt"));
    wait(&mut nvim, "the first file", |n| has(n, &["one.txt"]));
    nvim.input("ityped<Esc>");
    nvim.open(&dir.join("two.txt"));
    wait(&mut nvim, "both files", |n| has(n, &["one.txt", "two.txt"]));
    assert!(nvim.files().iter().all(|f| f.is_absolute()));
    // A terminal is not a file.
    nvim.input(":enew | terminal<CR>");
    wait(&mut nvim, "the terminal", |n| n.current_file().is_none());
    assert!(has(&nvim, &["one.txt", "two.txt"]));
    nvim.input("<C-\\><C-n>:bdelete! two.txt<CR>");
    // It only leaves a folder it is in.
    let cwd = |n: &Neovim| n.lua("return vim.fn.getcwd()").unwrap();
    let (sub, other) = (dir.join("sub"), dir.join("other"));
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let before = cwd(&nvim);
    nvim.leave(&sub, &other);
    assert_eq!(cwd(&nvim), before);
    nvim.cd(&sub);
    nvim.leave(&sub, &other);
    let now = cwd(&nvim);
    assert!(
        now.as_str().is_some_and(|dir| dir.ends_with("other")),
        "{now:?}"
    );
    wait(&mut nvim, "the hidden one alone", |n| has(n, &["one.txt"]));
    quit_without_saving(&mut nvim);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file that is only online has no text here: its empty buffer goes, and one
/// with something typed in it stays.
#[test]
fn the_empty_buffer_of_a_file_that_is_not_there_is_left() {
    if find_program("", &NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let home = folder("empty");
    let dir = home.clone();
    // Come to by a link, as every temporary folder of macOS is.
    #[cfg(unix)]
    let dir = {
        std::fs::create_dir(dir.join("real")).unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
        dir.join("link")
    };
    std::fs::write(dir.join("one.txt"), "text\n").unwrap();
    let mut nvim = start(&dir, "vim.o.swapfile = false\nvim.o.hidden = true\n", None);
    nvim.open(&dir.join("one.txt"));
    let away = dir.join("away.txt");
    let left = |nvim: &mut Neovim| {
        let start = Instant::now();
        loop {
            nvim.poll();
            if let [(file, stays)] = &nvim.take_left()[..] {
                assert!(file.ends_with("away.txt"), "{file:?}");
                return *stays;
            }
            assert!(start.elapsed() < Duration::from_secs(15), "no answer");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let shows =
        |name: &'static str| move |n: &Neovim| n.current_file().is_some_and(|f| f.ends_with(name));
    wait(&mut nvim, "the first file", shows("one.txt"));
    nvim.input(":e away.txt<CR>");
    wait(&mut nvim, "the file that is not there", shows("away.txt"));
    nvim.leave_empty(&away);
    assert!(!left(&mut nvim), "nothing was typed");
    wait(&mut nvim, "the file before", shows("one.txt"));
    assert_eq!(nvim.files().len(), 1);
    nvim.input(":e away.txt<CR>ityped<Esc>");
    wait(&mut nvim, "the text", |n| {
        n.screen().text().contains("typed")
    });
    nvim.leave_empty(&away);
    assert!(left(&mut nvim), "what was typed is kept");
    assert!(!away.exists());
    quit_without_saving(&mut nvim);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_buffer_as_it_was_read_is_left_when_its_text_is_of_no_use() {
    if find_program("", &NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let dir = folder("unchanged");
    let file = dir.join("large.txt");
    std::fs::write(dir.join("one.txt"), "text\n").unwrap();
    std::fs::write(&file, "it stands\nfor another\n").unwrap();
    let mut nvim = start(&dir, "vim.o.swapfile = false\nvim.o.hidden = true\n", None);
    nvim.open(&dir.join("one.txt"));
    let shows = |text: &'static str| move |n: &Neovim| n.screen().text().contains(text);
    wait(&mut nvim, "the first file", shows("text"));
    for (keys, stays) in [("", false), ("ityped<Esc>", true)] {
        nvim.input(&format!(":e large.txt<CR>{keys}"));
        let there = if stays { "typed" } else { "for another" };
        wait(&mut nvim, "the other file", shows(there));
        nvim.leave_unchanged(&file);
        let start = Instant::now();
        loop {
            nvim.poll();
            if let [(left, kept)] = &nvim.take_left()[..] {
                assert!(left.ends_with("large.txt"), "{left:?}");
                assert_eq!(*kept, stays, "{keys}");
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(15), "no answer");
            std::thread::sleep(Duration::from_millis(20));
        }
        if !stays {
            let one = |n: &Neovim| n.current_file().is_some_and(|f| f.ends_with("one.txt"));
            wait(&mut nvim, "the file before", one);
        }
    }
    let there = std::fs::read_to_string(&file).unwrap();
    assert_eq!(there, "it stands\nfor another\n");
    quit_without_saving(&mut nvim);
    let _ = std::fs::remove_dir_all(&dir);
}

fn quit_without_saving(nvim: &mut Neovim) {
    nvim.input("<Esc>:qa!<CR>");
    let start = Instant::now();
    while !nvim.exited() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "nvim did not exit"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_real_neovim_with_a_configuration_written_for_neovide() {
    if find_program("", &NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let dir = folder("neovide");
    let file = dir.join("notes.txt");
    std::fs::write(&file, "first line\nsecond line\n").unwrap();
    let mut nvim = start(
        &dir,
        "vim.o.swapfile = false\n\
         vim.g.seen_neovide = vim.g.neovide and 'yes' or 'no'\n\
         if vim.g.neovide then\n  vim.o.guifont = 'Hack:h15'\n  vim.g.neovide_scale_factor = 1.25\nend\n",
        None,
    );
    wait(&mut nvim, "the first screen", |n| {
        n.screen().version > 0 && n.screen().width() == 40
    });
    assert_eq!(nvim.screen().height(), 12);
    wait(&mut nvim, "the version", |n| n.version().is_some());

    // The configuration saw g:neovide, and its Neovide settings came through.
    assert_eq!(
        nvim.lua("return vim.g.seen_neovide").unwrap().as_str(),
        Some("yes")
    );
    assert_eq!(
        nvim.lua("return vim.g.vyron").unwrap().as_bool(),
        Some(true)
    );
    assert!(
        nvim.lua("return vim.g.neovide_channel_id")
            .unwrap()
            .as_u64()
            .is_some()
    );
    wait(&mut nvim, "the Neovide variables", |n| {
        n.var_f32("neovide_scale_factor") == Some(1.25)
    });
    wait(&mut nvim, "guifont", |n| {
        n.screen()
            .guifont()
            .is_some_and(|(_, size)| size == Some(15.0))
    });

    // Typing.
    nvim.input("ihello <lt>world><Esc>");
    wait(&mut nvim, "the typed text", |n| {
        n.screen().row_text(0) == "hello <world>"
    });

    // Opening a file.
    nvim.open(&file);
    wait(&mut nvim, "the file", |n| {
        n.screen().text().contains("second line")
    });
    wait(&mut nvim, "the current file", |n| {
        n.current_file().is_some_and(|f| f.ends_with("notes.txt"))
    });

    // Pasting, and the size.
    nvim.input("<Esc>G");
    nvim.paste("pasted\n");
    wait(&mut nvim, "the paste", |n| {
        n.screen().text().contains("pasted")
    });
    nvim.resize(30, 6);
    wait(&mut nvim, "the new size", |n| {
        n.screen().width() == 30 && n.screen().height() == 6
    });

    // Quitting, with a change not saved: Neovim asks, as in Neovide. The
    // question has the path of the file, long on some systems.
    nvim.resize(80, 12);
    wait(&mut nvim, "the room for the question", |n| {
        n.screen().width() == 80 && n.screen().height() == 12
    });
    nvim.quit();
    wait(&mut nvim, "the question", |n| {
        n.screen().text().contains("Save changes")
    });
    assert!(nvim.leaving());
    // Asked again meanwhile, the question is not answered by itself.
    nvim.quit();
    wait(&mut nvim, "the whole question", |n| {
        n.screen().text().trim_end().ends_with("(C)ancel:")
    });
    // Cancelled: it says that it stays, and takes keys as before.
    nvim.input("C");
    wait(&mut nvim, "Neovim stays", |n| !n.leaving());
    assert!(!nvim.exited());
    assert_eq!(nvim.lua("return vim.fn.mode()"), Ok("n".into()));
    nvim.quit();
    wait(&mut nvim, "the question again", |n| {
        n.screen().text().contains("Save changes")
    });
    // Do not save, neither the file nor the new buffer: one question each.
    let start = Instant::now();
    let mut answered = 0;
    while !nvim.exited() {
        nvim.poll();
        let screen = nvim.screen();
        if screen.text().trim_end().ends_with("(C)ancel:") && screen.version != answered {
            answered = screen.version;
            nvim.input("N");
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "nvim did not exit:\n{}",
            nvim.screen().text()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "first line\nsecond line\n",
        "not saved"
    );
}

#[test]
fn windows_floats_scrolling_the_clipboard_and_the_mouse_of_plugins() {
    if find_program("", &NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let dir = folder("grids");
    let file = dir.join("long.txt");
    let text: String = (1..=200).map(|n| format!("line {n}\n")).collect();
    std::fs::write(&file, &text).unwrap();
    let clipboard = MemoryClipboard(Arc::new(Mutex::new("from the computer\n".into())));
    let mut nvim = start(
        &dir,
        "vim.o.swapfile = false\nvim.o.mouse = 'a'\n",
        Some(clipboard.clone()),
    );
    wait(&mut nvim, "the first screen", |n| n.screen().width() == 40);
    nvim.open(&file);
    wait(&mut nvim, "the file", |n| {
        n.screen().text().contains("line 1")
    });

    // Each window has its own grid, placed on the global one.
    nvim.input(":vsplit<CR>");
    wait(&mut nvim, "two windows", |n| {
        n.screen()
            .layers()
            .iter()
            .filter(|l| l.kind == LayerKind::Window)
            .count()
            == 2
    });
    nvim.input(":only<CR>");
    wait(&mut nvim, "one window", |n| {
        n.screen()
            .layers()
            .iter()
            .filter(|l| l.kind == LayerKind::Window)
            .count()
            == 1
    });

    // Scrolling a window: the view gets what slides out.
    nvim.take_scrolls();
    nvim.input("<C-e><C-e><C-e>");
    wait(&mut nvim, "the scroll", |n| {
        n.screen().text().starts_with("line 4")
    });
    let scrolls = nvim.take_scrolls();
    let rows: i64 = scrolls.iter().map(|s| s.rows).sum();
    assert_eq!(rows, 3, "{scrolls:?}");
    assert!(scrolls[0].before.text().starts_with("line 1"));

    // A floating window of a plugin, above the text.
    nvim.lua(
        "local b = vim.api.nvim_create_buf(false, true)\n\
         vim.api.nvim_buf_set_lines(b, 0, -1, false, {'a float'})\n\
         vim.api.nvim_open_win(b, false, {relative='editor', row=2, col=5, width=12, height=1, border='single', zindex=60})",
    )
    .unwrap();
    wait(&mut nvim, "the float", |n| {
        n.screen()
            .layers()
            .iter()
            .any(|l| l.kind == LayerKind::Float && (l.row, l.col) == (2.0, 5.0))
    });
    assert!(nvim.screen().row_text(3).contains("│a float"));

    // The clipboard of the computer, through VYRON: "+y and "+p.
    assert_eq!(
        nvim.lua("return vim.g.clipboard.name").unwrap().as_str(),
        Some("VYRON")
    );
    nvim.input("gg\"+yy");
    wait(&mut nvim, "the copy", |n| {
        let _ = n;
        clipboard.0.lock().unwrap().as_str() == "line 1\n"
    });
    *clipboard.0.lock().unwrap() = "pasted from the computer".into();
    nvim.input("\"+P");
    wait(&mut nvim, "the paste", |n| {
        n.screen().text().contains("pasted from the computerline 1")
    });

    // A click on a cell of the window: the cursor goes there.
    nvim.input("<Esc>");
    let screen = nvim.screen();
    let target = screen.grid_at(4, 3);
    assert_ne!(target.0, 1, "a window, not the global grid");
    nvim.mouse(MouseButton::Left, "press", "", target);
    nvim.mouse(MouseButton::Left, "release", "", target);
    wait(&mut nvim, "the click", |n| {
        n.screen().cursor_on_screen() == (4.0, 3.0)
    });
    quit_without_saving(&mut nvim);
}

#[test]
fn a_neovim_already_running_as_neovide_server() {
    let Some(program) = find_program("", &NeovideConfig::default()) else {
        eprintln!("no nvim: skipped");
        return;
    };
    let dir = folder("server");
    // Neovim chooses its port and writes it: one chosen here could be taken by
    // another program before it listens.
    let said = dir.join("address");
    let tell =
        "call writefile([v:servername], 'address.new') | call rename('address.new', 'address')";
    let mut server = std::process::Command::new(program)
        .args(["--headless", "--clean", "-i", "NONE"])
        .args(["--listen", "127.0.0.1:0", "-c", tell])
        .current_dir(&dir)
        .envs(["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"].map(|k| (k, dir.join(k))))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("nvim --listen");
    let start = Instant::now();
    let address = loop {
        if let Ok(text) = std::fs::read_to_string(&said) {
            break text.trim().to_owned();
        }
        assert!(start.elapsed() < Duration::from_secs(15), "no address");
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut nvim = loop {
        match Neovim::start(
            Config {
                server: Some(address.clone()),
                neovide: true,
                size: (50, 10),
                ..Default::default()
            },
            || {},
        ) {
            Ok(nvim) => break nvim,
            Err(e) => {
                assert!(start.elapsed() < Duration::from_secs(15), "{e}");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    };
    assert!(nvim.remote());
    wait(&mut nvim, "the screen", |n| n.screen().width() == 50);
    wait(&mut nvim, "the version", |n| n.version().is_some());
    nvim.input("iremote text<Esc>");
    wait(&mut nvim, "the text", |n| {
        n.screen().text().contains("remote text")
    });
    // The commands of Neovide, and its API.
    assert_eq!(
        nvim.lua("return vim.fn.exists(':NeovideFocus')")
            .unwrap()
            .as_i64(),
        Some(2)
    );
    nvim.command("NeovideFocus");
    let start = Instant::now();
    let requests = loop {
        nvim.poll();
        let r = nvim.take_requests();
        if !r.is_empty() || start.elapsed() > Duration::from_secs(10) {
            break r;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(requests, [vyron_nvim::WindowRequest::Focus]);
    // Quitting only detaches: the server keeps its text.
    nvim.quit();
    assert!(nvim.exited());
    drop(nvim);
    assert!(server.try_wait().unwrap().is_none(), "still running");
    let _ = server.kill();
    let _ = server.wait();
}
