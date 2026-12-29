//! The program: `vyron-server init`, `serve`, and what its owner asks of it.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use vyron_server::settings::{FILE, FIRST, Settings};
use vyron_server::store::Store;
use vyron_server::{kept, serve};

const HELP: &str = "\
VYRON server — the server of a team that wants its own.

Usage: vyron-server init FOLDER NAME     make a new server in a new folder
       vyron-server serve FOLDER         answer, until Ctrl+C
       vyron-server invite FOLDER        an invitation for someone who runs it too
       vyron-server people FOLDER        who the server knows
       vyron-server remove FOLDER ID     take a person out, and their computers
       vyron-server copy FOLDER FILE     copy all it keeps to a new file, but what
                                         is in FOLDER/files: copy that after it
       vyron-server --version | --help

It answers this computer alone until server.toml, in its folder, says
otherwise. Log: VYRON_LOG=debug for details.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args[..] {
        ["init", folder, name] => init(Path::new(folder), name),
        ["serve", folder] => run(Path::new(folder)),
        ["invite", folder] => invite(Path::new(folder)),
        ["people", folder] => people(Path::new(folder)),
        ["remove", folder, person] => remove(Path::new(folder), person),
        ["copy", folder, file] => {
            open(Path::new(folder)).and_then(|store| store.copy_to(Path::new(file)))
        }
        ["--version" | "-V"] => {
            println!("VYRON server {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help" | "-h"] => {
            print!("{HELP}");
            Ok(())
        }
        _ => {
            eprint!("{HELP}");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("vyron-server: {why}");
            ExitCode::FAILURE
        }
    }
}

fn open(folder: &Path) -> Result<Store, String> {
    Store::open(&kept(folder))
}

/// Makes the folder of a server: only its owner reads it.
fn init(folder: &Path, name: &str) -> Result<(), String> {
    let said = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
    match std::fs::read_dir(folder).map(|mut there| there.next().is_some()) {
        Ok(true) => return Err(format!("{} is not empty", folder.display())),
        Ok(false) => {}
        Err(_) => std::fs::create_dir_all(folder).map_err(|e| said(folder, e))?,
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let alone = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(folder, alone).map_err(|e| said(folder, e))?;
    }
    Store::create(&kept(folder), name)?;
    let settings: PathBuf = folder.join(FILE);
    std::fs::write(&settings, FIRST).map_err(|e| said(&settings, e))?;
    println!("{}: ready", folder.display());
    invite(folder)
}

/// An invitation to run the server: it goes to the standard output, for its
/// owner alone.
fn invite(folder: &Path) -> Result<(), String> {
    let given = open(folder)?.invite_admin();
    let given = given.map_err(|_| "the invitation could not be written")?;
    println!(
        "Give this invitation to who runs the server, once, within a week:\n\n    {}\n",
        given.invitation
    );
    Ok(())
}

fn people(folder: &Path) -> Result<(), String> {
    let people = open(folder)?.people();
    let people = people.map_err(|_| "what the server keeps could not be read")?;
    for one in people {
        let runs = if one.admin { ", runs the server" } else { "" };
        println!(
            "{}  {}, {} computer(s){runs}",
            one.person, one.name, one.devices
        );
    }
    Ok(())
}

fn remove(folder: &Path, person: &str) -> Result<(), String> {
    use vyron_collaboration::wire::Refusal;
    let id = person
        .parse()
        .map_err(|_| format!("{person} is not one of: vyron-server people"))?;
    match open(folder)?.remove_person(id) {
        Ok(()) => {
            println!("{person} is out, with their computers");
            Ok(())
        }
        Err(Refusal::Missing) => Err(format!("{person} is not there")),
        Err(Refusal::Last) => Err("a team would have no owner left: give it another first".into()),
        Err(_) => Err("nothing was changed; the log says why".into()),
    }
}

fn run(folder: &Path) -> Result<(), String> {
    let filter = tracing_subscriber::EnvFilter::try_from_env("VYRON_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    let settings = Settings::read(folder)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let secure = settings.certificate.is_some();
    let told = move |at| {
        let scheme = if secure { "https" } else { "http" };
        tracing::info!("answering at {scheme}://{at}");
    };
    runtime.block_on(serve(folder, &settings, told, stopped()))
}

/// Ends when the owner, or the system, asks the server to stop.
async fn stopped() {
    let interrupted = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut asked) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = interrupted => {}
                _ = asked.recv() => {}
            }
            return;
        }
    }
    // Without a way to hear it, the server goes on.
    if interrupted.await.is_err() {
        std::future::pending::<()>().await;
    }
}
