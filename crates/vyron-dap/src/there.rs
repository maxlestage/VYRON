//! The debuggers and the compilers of the container of a project: asked
//! there, for what is installed on this computer says nothing of it.

use crate::Value;
use crate::adapters::{Adapter, Asked, Kind, Problem, QUESTION, debugpy_with};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use vyron_core::Language;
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

/// Whether the debugger of a language runs in a container. That of Go and
/// that of Node call back by the network, which stops at its door.
pub fn debugs_there(language: Language) -> bool {
    matches!(
        language,
        Language::Rust | Language::C | Language::Cpp | Language::Python | Language::Rythme
    )
}

/// Whether a language has a debugger that does not follow its project there.
pub fn debugs_here_only(language: Language) -> bool {
    matches!(
        language,
        Language::Go | Language::JavaScript | Language::TypeScript
    )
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
    fn answer(&self, command: &str, folder: &Path) -> Result<Vec<String>, Problem> {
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
