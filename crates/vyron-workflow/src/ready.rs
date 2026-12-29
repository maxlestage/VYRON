//! Deliveries ready to be added to the file of a project: the commands of the
//! services that many use, written as the person would write them.
//!
//! Nothing here depends on a service, and none is ever asked anything: a
//! [`Ready`] is a text, that becomes a workflow of the project like another
//! once the person adds it. The project says which ones look like it, by the
//! files that these services read.

use crate::edit::{free, quoted};
use crate::file::{System, Workflow};
use std::path::{Path, PathBuf};
use vyron_core::Strings;
use vyron_core::i18n::fill;
use vyron_core::process;

/// A service, and what its own documentation says to type.
struct Known {
    name: &'static str,
    /// What it reads in a project, from its folder.
    signs: &'static [&'static str],
    program: &'static str,
    /// What follows the program. `{app}`: the name of the application there.
    args: &'static str,
    /// What follows it to put back the commit of the target; empty: only the
    /// person knows how.
    back: &'static str,
    /// The variable it takes a key from.
    key: Option<&'static str>,
}

/// The commit that is delivered, in a command of [`Known`].
const COMMIT: &str = "{commit}";

const KNOWN: [Known; 9] = [
    Known {
        name: "Cloudflare Workers",
        signs: &["wrangler.toml", "wrangler.jsonc", "wrangler.json"],
        program: "wrangler",
        args: "deploy",
        back: "",
        key: Some("CLOUDFLARE_API_TOKEN"),
    },
    Known {
        name: "Docker Compose",
        signs: &[
            "compose.yaml",
            "compose.yml",
            "docker-compose.yaml",
            "docker-compose.yml",
        ],
        program: "docker",
        args: "compose up --detach --build --wait",
        back: "",
        key: None,
    },
    Known {
        name: "Firebase",
        signs: &["firebase.json"],
        program: "firebase",
        args: "deploy --non-interactive",
        back: "",
        key: None,
    },
    Known {
        name: "Fly.io",
        signs: &["fly.toml"],
        program: "fly",
        args: "deploy --yes",
        back: "",
        key: Some("FLY_API_TOKEN"),
    },
    Known {
        name: "HOSTRIX",
        signs: &["hostrix.toml"],
        program: "hostrix",
        args: "deploy {app} --commit {commit} --wait",
        back: "deploy {app} --commit {commit} --wait",
        key: None,
    },
    Known {
        name: "Kubernetes",
        signs: &["kustomization.yaml", "kustomization.yml", "Kustomization"],
        program: "kubectl",
        args: "apply -k .",
        back: "",
        key: None,
    },
    Known {
        name: "Netlify",
        signs: &["netlify.toml"],
        program: "netlify",
        args: "deploy --prod",
        back: "",
        key: Some("NETLIFY_AUTH_TOKEN"),
    },
    Known {
        name: "Vercel",
        signs: &["vercel.json", ".vercel/project.json"],
        program: "vercel",
        args: "deploy --prod --yes",
        back: "",
        key: Some("VERCEL_TOKEN"),
    },
    Known {
        name: "SSH",
        signs: &[],
        program: "scp",
        args: "-r dist nora@server.example.com:/srv/{app}/",
        back: "",
        key: None,
    },
];

/// A delivery ready to be added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    /// The service, by its own name.
    pub name: &'static str,
    /// The file of the project that this service reads, when it has one.
    pub sign: Option<PathBuf>,
    /// The program it needs.
    pub program: &'static str,
    /// Whether the project brings that program itself.
    pub own: bool,
    /// Whether it is there, in the project or on this computer.
    pub there: bool,
    /// What is added to the file.
    pub text: String,
    /// The id of the workflow that it adds.
    pub id: String,
}

/// Those that this project could have, beside the workflows it has; first
/// those whose files are there.
pub fn ready(root: &Path, has: &[Workflow], t: &Strings) -> Vec<Ready> {
    let mut all: Vec<Ready> = KNOWN.iter().map(|one| one.ready(root, has, t)).collect();
    all.sort_by_key(|one| one.sign.is_none());
    all
}

impl Known {
    fn ready(&self, root: &Path, has: &[Workflow], t: &Strings) -> Ready {
        let sign = self.signs.iter().find(|sign| root.join(sign).is_file());
        // As npm puts it in a project, with a second name on Windows.
        let own = root.join("node_modules/.bin").join(self.program).exists();
        let there = own || process::which(self.program).is_some();
        let id = free("deploy", &|id| has.iter().any(|w| w.id == id));
        let back = free("undo", &|id| has.iter().any(|w| w.id == id));
        let taken = |name: &str| {
            let mut targets = has.iter().filter_map(|w| w.target.as_ref());
            targets.any(|target| target.name == name)
        };
        let target = free("production", &taken);
        let goes_back = !self.back.is_empty();
        let mut text = format!(
            "[[workflow]]\nid = {}\nname = {}\ntarget = {}\n",
            quoted(&id),
            quoted(&fill(t.dp_on, &[&self.name])),
            quoted(&target)
        );
        if goes_back {
            text.push_str(&format!("back = {}\n", quoted(&back)));
        }
        self.steps(&mut text, self.args, root, own, t);
        if goes_back {
            let name = fill(t.dp_off, &[&self.name]);
            let (id, name) = (quoted(&back), quoted(&name));
            text.push_str(&format!("\n[[workflow]]\nid = {id}\nname = {name}\n"));
            self.steps(&mut text, self.back, root, own, t);
        }
        Ready {
            name: self.name,
            sign: sign.map(PathBuf::from),
            program: self.program,
            own,
            there,
            text,
            id,
        }
    }

    /// The step that types this; or one for each way of naming a variable.
    fn steps(&self, text: &mut String, args: &str, root: &Path, own: bool, t: &Strings) {
        // Never brought from the Internet by the way.
        let through = if own { "npx --no -- " } else { "" };
        let args = args.replace("{app}", &app(root));
        let command = format!("{through}{} {args}", self.program);
        let unix = [System::Linux, System::MacOs];
        let ways: &[(&str, &[System], &str)] = match command.contains(COMMIT) {
            false => &[("send", &[], "")],
            true => &[
                ("send", &unix, "$VYRON_COMMIT"),
                ("send-windows", &[System::Windows], "%VYRON_COMMIT%"),
            ],
        };
        for (id, on, commit) in ways {
            let name = match on {
                [System::Windows] => format!("{} (Windows)", t.nv_send_yes),
                _ => t.nv_send_yes.to_owned(),
            };
            let (id, name) = (quoted(id), quoted(&name));
            text.push_str(&format!("\n[[workflow.step]]\nid = {id}\nname = {name}\n"));
            if !on.is_empty() {
                let on: Vec<String> = on.iter().map(|on| quoted(on.word())).collect();
                text.push_str(&format!("on = [{}]\n", on.join(", ")));
            }
            let command = command.replace(COMMIT, commit);
            text.push_str(&format!("run = {}\n", quoted(&command)));
            if let Some(key) = self.key {
                let why = fill(t.dp_key_line, &[&self.program]);
                text.push_str(&format!("# {why}\n# keys = [{}]\n", quoted(key)));
            }
        }
    }
}

impl Ready {
    /// The file with this after all it says; the rest as it was, to the byte.
    pub fn after(&self, file: &str) -> String {
        let end = if file.contains("\r\n") { "\r\n" } else { "\n" };
        let mut all = file.to_owned();
        if !all.is_empty() && !all.ends_with('\n') {
            all.push_str(end);
        }
        all.push_str(end);
        all.push_str(&self.text.replace('\n', end));
        all
    }
}

/// The name of the application: that of the folder, when a command can hold
/// it as it is.
fn app(root: &Path) -> String {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_lowercase();
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    match name.chars().all(plain) && !name.is_empty() && !name.starts_with('-') {
        true => name,
        false => "app".to_owned(),
    }
}

#[cfg(test)]
mod tests;
