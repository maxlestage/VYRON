//! The program: `vyron-worker join`, then `vyron-worker work`.

use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use vyron_collaboration::client::{Place, Trouble};
use vyron_collaboration::proof::DeviceKey;
use vyron_collaboration::wire::Refusal;
use vyron_worker::settings::{self, FILE, PLACE};

const HELP: &str = "\
VYRON worker — runs the workflows of a team that wants them run elsewhere.

Usage: vyron-worker join FOLDER ADDRESS INVITATION NAME
                                     join the server, once, in a new folder
       vyron-worker work FOLDER      take what there is to do, until Ctrl+C
       vyron-worker --version | --help

An owner of the team gives the invitation, in the Team window of VYRON. The
worker then works only for the projects named in worker.toml, in its folder.
What they say to run is run with the rights of the account that starts it.
";

fn main() -> ExitCode {
    // This may be what puts up the wall around a step, and becomes that step.
    if let Some(code) = vyron_sandbox::instead(std::env::args_os().skip(1)) {
        return code;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args[..] {
        ["join", folder, address, invitation, name] => {
            join(Path::new(folder), address, invitation, name)
        }
        ["work", folder] => work(Path::new(folder)),
        ["--version" | "-V"] => {
            println!("VYRON worker {}", env!("CARGO_PKG_VERSION"));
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
            eprintln!("vyron-worker: {why}");
            ExitCode::FAILURE
        }
    }
}

fn join(folder: &Path, address: &str, invitation: &str, name: &str) -> Result<(), String> {
    let said = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
    if folder.join(PLACE).exists() {
        return Err(format!("{} joined a server already", folder.display()));
    }
    std::fs::create_dir_all(folder).map_err(|e| said(folder, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let alone = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(folder, alone).map_err(|e| said(folder, e))?;
    }
    let place = Place::parse(address).map_err(|why| words(why, address))?;
    let key = DeviceKey::new().map_err(|_| "a key could not be made")?;
    let account = place.join(invitation, name, name, &key);
    let account = account.map_err(|why| words(why, address))?;
    settings::keep(folder, &account, &key)?;
    settings::first(folder)?;
    println!(
        "{name} is a worker of “{}”. Name its projects in {}, then: vyron-worker work {}",
        account.called,
        folder.join(FILE).display(),
        folder.display()
    );
    Ok(())
}

fn words(why: Trouble, address: &str) -> String {
    match why {
        Trouble::BadAddress => format!("{address} is not the address of a server"),
        Trouble::InClear => format!("{address} is in clear: a worker joins a server in HTTPS"),
        Trouble::Refused(Refusal::Invitation) => {
            "this invitation was used, is over, or never was".to_owned()
        }
        Trouble::Unreachable => format!("{address} does not answer"),
        _ => format!("{address} refused"),
    }
}

fn work(folder: &Path) -> Result<(), String> {
    let client = settings::client(folder)?;
    let settings = settings::Settings::read(folder)?;
    println!(
        "a worker of “{}”, for {} project(s)",
        client.account().called,
        settings.project.len()
    );
    // This program puts up the wall around a step, where the system has one.
    let wall = match vyron_sandbox::possible() {
        Ok(()) if cfg!(target_os = "linux") => Some("/proc/self/exe".into()),
        Ok(()) => std::env::current_exe().ok(),
        Err(_) => None,
    };
    // Cut by Ctrl+C or by the system, the server says that its job is lost.
    let stop = AtomicBool::new(false);
    vyron_worker::work(folder, &client, wall.as_deref(), &stop, &mut |line| {
        println!("{line}");
    })
}
