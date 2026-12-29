//! What a project says of its development container, in the format of
//! containers.dev. Reading starts nothing and writes nothing.

use crate::compose::{self, Compose};
use crate::tools::{self, Wanted};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::path::{Component, Path, PathBuf};
use vyron_core::json;

/// A description is a page of settings: a longer one is not read.
const MOST: u64 = 1024 * 1024;

/// How many descriptions of one project are offered.
const MOST_FOUND: usize = 50;

/// Where the container of a project comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// An image, brought from where it is published.
    Image(String),
    /// Made here from a file of the project.
    Build(Build),
    /// One of several, that start together.
    Compose(Compose),
}

/// How an image is made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Build {
    /// The file that says how.
    pub file: PathBuf,
    /// The folder it can copy from.
    pub context: PathBuf,
    /// The values it is given.
    pub args: Vec<Variable>,
    /// The part of the file to stop at.
    pub target: Option<String>,
    /// More options for the build, as the project writes them.
    pub options: Vec<String>,
    /// Images whose layers can be reused.
    pub cache: Vec<String>,
}

/// A variable given to the container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variable {
    /// Its name.
    pub name: String,
    /// Its value; none takes it away.
    pub value: Option<String>,
    /// Whether the value comes from a variable of this computer: it may be a
    /// secret.
    pub from_here: bool,
}

/// A folder seen from the container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    /// As Docker is told: `type=bind,source=…,target=…`.
    pub told: String,
    /// The folder of this computer, or the name of a volume.
    pub source: Option<String>,
    /// Where it is in the container.
    pub target: Option<String>,
    /// Whether it is a folder of this computer.
    pub bound: bool,
}

/// A command of the project, as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Read by a shell.
    Line(String),
    /// A program and its arguments: no shell reads them.
    Words(Vec<String>),
}

impl Command {
    /// As it is shown.
    pub fn shown(&self) -> String {
        match self {
            Command::Line(line) => line.clone(),
            Command::Words(words) => words.join(" "),
        }
    }
}

/// When a command runs in the container, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// Once, when it is made.
    Create,
    /// Once, with the files of the project there.
    Content,
    /// Once, when all is ready.
    Ready,
    /// Each time it starts.
    Start,
    /// Each time VYRON joins it.
    Join,
}

impl Moment {
    /// All of them, in order, with their names in the description.
    pub const ALL: [(Moment, &'static str); 5] = [
        (Moment::Create, "onCreateCommand"),
        (Moment::Content, "updateContentCommand"),
        (Moment::Ready, "postCreateCommand"),
        (Moment::Start, "postStartCommand"),
        (Moment::Join, "postAttachCommand"),
    ];

    /// Its name in the description.
    pub fn name(self) -> &'static str {
        let found = Moment::ALL.iter().find(|(moment, _)| *moment == self);
        found.map_or("", |(_, name)| name)
    }

    /// Whether it happens each time the container starts.
    pub fn each_start(self) -> bool {
        matches!(self, Moment::Start | Moment::Join)
    }
}

/// Something the container asks of this computer, to be shown before it
/// starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// A command that runs on this computer, outside the container.
    RunsHere(String),
    /// All the rights over this computer.
    AllRights,
    /// A folder of this computer, other than the project.
    Folder(String),
    /// The same, that the container cannot change.
    Reads(String),
    /// An option given to Docker as it is.
    Option(String),
    /// A right that containers do not have.
    Right(String),
    /// A variable of this computer.
    Variable(String),
    /// A door open on this computer.
    Port(String),
}

impl Ask {
    /// A folder or a file of this computer, seen from the container, which
    /// cannot change it when it is `closed`. A program that listens there is
    /// reached all the same: such a place is never said to be only read.
    pub(crate) fn folder(source: String, closed: bool) -> Ask {
        let path = Path::new(&source);
        let real = path.canonicalize().unwrap_or_default();
        let is_plain = real.is_dir() || real.is_file();
        let has_doors = ["/run", "/var/run"].iter().any(|place| {
            let place = Path::new(place);
            let place = place.canonicalize().unwrap_or_else(|_| place.into());
            real.starts_with(&place) || place.starts_with(&real)
        });
        match closed && is_plain && !has_doors {
            true => Ask::Reads(source),
            false => Ask::Folder(source),
        }
    }

    /// Whether it opens this computer to what the container runs.
    pub fn is_serious(&self) -> bool {
        !matches!(self, Ask::Port(_) | Ask::Variable(_))
    }
}

/// The development container of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    /// The file it was read from, from the root of the project.
    pub file: PathBuf,
    /// What changes when the description does, or the file that makes the
    /// image.
    pub print: String,
    /// The name it has: the one the project gives, or that of its folder.
    pub name: String,
    /// Where it comes from.
    pub source: Source,
    /// How the project is seen from the container; the Compose files say it
    /// when there are several.
    pub project: Option<Mount>,
    /// The folder where commands run there; empty for that of the project.
    pub folder: String,
    /// Who runs the container; its image says it when nobody does.
    pub container_user: Option<String>,
    /// Who runs the commands and the terminals.
    pub remote_user: Option<String>,
    /// Whether that person takes the number of the one who has the project
    /// here, to be able to write in it.
    pub same_number: bool,
    /// The variables of the container.
    pub container_env: Vec<Variable>,
    /// Those of the commands and of the terminals.
    pub remote_env: Vec<Variable>,
    /// Other folders and volumes.
    pub mounts: Vec<Mount>,
    /// Options for Docker, as the project writes them.
    pub options: Vec<String>,
    /// Whether it has all the rights over this computer.
    pub privileged: bool,
    /// Whether a small program there looks after those that are left behind.
    pub init: bool,
    /// Rights that containers do not have.
    pub rights: Vec<String>,
    /// Settings of its walls.
    pub walls: Vec<String>,
    /// The doors open on this computer, as Docker is told.
    pub ports: Vec<String>,
    /// What runs on this computer, before anything else.
    pub here: Vec<Command>,
    /// What runs in the container.
    pub inside: Vec<(Moment, Vec<Command>)>,
    /// Whether what the image starts is replaced by a wait without end.
    pub waits: bool,
    /// Whether it goes on once VYRON is closed.
    pub goes_on: bool,
    /// The names of the variables of this computer it reads.
    pub reads: Vec<String>,
    /// The tools it adds to the image.
    pub tools: Vec<Wanted>,
    /// Those to install first, by name.
    pub first: Vec<String>,
    /// What its tools run each time it starts, before anything else.
    pub entries: Vec<String>,
    /// What it asks for and VYRON does not do.
    pub left_out: Vec<String>,
}

/// Why a description is not followed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    /// The file cannot be read.
    Unreadable(String),
    /// It is not JSON: the line that is wrong.
    NotJson(usize),
    /// It gives neither an image nor a file to make one.
    NoImage,
    /// This value does not have the shape it should.
    Shape(&'static str),
}

/// The descriptions of a project, from its root, the usual one first.
pub fn found(root: &Path) -> Vec<PathBuf> {
    let usual = [
        PathBuf::from(".devcontainer").join("devcontainer.json"),
        PathBuf::from(".devcontainer.json"),
    ];
    let mut found: Vec<PathBuf> = usual
        .into_iter()
        .filter(|file| root.join(file).is_file())
        .collect();
    let mut others: Vec<PathBuf> = std::fs::read_dir(root.join(".devcontainer"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            let folder = PathBuf::from(".devcontainer").join(e.file_name());
            folder.join("devcontainer.json")
        })
        .filter(|file| root.join(file).is_file())
        .take(MOST_FOUND)
        .collect();
    others.sort();
    found.extend(others);
    found
}

/// Reads a description of the project. `here` gives a variable of this
/// computer.
pub fn read(
    root: &Path,
    file: &Path,
    here: &dyn Fn(&str) -> Option<String>,
) -> Result<Description, Wrong> {
    let text = text_of(&root.join(file)).map_err(Wrong::Unreadable)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let bare = json::minify(text, true).map_err(|e| {
        let before = text.chars().take(e.start);
        Wrong::NotJson(1 + before.filter(|c| *c == '\n').count())
    })?;
    let Ok(Value::Object(given)) = serde_json::from_str(&bare) else {
        return Err(Wrong::NotJson(1));
    };
    let mut reader = Reader {
        root,
        file,
        here,
        given: &given,
        folder: String::new(),
        reads: Vec::new(),
        from_here: false,
    };
    reader.read(text)
}

pub(crate) fn text_of(path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MOST {
        return Err(format!("{size} > {MOST}"));
    }
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

/// What is known of a description and not done yet. Those that change
/// nothing here (the settings of other editors, the size of the computer
/// wanted) are not told.
const LEFT_OUT: [&str; 1] = ["secrets"];

struct Reader<'a> {
    root: &'a Path,
    file: &'a Path,
    here: &'a dyn Fn(&str) -> Option<String>,
    given: &'a Map<String, Value>,
    /// The folder of the project in the container.
    folder: String,
    reads: Vec<String>,
    /// Whether the last text read held a variable of this computer.
    from_here: bool,
}

impl Reader<'_> {
    fn read(&mut self, text: &str) -> Result<Description, Wrong> {
        let several = !self.given.get("dockerComposeFile").is_none_or(is_empty);
        let base = self.base();
        self.folder = format!("/workspaces/{base}");
        // The mount may name the folder, and the folder is that of the mount
        // when nothing else says it.
        let project = match self.given.get("workspaceMount") {
            _ if several => {
                self.folder.clear();
                None
            }
            Some(Value::String(told)) if !told.is_empty() => {
                if let Some(folder) = self.text("workspaceFolder")? {
                    self.folder = folder;
                }
                let told = self.filled(told);
                Some(mount(told))
            }
            None | Some(Value::Null) => {
                let source = vyron_core::process::plain(self.root);
                Some(bind(&source.to_string_lossy(), &self.folder))
            }
            Some(_) => return Err(Wrong::Shape("workspaceMount")),
        };
        if let Some(folder) = self.text("workspaceFolder")? {
            self.folder = folder;
        } else if let Some(target) = project.as_ref().and_then(|p| p.target.as_ref()) {
            self.folder.clone_from(target);
        }

        let mut source = match several {
            true => Source::Compose(self.compose()?),
            false => self.source()?,
        };
        let mut print = Sha256::new();
        print.update(text.as_bytes());
        let files = match &source {
            Source::Image(_) => &[],
            Source::Build(build) => std::slice::from_ref(&build.file),
            Source::Compose(compose) => compose.files.as_slice(),
        };
        for file in files {
            print.update([0]);
            print.update(text_of(file).unwrap_or_default().as_bytes());
        }
        let tools = self.tools()?;
        let beside = self.root.join(self.file);
        let beside = beside.parent().unwrap_or(self.root);
        // Those of the project change with it.
        for tool in tools.iter().filter(|tool| tool.name.starts_with('.')) {
            for file in ["devcontainer-feature.json", "install.sh"] {
                let text = text_of(&beside.join(&tool.name).join(file));
                print.update([0]);
                print.update(text.unwrap_or_default().as_bytes());
            }
        }
        let mut ports = self.published()?;
        let mut left = self.forwarded(&mut ports)?;
        if let Source::Compose(compose) = &mut source {
            // Another container has its own doors.
            left.retain(|door| {
                let known = door.rsplit_once(':').and_then(|(name, port)| {
                    let port = port.parse().ok()?;
                    Some((name.to_owned(), port))
                });
                let known = known.filter(|(name, _)| !name.is_empty());
                compose.doors.extend(known.clone());
                known.is_none()
            });
        }
        let left = left.iter().map(|door| format!("forwardPorts ({door})"));
        let mut inside = Vec::new();
        for (moment, name) in Moment::ALL {
            let commands = self.commands(name)?;
            if !commands.is_empty() {
                inside.push((moment, commands));
            }
        }
        let mut left_out: Vec<String> = LEFT_OUT
            .iter()
            .filter(|name| self.given.get(**name).is_some_and(|v| !is_empty(v)))
            .map(|name| match self.given.get(*name) {
                Some(Value::Object(all)) => {
                    let names: Vec<&str> = all.keys().map(String::as_str).collect();
                    format!("{name} ({})", names.join(", "))
                }
                _ => (*name).to_owned(),
            })
            .collect();
        left_out.extend(left);
        // These are words for `docker run`.
        if several && self.given.get("runArgs").is_some_and(|v| !is_empty(v)) {
            left_out.push("runArgs".into());
        }
        let name = self.text("name")?.filter(|n| !n.trim().is_empty());
        Ok(Description {
            file: self.file.to_path_buf(),
            print: hex(print),
            name: name.unwrap_or(base),
            source,
            project,
            folder: self.folder.clone(),
            container_user: self.text("containerUser")?,
            remote_user: self.text("remoteUser")?,
            same_number: self.flag("updateRemoteUserUID", true)?,
            container_env: self.variables(self.given.get("containerEnv"), "containerEnv")?,
            remote_env: self.variables(self.given.get("remoteEnv"), "remoteEnv")?,
            mounts: self.mounts()?,
            options: match several {
                true => Vec::new(),
                false => self.texts(self.given.get("runArgs"), "runArgs")?,
            },
            privileged: self.flag("privileged", false)?,
            init: self.flag("init", false)?,
            rights: self.texts(self.given.get("capAdd"), "capAdd")?,
            walls: self.texts(self.given.get("securityOpt"), "securityOpt")?,
            ports,
            here: self.commands("initializeCommand")?,
            inside,
            waits: self.flag("overrideCommand", !several)?,
            goes_on: self.text("shutdownAction")?.as_deref() == Some("none"),
            first: self.texts(
                self.given.get("overrideFeatureInstallOrder"),
                "overrideFeatureInstallOrder",
            )?,
            tools,
            entries: Vec::new(),
            reads: std::mem::take(&mut self.reads),
            left_out,
        })
    }

    /// The tools to add, with what they are told.
    fn tools(&mut self) -> Result<Vec<Wanted>, Wrong> {
        let tools = tools::described_in(self.given.get("features"));
        let mut tools = tools.ok_or(Wrong::Shape("features"))?;
        for (_, value) in tools.iter_mut().flat_map(|tool| &mut tool.options) {
            *value = self.filled(value);
        }
        Ok(tools)
    }

    /// Adds what one description of an image says.
    fn add_to(&mut self, image: &mut OfImage) -> Result<(), Wrong> {
        image.init |= self.flag("init", false)?;
        if let Some(user) = self.text("containerUser")? {
            image.container_user = Some(user);
        }
        if let Some(user) = self.text("remoteUser")? {
            image.remote_user = Some(user);
        }
        let env = self.variables(self.given.get("containerEnv"), "containerEnv")?;
        image.container_env.extend(env);
        let env = self.variables(self.given.get("remoteEnv"), "remoteEnv")?;
        image.remote_env.extend(env);
        for (moment, name) in Moment::ALL {
            let commands = self.commands(name)?;
            if !commands.is_empty() {
                image.inside.push((moment, commands));
            }
        }
        Ok(())
    }

    /// The name of the folder of the project.
    fn base(&self) -> String {
        let name = self.root.file_name();
        name.map_or_else(|| "project".into(), |n| n.to_string_lossy().into_owned())
    }

    /// The files of several containers, and which one is that of the project.
    fn compose(&mut self) -> Result<Compose, Wrong> {
        const FILES: &str = "dockerComposeFile";
        let files = match self.given.get(FILES) {
            Some(Value::String(one)) => vec![self.filled(one)],
            many => self.texts(many, FILES)?,
        };
        let folder = self.root.join(self.file);
        let folder = folder.parent().unwrap_or(self.root).to_path_buf();
        let service = self.text("service")?.filter(|s| is_service(s));
        let run = match self.given.get("runServices") {
            None | Some(Value::Null) => None,
            list => Some(self.texts(list, "runServices")?),
        };
        if run.iter().flatten().any(|name| !is_service(name)) {
            return Err(Wrong::Shape("runServices"));
        }
        Ok(Compose {
            files: files.iter().map(|file| beside(&folder, file)).collect(),
            service: service.ok_or(Wrong::Shape("service"))?,
            run,
            doors: Vec::new(),
        })
    }

    fn source(&mut self) -> Result<Source, Wrong> {
        let empty = Map::new();
        let build = match self.given.get("build") {
            Some(Value::Object(build)) => Some(build),
            None | Some(Value::Null) => None,
            Some(_) => return Err(Wrong::Shape("build")),
        };
        // The older way to write it has the file beside the image.
        let file = build.and_then(|b| b.get("dockerfile"));
        let file = file.or_else(|| self.given.get("dockerFile"));
        if let Some(file) = file {
            let Value::String(file) = file else {
                return Err(Wrong::Shape("build.dockerfile"));
            };
            let build = build.unwrap_or(&empty);
            let context = build.get("context").or_else(|| self.given.get("context"));
            let context = match context {
                None | Some(Value::Null) => ".".to_owned(),
                Some(Value::String(context)) => self.filled(context),
                Some(_) => return Err(Wrong::Shape("build.context")),
            };
            let folder = self.root.join(self.file);
            let folder = folder.parent().unwrap_or(self.root).to_path_buf();
            let file = folder.join(self.filled(file));
            let target = match build.get("target") {
                None | Some(Value::Null) => None,
                Some(Value::String(target)) => Some(self.filled(target)),
                Some(_) => return Err(Wrong::Shape("build.target")),
            };
            let cache = match build.get("cacheFrom") {
                Some(Value::String(one)) => vec![self.filled(one)],
                many => self.texts(many, "build.cacheFrom")?,
            };
            return Ok(Source::Build(Build {
                file,
                context: folder.join(context),
                args: self.variables(build.get("args"), "build.args")?,
                target,
                options: self.texts(build.get("options"), "build.options")?,
                cache,
            }));
        }
        match self.text("image")? {
            // It would be read as an option of Docker.
            Some(image) if image.starts_with('-') => Err(Wrong::Shape("image")),
            Some(image) if !image.trim().is_empty() => Ok(Source::Image(image)),
            _ => Err(Wrong::NoImage),
        }
    }

    fn text(&mut self, name: &'static str) -> Result<Option<String>, Wrong> {
        match self.given.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(self.filled(text))),
            Some(_) => Err(Wrong::Shape(name)),
        }
    }

    fn flag(&self, name: &'static str, usual: bool) -> Result<bool, Wrong> {
        match self.given.get(name) {
            None | Some(Value::Null) => Ok(usual),
            Some(Value::Bool(flag)) => Ok(*flag),
            Some(_) => Err(Wrong::Shape(name)),
        }
    }

    fn texts(&mut self, from: Option<&Value>, name: &'static str) -> Result<Vec<String>, Wrong> {
        let list = match from {
            None | Some(Value::Null) => return Ok(Vec::new()),
            Some(Value::Array(list)) => list,
            Some(_) => return Err(Wrong::Shape(name)),
        };
        list.iter()
            .map(|one| match one {
                Value::String(text) => Ok(self.filled(text)),
                _ => Err(Wrong::Shape(name)),
            })
            .collect()
    }

    fn variables(
        &mut self,
        from: Option<&Value>,
        name: &'static str,
    ) -> Result<Vec<Variable>, Wrong> {
        let all = match from {
            None | Some(Value::Null) => return Ok(Vec::new()),
            Some(Value::Object(all)) => all,
            Some(_) => return Err(Wrong::Shape(name)),
        };
        all.iter()
            .map(|(variable, value)| {
                if variable.is_empty() || variable.contains(['=', '\0', '\n']) {
                    return Err(Wrong::Shape(name));
                }
                self.from_here = false;
                let value = match value {
                    Value::Null => None,
                    Value::String(text) => Some(self.filled(text)),
                    Value::Number(number) => Some(number.to_string()),
                    Value::Bool(flag) => Some(flag.to_string()),
                    _ => return Err(Wrong::Shape(name)),
                };
                Ok(Variable {
                    name: variable.clone(),
                    value,
                    from_here: self.from_here,
                })
            })
            .collect()
    }

    fn mounts(&mut self) -> Result<Vec<Mount>, Wrong> {
        let list = match self.given.get("mounts") {
            None | Some(Value::Null) => return Ok(Vec::new()),
            Some(Value::Array(list)) => list,
            Some(_) => return Err(Wrong::Shape("mounts")),
        };
        list.iter()
            .map(|one| match one {
                Value::String(told) => Ok(mount(self.filled(told))),
                Value::Object(parts) => {
                    let mut part = |name: &str| match parts.get(name) {
                        Some(Value::String(text)) => Some(self.filled(text)),
                        _ => None,
                    };
                    let kind = part("type").ok_or(Wrong::Shape("mounts"))?;
                    let target = part("target").ok_or(Wrong::Shape("mounts"))?;
                    let mut fields = vec![format!("type={kind}")];
                    fields.extend(part("source").map(|s| format!("source={s}")));
                    fields.push(format!("target={target}"));
                    Ok(mount(joined(&fields)))
                }
                _ => Err(Wrong::Shape("mounts")),
            })
            .collect()
    }

    /// The doors the older `appPort` opens: `3000`, `"8000:80"`.
    fn published(&mut self) -> Result<Vec<String>, Wrong> {
        let list = match self.given.get("appPort") {
            None | Some(Value::Null) => return Ok(Vec::new()),
            Some(Value::Array(list)) => list.clone(),
            Some(one) => vec![one.clone()],
        };
        list.iter()
            .map(|one| match one {
                Value::Number(port) => port
                    .as_u64()
                    .and_then(|p| u16::try_from(p).ok())
                    .map(compose::own)
                    .ok_or(Wrong::Shape("appPort")),
                Value::String(told) if !told.starts_with('-') => Ok(self.filled(told)),
                _ => Err(Wrong::Shape("appPort")),
            })
            .collect()
    }

    /// Adds the doors of `forwardPorts`, each seen from this computer alone,
    /// and gives those of another container.
    fn forwarded(&mut self, ports: &mut Vec<String>) -> Result<Vec<String>, Wrong> {
        let list = match self.given.get("forwardPorts") {
            None | Some(Value::Null) => return Ok(Vec::new()),
            Some(Value::Array(list)) => list,
            Some(_) => return Err(Wrong::Shape("forwardPorts")),
        };
        let mut left = Vec::new();
        for one in list {
            let port = match one {
                Value::Number(port) => port.as_u64().and_then(|p| u16::try_from(p).ok()),
                Value::String(told) => {
                    let port = told.strip_prefix("localhost:").unwrap_or(told).parse();
                    if port.is_err() {
                        left.push(told.clone());
                        continue;
                    }
                    port.ok()
                }
                _ => None,
            };
            let port = compose::own(port.ok_or(Wrong::Shape("forwardPorts"))?);
            if !ports.contains(&port) {
                ports.push(port);
            }
        }
        Ok(left)
    }

    fn commands(&mut self, name: &'static str) -> Result<Vec<Command>, Wrong> {
        match self.given.get(name) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Object(all)) => {
                let mut commands = Vec::new();
                for one in all.values() {
                    commands.extend(self.command(one).ok_or(Wrong::Shape(name))?);
                }
                Ok(commands)
            }
            Some(one) => Ok(self
                .command(one)
                .ok_or(Wrong::Shape(name))?
                .into_iter()
                .collect()),
        }
    }

    /// A command, or none when it is empty; nothing when it is not one.
    fn command(&mut self, one: &Value) -> Option<Option<Command>> {
        match one {
            Value::String(line) => {
                let line = self.filled(line);
                Some((!line.trim().is_empty()).then_some(Command::Line(line)))
            }
            Value::Array(words) => {
                let words: Option<Vec<String>> = words
                    .iter()
                    .map(|word| match word {
                        Value::String(word) => Some(self.filled(word)),
                        _ => None,
                    })
                    .collect();
                let words = words?;
                let some = words.first().is_some_and(|program| !program.is_empty());
                Some(some.then_some(Command::Words(words)))
            }
            _ => None,
        }
    }

    /// A text with its variables replaced. Those of the container are left:
    /// it does not run yet.
    fn filled(&mut self, text: &str) -> String {
        replaced(text, &mut |name, rest| {
            let root = || {
                let root = vyron_core::process::plain(self.root);
                root.to_string_lossy().into_owned()
            };
            match name {
                "localEnv" | "env" => {
                    let (variable, usual) = rest?.split_once(':').unwrap_or((rest?, ""));
                    if !self.reads.iter().any(|r| r == variable) {
                        self.reads.push(variable.to_owned());
                    }
                    self.from_here = true;
                    Some((self.here)(variable).unwrap_or_else(|| usual.to_owned()))
                }
                "localWorkspaceFolder" => Some(root()),
                "localWorkspaceFolderBasename" => Some(self.base()),
                "containerWorkspaceFolder" => Some(self.folder.clone()),
                "containerWorkspaceFolderBasename" => {
                    let last = self.folder.trim_end_matches('/').rsplit('/').next();
                    last.map(str::to_owned)
                }
                "devcontainerId" => Some(id(self.root, self.file)),
                _ => None,
            }
        })
    }
}

/// Adds what a tool asks for the container it is in, from what it says of
/// itself. An error is what does not have the shape it should.
pub(crate) fn add_tool(
    root: &Path,
    described: &mut Description,
    given: &Map<String, Value>,
) -> Result<(), &'static str> {
    let file = described.file.clone();
    let mut reader = Reader {
        root,
        file: &file,
        // It is the project that says what is read of this computer.
        here: &|_| None,
        given,
        folder: described.folder.clone(),
        reads: Vec::new(),
        from_here: false,
    };
    let mut add = || {
        described.privileged |= reader.flag("privileged", false)?;
        described.init |= reader.flag("init", false)?;
        for right in reader.texts(given.get("capAdd"), "capAdd")? {
            if !described.rights.contains(&right) {
                described.rights.push(right);
            }
        }
        for wall in reader.texts(given.get("securityOpt"), "securityOpt")? {
            if !described.walls.contains(&wall) {
                described.walls.push(wall);
            }
        }
        for mount in reader.mounts()? {
            // The project has the last word on what is at a place.
            if !described.mounts.iter().any(|m| m.target == mount.target) {
                described.mounts.push(mount);
            }
        }
        described.entries.extend(reader.text("entrypoint")?);
        Ok(())
    };
    add().map_err(|wrong| match wrong {
        Wrong::Shape(name) => name,
        _ => "",
    })
}

/// What an image says of the containers made from it.
#[derive(Debug, Default)]
pub(crate) struct OfImage {
    pub container_user: Option<String>,
    pub remote_user: Option<String>,
    pub container_env: Vec<Variable>,
    pub remote_env: Vec<Variable>,
    pub init: bool,
    pub inside: Vec<(Moment, Vec<Command>)>,
    /// What it asks of this computer: it was not shown before the container
    /// was made, so it does not get it.
    pub left_out: Vec<String>,
}

/// Reads what an image says: one description, or several, the last one
/// first obeyed. What cannot be read counts for nothing.
pub(crate) fn of_image(root: &Path, described: &Description, metadata: &str) -> OfImage {
    let all = match serde_json::from_str(metadata) {
        Ok(Value::Array(all)) => all,
        Ok(one @ Value::Object(_)) => vec![one],
        _ => Vec::new(),
    };
    let mut image = OfImage::default();
    for given in all.iter().filter_map(Value::as_object) {
        let mut reader = Reader {
            root,
            file: &described.file,
            // Nobody was shown that it reads a variable of this computer.
            here: &|_| None,
            given,
            folder: described.folder.clone(),
            reads: Vec::new(),
            from_here: false,
        };
        let _ = reader.add_to(&mut image);
        let asks = ["privileged", "capAdd", "securityOpt", "mounts"];
        for name in asks {
            let asked = given.get(name).filter(|v| !is_empty(v));
            if asked.is_some_and(|v| *v != Value::Bool(false))
                && !image.left_out.iter().any(|l| l == name)
            {
                image.left_out.push(name.to_owned());
            }
        }
    }
    image
}

/// What names the container of this description on this computer.
pub fn id(root: &Path, file: &Path) -> String {
    let mut print = Sha256::new();
    print.update(root.as_os_str().as_encoded_bytes());
    print.update([0]);
    print.update(file.as_os_str().as_encoded_bytes());
    let mut id = hex(print);
    id.truncate(32);
    id
}

pub(crate) fn hex(print: Sha256) -> String {
    let print = print.finalize();
    print.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Replaces each `${name}` and `${name:rest}` that `by` knows.
pub(crate) fn replaced(
    text: &str,
    by: &mut dyn FnMut(&str, Option<&str>) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut left = text;
    while let Some(at) = left.find("${") {
        out.push_str(&left[..at]);
        let inner = &left[at + 2..];
        let Some(end) = inner.find('}') else {
            left = &left[at..];
            break;
        };
        let (name, rest) = match inner[..end].split_once(':') {
            Some((name, rest)) => (name, Some(rest)),
            None => (&inner[..end], None),
        };
        match by(name, rest) {
            Some(value) => out.push_str(&value),
            None => out.push_str(&left[at..at + end + 3]),
        }
        left = &inner[end + 1..];
    }
    out.push_str(left);
    out
}

/// A path from this folder, without its steps up: Compose does the same.
fn beside(folder: &Path, file: &str) -> PathBuf {
    let mut path = PathBuf::new();
    for part in folder.join(file).components() {
        match part {
            Component::ParentDir => drop(path.pop()),
            Component::CurDir => {}
            part => path.push(part),
        }
    }
    path
}

/// Whether this can name a container of several: it is a word for Docker.
fn is_service(name: &str) -> bool {
    let good = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
    !name.starts_with('-') && !name.is_empty() && name.chars().all(good)
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Object(all) => all.is_empty(),
        Value::Array(all) => all.is_empty(),
        _ => false,
    }
}

/// A folder of this computer, for Docker.
pub(crate) fn bind(source: &str, target: &str) -> Mount {
    mount(joined(&[
        "type=bind".to_owned(),
        format!("source={source}"),
        format!("target={target}"),
    ]))
}

/// Fields on one line, as Docker reads them: a comma in a path is no end.
fn joined(fields: &[String]) -> String {
    let field = |field: &String| match field.contains([',', '"']) {
        true => format!("\"{}\"", field.replace('"', "\"\"")),
        false => field.clone(),
    };
    fields.iter().map(field).collect::<Vec<_>>().join(",")
}

/// The fields of such a line.
fn fields(told: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut quoted = false;
    let mut chars = told.chars().peekable();
    while let Some(c) = chars.next() {
        let last = fields.len() - 1;
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                fields[last].push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(String::new()),
            c => fields[last].push(c),
        }
    }
    fields
}

/// Whether a line for Docker says clearly that its folder is only read.
pub(crate) fn is_closed(told: &str) -> bool {
    let mut closed = false;
    for field in fields(told) {
        let field = field.trim().to_ascii_lowercase();
        let (name, value) = field.split_once('=').unwrap_or((&field, "true"));
        match name {
            "readonly" | "ro" => closed = ["1", "t", "true"].contains(&value),
            // What opens it again, in whole or in part.
            "rw" | "bind-recursive" | "bind-nonrecursive" => return false,
            _ => {}
        }
    }
    closed
}

/// What a line for Docker says of a folder.
pub(crate) fn mount(told: String) -> Mount {
    let (mut source, mut target, mut kind) = (None, None, None);
    for field in fields(&told) {
        let Some((name, value)) = field.split_once('=') else {
            continue;
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "source" | "src" => source = Some(value.to_owned()),
            "target" | "destination" | "dst" => target = Some(value.to_owned()),
            "type" => kind = Some(value.to_owned()),
            _ => {}
        }
    }
    // Without a type, Docker makes a volume.
    let bound = kind.as_deref() == Some("bind");
    Mount {
        told,
        source,
        target,
        bound,
    }
}

impl Description {
    /// What the container asks of this computer, the gravest first.
    pub fn asks(&self, root: &Path) -> Vec<Ask> {
        let mut asks: Vec<Ask> = Vec::new();
        asks.extend(self.here.iter().map(|c| Ask::RunsHere(c.shown())));
        if self.privileged {
            asks.push(Ask::AllRights);
        }
        let own = vyron_core::process::plain(root);
        for mount in self.project.iter().chain(&self.mounts) {
            let Some(source) = mount.source.as_ref().filter(|_| mount.bound) else {
                continue;
            };
            if Path::new(source) != own {
                asks.push(Ask::folder(source.clone(), is_closed(&mount.told)));
            }
        }
        // The options for the build come from the same file.
        let build = match &self.source {
            Source::Build(build) => build.options.as_slice(),
            Source::Image(_) | Source::Compose(_) => &[],
        };
        let options = self.options.iter().chain(build);
        asks.extend(options.map(|o| Ask::Option(o.clone())));
        let rights = self.rights.iter().chain(&self.walls);
        asks.extend(rights.map(|r| Ask::Right(r.clone())));
        asks.extend(self.reads.iter().map(|v| Ask::Variable(v.clone())));
        asks.extend(self.ports.iter().map(|p| Ask::Port(p.clone())));
        if let Source::Compose(compose) = &self.source {
            let doors = compose.doors.iter();
            asks.extend(doors.map(|(_, port)| Ask::Port(compose::own(*port))));
        }
        asks
    }
}

#[cfg(test)]
mod tests;
