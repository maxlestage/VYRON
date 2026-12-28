//! The Docker of this computer: it makes the container of a project, starts
//! it, stops it, and runs commands in it.
//!
//! Its `docker` is given words, never a line for a shell, and what it answers
//! is read as data. All this works on the thread that calls it.

use crate::description::{self, Command, Description, Moment, OfImage, Source, Variable};
use crate::tools::bring::Finder;
use crate::tools::{self, Content, People, Refused, Tools};
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use vyron_core::process::{self, Ended, Order, Outputs};
use vyron_platform_core::TaskId;

/// The project whose container it is.
const PROJECT: &str = "dev.vyron.project";

/// The file its description came from.
const FILE: &str = "dev.vyron.file";

/// What its description was when it was made.
const PRINT: &str = "dev.vyron.description";

/// Where an image keeps what it says of itself.
const METADATA: &str = "devcontainer.metadata";

/// How long Docker has for a short question.
const SHORT: Duration = Duration::from_secs(30);

/// How long the shell of the container has to say its variables.
const PROBE: Duration = Duration::from_secs(15);

/// How much of an answer is kept, in bytes.
const MOST_SAID: usize = 4 * 1024 * 1024;

/// How many lines are kept of what failed.
const LAST_LINES: usize = 5;

/// Waits without end, and leaves at once when it is asked to.
const WAIT: &str = "trap 'exit 0' TERM INT; while :; do sleep 1000 & wait $!; done";

/// Written in the container once all that runs once has run.
const READY: &str = "/.vyron-ready";

/// The `docker` of this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Docker {
    program: PathBuf,
}

/// What is being done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The command of the project on this computer.
    Here,
    /// The image comes.
    Getting,
    /// The image is made.
    Building,
    /// The tools of the description come.
    Fetching,
    /// They are added to the image.
    Adding,
    /// The container starts.
    Starting,
    /// A command of the project in the container.
    Inside(Moment),
}

/// What happens meanwhile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// This begins.
    Begins(Phase),
    /// This command of the project runs.
    Runs(String),
    /// A line that was written.
    Line(String),
}

/// Why it does not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Docker is not on this computer.
    NoDocker,
    /// It is there and does not answer: what it says.
    Silent(String),
    /// This did not work: its code, and the last lines.
    Failed {
        /// What was being done.
        phase: Phase,
        /// The code of what failed.
        code: Option<i32>,
        /// The last lines it wrote.
        said: String,
    },
    /// This tool cannot be added.
    Tool(String, Refused),
    /// The tools ask more of this computer than the description says: the
    /// person has to see it first. Nothing was made.
    Asks(Tools),
    /// The person stopped it.
    Stopped,
}

/// Whether the container that is there is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Again {
    /// It starts as it is; it is made when there is none.
    AsItIs,
    /// It is made again: what was put in it, outside the project, goes.
    Anew,
}

/// The container of a project, as Docker has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct There {
    /// Its number for Docker.
    pub id: String,
    /// Whether it runs.
    pub running: bool,
    /// The file its description came from.
    pub file: PathBuf,
    /// What its description was.
    pub print: String,
}

/// A container that runs, ready for commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inside {
    /// Its number for Docker.
    pub id: String,
    /// Who runs the commands.
    pub user: String,
    /// The folder of the project there.
    pub folder: String,
    /// The shell of that person.
    pub shell: String,
    /// The variables the project gives.
    pub env: Vec<Variable>,
    /// Those the settings of the shell add: a terminal reads them by itself.
    pub shell_env: Vec<Variable>,
    /// Whether it goes on once VYRON is closed.
    pub goes_on: bool,
    /// What the image asks for by itself and does not get: nobody was shown
    /// it.
    pub left_out: Vec<String>,
}

/// A command for the container, to be started on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exec {
    /// The program: `docker`.
    pub program: PathBuf,
    /// Its arguments, up to the program that runs in the container.
    pub args: Vec<String>,
    /// The variables `docker` is given; none for one it does not have. They
    /// may hold a secret.
    pub env: Vec<(String, Option<String>)>,
}

/// Whether a text can mark a run: it is written in a script.
pub fn is_mark(mark: &str) -> bool {
    !mark.is_empty() && mark.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// What Docker says of an image or of a container.
#[derive(Debug, Default)]
struct Config {
    user: Option<String>,
    env: Vec<(String, String)>,
    /// What the image starts by itself.
    starts: Vec<String>,
    /// What it says of itself, as it says it.
    metadata: String,
    of_image: OfImage,
}

/// Whether the value of this variable reaches `docker` in its own variables,
/// away from the list of programs that everybody can read: not one that
/// `docker` itself would follow.
fn passes_by_name(variable: &Variable) -> bool {
    const ITS_OWN: [&str; 16] = [
        "PATH",
        "HOME",
        "SHELL",
        "PWD",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "PROGRAMFILES",
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
        "TEMP",
        "TMP",
        "TMPDIR",
    ];
    const FAMILIES: [&str; 9] = [
        "DOCKER_",
        "BUILDKIT_",
        "BUILDX_",
        "SSH_",
        "SSL_",
        "XDG_",
        "OTEL_",
        "GODEBUG",
        "LD_",
    ];
    let name = variable.name.to_ascii_uppercase();
    (variable.from_here || variable.value.is_none())
        && !name.ends_with("_PROXY")
        && !ITS_OWN.contains(&name.as_str())
        && !FAMILIES.iter().any(|f| name.starts_with(f))
}

/// Adds variables to the words given to `docker`.
fn give(
    all: &[Variable],
    option: &str,
    args: &mut Vec<String>,
    env: &mut Vec<(String, Option<String>)>,
) {
    for variable in all {
        if passes_by_name(variable) {
            env.push((variable.name.clone(), variable.value.clone()));
            args.extend([option.to_owned(), variable.name.clone()]);
        } else if let Some(value) = &variable.value {
            args.extend([option.to_owned(), format!("{}={value}", variable.name)]);
        }
    }
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).collect()
}

/// What `docker` is asked.
struct Asked<'a> {
    args: Vec<String>,
    env: Vec<(String, Option<String>)>,
    folder: &'a Path,
    limit: Option<Duration>,
}

impl Asked<'_> {
    fn new(args: Vec<String>) -> Asked<'static> {
        Asked {
            args,
            env: Vec::new(),
            folder: Path::new("."),
            limit: Some(SHORT),
        }
    }
}

impl Docker {
    /// That of this computer, if it is there.
    pub fn here() -> Option<Docker> {
        process::which("docker").map(Docker::at)
    }

    /// This one.
    pub fn at(program: PathBuf) -> Docker {
        Docker { program }
    }

    /// Runs `docker` to its end, and gives what it wrote.
    fn ask(
        &self,
        asked: Asked,
        stop: &AtomicBool,
        say: &mut dyn FnMut(&str),
    ) -> Result<(Ended, Vec<u8>), Fault> {
        let mut through = vec![self.program.clone().into_os_string()];
        through.extend(asked.args.into_iter().map(OsString::from));
        let env = asked.env.into_iter();
        let env = env.map(|(name, value)| (name.into(), value.map(Into::into)));
        follow(
            String::new(),
            through,
            env.collect(),
            asked.folder,
            asked.limit,
            stop,
            say,
        )
    }

    /// The answer to a short question; what it wrote when it failed.
    fn answer(
        &self,
        args: Vec<String>,
        stop: &AtomicBool,
    ) -> Result<Result<String, String>, Fault> {
        let (ended, said) = self.ask(Asked::new(args), stop, &mut |_| {})?;
        let said = String::from_utf8_lossy(&said).into_owned();
        match ended {
            Ended::Succeeded => Ok(Ok(said)),
            Ended::Stopped => Err(Fault::Stopped),
            Ended::NotStarted(why) => Err(Fault::Silent(why)),
            Ended::Failed(_) | Ended::TimedOut | Ended::Lost => Ok(Err(last_lines(&said))),
        }
    }

    /// Whether it answers: installed, it may not have been started.
    pub fn answers(&self, stop: &AtomicBool) -> Result<(), Fault> {
        let asked = words(&["version", "--format", "{{.Server.Version}}"]);
        self.answer(asked, stop)?.map(drop).map_err(Fault::Silent)
    }

    /// The container of this project, running or not.
    pub fn there(&self, root: &Path, stop: &AtomicBool) -> Result<Option<There>, Fault> {
        let mut asked = words(&["ps", "--all", "--no-trunc", "--format"]);
        asked.push(format!(
            "vyron {{{{.ID}}}} {{{{.State}}}} {{{{.Label \"{PRINT}\"}}}} {{{{.Label \"{FILE}\"}}}}"
        ));
        asked.push("--filter".into());
        asked.push(format!("label={PROJECT}={}", project(root)));
        let said = self.answer(asked, stop)?.map_err(Fault::Silent)?;
        let mut all = said.lines().filter_map(|line| {
            let mut parts = line.strip_prefix("vyron ")?.splitn(4, ' ');
            Some(There {
                id: parts.next()?.to_owned(),
                running: parts.next()? == "running",
                print: parts.next()?.to_owned(),
                file: PathBuf::from(parts.next()?),
            })
        });
        // The one made last comes first.
        Ok(all.next())
    }

    /// Starts the container of a project: makes it when there is none, or
    /// when it is asked anew. The person has been shown what it asks of this
    /// computer, and what `tools` ask; without them, those of the description
    /// come, and [`Fault::Asks`] says when they ask for more.
    pub fn start(
        &self,
        root: &Path,
        described: &Description,
        (again, tools): (Again, Option<&Tools>),
        stop: &AtomicBool,
        say: &mut dyn FnMut(Step),
    ) -> Result<Inside, Fault> {
        self.answers(stop)?;
        let there = self.there(root, stop)?;
        let made = there.is_none() || again == Again::Anew;
        let come = match tools {
            None if made && !described.tools.is_empty() => {
                say(Step::Begins(Phase::Fetching));
                let come = fetched(root, described, stop)?;
                if come.asks(root, described).iter().any(|a| a.is_serious()) {
                    return Err(Fault::Asks(come));
                }
                Some(come)
            }
            _ => None,
        };
        let tools = come.as_ref().or(tools);
        let whole = tools.map(|tools| tools.with(root, described));
        let whole = whole
            .transpose()
            .map_err(|(name, why)| Fault::Tool(name, why))?;
        let described = whole.as_ref().unwrap_or(described);
        for command in &described.here {
            say(Step::Begins(Phase::Here));
            say(Step::Runs(command.shown()));
            let (line, through) = match command {
                Command::Line(line) => (line.clone(), Vec::new()),
                Command::Words(words) => {
                    let words = words.iter().map(OsString::from).collect();
                    (String::new(), words)
                }
            };
            let mut tell = |line: &str| say(Step::Line(line.to_owned()));
            let done = follow(line, through, Vec::new(), root, None, stop, &mut tell)?;
            finished(Phase::Here, done)?;
        }
        let kept = match (there, again) {
            (Some(there), Again::AsItIs) => {
                if !there.running {
                    say(Step::Begins(Phase::Starting));
                    let asked = Asked {
                        limit: None,
                        ..Asked::new(words(&["start", &there.id]))
                    };
                    self.told(Phase::Starting, asked, stop, say)?;
                }
                there.id
            }
            (there, _) => {
                let made = self.make(root, described, (there, tools), stop, say);
                if made.is_err() {
                    self.clear(root);
                }
                made?
            }
        };
        let joined = self.join(root, described, &kept, stop, say);
        // Stopped before it was ready, it is of no use.
        if joined == Err(Fault::Stopped) && !self.is_ready(&kept) {
            self.clear(root);
        }
        joined
    }

    /// Takes away what was being made. Not stopped: it would be left there.
    fn clear(&self, root: &Path) {
        let go_on = AtomicBool::new(false);
        if let Ok(Some(there)) = self.there(root, &go_on) {
            let _ = self.remove(&there.id);
        }
    }

    fn is_ready(&self, id: &str) -> bool {
        let asked = words(&["exec", "-u", "0", id, "/bin/sh", "-c"]);
        let asked = [asked, vec![format!("[ -e {READY} ]")]].concat();
        matches!(self.answer(asked, &AtomicBool::new(false)), Ok(Ok(_)))
    }

    /// Runs `docker` and tells what it writes; an error when it fails.
    fn told(
        &self,
        phase: Phase,
        asked: Asked,
        stop: &AtomicBool,
        say: &mut dyn FnMut(Step),
    ) -> Result<(), Fault> {
        let mut tell = |line: &str| say(Step::Line(line.to_owned()));
        finished(phase, self.ask(asked, stop, &mut tell)?)
    }

    /// Makes the image, then the container. Gives the number of the latter.
    fn make(
        &self,
        root: &Path,
        described: &Description,
        (there, tools): (Option<There>, Option<&Tools>),
        stop: &AtomicBool,
        say: &mut dyn FnMut(Step),
    ) -> Result<String, Fault> {
        let (mut image, asked) = image(root, described);
        let has = |name: &str| self.answer(words(&["image", "inspect", name]), stop);
        match asked {
            Some(asked) => {
                say(Step::Begins(Phase::Building));
                self.told(Phase::Building, asked, stop, say)?;
            }
            None => {
                let known = has(&image)?.is_ok();
                if !known || there.is_some() {
                    say(Step::Begins(Phase::Getting));
                    let asked = Asked {
                        limit: None,
                        ..Asked::new(words(&["pull", &image]))
                    };
                    match self.told(Phase::Getting, asked, stop, say) {
                        // Made on this computer, or no network: it is there.
                        Err(Fault::Failed { .. }) if known => {}
                        other => other?,
                    }
                }
            }
        }
        if let Some(tools) = tools {
            say(Step::Begins(Phase::Adding));
            image = self.add(root, described, &image, tools, stop, say)?;
        }
        // The one that is there goes once the new image is known to be good.
        if let Some(there) = there {
            self.remove(&there.id)?;
        }
        say(Step::Begins(Phase::Starting));
        let config = self.config(root, described, "image", &image, stop)?;
        let (args, env) = run_words(root, described, &config, &image);
        let asked = Asked {
            env,
            limit: None,
            ..Asked::new(args)
        };
        self.told(Phase::Starting, asked, stop, say)?;
        let there = self.there(root, stop)?;
        there.map(|t| t.id).ok_or_else(|| Fault::Failed {
            phase: Phase::Starting,
            code: None,
            said: String::new(),
        })
    }

    /// Adds its tools to an image, and gives the name of the one it makes.
    fn add(
        &self,
        root: &Path,
        described: &Description,
        image: &str,
        tools: &Tools,
        stop: &AtomicBool,
        say: &mut dyn FnMut(Step),
    ) -> Result<String, Fault> {
        let config = self.config(root, described, "image", image, stop)?;
        let user = config.user.as_deref().unwrap_or_default();
        let recipe = tools.recipe(&config.metadata, user, &people(described, &config));
        let recipe = recipe.map_err(|(name, why)| Fault::Tool(name, why))?;
        let folder = Folder::new(&recipe).map_err(|e| Fault::Failed {
            phase: Phase::Adding,
            code: None,
            said: e.to_string(),
        })?;
        let name = with_tools(root, &described.file);
        let from = format!("VYRON_BASE={image}");
        let place = process::plain(&folder.0).to_string_lossy().into_owned();
        let asked = Asked {
            limit: None,
            ..Asked::new(words(&["build", "-t", &name, "--build-arg", &from, &place]))
        };
        self.told(Phase::Adding, asked, stop, say)?;
        Ok(name)
    }

    /// Runs what the project asks in a container that started, and learns how
    /// to run commands in it.
    fn join(
        &self,
        root: &Path,
        described: &Description,
        id: &str,
        stop: &AtomicBool,
        say: &mut dyn FnMut(Step),
    ) -> Result<Inside, Fault> {
        let config = self.config(root, described, "container", id, stop)?;
        let of_image = &config.of_image;
        let user = people(described, &config).remote;

        let root_script = |script: &str, more: &[&str]| {
            let asked = words(&["exec", "-u", "0", id, "/bin/sh", "-c", script, "vyron"]);
            [asked, words(more)].concat()
        };
        if described.same_number
            && let Some((number, group)) = owner(root)
            && is_name(&user)
        {
            let numbers = [user.as_str(), &number.to_string(), &group.to_string()];
            // Without it the files are only harder to write.
            let _ = self.answer(root_script(SAME_NUMBER, &numbers), stop)?;
        }
        let mut inside = Inside {
            id: id.to_owned(),
            user,
            folder: described.folder.clone(),
            shell: "/bin/sh".into(),
            env: env_of(described, &config),
            shell_env: Vec::new(),
            goes_on: described.goes_on,
            left_out: of_image.left_out.clone(),
        };
        let asked = words(&["exec", "-u", &inside.user, id, "/bin/sh", "-c", SHELL]);
        match self.answer(asked, stop)? {
            Ok(said) => {
                let shell = said.lines().find_map(|l| l.strip_prefix("vyron "));
                if let Some(shell) = shell.filter(|s| s.starts_with('/')) {
                    inside.shell = shell.to_owned();
                }
            }
            Err(said) => {
                return Err(Fault::Failed {
                    phase: Phase::Starting,
                    code: None,
                    said,
                });
            }
        }
        let mut ready = self.is_ready(id);
        if !ready {
            // Without it the tools of the image are only harder to find.
            let _ = self.answer(root_script(KEEPS_PATH, &[]), stop)?;
        }
        inside.shell_env = self.probe(&inside, &config, stop)?;

        let all = Moment::ALL.iter().map(|(moment, _)| *moment);
        for moment in all {
            if moment.each_start() && !ready {
                let _ = self.answer(root_script(&format!(": > {READY}"), &[]), stop)?;
                ready = true;
            }
            if ready && !moment.each_start() {
                continue;
            }
            let commands = [&of_image.inside, &described.inside].into_iter().flatten();
            for command in commands.filter(|(m, _)| *m == moment).flat_map(|(_, c)| c) {
                say(Step::Begins(Phase::Inside(moment)));
                say(Step::Runs(command.shown()));
                let exec = self.exec(&inside, false, None);
                let mut args = exec.args;
                match command {
                    Command::Line(line) => args.extend(words(&["/bin/sh", "-c", line])),
                    Command::Words(words) => args.extend(words.iter().cloned()),
                }
                let asked = Asked {
                    env: exec.env,
                    limit: None,
                    ..Asked::new(args)
                };
                self.told(Phase::Inside(moment), asked, stop, say)?;
            }
        }
        Ok(inside)
    }

    /// The variables that the settings of the person's shell add: a tool put
    /// there by one of them is then found.
    fn probe(
        &self,
        inside: &Inside,
        config: &Config,
        stop: &AtomicBool,
    ) -> Result<Vec<Variable>, Fault> {
        let mut exec = self.exec(inside, false, None);
        let script = "printf 'vyron-env\\0'; exec cat /proc/self/environ";
        exec.args
            .extend(words(&[&inside.shell, "-l", "-i", "-c", script]));
        let asked = Asked {
            env: exec.env,
            limit: Some(PROBE),
            ..Asked::new(exec.args)
        };
        let (ended, said) = self.ask(asked, stop, &mut |_| {})?;
        match ended {
            Ended::Succeeded => Ok(added(&said, inside, config)),
            Ended::Stopped => Err(Fault::Stopped),
            Ended::Failed(_) | Ended::TimedOut | Ended::Lost | Ended::NotStarted(_) => {
                Ok(Vec::new())
            }
        }
    }

    fn config(
        &self,
        root: &Path,
        described: &Description,
        kind: &str,
        name: &str,
        stop: &AtomicBool,
    ) -> Result<Config, Fault> {
        let asked = words(&[kind, "inspect", "--format", "{{json .Config}}", name]);
        let failed = |said: String| Fault::Failed {
            phase: Phase::Starting,
            code: None,
            said,
        };
        let said = self.answer(asked, stop)?.map_err(failed)?;
        let line = said.lines().find(|l| l.starts_with('{'));
        let config: Value = line
            .and_then(|l| serde_json::from_str(l).ok())
            .ok_or_else(|| failed(last_lines(&said)))?;
        let env = config["Env"].as_array().into_iter().flatten();
        let env = env.filter_map(|v| v.as_str()?.split_once('='));
        let metadata = config["Labels"][METADATA].as_str().unwrap_or_default();
        let starts = ["Entrypoint", "Cmd"].into_iter();
        let starts = starts.flat_map(|name| config[name].as_array().into_iter().flatten());
        Ok(Config {
            starts: starts
                .filter_map(|w| w.as_str().map(str::to_owned))
                .collect(),
            metadata: metadata.to_owned(),
            user: config["User"].as_str().map(str::to_owned),
            env: env.map(|(n, v)| (n.to_owned(), v.to_owned())).collect(),
            of_image: description::of_image(root, described, metadata),
        })
    }

    /// How a command is run in the container; what follows is the program
    /// there and its arguments. With a mark, [`Docker::end`] can end it.
    pub fn exec(&self, inside: &Inside, terminal: bool, mark: Option<&str>) -> Exec {
        let mut args = words(&["exec", "-u", &inside.user, "-w", &inside.folder]);
        let mut env = Vec::new();
        if terminal {
            args.extend(words(&["-i", "-t", "-e", "TERM", "-e", "COLORTERM"]));
        } else {
            give(&inside.shell_env, "-e", &mut args, &mut env);
        }
        give(&inside.env, "-e", &mut args, &mut env);
        if let Some(mark) = mark {
            args.extend(["-e".into(), format!("VYRON_RUN={mark}")]);
        }
        args.push(inside.id.clone());
        Exec {
            program: self.program.clone(),
            args,
            env,
        }
    }

    /// Ends what was started with this mark: once `docker` is gone, what it
    /// ran in the container goes on. The one who ran it does: the variables
    /// of a program are hidden from the others, the administrator of the
    /// container among them.
    pub fn end(&self, inside: &Inside, mark: &str) -> Result<(), Fault> {
        if !is_mark(mark) {
            return Ok(());
        }
        let script = END.replace("MARK", mark);
        let asked = words(&[
            "exec",
            "-u",
            &inside.user,
            &inside.id,
            "/bin/sh",
            "-c",
            &script,
        ]);
        self.answer(asked, &AtomicBool::new(false))?
            .map(drop)
            .map_err(Fault::Silent)
    }

    /// Makes a folder there for the one who runs the commands, with the files
    /// of this one of here.
    pub(crate) fn lend(&self, inside: &Inside, folder: &Path, there: &str) -> Result<(), Fault> {
        let (id, user) = (inside.id.as_str(), inside.user.as_str());
        self.short(&["exec", "-u", user, id, "mkdir", "-m", "700", there])?;
        let is_empty = std::fs::read_dir(folder).is_ok_and(|mut files| files.next().is_none());
        if is_empty {
            return Ok(());
        }
        let from = format!("{}/.", process::plain(folder).display());
        self.short(&["cp", &from, &format!("{id}:{there}")])?;
        // Docker gives them to the administrator.
        self.short(&["exec", "-u", "0", id, "chown", "-R", user, there])
    }

    /// Brings a folder of there, or a file, in the place of this one of here,
    /// and takes it away there.
    pub(crate) fn bring(&self, id: &str, there: &str, here: &Path) -> Result<(), Fault> {
        let all = if here.is_dir() { "/." } else { "" };
        let to = process::plain(here).to_string_lossy().into_owned();
        let brought = self.short(&["cp", &format!("{id}:{there}{all}"), &to]);
        self.short(&["exec", "-u", "0", id, "rm", "-rf", there])?;
        brought
    }

    /// Copies a file of there in this one of here: what a link leads to, not
    /// the link.
    pub(crate) fn copy(&self, id: &str, there: &str, here: &Path) -> Result<(), Fault> {
        let to = process::plain(here).to_string_lossy().into_owned();
        self.short(&["cp", "-L", &format!("{id}:{there}"), &to])
    }

    /// Stops the container; it is kept.
    pub fn stop(&self, id: &str) -> Result<(), Fault> {
        self.short(&["stop", "-t", "3", id])
    }

    /// Takes the container away, and what was put in it outside the project.
    pub fn remove(&self, id: &str) -> Result<(), Fault> {
        self.short(&["rm", "--force", "--volumes", id])
    }

    /// Takes away the images made from this description, once its container is
    /// gone. One that was brought stays: other projects may use it.
    pub fn remove_images(&self, root: &Path, file: &Path) -> Result<(), Fault> {
        for name in [with_tools(root, file), image_name(root, file)] {
            let known =
                self.answer(words(&["image", "inspect", &name]), &AtomicBool::new(false))?;
            if known.is_ok() {
                self.short(&["image", "rm", &name])?;
            }
        }
        Ok(())
    }

    fn short(&self, asked: &[&str]) -> Result<(), Fault> {
        let answer = self.answer(words(asked), &AtomicBool::new(false))?;
        answer.map(drop).map_err(Fault::Silent)
    }

    /// Stops the container without waiting for the answer: VYRON closes, and
    /// the `docker` that does it goes on after.
    pub fn stop_behind(&self, id: &str) {
        let mut command = std::process::Command::new(&self.program);
        process::no_window(&mut command)
            .args(["stop", "-t", "3", id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        // Not started, the container goes on: it is seen again at the next
        // opening of the project.
        let _ = command.spawn();
    }
}

/// Runs a program to its end, and gives what it wrote.
fn follow(
    command: String,
    through: Vec<OsString>,
    env: Vec<(OsString, Option<OsString>)>,
    folder: &Path,
    limit: Option<Duration>,
    stop: &AtomicBool,
    say: &mut dyn FnMut(&str),
) -> Result<(Ended, Vec<u8>), Fault> {
    let id = TaskId::random().map_err(|e| Fault::Silent(e.to_string()))?;
    let order = Order {
        id,
        command,
        through,
        folder: folder.to_path_buf(),
        room: None,
        limit,
        env,
        outputs: Outputs::Apart,
        may: &|| true,
    };
    let mut said = Vec::new();
    let done = process::run(order, stop, &mut |step| {
        if let process::Step::Line(line) = step {
            if said.len() + line.len() <= MOST_SAID {
                said.extend_from_slice(line);
            }
            say(String::from_utf8_lossy(line).trim_end_matches(['\r', '\n']));
        }
    });
    Ok((done.ended().clone(), said))
}

fn finished(phase: Phase, (ended, said): (Ended, Vec<u8>)) -> Result<(), Fault> {
    let said = || last_lines(&String::from_utf8_lossy(&said));
    let (code, said) = match ended {
        Ended::Succeeded => return Ok(()),
        Ended::Stopped => return Err(Fault::Stopped),
        Ended::Failed(code) => (code, said()),
        Ended::NotStarted(why) => (None, why),
        Ended::TimedOut | Ended::Lost => (None, said()),
    };
    Err(Fault::Failed { phase, code, said })
}

fn last_lines(said: &str) -> String {
    let lines: Vec<&str> = said.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(LAST_LINES)..].join("\n")
}

/// What names a project for Docker.
fn project(root: &Path) -> String {
    description::id(root, Path::new(""))
}

/// The name of the image made from this description.
fn image_name(root: &Path, file: &Path) -> String {
    format!("vyron-{}", description::id(root, file))
}

/// The name of that image once its tools are in it.
fn with_tools(root: &Path, file: &Path) -> String {
    format!("{}-tools", image_name(root, file))
}

/// The tools of a description, from where they are published.
fn fetched(root: &Path, described: &Description, stop: &AtomicBool) -> Result<Tools, Fault> {
    let mut finder = Finder::new(root, &described.file, stop);
    let found = tools::gather(described, &mut |name| finder.find(name));
    found.map_err(|(name, why)| match stop.load(Ordering::Relaxed) {
        true => Fault::Stopped,
        false => Fault::Tool(name, why),
    })
}

/// Who is in the container: who the description says, or its image.
fn people(described: &Description, config: &Config) -> People {
    let of_image = &config.of_image;
    let container = described.container_user.clone();
    let container = container.or_else(|| of_image.container_user.clone());
    let container = container.or_else(|| config.user.clone().filter(|u| !u.is_empty()));
    let container = container.unwrap_or_else(|| "root".into());
    let remote = described.remote_user.clone();
    let remote = remote.or_else(|| of_image.remote_user.clone());
    People {
        remote: remote.unwrap_or_else(|| container.clone()),
        container,
    }
}

/// What Docker reads to add tools: a folder of this computer, gone with this.
struct Folder(PathBuf);

impl Folder {
    fn new(recipe: &tools::Recipe) -> std::io::Result<Folder> {
        let id = TaskId::random().map_err(std::io::Error::other)?;
        let path = std::env::temp_dir().join(format!("vyron-tools-{id}"));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path)?;
        let folder = Folder(path);
        let path = &folder.0;
        std::fs::write(path.join("Dockerfile"), &recipe.file)?;
        std::fs::write(path.join("add"), tools::ADD)?;
        for (at, variables) in recipe.variables.iter().enumerate() {
            std::fs::write(path.join(format!("{at}.env")), variables)?;
        }
        for (at, content) in recipe.contents.iter().enumerate() {
            let to = path.join(at.to_string());
            match content {
                Content::Archive(bytes) => std::fs::write(to, bytes.as_slice())?,
                Content::Folder(from) => copied(from, &to, &mut 0)?,
            }
        }
        Ok(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Copies a folder of the project; a link could lead out of it, and is left.
fn copied(from: &Path, to: &Path, files: &mut usize) -> std::io::Result<()> {
    /// A tool is a script and a few files.
    const MOST: usize = 2000;
    std::fs::create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        *files += 1;
        if *files > MOST {
            return Err(std::io::Error::other(format!("> {MOST}")));
        }
        let (kind, to) = (entry.file_type()?, to.join(entry.file_name()));
        if kind.is_dir() {
            copied(&entry.path(), &to, files)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

/// The image of a container, and how it is made when it is made here.
fn image<'a>(root: &'a Path, described: &Description) -> (String, Option<Asked<'a>>) {
    let build = match &described.source {
        Source::Image(image) => return (image.clone(), None),
        Source::Build(build) => build,
    };
    let image = image_name(root, &described.file);
    let path = |path: &Path| process::plain(path).to_string_lossy().into_owned();
    let mut args = words(&["build", "-t", &image, "-f", &path(&build.file)]);
    let mut env = Vec::new();
    args.extend(build.target.iter().map(|t| format!("--target={t}")));
    args.extend(build.cache.iter().map(|c| format!("--cache-from={c}")));
    give(&build.args, "--build-arg", &mut args, &mut env);
    args.extend(build.options.iter().cloned());
    args.push(path(&build.context));
    let asked = Asked {
        args,
        env,
        folder: root,
        limit: None,
    };
    (image, Some(asked))
}

type Env = Vec<(String, Option<String>)>;

/// The words that make the container and start it.
fn run_words(
    root: &Path,
    described: &Description,
    config: &Config,
    image: &str,
) -> (Vec<String>, Env) {
    let mut args = words(&["run", "-d"]);
    let mut env = Vec::new();
    let labels = [
        (PROJECT, project(root)),
        (PRINT, described.print.clone()),
        (FILE, described.file.to_string_lossy().into_owned()),
    ];
    for (name, value) in labels {
        args.extend(["--label".into(), format!("{name}={value}")]);
    }
    for mount in std::iter::once(&described.project).chain(&described.mounts) {
        args.extend(["--mount".into(), mount.told.clone()]);
    }
    if described.init || config.of_image.init {
        args.push("--init".into());
    }
    if described.privileged {
        args.push("--privileged".into());
    }
    args.extend(described.rights.iter().map(|r| format!("--cap-add={r}")));
    args.extend(
        described
            .walls
            .iter()
            .map(|w| format!("--security-opt={w}")),
    );
    args.extend(described.ports.iter().map(|p| format!("--publish={p}")));
    let user = described.container_user.as_ref();
    let user = user.or(config.of_image.container_user.as_ref());
    args.extend(user.map(|u| format!("--user={u}")));
    give(&config.of_image.container_env, "-e", &mut args, &mut env);
    give(&described.container_env, "-e", &mut args, &mut env);
    args.extend(described.options.iter().cloned());
    let entries = described.entries.join("\n");
    if described.waits {
        args.push("--entrypoint=/bin/sh".into());
        args.push(image.to_owned());
        let script = format!("{entries}\n{WAIT}");
        args.extend(words(&["-c", script.trim_start()]));
    } else if !entries.is_empty() {
        // What the image starts comes after what its tools start.
        args.push("--entrypoint=/bin/sh".into());
        args.push(image.to_owned());
        let script = format!("{entries}\nexec \"$@\"");
        args.extend(words(&["-c", &script, "vyron"]));
        args.extend(config.starts.iter().cloned());
    } else {
        args.push(image.to_owned());
    }
    (args, env)
}

/// The variables of the commands: those of the image, then of the project,
/// with what the container has.
fn env_of(described: &Description, config: &Config) -> Vec<Variable> {
    let mut env: Vec<Variable> = Vec::new();
    for variable in config
        .of_image
        .remote_env
        .iter()
        .chain(&described.remote_env)
    {
        let mut variable = variable.clone();
        variable.value = variable.value.map(|value| {
            description::replaced(&value, &mut |name, rest| {
                let (wanted, usual) = rest?.split_once(':').unwrap_or((rest?, ""));
                let found = config.env.iter().find(|(name, _)| name == wanted);
                let value = found.map_or(usual, |(_, value)| value);
                (name == "containerEnv").then(|| value.to_owned())
            })
        });
        env.retain(|v| v.name != variable.name);
        env.push(variable);
    }
    env
}

/// What the shell added, from what it wrote.
fn added(said: &[u8], inside: &Inside, config: &Config) -> Vec<Variable> {
    // These are of that one run.
    const OF_THE_RUN: [&str; 7] = [
        "_",
        "SHLVL",
        "PWD",
        "OLDPWD",
        "TERM",
        "HOSTNAME",
        "COLORTERM",
    ];
    let said = String::from_utf8_lossy(said);
    let Some((_, all)) = said.split_once("vyron-env\0") else {
        return Vec::new();
    };
    let mut added = Vec::new();
    for (name, value) in all.split('\0').filter_map(|v| v.split_once('=')) {
        let known = config.env.iter().any(|(n, v)| n == name && v == value);
        let given = inside.env.iter().any(|v| v.name == name);
        if !known && !given && !OF_THE_RUN.contains(&name) && !name.contains(['\n', '%', ' ']) {
            added.push(Variable {
                name: name.to_owned(),
                value: Some(value.to_owned()),
                from_here: false,
            });
        }
    }
    added
}

/// Whether this is the name of a person, and not a number.
fn is_name(user: &str) -> bool {
    let good = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
    user.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && user.chars().all(good)
}

/// The number of the person who has the project, and that of their group: the
/// container writes there under its own numbers. Docker sees to it on the
/// other systems.
#[cfg(target_os = "linux")]
fn owner(root: &Path) -> Option<(u32, u32)> {
    use std::os::unix::fs::MetadataExt;
    let found = std::fs::metadata(root).ok()?;
    (found.uid() != 0).then(|| (found.uid(), found.gid()))
}

#[cfg(not(target_os = "linux"))]
fn owner(_root: &Path) -> Option<(u32, u32)> {
    None
}

/// Gives a person of the container the number of the one here: `user number
/// group`. Nothing when that number is taken.
const SAME_NUMBER: &str = r#"
old=$(id -u "$1") || exit 0
[ "$old" = 0 ] && exit 0
[ "$old" = "$2" ] && exit 0
grep -q "^[^:]*:[^:]*:$2:" /etc/passwd && exit 0
group=$(id -g "$1")
home=
while IFS=: read -r name _ _ _ _ where _; do
  [ "$name" = "$1" ] && home=$where
done < /etc/passwd
if ! grep -q "^[^:]*:[^:]*:$3:" /etc/group; then
  sed -i "s/^\([^:]*:[^:]*:\)$group:/\1$3:/" /etc/group && group=$3
fi
sed -i "s/^\($1:[^:]*:\)[^:]*:[^:]*:/\1$2:$group:/" /etc/passwd
case $home in
  /?*) chown -R "$2:$group" "$home" ;;
esac
exit 0
"#;

/// The settings of many systems forget where the image says its programs are:
/// `PATH="/usr/bin"` gives way to what is known already.
const KEEPS_PATH: &str = r#"
[ -w /etc/profile ] || exit 0
sed -i -E 's/((^|[[:space:]])PATH=)([^$]*)$/\1${PATH:-\3}/' /etc/profile
exit 0
"#;

/// Says which shell the person there has.
const SHELL: &str = r#"
me=$(id -un 2>/dev/null)
shell=
while IFS=: read -r name _ _ _ _ _ found; do
  [ "$name" = "$me" ] && shell=$found
done < /etc/passwd
case $shell in
  */nologin|*/false|"") shell=$(command -v bash || command -v sh) ;;
esac
[ -x "$shell" ] || shell=/bin/sh
echo "vyron $shell"
"#;

/// Ends each program that carries a mark: asked first, then stopped.
const END: &str = r#"
all() {
  for p in /proc/[0-9]*; do
    if tr '\0' '\n' < "$p/environ" 2>/dev/null | grep -qx 'VYRON_RUN=MARK'; then
      kill "-$1" "${p#/proc/}" 2>/dev/null
    fi
  done
}
all HUP
sleep 1
all KILL
exit 0
"#;

#[cfg(test)]
mod tests;
