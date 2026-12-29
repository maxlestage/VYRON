//! The debuggers and the compilers of the container of a project: asked
//! there, for what is installed on this computer says nothing of it.

use crate::Value;
use crate::adapters::{Adapter, Asked, Kind, Problem, QUESTION, debugpy_with};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use vyron_core::process::{self, Ended, Order, Outputs, Sides, Step};
use vyron_core::python;
use vyron_platform_core::TaskId;

/// Says where the debugger of compiled programs is, the one that comes first
/// on this computer too.
const NATIVE: &str = r#"
command -v lldb-dap && exit
command -v lldb-vscode && exit
ls -d /usr/lib/llvm-*/bin/lldb-dap 2>/dev/null | sort -V | tail -n 1 | grep . && exit
command -v gdb && gdb --version | head -n 1
"#;

/// Where Delve is when it is not among the programs of the project, as `go
/// install` leaves it.
const DELVE: &str = r#"
command -v dlv && exit
for place in "$(go env GOBIN)" "$(go env GOPATH)/bin"
do test -x "$place/dlv" && echo "$place/dlv" && exit
done
"#;

/// What lets Delve speak by the streams of a program.
const RELAY: &str = include_str!("relay.go");

/// Where it is built there.
pub(crate) const RELAY_AT: &str = "/tmp/vyron-debug/relay";

/// Where a program is built there: out of the project, under a name of its
/// own.
pub(crate) fn built_at(of: &Path, name: &str) -> String {
    format!("/tmp/vyron-debug/{}/{name}", crate::adapters::own_name(of))
}

/// The first folder above a file that is here.
fn root_of(file: &Path) -> Option<&Path> {
    file.ancestors().skip(1).find(|dir| dir.is_dir())
}

/// A word of a command there, whatever it holds.
pub(crate) fn word(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The container of a project, asked while a session gets ready.
pub(crate) struct There<'a> {
    pub(crate) sides: &'a Arc<Sides>,
    pub(crate) cancel: &'a AtomicBool,
}

impl There<'_> {
    /// Runs a command there to its end. The lines name the files of here.
    fn run(
        &self,
        command: String,
        folder: &Path,
        line: &mut dyn FnMut(String),
    ) -> Result<Ended, Problem> {
        let order = Order {
            id: TaskId::random().map_err(|e| Problem::Other(e.to_string()))?,
            command,
            through: Vec::new(),
            folder: folder.to_path_buf(),
            room: Some(self.sides.room().clone()),
            limit: None,
            env: Vec::new(),
            outputs: Outputs::Apart,
            may: &|| true,
        };
        let done = process::run(order, self.cancel, &mut |step| match step {
            Step::Line(text) => {
                let text = String::from_utf8_lossy(text);
                line(text.trim_end_matches(['\r', '\n']).to_owned());
            }
            Step::Started(_) | Step::Tick => {}
        });
        match done.ended() {
            Ended::Stopped => Err(Problem::Cancelled),
            Ended::NotStarted(why) => Err(Problem::Other(why.clone())),
            ended => Ok(ended.clone()),
        }
    }

    /// What a command writes, by lines.
    pub(crate) fn answer(&self, command: &str, folder: &Path) -> Result<Vec<String>, Problem> {
        let mut said = Vec::new();
        // Not found is an end like another: what it wrote says it.
        let _ = self.run(command.to_owned(), folder, &mut |line| said.push(line))?;
        Ok(said)
    }

    /// Where a program is there.
    fn which(&self, names: &[&str], folder: &Path) -> Result<Option<String>, Problem> {
        let tries = names.iter().map(|name| format!("command -v {name}"));
        let tries = tries.collect::<Vec<_>>().join(" || ");
        let found = self.answer(&tries, folder)?.into_iter().next();
        Ok(found.filter(|path| path.starts_with('/')))
    }

    /// Asks a Python of there whether it has a package.
    pub(crate) fn ask_for(
        &self,
        python: &str,
        package: &str,
        folder: &Path,
    ) -> Result<Asked, Problem> {
        let command = format!("{} -c {} {package}", word(python), word(QUESTION));
        let ended = self.run(command, folder, &mut |_| {})?;
        Ok(Asked::of(match ended {
            Ended::Succeeded => Some(0),
            Ended::Failed(code) => code,
            _ => None,
        }))
    }

    /// The debugger of Python, and the Python that runs the program.
    pub(crate) fn debugpy(&self, folder: &Path, top: &Path) -> Result<(Adapter, String), Problem> {
        // One made on this computer does not start there: it counts for
        // nothing, and stays as it is.
        let own = python::environment_for(folder, top)
            .and_then(|environment| self.sides.there(&environment))
            .map(|environment| format!("{environment}/bin/python"));
        let mut works = Vec::new();
        for python in own.into_iter().chain(["python3".into(), "python".into()]) {
            match self.ask_for(&python, "debugpy", top)? {
                Asked::Broken => continue,
                Asked::Here => {
                    let runs = works.first().map_or(&python, |(first, _)| first).clone();
                    return Ok((debugpy_with(PathBuf::from(python)), runs));
                }
                asked => works.push((python, asked)),
            }
        }
        let Some((python, asked)) = works.into_iter().next() else {
            return Err(Problem::MissingThere {
                adapter: "Python",
                install: "apt-get install python3 python3-debugpy".to_owned(),
            });
        };
        Err(self.lacks(&python, "debugpy", asked))
    }

    /// What installs a package that a Python of there does not have.
    pub(crate) fn lacks(&self, python: &str, package: &'static str, asked: Asked) -> Problem {
        let python = match self.sides.room().here(python) {
            Some(_) => word(python),
            None => python.to_owned(),
        };
        // The system of a container is for the project alone.
        let managed = match asked {
            Asked::Managed => "--break-system-packages ",
            _ => "",
        };
        Problem::MissingThere {
            adapter: package,
            install: format!("{python} -m pip install {managed}{package}"),
        }
    }

    /// The debugger of compiled programs.
    pub(crate) fn native(&self, folder: &Path) -> Result<Adapter, Problem> {
        let mut said = self.answer(NATIVE, folder)?;
        // What a shell complains of comes with it.
        said.retain(|line| line.starts_with('/') || line.starts_with("GNU gdb"));
        let (kind, args) = match &*said {
            [program] if !program.ends_with("/gdb") => (Kind::Lldb, Vec::new()),
            [_, version] if crate::adapters::gdb_is_new(version) => {
                let args = ["--interpreter=dap", "-q"].map(str::to_owned);
                (Kind::Gdb, args.to_vec())
            }
            _ => {
                return Err(Problem::MissingThere {
                    adapter: "gdb",
                    install: "apt-get install gdb".to_owned(),
                });
            }
        };
        Ok(Adapter {
            kind,
            program: PathBuf::from(&said[0]),
            args,
        })
    }

    /// debugpy enters a Python that runs with the help of GDB.
    pub(crate) fn gdb(&self, folder: &Path) -> Result<(), Problem> {
        let found = self.which(&["gdb"], folder)?;
        found.map(drop).ok_or(Problem::MissingThere {
            adapter: "GDB",
            install: "apt-get install gdb".to_owned(),
        })
    }

    /// Whether a program that runs there was made by Go.
    pub(crate) fn is_of_go(&self, pid: u32, folder: &Path) -> Result<bool, Problem> {
        let command = format!("grep -q ' Go buildinf:' /proc/{pid}/exe && echo yes");
        Ok(!self.answer(&command, folder)?.is_empty())
    }

    /// Has a program of Node open its inspector.
    pub(crate) fn open_inspector(
        &self,
        node: &str,
        pid: u32,
        folder: &Path,
    ) -> Result<(), Problem> {
        let opens = word(crate::node::reach::OPENS);
        let command = format!("NODE_OPTIONS= {} -e {opens} {pid}", word(node));
        let mut said = Vec::new();
        match self.run(command, folder, &mut |line| said.push(line))? {
            Ended::Succeeded => Ok(()),
            _ => Err(crate::node::reach::not_open(&said.join("\n"))),
        }
    }

    /// The debugger of Rythme.
    pub(crate) fn rythme(&self, folder: &Path) -> Result<Adapter, Problem> {
        let found = self.which(&["rythme"], folder)?;
        let program = found.ok_or(Problem::MissingThere {
            adapter: "Rythme",
            install: crate::adapters::RYTHME_FOR_UNIX.to_owned(),
        })?;
        Ok(Adapter {
            kind: Kind::Rythme,
            program: PathBuf::from(program),
            args: vec!["dap".into()],
        })
    }

    /// Builds with the Cargo of there.
    pub(crate) fn cargo(
        &self,
        words: &[&str],
        root: &Path,
        say: &mut dyn FnMut(String),
    ) -> Result<Vec<Value>, Problem> {
        let cargo = self.which(&["cargo"], root)?;
        let cargo = cargo.ok_or(Problem::MissingThere {
            adapter: "cargo",
            install: "curl -sSf https://sh.rustup.rs | sh".to_owned(),
        })?;
        let words = words.iter().map(|w| word(w)).collect::<Vec<_>>().join(" ");
        self.build(format!("{} {words}", word(&cargo)), root, say)
    }

    /// The first of these files of the project that is there.
    pub(crate) fn first_of(&self, files: Vec<PathBuf>) -> Result<Option<PathBuf>, Problem> {
        let named = files.into_iter();
        let named = named.filter_map(|file| self.sides.there(&file).map(|there| (file, there)));
        let named: Vec<(PathBuf, String)> = named.collect();
        let Some(folder) = named.last().and_then(|(file, _)| root_of(file)) else {
            return Ok(None);
        };
        let tries = named.iter().enumerate();
        let tries = tries.map(|(at, (_, there))| format!("test -f {} && echo {at}", word(there)));
        let command = tries.collect::<Vec<_>>().join(" || ");
        let said = self.answer(&command, folder)?;
        let at = said.first().and_then(|at| at.parse::<usize>().ok());
        Ok(at
            .and_then(|at| named.into_iter().nth(at))
            .map(|(file, _)| file))
    }

    /// The Node of there.
    pub(crate) fn node(&self, folder: &Path) -> Result<PathBuf, Problem> {
        let found = self.which(&["node"], folder)?;
        found.map(PathBuf::from).ok_or(Problem::MissingThere {
            adapter: Kind::Node.name(),
            install: "apt-get install nodejs".to_owned(),
        })
    }

    pub(crate) fn version_of_node(
        &self,
        node: &Path,
        folder: &Path,
    ) -> Result<Option<String>, Problem> {
        let command = format!("NODE_OPTIONS= {} --version", word(&node.to_string_lossy()));
        let said = self.answer(&command, folder)?;
        Ok(said.first().map(|said| crate::node::numbers(said)))
    }

    /// The Go of there, and Delve behind what hands on its words.
    pub(crate) fn go(&self, folder: &Path) -> Result<(String, Adapter), Problem> {
        let go = self.which(&["go"], folder)?;
        let go = go.ok_or(Problem::MissingThere {
            adapter: "Go",
            install: "apt-get install golang".to_owned(),
        })?;
        let found = self.answer(DELVE, folder)?;
        let Some(delve) = found.into_iter().find(|line| line.starts_with('/')) else {
            let said = self.answer("GOTOOLCHAIN=local go version", folder)?;
            let has = said.first().and_then(|said| crate::go::version_in(said));
            return Err(crate::go::missing(has, true));
        };
        // Built each time: Go remembers it, and it is then that of this VYRON.
        // It runs there, whatever the project is built for.
        let command = format!(
            "umask 077 && mkdir -p {RELAY_AT} && cd {RELAY_AT} && \
             printf %s {} > relay.go && \
             GOFLAGS= GOWORK=off GOOS= GOARCH= CGO_ENABLED=0 {} build -o relay relay.go",
            word(RELAY),
            word(&go),
        );
        self.build(command, folder, &mut |_| {})?;
        let adapter = Adapter {
            kind: Kind::Delve,
            program: PathBuf::from(format!("{RELAY_AT}/relay")),
            args: vec![delve, "dap".into()],
        };
        Ok((go, adapter))
    }

    /// Builds a program with the Go of there, by these words.
    pub(crate) fn go_build(
        &self,
        go: &str,
        words: &[String],
        program: &str,
        folder: &Path,
        say: &mut dyn FnMut(String),
    ) -> Result<(), Problem> {
        let words = words.iter().map(|w| word(w)).collect::<Vec<_>>().join(" ");
        let (go, program) = (word(go), word(program));
        // One of before could be taken for the one that a folder without
        // tests does not make.
        let command =
            format!("mkdir -p \"$(dirname {program})\" && rm -f {program} && {go} {words}");
        self.build(command, folder, say)?;
        let made = self.answer(&format!("test -f {program} && echo yes"), folder)?;
        match made.is_empty() {
            true => Err(Problem::NoProgram),
            false => Ok(()),
        }
    }

    /// Runs a build, telling what it writes, and gives what Cargo says of
    /// what it built.
    fn build(
        &self,
        command: String,
        folder: &Path,
        say: &mut dyn FnMut(String),
    ) -> Result<Vec<Value>, Problem> {
        let (mut built, mut tail) = (Vec::new(), Vec::new());
        let ended = self.run(command, folder, &mut |line| {
            if line.starts_with(r#"{"reason":"#)
                && let Ok(message) = serde_json::from_str(&line)
            {
                built.push(message);
                return;
            }
            if tail.len() == 30 {
                tail.remove(0);
            }
            tail.push(line.clone());
            say(line);
        })?;
        match ended {
            Ended::Succeeded => Ok(built),
            _ => Err(Problem::Build(tail.join("\n"))),
        }
    }

    /// Compiles a C or C++ file, out of the project; gives its program.
    pub(crate) fn compile(
        &self,
        file: &Path,
        cpp: bool,
        say: &mut dyn FnMut(String),
    ) -> Result<PathBuf, Problem> {
        let folder = file.parent().unwrap_or(file);
        let names: &[&str] = match cpp {
            true => &["c++", "clang++", "g++"],
            false => &["cc", "clang", "gcc"],
        };
        let compiler = self.which(names, folder)?;
        let compiler = compiler.ok_or(Problem::MissingThere {
            adapter: names[0],
            install: match cpp {
                true => "apt-get install g++",
                false => "apt-get install gcc libc6-dev",
            }
            .to_owned(),
        })?;
        let there = self.sides.there(file);
        let there = there.ok_or_else(|| Problem::Other(file.display().to_string()))?;
        let out = format!("/tmp/vyron-debug/{}", crate::adapters::own_name(file));
        let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned());
        let program = format!("{out}/{}", stem.unwrap_or_else(|| "program".into()));
        let command = format!("{} -g -O0 {} -o {}", compiler, word(&there), word(&program));
        say(command.clone());
        self.build(format!("mkdir -p {out} && {command}"), folder, say)?;
        Ok(PathBuf::from(program))
    }
}
