//! VYRON — The IDE that understands your code.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod author;
mod dialogs;
mod icon;
mod logging;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod notice;
#[cfg(feature = "rehearsal")]
mod rehearsal;
#[cfg(target_os = "linux")]
mod system_look;

use eframe::egui;
use std::process::ExitCode;
use std::time::Duration;
use vyron_core::log::LogBuffer;
use vyron_core::origin::{self, Origin};
use vyron_extensions::signature;
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench};

/// The memory of VYRON. The one of the C library of Linux keeps what each
/// thread let go: every large reading of a project, made in the background,
/// left some more.
#[cfg(target_os = "linux")]
#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The commit this program is built from, as `build.rs` found it; an empty
/// one is not known.
const COMMIT: Origin = Origin {
    commit: env!("VYRON_BUILT_COMMIT"),
    date: env!("VYRON_BUILT_DATE"),
    // Not given by the CI: read from the folder it was built in.
    local: !matches!(env!("VYRON_BUILT_GIVEN").as_bytes(), b"true"),
};

/// How long the programs asked to leave have to do so as VYRON closes: a
/// debugger with the program it runs, the language servers.
const LEAVING: Duration = Duration::from_secs(1);

/// How long a debugger may take to let go of a program that ran before it:
/// stopped short, it would take that program with it.
const LETTING_GO: Duration = Duration::from_secs(10);

/// How long the last program debugged may take to stop as VYRON closes: its
/// debugger has two seconds to do it, then goes.
const CLEANING: Duration = Duration::from_secs(3);

struct App {
    workbench: Workbench,
    /// Dropped after the workbench, which asks them to leave.
    _programs: Programs,
}

/// The programs VYRON started, stopped with the window on macOS: Cmd+Q ends
/// VYRON there, without a return to `main`.
struct Programs;

impl Drop for Programs {
    fn drop(&mut self) {
        if cfg!(target_os = "macos") {
            vyron_ui::debug::let_go(LETTING_GO);
            vyron_core::process::finish(LEAVING);
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.workbench.logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.workbench.frame_took(frame.info().cpu_usage);
        self.workbench.ui(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.workbench.clear_color()
    }
}

/// What asks whether the desktop is dark or light. On Linux only: the other
/// systems tell it to the window.
fn desktop() -> Option<vyron_ui::AskDesktop> {
    #[cfg(target_os = "linux")]
    return Some(std::sync::Arc::new(system_look::of_desktop));
    #[cfg(not(target_os = "linux"))]
    None
}

/// What tells the desktop that a long work is over, besides the button of the
/// window and its title.
fn tell() -> Option<vyron_ui::TellDesktop> {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    return Some(std::sync::Arc::new(notice::tell));
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    None
}

/// This program, which puts up a wall around a command when the system has
/// one. On Linux, the one that runs, even once an update replaced its file.
fn wall() -> Option<std::path::PathBuf> {
    match vyron_sandbox::possible() {
        Ok(()) if cfg!(target_os = "linux") => Some("/proc/self/exe".into()),
        // The one an update puts there knows how to do it as well.
        Ok(()) => std::env::current_exe().ok(),
        Err(lack) => {
            tracing::debug!("no wall around the commands of the agent here: {lack:?}");
            None
        }
    }
}

/// Says what a command did, or why it did not.
fn done(result: Result<String, String>) -> ExitCode {
    match result {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    // Before anything else: this may not be the editor, but what puts up the
    // wall around a command of the agent, and becomes that command.
    if let Some(code) = vyron_sandbox::instead(std::env::args_os().skip(1)) {
        return code;
    }
    // Nor when `ssh` starts it to ask the person something: the window that
    // is open has the question.
    if let Some(code) = vyron_ssh::ask::instead(std::env::args_os().skip(1)) {
        return code;
    }
    // Nor when an external agent starts it to ask what VYRON understands of
    // the project it works on.
    if let Some(code) = vyron_ui::lend::instead(std::env::args_os().skip(1)) {
        return code;
    }
    // The version asked, the log, a crash report say it.
    origin::set(COMMIT);
    // A program of a rehearsal of a release is not an editor.
    #[cfg(feature = "rehearsal")]
    if let Some(code) = rehearsal::instead(std::env::args_os().skip(1)) {
        return code;
    }
    let paths = match args::parse(std::env::args_os().skip(1)) {
        Ok(args::Action::Run(paths)) => paths,
        Ok(args::Action::Help) => {
            print!("{}", args::HELP);
            return ExitCode::SUCCESS;
        }
        Ok(args::Action::Version) => {
            println!("{} {}", vyron_core::NAME, origin::version());
            return ExitCode::SUCCESS;
        }
        Ok(args::Action::NewExtension(folder, kind)) => {
            return done(author::create(&folder, kind));
        }
        Ok(args::Action::Build(folder)) => return done(author::build(&folder)),
        Ok(args::Action::Publish { folder, catalog }) => {
            return done(author::publish(&folder, &catalog));
        }
        Ok(args::Action::Withdraw { id, catalog, why }) => {
            return done(author::withdraw(&id, &catalog, &why));
        }
        Ok(args::Action::Check { folder, catalog }) => {
            return done(author::check(&folder, catalog.as_deref()));
        }
        Ok(args::Action::Try {
            folder,
            command,
            file,
        }) => {
            return match author::try_out(&folder, command.as_deref(), file.as_deref()) {
                Ok(text) => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                Err(e) => done(Err(e)),
            };
        }
        Ok(args::Action::NewKey(file)) => {
            return done(signature::new_key(&file).map(|key| {
                let file = file.display();
                format!("your key is in {file}: keep a copy, never give it\nto publish: {key}")
            }));
        }
        Ok(args::Action::Sign { folder, key }) => {
            return done(
                signature::sign_folder(&folder, &key)
                    .map(|(key, file)| format!("{}: signed with the key {key}", file.display())),
            );
        }
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let settings = Paths::system();
    if let Some(paths) = &settings {
        vyron_core::crash::install(paths.logs.clone());
    }
    let log = LogBuffer::default();
    logging::init(&log, settings.as_ref());
    // What an update left behind: the old program, on Windows.
    vyron_ui::updates::clean_after_update();
    tracing::info!(
        "{} {} — {}",
        vyron_core::NAME,
        origin::version(),
        std::env::consts::OS
    );
    if settings.is_none() {
        tracing::warn!("no settings folder on this system: the settings are kept in memory");
    }
    let (folder, files) = args::split(paths);

    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(vyron_core::NAME)
            .with_app_id("vyron")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([640.0, 420.0])
            .with_icon(icon::icon()),
        persist_window: true,
        ..Default::default()
    };
    let result = eframe::run_native(
        vyron_core::NAME,
        native,
        Box::new(move |_cc| {
            let workbench = Workbench::new(Options {
                paths: settings,
                log,
                dialogs: Box::new(dialogs::SystemDialogs),
                folder,
                files,
                // The keys of the providers in the keychain of the system,
                // when there is one; else in keys.toml.
                vault: Some(std::sync::Arc::new(vyron_settings::SystemVault)),
                // That of VYRON, or VYRON_CATALOG.
                catalog: None,
                reach: None,
                // The releases of VYRON on GitHub, or VYRON_UPDATES.
                updates: Some(vyron_ui::updates::Updates::here()),
                // A folder opened the first time runs nothing until it is
                // trusted.
                trust_folders: true,
                wall: wall(),
                desktop: desktop(),
                tell: tell(),
                // The one of this computer.
                docker: None,
            });
            Ok(Box::new(App {
                workbench,
                _programs: Programs,
            }))
        }),
    );
    // The window is closed: the threads that stop the programs end with
    // `main`, and nothing must be left running.
    vyron_ui::debug::let_go(LETTING_GO);
    vyron_core::process::finish(LEAVING);
    // The threads that clean after the debugger end with `main`.
    vyron_ui::debug::finish(CLEANING);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("the window could not open: {e}");
            eprintln!("VYRON: the window could not open: {e}");
            ExitCode::FAILURE
        }
    }
}
