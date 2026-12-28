//! What a program may read behind the wall: the system, and the tools the
//! person installed in their own folder, never the rest of it.

use crate::{Network, Person};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The programs of the system, and what all of them read. Not `/proc`: it
/// holds the variables and the arguments of the other programs of the person,
/// a key among them, and nothing stops them from being read there.
#[cfg(not(target_os = "macos"))]
const SYSTEM: &[&str] = &[
    "/bin",
    "/etc",
    "/gnu/store",
    "/lib",
    "/lib32",
    "/lib64",
    "/nix/store",
    "/opt",
    "/proc/cpuinfo",
    "/proc/filesystems",
    "/proc/loadavg",
    "/proc/meminfo",
    "/proc/stat",
    "/proc/sys",
    "/proc/uptime",
    "/proc/version",
    "/run/current-system",
    // Where the addresses of the servers of names are, on many systems.
    "/run/systemd/resolve/resolv.conf",
    "/run/systemd/resolve/stub-resolv.conf",
    "/sbin",
    "/sys",
    "/usr",
];

/// The same on macOS, told part by part. `/System` whole would give all the
/// files of the person, which are also in `/System/Volumes/Data`; `/Library`
/// holds keys, and the `var` of Homebrew the files of its databases.
#[cfg(target_os = "macos")]
const SYSTEM: &[&str] = &[
    "/bin",
    "/sbin",
    "/usr/bin",
    "/usr/lib",
    "/usr/libexec",
    "/usr/sbin",
    "/usr/share",
    "/System/Cryptexes",
    "/System/DriverKit",
    "/System/Library",
    "/System/Volumes/Preboot/Cryptexes",
    "/System/iOSSupport",
    "/Applications/Xcode.app",
    "/Library/Apple",
    "/Library/Developer",
    "/Library/Fonts",
    "/Library/Frameworks",
    "/Library/Java",
    "/Library/Perl",
    // Without it, the tools of Xcode ask for its license again.
    "/Library/Preferences/com.apple.dt.Xcode.plist",
    "/Library/Ruby",
    "/nix/store",
    "/private/etc",
    "/private/var/db/dyld",
    "/private/var/db/oah",
    "/private/var/db/timezone",
    // Which shell `/bin/sh` is, and which Xcode is used.
    "/private/var/select",
    "/private/var/db/xcode_select_link",
];

/// Where Homebrew and MacPorts keep the programs they install, and what of it
/// is read.
#[cfg(target_os = "macos")]
const ADDED: (&[&str], &[&str]) = (
    &["/opt/homebrew", "/opt/local", "/usr/local"],
    &[
        "Caskroom",
        "Cellar",
        "Frameworks",
        "Homebrew/Library",
        "Library",
        "bin",
        "etc",
        "go",
        "include",
        "lib",
        "libexec",
        "opt",
        "sbin",
        "share",
    ],
);

/// A tool kept in the folder of the person.
struct Tool {
    /// Its folder there.
    folder: &'static str,
    /// The variable that says it is elsewhere, and that is given to find it
    /// from a home that is not the one of the person.
    var: Option<&'static str>,
    /// What is read of it; all of it when there is none. Told part by part
    /// for a tool that keeps a key next to its programs.
    parts: &'static [&'static str],
}

/// The names of the settings of Cargo.
const CONFIGS: [&str; 2] = ["config.toml", "config"];

const TOOLS: &[Tool] = &[
    tool(".rustup", Some("RUSTUP_HOME"), &[]),
    // Not `credentials.toml`.
    tool(".cargo", Some("CARGO_HOME"), &["bin", "git", "registry"]),
    tool("go", None, &["bin"]),
    tool("go/pkg/mod", Some("GOMODCACHE"), &[]),
    tool(".nvm", Some("NVM_DIR"), &[]),
    tool(".fnm", None, &[]),
    tool(".local/share/fnm", Some("FNM_DIR"), &[]),
    tool(".volta", Some("VOLTA_HOME"), &[]),
    tool(".bun", Some("BUN_INSTALL"), &["bin"]),
    tool(".deno", Some("DENO_INSTALL"), &["bin"]),
    tool(".pyenv", Some("PYENV_ROOT"), &[]),
    tool(".rbenv", Some("RBENV_ROOT"), &[]),
    tool(".asdf", Some("ASDF_DATA_DIR"), &[]),
    tool(".local/share/mise", Some("MISE_DATA_DIR"), &[]),
    tool(".sdkman", Some("SDKMAN_DIR"), &["candidates"]),
    tool(".local", Some("PYTHONUSERBASE"), &["bin", "lib"]),
    // Not `credentials`.
    tool(".local/share/uv", None, &["python", "tools"]),
    tool(".local/share/pipx", None, &["venvs"]),
    // Where macOS has them.
    tool("Library/Java/JavaVirtualMachines", None, &[]),
    tool("Library/Python", None, &[]),
    tool("Library/pnpm", Some("PNPM_HOME"), &[]),
    tool(
        ".dotnet",
        Some("DOTNET_ROOT"),
        &["host", "sdk", "shared", "packs", "dotnet"],
    ),
];

const fn tool(
    folder: &'static str,
    var: Option<&'static str>,
    parts: &'static [&'static str],
) -> Tool {
    Tool { folder, var, parts }
}

/// The variables of the tools that fill their folder with what they download:
/// with the network, they do it in the home behind the wall.
const FILLED: &[&str] = &["CARGO_HOME", "GOMODCACHE"];

/// The variables that name the certificates of a network that has its own,
/// that of a company for example.
pub(crate) const CERTIFICATES: &[&str] = &[
    "SSL_CERT_FILE",
    "CARGO_HTTP_CAINFO",
    "CURL_CA_BUNDLE",
    "GIT_SSL_CAINFO",
    "NODE_EXTRA_CA_CERTS",
    "PIP_CERT",
    "REQUESTS_CA_BUNDLE",
];

/// What was found.
#[derive(Default)]
pub(crate) struct Found {
    /// The files and folders to read.
    pub(crate) folders: Vec<PathBuf>,
    /// The variables that say where the tools are.
    pub(crate) env: Vec<(&'static str, OsString)>,
}

pub(crate) fn of(person: &Person, network: Network) -> Found {
    let mut found = Found::default();
    let home = person.home;
    // A system folder that holds the folder of the person would give it whole.
    let mut read = |path: PathBuf| {
        if !home.starts_with(&path) && !found.folders.contains(&path) && path.exists() {
            found.folders.push(path);
        }
    };
    for path in SYSTEM {
        read(path.into());
    }
    #[cfg(target_os = "macos")]
    for place in ADDED.0 {
        for part in ADDED.1 {
            read(Path::new(place).join(part));
        }
    }
    for tool in TOOLS {
        let said = tool.var.and_then(person.var).map(PathBuf::from);
        let folder = match said {
            Some(folder) if folder.is_absolute() => folder,
            _ => home.join(tool.folder),
        };
        if !folder.is_dir() {
            continue;
        }
        if tool.parts.is_empty() {
            read(folder.clone());
        }
        for part in tool.parts {
            read(folder.join(part));
        }
        if tool.folder == ".cargo" {
            // Cargo reads it for any project below the folder of the person,
            // the copy among them, and stops when it cannot.
            for name in CONFIGS {
                let config = folder.join(name);
                if holds_no_key(&config) {
                    read(config);
                }
            }
        }
        if let Some(var) = tool.var
            && !(network == Network::Computer && FILLED.contains(&var))
        {
            found.env.push((var, folder.into()));
        }
    }
    if network == Network::Computer {
        for file in CERTIFICATES.iter().filter_map(|name| (person.var)(name)) {
            let file = PathBuf::from(file);
            if file.is_absolute() && holds_certificates(&file) {
                read(file);
            }
        }
    }
    // Another folder of programs the person added.
    let path = (person.var)("PATH").unwrap_or_default();
    for folder in std::env::split_paths(&path) {
        if folder.is_absolute() && holds_programs(&folder, home) {
            found.folders.push(folder);
        }
    }
    found.folders.sort();
    found.folders.dedup();
    if network == Network::Own {
        // Told at once, rather than after a search on a network that is not
        // there.
        for (name, value) in [
            ("CARGO_NET_OFFLINE", "true"),
            ("GOPROXY", "off"),
            ("GOTOOLCHAIN", "local"),
        ] {
            found.env.push((name, value.into()));
        }
    }
    found
}

/// The settings Cargo reads in each folder above a project, and stops at when
/// it cannot. One that holds a key stays outside.
pub(crate) fn above(root: &Path) -> Vec<PathBuf> {
    let folders = root.ancestors().skip(1).map(|above| above.join(".cargo"));
    let files = folders.flat_map(|folder| CONFIGS.map(|name| folder.join(name)));
    files.filter(|file| holds_no_key(file)).collect()
}

/// Whether a file can be read behind the wall: a word that goes with a key
/// keeps it out.
fn holds_no_key(file: &Path) -> bool {
    std::fs::read_to_string(file).is_ok_and(|text| {
        let text = text.to_lowercase();
        !["token", "secret", "password", "credential"]
            .iter()
            .any(|word| text.contains(word))
    })
}

/// Whether a file holds certificates and nothing else: a key can be in the
/// same file as its own.
fn holds_certificates(file: &Path) -> bool {
    std::fs::read_to_string(file).is_ok_and(|text| {
        let mut parts = text.split("-----BEGIN ").skip(1).peekable();
        parts.peek().is_some()
            && parts.all(|part| {
                part.starts_with("CERTIFICATE-----") || part.starts_with("TRUSTED CERTIFICATE-----")
            })
    })
}

/// Whether a folder of `PATH` is one of programs, not one that holds the
/// files of the person as well: its name says so.
fn holds_programs(folder: &Path, home: &Path) -> bool {
    !home.starts_with(folder)
        && folder
            .file_name()
            .is_some_and(|name| name == "bin" || name == "sbin" || name == "shims")
        && folder.is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of a person, with these files; gone when it is dropped.
    struct Home(PathBuf);

    impl Home {
        fn with(name: &str, files: &[(&str, &str)]) -> Home {
            let dir = std::env::temp_dir()
                .join(format!("vyron-sandbox-tools-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            for (path, text) in files {
                let path = dir.join(path);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
            Home(dir)
        }

        /// What is read of it, and the variables.
        fn found(&self, vars: &[(&str, &Path)], network: Network) -> (Vec<String>, Found) {
            let var = |name: &str| {
                let found = vars.iter().find(|(n, _)| *n == name);
                found.map(|(_, value)| value.as_os_str().to_owned())
            };
            let found = of(
                &Person {
                    home: &self.0,
                    var: &var,
                },
                network,
            );
            let own = found
                .folders
                .iter()
                .filter_map(|p| p.strip_prefix(&self.0).ok());
            let own = own
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .collect();
            (own, found)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_tools_are_read_never_the_keys_beside_them() {
        let home = Home::with(
            "keys",
            &[
                (".cargo/bin/cargo", ""),
                (".cargo/credentials.toml", "demo"),
                (".cargo/config.toml", "[build]\njobs = 2\n"),
                (".cargo/registry/a", ""),
                (".local/share/uv/credentials/a", "demo"),
                (".local/share/uv/python/a", ""),
                (".local/share/keyrings/a", "demo"),
                (".nvm/versions/a", ""),
                (".ssh/id_demo", "demo"),
                ("Documents/a.txt", "demo"),
                ("work/bin/tool", ""),
                ("notes/a.txt", "demo"),
            ],
        );
        let at = |p: &str| home.0.join(p);
        let path = std::env::join_paths([at("work/bin"), at("notes"), home.0.clone()]).unwrap();
        let (read, found) = home.found(&[("PATH", Path::new(&path))], Network::Own);
        assert_eq!(
            read,
            [
                ".cargo/bin",
                ".cargo/config.toml",
                ".cargo/registry",
                ".local/share/uv/python",
                ".nvm",
                "work/bin",
            ]
        );
        assert!(found.env.contains(&("CARGO_HOME", at(".cargo").into())));
        assert!(found.env.contains(&("GOPROXY", "off".into())));
    }

    #[test]
    fn a_setting_that_holds_a_key_stays_outside() {
        let home = Home::with(
            "config",
            &[(".cargo/config.toml", "[registry]\ntoken = \"demo\"\n")],
        );
        let (read, _) = home.found(&[], Network::Own);
        assert_eq!(read, [""; 0]);
    }

    #[test]
    fn the_settings_above_a_project_are_read_without_their_keys() {
        let home = Home::with(
            "above",
            &[
                ("dev/.cargo/config.toml", "[profile.dev]\ndebug = 0\n"),
                (".cargo/config", "[registry]\ntoken = \"demo\"\n"),
                ("dev/shop/.cargo/config.toml", ""),
            ],
        );
        let found = above(&home.0.join("dev/shop"));
        let ours: Vec<_> = found.iter().filter(|f| f.starts_with(&home.0)).collect();
        assert_eq!(ours, [&home.0.join("dev/.cargo/config.toml")]);
    }

    #[test]
    fn a_tool_kept_elsewhere_is_found() {
        let home = Home::with("elsewhere", &[("mine/rust/toolchains/a", "")]);
        let rust = home.0.join("mine/rust");
        let (read, found) = home.found(&[("RUSTUP_HOME", &rust)], Network::Own);
        assert_eq!(read, ["mine/rust"]);
        assert!(found.env.contains(&("RUSTUP_HOME", rust.into())));
    }

    #[test]
    fn the_certificates_of_a_company_are_read_with_the_network() {
        let one = "-----BEGIN CERTIFICATE-----\ndemo\n-----END CERTIFICATE-----\n";
        let both = format!("{one}-----BEGIN PRIVATE KEY-----\ndemo\n-----END PRIVATE KEY-----\n");
        let files = [
            ("mine/ca.pem", one),
            ("mine/both.pem", &both),
            ("a", "demo"),
        ];
        let home = Home::with("certificates", &files);
        let vars = [
            ("SSL_CERT_FILE", home.0.join("mine/ca.pem")),
            ("PIP_CERT", home.0.join("mine/both.pem")),
            ("CURL_CA_BUNDLE", home.0.join("a")),
        ];
        let vars = vars.each_ref().map(|(name, file)| (*name, file.as_path()));
        assert_eq!(home.found(&vars, Network::Computer).0, ["mine/ca.pem"]);
        assert_eq!(home.found(&vars, Network::Own).0, [""; 0]);
    }

    #[test]
    fn with_the_network_what_is_downloaded_goes_behind_the_wall() {
        let home = Home::with("network", &[(".cargo/bin/a", ""), (".rustup/a", "")]);
        let (_, found) = home.found(&[], Network::Computer);
        let names: Vec<_> = found.env.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["RUSTUP_HOME"]);
    }
}
