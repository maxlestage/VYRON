//! The container of a copy of the project: that of the project as it is now,
//! with what was installed in it, but for the project itself. It has the copy
//! in its place, and nothing else of this computer: no other folder, no
//! volume, no right that was added. It goes with the mission it is for.

use super::{
    Asked, COPY, Docker, Fault, GROUP, Inside, OfPodman, PROJECT, Phase, last_lines, owner, words,
};
use crate::description::bind;
use crate::run::{Joined, said};
use crate::tools::People;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use vyron_core::process::{self, Entered, Room, Tie, no_window, plain};
use vyron_platform_core::TaskId;

/// How long it has to start.
const STARTS: Duration = Duration::from_secs(60);
/// How long its `docker` has to go once the container is gone.
const GRACE: Duration = Duration::from_secs(5);

/// What it does: it waits for the end of what it hears. When VYRON goes, even
/// killed, it hears it.
const HEARS: &str = "exec cat >/dev/null";

/// The images are made one at a time: one that nothing uses yet looks like
/// one left behind.
static MAKING: Mutex<()> = Mutex::new(());

/// The container of a copy.
#[derive(Debug)]
pub(crate) struct Twin {
    joined: Joined,
    image: String,
    /// The number of the person here, there: what is written in the copy is
    /// given back to them.
    person: Option<String>,
    /// Its `docker`, until it is taken away.
    held: Mutex<Option<(Child, Tie)>>,
}

impl Docker {
    /// Makes that of `copy`, a copy of the project this container has.
    pub(crate) fn twin(
        &self,
        inside: &Inside,
        copy: &Path,
        stop: &AtomicBool,
    ) -> Result<Twin, Fault> {
        let _alone = MAKING.lock().unwrap_or_else(PoisonError::into_inner);
        self.clear_twins();
        let mark = TaskId::random().map_err(|e| Fault::Silent(e.to_string()))?;
        let name = format!("vyron-twin-{mark}");
        let networks = self.networks(&inside.id, stop)?;
        let mut asked = words(&["commit", "--pause=false"]);
        // It is not that of the project, nor one of Compose.
        for label in [PROJECT, GROUP] {
            asked.extend(["--change".into(), format!("LABEL {label}=")]);
        }
        asked.extend(["--change".into(), format!("LABEL {COPY}=yes")]);
        asked.extend([inside.id.clone(), name.clone()]);
        let asked = Asked {
            limit: None,
            ..Asked::new(asked)
        };
        self.answer_of(asked, stop)?.map_err(Fault::Silent)?;
        let made = self.twin_of(inside, copy, (&name, &networks), stop);
        if made.is_err() {
            let _ = self.short(&["image", "rm", &name]);
        }
        made
    }

    fn twin_of(
        &self,
        inside: &Inside,
        copy: &Path,
        (name, networks): (&str, &[String]),
        stop: &AtomicBool,
    ) -> Result<Twin, Fault> {
        let user = words(&["image", "inspect", "--format", "vyron {{.Config.User}}"]);
        let user = self.answer([user, vec![name.into()]].concat(), stop)?;
        let user = user.map_err(Fault::Silent)?;
        let user = user.lines().find_map(|l| l.strip_prefix("vyron "));
        let user = user.filter(|u| !u.is_empty()).unwrap_or("root");
        let people = People {
            container: user.to_owned(),
            remote: inside.user.clone(),
        };
        let told = self.of_podman(name, people, stop)?;

        let mut args = words(&["run", "-i", "--rm", "--pull=never", "--name", name]);
        // Nothing in it is worth waiting for: Podman asks it to leave first.
        args.push("--stop-timeout=0".into());
        if let Some(told) = &told {
            args.extend(told.words());
        }
        if let Some(network) = networks.first() {
            args.push(format!("--network={network}"));
        }
        let place = plain(copy).to_string_lossy().into_owned();
        args.extend(["--mount".into(), bind(&place, &inside.folder).told]);
        args.extend(words(&["--entrypoint=/bin/sh", name, "-c", HEARS]));
        let mut command = Command::new(&self.program);
        no_window(&mut command)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let held = process::start(&mut command).map_err(|e| Fault::Silent(e.to_string()))?;
        let mut twin = Twin {
            joined: Joined {
                docker: self.clone(),
                inside: Inside {
                    id: name.to_owned(),
                    group: None,
                    goes_on: false,
                    ..inside.clone()
                },
                name: String::new(),
                root: copy.to_path_buf(),
            },
            image: name.to_owned(),
            person: person(copy, told.as_ref()),
            held: Mutex::new(Some(held)),
        };
        twin.joined.inside.id = twin.starts(stop)?;
        for more in networks.iter().skip(1) {
            // Without it, only what is on that one is not found.
            let _ = self.short(&["network", "connect", more, name]);
        }
        Ok(twin)
    }

    /// The networks of a container, the first that it was made with.
    fn networks(&self, id: &str, stop: &AtomicBool) -> Result<Vec<String>, Fault> {
        let format = "vyron {{.HostConfig.NetworkMode}}\
                      {{range $name, $_ := .NetworkSettings.Networks}} {{$name}}{{end}}";
        let asked = words(&["container", "inspect", "--format", format, id]);
        let said = self.answer(asked, stop)?.map_err(Fault::Silent)?;
        let names = said.lines().find_map(|l| l.strip_prefix("vyron "));
        Ok(networks_of(names.unwrap_or_default()))
    }

    /// Takes away the images left behind by a VYRON that was killed. One that
    /// is used is refused.
    fn clear_twins(&self) {
        let filter = format!("label={COPY}");
        let asked = words(&[
            "image",
            "ls",
            "--filter",
            &filter,
            "--format",
            "vyron {{.ID}}",
        ]);
        let left = self.answer(asked, &AtomicBool::new(false));
        let left = left.ok().and_then(Result::ok).unwrap_or_default();
        for id in left.lines().filter_map(|l| l.strip_prefix("vyron ")) {
            let _ = self.short(&["image", "rm", id]);
        }
    }
}

/// The networks to give, of the mode of a container and the names it is on.
fn networks_of(told: &str) -> Vec<String> {
    let mut names = told.split(' ').filter(|name| !name.is_empty());
    let mode = names.next().unwrap_or_default();
    // Not a network: that of the computer, of another container, or none.
    if matches!(mode, "host" | "none") || mode.starts_with("container:") {
        return vec![mode.to_owned()];
    }
    let mut all: Vec<String> = names.map(str::to_owned).collect();
    if let Some(at) = all.iter().position(|name| name == mode) {
        all.swap(0, at);
    }
    all
}

/// Who has the files of the copy, as the container counts.
fn person(copy: &Path, told: Option<&OfPodman>) -> Option<String> {
    let (user, group) = owner(copy)?;
    Some(match told {
        None => format!("{user}:{group}"),
        // The one who works there is the one here; with none said, the
        // administrator is.
        Some(told) => {
            let (user, group) = told.numbers.unwrap_or((0, 0));
            format!("{user}:{group}")
        }
    })
}

impl Twin {
    /// Waits until it runs, and gives its number.
    fn starts(&self, stop: &AtomicBool) -> Result<String, Fault> {
        let asked = words(&[
            "container",
            "inspect",
            "--format",
            "vyron {{.State.Running}} {{.Id}}",
            &self.image,
        ]);
        let from = Instant::now();
        loop {
            let said = self.joined.docker.answer(asked.clone(), stop)?;
            let said = said.unwrap_or_default();
            if let Some(id) = said.lines().find_map(|l| l.strip_prefix("vyron true ")) {
                return Ok(id.trim().to_owned());
            }
            let ended = {
                let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
                match held.as_mut() {
                    Some((child, _)) => match child.try_wait() {
                        Ok(None) => None,
                        _ => Some(child.stderr.take()),
                    },
                    None => Some(None),
                }
            };
            if let Some(told) = ended {
                let mut why = String::new();
                if let Some(mut told) = told {
                    let _ = told.read_to_string(&mut why);
                }
                return Err(Fault::Failed {
                    phase: Phase::Starting,
                    code: None,
                    said: last_lines(&why),
                });
            }
            if from.elapsed() > STARTS {
                return Err(Fault::Silent("It did not start.".into()));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Gives back what was written in the copy, and takes the container away.
    fn leave(&self) {
        let held = self
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let Some((child, tie)) = held else {
            return;
        };
        let (docker, inside) = (&self.joined.docker, &self.joined.inside);
        if let Some(person) = &self.person {
            let asked = [
                "exec",
                "-u",
                "0",
                &inside.id,
                "chown",
                "-hR",
                person,
                &inside.folder,
            ];
            // Without it, what the administrator wrote is only harder to read.
            let _ = docker.short(&asked);
        }
        let _ = docker.short(&["rm", "--force", "--volumes", &inside.id]);
        let _ = docker.short(&["image", "rm", &self.image]);
        process::let_go(child, tie, GRACE);
    }
}

impl Drop for Twin {
    fn drop(&mut self) {
        self.leave();
    }
}

impl Room for Twin {
    fn name(&self) -> String {
        self.joined.name()
    }

    fn enter(
        &self,
        command: &str,
        folder: &Path,
        env: &[(OsString, Option<OsString>)],
        mark: &str,
    ) -> Result<Entered, String> {
        self.joined.enter(command, folder, env, mark)
    }

    fn end(&self, mark: &str) {
        self.joined.end(mark);
    }

    fn there(&self, path: &Path) -> Option<String> {
        Room::there(&self.joined, path)
    }

    fn here(&self, named: &str) -> Option<PathBuf> {
        Room::here(&self.joined, named)
    }

    fn text_here(&self, text: &[u8]) -> Vec<u8> {
        Room::text_here(&self.joined, text)
    }

    fn lend(&self, folder: &Path, there: &str) -> Result<(), String> {
        self.joined.lend(folder, there)
    }

    fn bring(&self, there: &str, folder: &Path) {
        self.joined.bring(there, folder);
    }

    fn copy(&self, there: &str, to: &Path) -> Result<(), String> {
        Room::copy(&self.joined, there, to)
    }

    fn over(&self) {
        self.leave();
    }
}

/// See [`Room::of_copy`].
pub(crate) fn of_copy(
    joined: &Joined,
    copy: &Path,
    stop: &AtomicBool,
) -> Result<Arc<dyn Room>, String> {
    let twin = joined.docker.twin(&joined.inside, copy, stop);
    twin.map(|twin| Arc::new(twin) as Arc<dyn Room>)
        .map_err(said)
}

#[cfg(test)]
mod tests {
    use super::networks_of;

    #[test]
    fn it_is_on_the_networks_of_the_project() {
        let of = |told| networks_of(told).join(" ");
        assert_eq!(of("host host"), "host");
        assert_eq!(of("none none"), "none");
        assert_eq!(of("container:ab12"), "container:ab12");
        assert_eq!(of("default bridge"), "bridge");
        assert_eq!(of("shop_back shop_a shop_back"), "shop_back shop_a");
        // Podman, without a network of its own.
        assert_eq!(of("slirp4netns"), "");
        assert_eq!(of(""), "");
    }
}
