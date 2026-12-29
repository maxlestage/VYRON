//! A project made of several containers, with Compose: what its files say
//! once `docker compose config` has put them together.
//!
//! What was read is what starts: the containers are made from that answer,
//! with what the description adds, not from the files.

use crate::description::{Ask, Description, Mount, OfImage, is_closed};
use crate::engine::OfPodman;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use vyron_core::process::plain;

/// Several containers, and the one where the project is worked on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compose {
    /// The files that say how, each one completing those before.
    pub files: Vec<PathBuf>,
    /// The name of the container where the project is.
    pub service: String,
    /// The names of the others to start; all of them when it is not said.
    pub run: Option<Vec<String>>,
    /// Doors of the other containers, opened on this computer alone.
    pub doors: Vec<(String, u16)>,
}

/// Why several containers are not started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unfit {
    /// Docker does not know Compose on this computer.
    Absent,
    /// The description names a container that the files do not have.
    NoService(String),
    /// This container does not see the files of the project.
    NoProject(String),
}

/// The containers, all their files read.
#[derive(Debug, Clone)]
pub(crate) struct Model {
    whole: Map<String, Value>,
    service: String,
    names: Vec<String>,
    /// Where the project is in its container.
    pub place: String,
}

/// What a container can be told that opens nothing of this computer.
/// Anything else is shown, what Compose learns to do after today with it.
const QUIET: [&str; 64] = [
    "annotations",
    "attach",
    "blkio_config",
    "command",
    "configs",
    "container_name",
    "cpu_count",
    "cpu_percent",
    "cpu_period",
    "cpu_quota",
    "cpu_rt_period",
    "cpu_rt_runtime",
    "cpu_shares",
    "cpus",
    "cpuset",
    "depends_on",
    "develop",
    "dns",
    "dns_opt",
    "dns_search",
    "domainname",
    "entrypoint",
    "env_file",
    "environment",
    "expose",
    "extra_hosts",
    "group_add",
    "healthcheck",
    "hostname",
    "image",
    "init",
    "isolation",
    "label_file",
    "labels",
    "links",
    "logging",
    "mac_address",
    "mem_limit",
    "mem_reservation",
    "mem_swappiness",
    "memswap_limit",
    "networks",
    "oom_kill_disable",
    "oom_score_adj",
    "pids_limit",
    "platform",
    "profiles",
    "pull_policy",
    "pull_refresh_after",
    "read_only",
    "restart",
    "scale",
    "secrets",
    "shm_size",
    "stdin_open",
    "stop_grace_period",
    "stop_signal",
    "storage_opt",
    "sysctls",
    "tmpfs",
    "tty",
    "ulimits",
    "user",
    "working_dir",
];

/// The same, for the making of an image.
const QUIET_BUILD: [&str; 15] = [
    "args",
    "cache_from",
    "dockerfile",
    "dockerfile_inline",
    "extra_hosts",
    "isolation",
    "labels",
    "no_cache",
    "platforms",
    "provenance",
    "pull",
    "sbom",
    "secrets",
    "shm_size",
    "target",
];

/// How much of an option is shown.
const MOST_SHOWN: usize = 200;

impl Model {
    /// Reads the answer of `docker compose config --format json`.
    pub fn read(
        root: &Path,
        described: &Description,
        compose: &Compose,
        said: &str,
    ) -> Result<Model, Unfit> {
        let whole = json_in(said).unwrap_or_default();
        let mut model = Model {
            names: Vec::new(),
            place: String::new(),
            service: compose.service.clone(),
            whole,
        };
        let services = model.whole.get("services").and_then(Value::as_object);
        let empty = Map::new();
        let services = services.unwrap_or(&empty);
        let mut names = vec![compose.service.clone()];
        match &compose.run {
            Some(run) => names.extend(run.iter().cloned()),
            None => {
                let usual = services.iter().filter(|(_, s)| is_empty(&s["profiles"]));
                names.extend(usual.map(|(name, _)| name.clone()));
            }
        }
        // And those they wait for.
        let mut at = 0;
        while let Some(name) = names.get(at).cloned() {
            let service = services.get(&name);
            let service = service.ok_or(Unfit::NoService(name))?;
            let waits = service["depends_on"].as_object();
            names.extend(waits.into_iter().flat_map(Map::keys).cloned());
            names.extend(shared(service).map(str::to_owned));
            let mut seen = BTreeSet::new();
            names.retain(|name| seen.insert(name.clone()));
            at += 1;
        }
        model.place = place(root, described, &services[&compose.service])
            .ok_or_else(|| Unfit::NoProject(compose.service.clone()))?;
        model.names = names;
        Ok(model)
    }

    fn services(&self) -> impl Iterator<Item = (&str, &Map<String, Value>)> {
        self.names.iter().filter_map(|name| {
            let service = self.whole["services"][name].as_object()?;
            Some((name.as_str(), service))
        })
    }

    /// What the containers ask of this computer. `written` is what the files
    /// say before any variable is replaced, or a list of the variables.
    pub fn asks(
        &self,
        root: &Path,
        written: &str,
        here: &dyn Fn(&str) -> Option<String>,
    ) -> Vec<Ask> {
        let mut asks = Vec::new();
        for (name, service) in self.services() {
            of_service(root, name, service, &mut asks);
        }
        for (part, all) in &self.whole {
            match part.as_str() {
                "name" | "services" | "version" => {}
                "volumes" | "networks" | "secrets" | "configs" => {
                    for (name, one) in all.as_object().into_iter().flatten() {
                        of_part(root, (part, name), one, &mut asks);
                    }
                }
                part if part.starts_with("x-") => {}
                part => asks.push(option(part, all)),
            }
        }
        let mut names = BTreeSet::new();
        match json_in(written) {
            Some(whole) => {
                let whole = Value::Object(whole);
                read_here(&whole, &mut names);
                // A file of variables is read by Compose, not by the container.
                for (name, service) in whole["services"].as_object().into_iter().flatten() {
                    for file in service["env_file"].as_array().into_iter().flatten() {
                        let path = file["path"].as_str().or(file.as_str());
                        if let Some(path) = path.filter(|p| is_outside(root, p))
                            && self.names.contains(name)
                        {
                            asks.push(Ask::Option(format!("{name}.env_file: {path}")));
                        }
                    }
                }
            }
            None => {
                let first = written.lines().filter_map(|l| l.split_whitespace().next());
                names.extend(first.skip(1).map(str::to_owned));
            }
        }
        // One that is not on this computer is not read.
        let names = names.into_iter().filter(|name| here(name).is_some());
        asks.extend(names.map(Ask::Variable));
        let mut seen: Vec<Ask> = Vec::new();
        for ask in asks {
            if !seen.contains(&ask) {
                seen.push(ask);
            }
        }
        seen
    }

    /// Those that start: no other one does.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    /// Whether some of the images are made here.
    pub fn builds(&self) -> bool {
        self.services().any(|(_, s)| !is_empty_in(s, "build"))
    }

    /// The image of the container of the project, and whether it is made here.
    pub fn image(&self, group: &str) -> (String, bool) {
        let service = &self.whole["services"][&self.service];
        let image = image_of(service, group, &self.service);
        (image, !is_empty(&service["build"]))
    }

    /// Takes this image for the container of the project: it is there.
    pub fn use_image(&mut self, image: &str) {
        if let Some(service) = self.service_mut(None) {
            service.remove("build");
            service.insert("image".into(), escaped(image).into());
            service.insert("pull_policy".into(), "never".into());
        }
    }

    fn service_mut(&mut self, name: Option<&str>) -> Option<&mut Map<String, Value>> {
        let name = name.unwrap_or(&self.service);
        let services = self.whole.get_mut("services")?;
        services.get_mut(name)?.as_object_mut()
    }

    /// Adds what the description says of the container of the project, what
    /// its image says of itself, and these labels. `starts` is what the image
    /// starts: its entry, then its command.
    pub fn complete(
        &mut self,
        described: &Description,
        compose: &Compose,
        of_image: &OfImage,
        starts: [&[String]; 2],
        labels: &[(&str, String)],
        wait: &str,
    ) {
        let mut volumes = Vec::new();
        let doors = described.ports.iter().map(|port| (None, port.clone()));
        let others = compose.doors.iter();
        let others = others.map(|(name, port)| (Some(name.as_str()), own(*port)));
        for (name, port) in doors.chain(others) {
            self.open(name, &port);
        }
        let Some(service) = self.service_mut(None) else {
            return;
        };
        let told = part(service, "labels");
        for (name, value) in labels {
            told.insert((*name).into(), escaped(value).into());
        }
        let env = part(service, "environment");
        for variable in &of_image.container_env {
            if let Some(value) = &variable.value
                && !env.contains_key(&variable.name)
            {
                env.insert(variable.name.clone(), escaped(value).into());
            }
        }
        for variable in &described.container_env {
            match &variable.value {
                Some(value) => env.insert(variable.name.clone(), escaped(value).into()),
                None => env.remove(&variable.name),
            };
        }
        let user = described.container_user.as_ref();
        let by_image = of_image.container_user.as_ref();
        let by_image = by_image.filter(|_| is_empty_in(service, "user"));
        if let Some(user) = user.or(by_image) {
            service.insert("user".into(), escaped(user).into());
        }
        if described.init || of_image.init {
            service.insert("init".into(), true.into());
        }
        if described.privileged {
            service.insert("privileged".into(), true.into());
        }
        for (name, more) in [
            ("cap_add", &described.rights),
            ("security_opt", &described.walls),
        ] {
            let more = more.iter().map(|one| Value::from(escaped(one)));
            list(service, name).extend(more);
        }
        for mount in &described.mounts {
            let (told, volume) = volume(mount);
            let mounts = list(service, "volumes");
            mounts.retain(|m| m["target"] != told["target"]);
            mounts.push(told);
            volumes.extend(volume);
        }
        // There is one of it: commands run in it.
        service.remove("scale");
        if let Some(deploy) = service.get_mut("deploy").and_then(Value::as_object_mut) {
            deploy.remove("replicas");
        }
        entry(service, described, starts, wait);
        for name in volumes {
            let told = json!({ "name": escaped(&name) });
            part(&mut self.whole, "volumes").entry(name).or_insert(told);
        }
    }

    /// Who starts the container of the project, when the files say it.
    pub fn user(&self) -> Option<String> {
        user_of(&self.whole["services"][&self.service])
    }

    /// The one whose network this one uses in the end: itself, most often.
    fn host_of<'a>(&'a self, name: &'a str) -> &'a str {
        let mut host = name;
        for _ in 0..self.names.len() {
            let mode = self.whole["services"][host]["network_mode"].as_str();
            match mode.and_then(|mode| mode.strip_prefix("service:")) {
                Some(other) => host = other,
                None => break,
            }
        }
        host
    }

    /// The other container whose network that of the project uses: its image,
    /// and who starts it when the files say it.
    pub fn host(&self, group: &str) -> Option<(String, Option<String>)> {
        let name = self.host_of(&self.service);
        let service = &self.whole["services"][name];
        (name != self.service).then(|| (image_of(service, group, name), user_of(service)))
    }

    /// Adds what Podman needs to be told. Those that share a network have to
    /// share who is who: `host` starts the one whose network it is, when it
    /// is not that of the project.
    pub fn of_podman(&mut self, told: &OfPodman, group: &str, host: Option<&str>) {
        let Some(service) = self.service_mut(None) else {
            return;
        };
        list(service, "security_opt").push(OfPodman::FILES.into());
        let Some(people) = told.people() else {
            return;
        };
        if !is_empty_in(service, "userns_mode") {
            return;
        }
        // Podman would take the person here, whoever the image says.
        if is_empty_in(service, "user") {
            service.insert("user".into(), escaped(&told.user).into());
        }
        let of_all = self.host_of(&self.service).to_owned();
        let named = &self.whole["services"][&of_all]["container_name"];
        let named = named.as_str().map(str::to_owned);
        let named = named.unwrap_or_else(|| format!("{group}-{of_all}-1"));
        for name in self.names.clone() {
            if self.host_of(&name) != of_all {
                continue;
            }
            let mode = match name == of_all {
                true => people.clone(),
                false => format!("container:{named}"),
            };
            let Some(service) = self.service_mut(Some(&name)) else {
                continue;
            };
            service.insert("userns_mode".into(), mode.into());
            if let Some(host) = host
                && name == of_all
                && is_empty_in(service, "user")
            {
                service.insert("user".into(), escaped(host).into());
            }
        }
    }

    /// Opens a door of a container: on the one whose network it uses.
    fn open(&mut self, name: Option<&str>, port: &str) {
        let mut name = name.unwrap_or(&self.service).to_owned();
        for _ in 0..self.names.len() {
            let service = &self.whole["services"][&name];
            match service["network_mode"].as_str() {
                Some(mode) => match mode.strip_prefix("service:") {
                    Some(other) => name = other.to_owned(),
                    None if mode == "bridge" => break,
                    // It has the doors of this computer, or none.
                    None => return,
                },
                None => break,
            }
        }
        let target = port.rsplit(':').next().unwrap_or(port);
        let target = target.split('/').next().unwrap_or(target).to_owned();
        let Some(service) = self.service_mut(Some(&name)) else {
            return;
        };
        let ports = list(service, "ports");
        let is_open = |open: &Value| {
            let same = open["target"].as_u64().map(|t| t.to_string());
            same.as_deref() == Some(&target) && !is_empty(&open["published"])
        };
        if !ports.iter().any(is_open) {
            ports.push(escaped(port).into());
        }
    }

    /// As Compose reads it again.
    pub fn text(&self) -> String {
        Value::Object(self.whole.clone()).to_string()
    }
}

/// The image of a container.
fn image_of(service: &Value, group: &str, name: &str) -> String {
    let image = service["image"].as_str().filter(|image| !image.is_empty());
    image.map_or_else(|| format!("{group}-{name}"), str::to_owned)
}

/// Who starts a container, when the files say it.
fn user_of(service: &Value) -> Option<String> {
    let user = service["user"].as_str().filter(|user| !user.is_empty());
    user.map(|user| user.replace("$$", "$"))
}

/// A door seen from this computer alone.
pub(crate) fn own(port: u16) -> String {
    format!("127.0.0.1:{port}:{port}")
}

/// What starts in the container of the project.
fn entry(
    service: &mut Map<String, Value>,
    described: &Description,
    [entry, command]: [&[String]; 2],
    wait: &str,
) {
    let entries = described.entries.join("\n");
    if !described.waits && entries.is_empty() {
        return;
    }
    let mut words = Vec::new();
    let script = match described.waits {
        true => format!("{entries}\n{wait}").trim_start().to_owned(),
        false => {
            // What it starts comes after what its tools start. Told what to
            // enter by, a container forgets the command of its image.
            let told = |name: &str| {
                let told = service.get(name).and_then(Value::as_array).cloned();
                told.filter(|words| !words.is_empty())
            };
            let own = |words: &[String]| -> Vec<Value> {
                words.iter().map(|w| escaped(w).into()).collect()
            };
            let entered = told("entrypoint");
            let ran = told("command");
            let usual = if entered.is_some() { &[] } else { command };
            words.push("vyron".into());
            words.extend(entered.unwrap_or_else(|| own(entry)));
            words.extend(ran.unwrap_or_else(|| own(usual)));
            format!("{entries}\nexec \"$@\"")
        }
    };
    let enter = json!(["/bin/sh", "-c", escaped(&script)]);
    service.insert("entrypoint".into(), enter);
    service.insert("command".into(), Value::Array(words));
}

/// A folder of the description, as Compose is told, and the name of the volume
/// it is, if it is one.
fn volume(mount: &Mount) -> (Value, Option<String>) {
    let told = mount.told.to_ascii_lowercase();
    let kind = match mount.bound {
        true => "bind",
        false if told.split(',').any(|f| f.trim() == "type=tmpfs") => "tmpfs",
        false => "volume",
    };
    let mut parts = Map::new();
    parts.insert("type".into(), kind.into());
    if let Some(source) = &mount.source {
        parts.insert("source".into(), escaped(source).into());
    }
    let target = mount.target.as_deref().unwrap_or_default();
    parts.insert("target".into(), escaped(target).into());
    if is_closed(&mount.told) {
        parts.insert("read_only".into(), true.into());
    }
    let volume = mount.source.clone().filter(|_| kind == "volume");
    (Value::Object(parts), volume)
}

/// Where the project is, from the folders a container sees.
fn place(root: &Path, described: &Description, service: &Value) -> Option<String> {
    let told = service["volumes"].as_array().into_iter().flatten();
    let told = told
        .filter(|v| v["type"] == "bind")
        .filter_map(|v| Some((v["source"].as_str()?, v["target"].as_str()?)));
    let more = described.mounts.iter().filter(|m| m.bound);
    let more = more.filter_map(|m| Some((m.source.as_deref()?, m.target.as_deref()?)));
    let root = real(root);
    let mut found: Option<(usize, bool, String)> = None;
    for (source, target) in told.chain(more) {
        // What Compose writes it writes twice.
        let source = real(Path::new(&source.replace("$$", "$")));
        let Ok(rest) = root.strip_prefix(&source) else {
            continue;
        };
        let mut place = target.replace("$$", "$").trim_end_matches('/').to_owned();
        for name in rest {
            place.push('/');
            place.push_str(name.to_str()?);
        }
        if place.is_empty() {
            place.push('/');
        }
        // The nearest folder is the one seen; the one where commands run
        // decides between two.
        let near = source.components().count();
        let wanted = Path::new(&described.folder).starts_with(&place);
        if found
            .as_ref()
            .is_none_or(|(n, w, _)| (near, wanted) >= (*n, *w))
        {
            found = Some((near, wanted, place));
        }
    }
    found.map(|(_, _, place)| place)
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| plain(path))
}

/// Whether a path of this computer is out of the project, links followed.
fn is_outside(root: &Path, path: &str) -> bool {
    let path = path.replace("$$", "$");
    let path = Path::new(&path);
    // One that is not there yet is made where it says.
    let there = path.ancestors().find(|p| p.exists());
    let rest = there.and_then(|there| path.strip_prefix(there).ok());
    let whole = match (there, rest) {
        (Some(there), Some(rest)) => real(there).join(rest),
        _ => path.to_path_buf(),
    };
    let climbs = path.components().any(|c| c.as_os_str() == "..");
    climbs || !whole.starts_with(real(root))
}

/// The others whose walls a container shares.
fn shared(service: &Value) -> impl Iterator<Item = &str> {
    ["network_mode", "pid", "ipc"]
        .into_iter()
        .filter_map(|name| service[name].as_str()?.strip_prefix("service:"))
}

fn of_service(root: &Path, name: &str, service: &Map<String, Value>, asks: &mut Vec<Ask>) {
    let each = |value: &Value| value.as_array().cloned().unwrap_or_default();
    for (key, value) in service {
        let named = format!("{name}.{key}");
        match key.as_str() {
            _ if is_empty(value) || *value == Value::Bool(false) => {}
            "privileged" => asks.push(Ask::AllRights),
            "cap_add" | "security_opt" => {
                asks.extend(each(value).iter().map(|right| Ask::Right(text(right))));
            }
            "volumes" => {
                for volume in each(value) {
                    let source = volume["source"].as_str().unwrap_or_default();
                    match volume["type"].as_str() {
                        Some("bind") if !is_outside(root, source) => {}
                        Some("bind") => {
                            let closed = volume["read_only"] == true
                                && volume["bind"]["recursive"].is_null();
                            asks.push(Ask::folder(source.replace("$$", "$"), closed));
                        }
                        Some("volume" | "tmpfs" | "image" | "cluster") => {}
                        _ => asks.push(option(&named, &volume)),
                    }
                }
            }
            "ports" => asks.extend(each(value).iter().map(|port| Ask::Port(door(port)))),
            "network_mode" | "pid" | "ipc" | "uts" | "cgroup" | "userns_mode" => {
                let mode = value.as_str().unwrap_or_default();
                let quiet = ["none", "bridge", "private", "shareable"].contains(&mode);
                if !quiet && !mode.starts_with("service:") {
                    asks.push(option(&named, value));
                }
            }
            "deploy" => {
                let devices = &value["resources"]["reservations"]["devices"];
                if !is_empty(devices) {
                    asks.push(option(&format!("{named}.devices"), devices));
                }
            }
            "post_start" | "pre_stop" => {
                if each(value).iter().any(|run| run["privileged"] == true) {
                    asks.push(Ask::AllRights);
                }
            }
            "volumes_from" => {
                let out = each(value).into_iter().map(|from| text(&from));
                let out = out.filter(|from| from.starts_with("container:"));
                asks.extend(out.map(|from| Ask::Option(format!("{named}: {from}"))));
            }
            // A program of this computer, that Compose starts.
            "provider" => asks.push(Ask::RunsHere(shown(&named, value))),
            "build" => of_build(root, &named, value, asks),
            key if QUIET.contains(&key) => {}
            _ => asks.push(option(&named, value)),
        }
    }
}

fn of_build(root: &Path, named: &str, build: &Value, asks: &mut Vec<Ask>) {
    let path = |path: &str, asks: &mut Vec<Ask>| {
        // Anything else is an address.
        let is_path = Path::new(path).is_absolute() || path.starts_with('.');
        if is_path && is_outside(root, path) {
            asks.push(Ask::Folder(path.replace("$$", "$")));
        }
    };
    for (key, value) in build.as_object().into_iter().flatten() {
        let named = format!("{named}.{key}");
        match key.as_str() {
            _ if is_empty(value) || *value == Value::Bool(false) => {}
            "context" => path(value.as_str().unwrap_or_default(), asks),
            "additional_contexts" => {
                for one in value.as_object().into_iter().flatten() {
                    path(one.1.as_str().unwrap_or_default(), asks);
                }
            }
            "privileged" => asks.push(Ask::AllRights),
            "network" if value != "host" => {}
            key if QUIET_BUILD.contains(&key) => {}
            _ => asks.push(option(&named, value)),
        }
    }
}

/// What a volume, a network, a secret or a settings file of the whole is.
fn of_part(root: &Path, (part, name): (&str, &str), one: &Value, asks: &mut Vec<Ask>) {
    let named = |key: &str| format!("{part}.{name}.{key}");
    if one["external"] == true {
        let called = one["name"].as_str().unwrap_or(name);
        asks.push(Ask::Option(format!("{}: {called}", named("external"))));
    }
    if let Some(variable) = one["environment"].as_str() {
        asks.push(Ask::Variable(variable.to_owned()));
    }
    let file = one["file"].as_str();
    if let Some(file) = file.filter(|file| is_outside(root, file)) {
        asks.push(Ask::Option(format!("{}: {file}", named("file"))));
    }
    let driver = &one["driver"];
    let usual = ["", "local", "bridge", "overlay"];
    if !usual.contains(&driver.as_str().unwrap_or_default()) {
        asks.push(option(&named("driver"), driver));
    }
    let told = &one["driver_opts"];
    if part == "volumes" && !is_empty(told) {
        // A volume can be a folder of this computer.
        match told["device"].as_str() {
            Some(device) if Path::new(device).is_absolute() => {
                if is_outside(root, device) {
                    asks.push(Ask::Folder(device.replace("$$", "$")));
                }
            }
            _ => asks.push(option(&named("driver_opts"), told)),
        }
    }
}

/// The names of the variables a text reads, `$NAME` and `${NAME:-usual}`.
fn read_here(value: &Value, names: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => read_in(text, names),
        Value::Array(all) => all.iter().for_each(|one| read_here(one, names)),
        Value::Object(all) => {
            for (key, one) in all {
                // One without a value takes that of this computer.
                if key == "environment" || key == "args" {
                    let bare = one.as_object().into_iter().flatten();
                    let bare = bare.filter(|(_, value)| value.is_null());
                    names.extend(bare.map(|(name, _)| name.clone()));
                }
                read_here(one, names);
            }
        }
        _ => {}
    }
}

fn read_in(text: &str, names: &mut BTreeSet<String>) {
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut left = text;
    while let Some(at) = left.find('$') {
        left = &left[at + 1..];
        if let Some(rest) = left.strip_prefix('$') {
            left = rest;
            continue;
        }
        let inner = left.strip_prefix('{').unwrap_or(left);
        let end = inner.find(|c| !is_part(c)).unwrap_or(inner.len());
        if end > 0 {
            names.insert(inner[..end].to_owned());
        }
        // What it gives without the variable can name another one.
        left = &inner[end..];
    }
}

/// A door as `docker` writes it: `127.0.0.1:8000:80`.
fn door(port: &Value) -> String {
    let Some(target) = port["target"].as_u64() else {
        return text(port);
    };
    let mut said = String::new();
    if let Some(address) = port["host_ip"].as_str().filter(|a| *a != "0.0.0.0") {
        said = format!("{address}:");
    }
    let published = match &port["published"] {
        Value::Null => String::new(),
        published => text(published),
    };
    said.push_str(&format!("{published}:{target}"));
    match port["protocol"].as_str() {
        None | Some("tcp") => said,
        Some(protocol) => format!("{said}/{protocol}"),
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn shown(named: &str, value: &Value) -> String {
    let text = text(value);
    let mut short: String = text.chars().take(MOST_SHOWN).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    format!("{named}: {short}")
}

fn option(named: &str, value: &Value) -> Ask {
    Ask::Option(shown(named, value))
}

/// Compose replaces variables in what it reads, and two `$` are one.
fn escaped(text: &str) -> String {
    text.replace('$', "$$")
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Object(all) => all.is_empty(),
        Value::Array(all) => all.is_empty(),
        _ => false,
    }
}

fn is_empty_in(service: &Map<String, Value>, name: &str) -> bool {
    service.get(name).is_none_or(is_empty)
}

/// The part of this name, made when there is none.
fn part<'a>(of: &'a mut Map<String, Value>, name: &str) -> &'a mut Map<String, Value> {
    let part = of.entry(name).or_insert(Value::Null);
    if !part.is_object() {
        *part = Value::Object(Map::new());
    }
    match part {
        Value::Object(part) => part,
        _ => unreachable!("made just above"),
    }
}

fn list<'a>(of: &'a mut Map<String, Value>, name: &str) -> &'a mut Vec<Value> {
    let list = of.entry(name).or_insert(Value::Null);
    if !list.is_array() {
        *list = Value::Array(Vec::new());
    }
    match list {
        Value::Array(list) => list,
        _ => unreachable!("made just above"),
    }
}

/// The JSON of an answer: its warnings are on lines of their own.
fn json_in(said: &str) -> Option<Map<String, Value>> {
    let of_json = |line: &&str| line.starts_with([' ', '{', '}']);
    let lines: Vec<&str> = said.lines().filter(of_json).collect();
    serde_json::from_str(&lines.join("\n")).ok()
}

#[cfg(test)]
mod tests;
