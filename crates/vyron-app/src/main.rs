//! VYRON — The IDE that understands your code.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod dialogs;
mod icon;
mod logging;
#[cfg(feature = "rehearsal")]
mod rehearsal;

use eframe::egui;
use std::process::ExitCode;
use vyron_core::log::LogBuffer;
use vyron_core::origin::{self, Origin};
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench};

/// The commit this program is built from, as `build.rs` found it; an empty
/// one is not known.
const COMMIT: Origin = Origin {
    commit: env!("VYRON_BUILT_COMMIT"),
    date: env!("VYRON_BUILT_DATE"),
    // Not given by the CI: read from the folder it was built in.
    local: !matches!(env!("VYRON_BUILT_GIVEN").as_bytes(), b"true"),
};

struct App {
    workbench: Workbench,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.workbench.frame_took(frame.info().cpu_usage);
        self.workbench.ui(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.workbench.clear_color()
    }
}

fn main() -> ExitCode {
    // First: the version asked, the log, a crash report say it.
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
                // The releases of VYRON on GitHub, or VYRON_UPDATES.
                updates: Some(vyron_ui::updates::Updates::here()),
                // A folder opened the first time runs nothing until it is
                // trusted.
                trust_folders: true,
            });
            Ok(Box::new(App { workbench }))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("the window could not open: {e}");
            eprintln!("VYRON: the window could not open: {e}");
            ExitCode::FAILURE
        }
    }
}
