//! With a real Neovim, when one is installed (skipped otherwise).

use std::time::{Duration, Instant};
use vyron_nvim::{Config, NeovideConfig, Neovim, find_program};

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

#[test]
fn a_real_neovim_with_a_configuration_written_for_neovide() {
    let Some(program) = find_program("", &NeovideConfig::default()) else {
        eprintln!("no nvim: skipped");
        return;
    };
    let dir = std::env::temp_dir().join(format!("vyron-nvim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let init = dir.join("init.lua");
    std::fs::write(
        &init,
        "vim.o.swapfile = false\n\
         vim.g.seen_neovide = vim.g.neovide and 'yes' or 'no'\n\
         if vim.g.neovide then\n  vim.o.guifont = 'Hack:h15'\n  vim.g.neovide_scale_factor = 1.25\nend\n",
    )
    .unwrap();
    let file = dir.join("notes.txt");
    std::fs::write(&file, "first line\nsecond line\n").unwrap();
    let mut nvim = Neovim::start(
        Config {
            program,
            args: vec![
                "-u".into(),
                init.display().to_string(),
                "-i".into(),
                "NONE".into(),
            ],
            cwd: Some(dir.clone()),
            files: Vec::new(),
            neovide: true,
            size: (40, 8),
        },
        || {},
    )
    .expect("nvim starts");
    wait(&mut nvim, "the first screen", |n| {
        n.screen().version > 0 && n.screen().width == 40
    });
    assert_eq!(nvim.screen().height, 8);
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
        n.screen().width == 30 && n.screen().height == 6
    });

    // Quitting, with a change not saved: Neovim asks, as in Neovide.
    nvim.quit();
    wait(&mut nvim, "the question", |n| {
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
