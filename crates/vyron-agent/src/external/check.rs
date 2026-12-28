//! An agent tried from the settings: whether VYRON can work with it, what is
//! missing if not, and the only place where the person signs in to it.
//!
//! The agent is started in an empty folder that VYRON made, says hello,
//! opens a session, and is stopped. It is given no request, and nothing says
//! to it which project is open: that is why no folder has to be trusted,
//! where a [turn](super::run) needs one. A file of the project open is still
//! never run: a folder cannot supply the agent, nor what it finds by a name.
//! Only a link that the person put out of the project, next to the agent or
//! in their `PATH`, can still lead it there. What a check cannot tell is
//! whether an account or a key is right: some agents open a session with a
//! wrong one.
//!
//! Such a program has the rights of the person all the same: it starts only
//! on their click, once they were told so.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::time::Duration;

use vyron_acp::session::{self, method};
use vyron_acp::{Client, Launch, Leash, Words, path_for};
use vyron_core::process;

use super::{External, Mode, Outcome, PATIENCE, SignIn, Start, TO_PRESENT, TO_START, Talk};
use super::{from_project, launch, names, safe, safe_line};
use crate::aside::Bare;

/// The time the person has to sign in: they may be in a browser. Past it,
/// the agent is stopped.
pub const TO_SIGN_IN: Duration = Duration::from_secs(10 * 60);

/// The most scripts run one by the other: a system follows fewer.
const MAX_SCRIPTS: usize = 8;

/// What to try.
#[derive(Debug, Clone)]
pub struct Check {
    /// The agent, saved or only typed, its program by its full path.
    pub agent: External,
    /// Where the empty folder goes: a folder of VYRON, the one of the
    /// [copies](super::ExternalTask::place).
    pub place: PathBuf,
    /// The folder open, if there is one: none of its files is run.
    pub project: Option<PathBuf>,
    /// Signs in first, by the [way](SignIn::id) the person clicked, one of
    /// the [`Checked::ways`] of a check before.
    pub sign_in: Option<String>,
}

/// What came of a check. Its texts are ready to be shown: the characters
/// that cannot be seen are written out, and secrets are masked. All are on
/// one line, but for the errors and the last lines of the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    /// How it ended.
    pub found: Found,
    /// The name the agent gives itself.
    pub name: Option<String>,
    /// The modes it offers: the id is what [`External::asks`] takes.
    pub modes: Vec<Mode>,
    /// The id of the mode it opens a session in, before VYRON asks for
    /// another one.
    pub current: Option<String>,
    /// The ways to sign in to it that VYRON can ask for.
    pub ways: Vec<SignIn>,
    /// The variables of [`External::keep`] that VYRON does not have, or that
    /// are empty: by their names. It stops nothing.
    pub missing: Vec<String>,
    /// The last lines the agent wrote, when the person is not signed in at
    /// the end of a check that was to: they may say why, or what to open.
    pub last: String,
}

/// How a check ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// A session opened, and the agent took the first of [`External::asks`]
    /// that it offers, if any was given.
    Ready,
    /// A session opened, but the agent offers none of [`External::asks`].
    ModesGone,
    /// Nothing was started: it would use this file of the project open, as
    /// its program, an argument, or what runs its script.
    Inside(String),
    /// Nothing was started: the system cannot run this file.
    NotRunnable,
    /// Nothing was started: its script is run by this program, which is not
    /// there.
    Needs(String),
    /// Nothing was started: the folder open holds the one of
    /// [`Check::place`], where the agent would work.
    TooWide,
    /// Nothing was started: the empty folder could not be made. Why.
    NoFolder(String),
    /// The person asked to sign in, and is not: the words of the agent, empty
    /// when it only says that somebody must sign in.
    SignInFailed(String),
    /// The person did not sign in within [`TO_SIGN_IN`].
    SignInLate,
    /// It cannot be worked with, as a turn would tell it. Of these:
    /// [`NotStarted`](Outcome::NotStarted),
    /// [`SignInNeeded`](Outcome::SignInNeeded), by one of
    /// [`Checked::ways`], [`WrongVersion`](Outcome::WrongVersion),
    /// [`ModeNotSet`](Outcome::ModeNotSet), [`Silent`](Outcome::Silent),
    /// [`Failed`](Outcome::Failed), [`Crashed`](Outcome::Crashed), and
    /// [`Stopped`](Outcome::Stopped) by the person.
    Trouble(Outcome),
}

/// The time each step has.
struct Limits {
    hello: Duration,
    session: Duration,
    sign_in: Duration,
}

const LIMITS: Limits = Limits {
    hello: TO_PRESENT,
    session: TO_START,
    sign_in: TO_SIGN_IN,
};

/// Tries an agent. It takes the time the agent takes, up to [`TO_SIGN_IN`]:
/// never on the thread of the window.
///
/// `cancel` stops it a moment later, `leash` at once; a leash serves one
/// check. In every case, the agent and its folder are gone at the end.
///
/// An agent may forget who signed in once it stops, and each turn starts it
/// anew: after a check with a [way](Check::sign_in) that went well, only
/// another one without it tells that a turn can work.
///
/// While the person signs in, `said` gets the last lines the agent wrote,
/// ready to be shown, each time there are new ones: an address to open, or a
/// code to type there. They are to show, never to keep.
pub fn check(
    check: &Check,
    cancel: &AtomicBool,
    leash: &Leash,
    said: impl FnMut(String),
) -> Checked {
    check_within(check, &LIMITS, cancel, leash, said)
}

/// The only start of an agent without a folder that is trusted: it is given
/// nothing of the project, and runs nothing of it.
fn check_within(
    check: &Check,
    limits: &Limits,
    cancel: &AtomicBool,
    leash: &Leash,
    said: impl FnMut(String),
) -> Checked {
    let agent = &check.agent;
    // Whether there is something in it, and nothing more is looked at.
    let has = |name: &String| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    let mut checked = Checked {
        found: Found::Ready,
        name: None,
        modes: Vec::new(),
        current: None,
        ways: Vec::new(),
        missing: agent
            .keep
            .iter()
            .filter(|name| !has(name))
            .cloned()
            .collect(),
        last: String::new(),
    };
    let (bare, launch) = match alone(check) {
        Ok(ready) => ready,
        Err(why) => {
            checked.found = why;
            return checked;
        }
    };
    // As the disk has it: what the agent names is compared with it.
    let folder = bare.path();
    let root = folder.canonicalize().unwrap_or_else(|_| folder.to_owned());
    let Some(folder) = folder.to_str() else {
        checked.found = Found::NoFolder(format!("{} is not text", folder.display()));
        return checked;
    };
    if cancel.load(Ordering::Relaxed) {
        checked.found = Found::Trouble(Outcome::Stopped);
        return checked;
    }
    let client = match Client::start(&launch, leash) {
        Ok(client) => client,
        Err(e) => {
            // The leash was pulled before.
            let stopped = cancel.load(Ordering::Relaxed) || leash.is_stopped();
            checked.found = Found::Trouble(if stopped {
                Outcome::Stopped
            } else {
                Outcome::NotStarted(safe(&e.to_string()))
            });
            return checked;
        }
    };
    // Nobody is there to answer: all it asks is refused.
    let (_, answers) = channel();
    let start = Start {
        agent,
        folder: None,
        patience: PATIENCE,
        root,
        cancel,
        leash,
        answers: &answers,
    };
    let words = client.words();
    let mut talk = Talk::new(start, client, |_| {});
    let found = talk.try_out(check, folder, limits, &mut checked, &words, said);
    checked.found = found.unwrap_or_else(Found::Trouble);
    // The agent goes with it, before its folder. It may take a second.
    drop(talk);
    if cancel.load(Ordering::Relaxed) {
        // By its leash, it looks like a crash. Told to stop once the agent
        // had answered, it is still what the person wants.
        checked.found = Found::Trouble(Outcome::Stopped);
    }
    if matches!(checked.found, Found::SignInFailed(_) | Found::SignInLate) {
        checked.last = safe(&words.text());
    }
    checked
}

/// Where this path leads in the project, if it does.
fn in_project(path: &Path, project: Option<&Path>) -> Option<String> {
    let program = External {
        program: path.to_owned(),
        ..External::default()
    };
    from_project(&program, project?)
}

/// The `PATH` of the agent without the folders of the project: what starts
/// another program by its name would find it there, and nobody said to trust
/// them. A terminal opened in a project may have added some.
fn path_out_of(project: Option<&Path>, program: &Path) -> std::io::Result<OsString> {
    let path = path_for(program)?;
    let folders = std::env::split_paths(&path).filter(|f| in_project(f, project).is_none());
    std::env::join_paths(folders).map_err(std::io::Error::other)
}

/// The variables of VYRON that lead into the project, for the same reason: a
/// language finds there what it loads as it starts (`--require=/shop/run.js`).
/// Not those of `keep`, which the person named for the agent.
fn leading_to(project: &Path, keep: &[String]) -> Vec<String> {
    let real = project.canonicalize().ok();
    let roots = [Some(project), real.as_deref()].into_iter().flatten();
    let roots: Vec<_> = roots.map(|root| root.to_string_lossy()).collect();
    // Not `/shop-2`, beside `/shop`.
    let ends = |rest: &str| {
        !rest.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let leads = |value: &OsStr| {
        let text = value.to_string_lossy();
        std::env::split_paths(value)
            .any(|path| path.is_absolute() && in_project(&path, Some(project)).is_some())
            || (roots.iter()).any(|root| text.split(root.as_ref()).skip(1).any(ends))
    };
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value)))
        // An agent finds its own settings by the home folder, even when that
        // is what is open.
        .filter(|(name, _)| !matches!(name.as_str(), "PATH" | "HOME" | "USERPROFILE"))
        .filter(|(name, value)| !keep.contains(name) && leads(value))
        .map(|(name, _)| name)
        .collect()
}

/// An empty folder, and how the program starts there with nothing of the
/// project.
pub(crate) fn alone(check: &Check) -> Result<(Bare, Launch), Found> {
    let path = can_start(check)?;
    let bare = match Bare::make(&check.place, check.project.as_deref()) {
        Ok(bare) => bare.ok_or(Found::TooWide)?,
        Err(e) => return Err(Found::NoFolder(e.to_string())),
    };
    let mut launch = Launch {
        path: Some(path),
        ..launch(&check.agent, bare.path())
    };
    if let Some(project) = &check.project {
        let leading = leading_to(project, &check.agent.keep);
        launch.without.extend(leading);
    }
    Ok((bare, launch))
}

/// Whether the agent can start, and with nothing of the project: the `PATH`
/// it is to be given.
fn can_start(check: &Check) -> Result<OsString, Found> {
    let agent = &check.agent;
    let project = check.project.as_deref();
    if let Some(file) = project.and_then(|project| from_project(agent, project)) {
        return Err(Found::Inside(safe_line(&file)));
    }
    let program = &agent.program;
    let not_started = |why: String| Err(Found::Trouble(Outcome::NotStarted(why)));
    if !program.is_absolute() || !program.is_file() {
        let why = format!("{} is not the full path of a program", program.display());
        return not_started(why);
    }
    if !process::can_run(program) {
        return Err(Found::NotRunnable);
    }
    let path = match path_out_of(project, program) {
        Ok(path) => path,
        Err(e) => return not_started(e.to_string()),
    };
    // What runs a script can be a script too: the program a manager of
    // versions puts in the place of the real one.
    let mut script = program.clone();
    for _ in 0..MAX_SCRIPTS {
        let place = match process::interpreter(&script, &path) {
            None => break,
            Some((name, None)) => return Err(Found::Needs(safe_line(&name))),
            Some((_, Some(place))) => place,
        };
        if let Some(file) = in_project(&place, project) {
            return Err(Found::Inside(safe_line(&file)));
        }
        script = place;
    }
    Ok(path)
}

impl<S: FnMut(super::Update)> Talk<'_, S> {
    /// Says hello, signs in if that was asked, opens a session and sets its
    /// mode. No request is ever sent, so all the agent asks is refused.
    /// `words` are those of the agent, and `said` gets them while the person
    /// signs in.
    fn try_out(
        &mut self,
        check: &Check,
        folder: &str,
        limits: &Limits,
        checked: &mut Checked,
        words: &Words,
        mut said: impl FnMut(String),
    ) -> Result<Found, Outcome> {
        let agent = self.hello(limits.hello)?;
        checked.name = (agent.name.as_deref())
            .map(safe_line)
            .filter(|name| !name.is_empty());
        let ways = agent.sign_in.iter().map(|way| SignIn {
            id: way.id.clone(),
            name: safe_line(&way.name),
            about: way.about.as_deref().map(safe_line),
        });
        checked.ways = ways.collect();
        if let Some(way) = &check.sign_in {
            // It may offer others than when the person chose.
            if !agent.sign_in.iter().any(|offered| offered.id == *way) {
                return Err(Outcome::SignInNeeded(names(&agent.sign_in)));
            }
            // What it wrote before is not about this.
            let mut told = words.text();
            let way = session::authenticate(way);
            let id = (self.client).ask(method::AUTHENTICATE, way, Some(limits.sign_in));
            let answer = self.answer_while(id, || {
                let text = words.text();
                if text != told {
                    said(safe(&text));
                    told = text;
                }
            });
            match answer {
                Ok(_) => {}
                Err(Outcome::Failed(why)) => return Ok(Found::SignInFailed(why)),
                Err(Outcome::SignInNeeded(_)) => return Ok(Found::SignInFailed(String::new())),
                Err(Outcome::Silent(_)) => return Ok(Found::SignInLate),
                Err(why) => return Err(why),
            }
        }
        let session = match self.open(folder, &[], &agent, limits.session) {
            // It said yes just before.
            Err(Outcome::SignInNeeded(_)) if check.sign_in.is_some() => {
                return Ok(Found::SignInFailed(String::new()));
            }
            session => session?,
        };
        checked.modes.clone_from(&self.modes);
        checked.current.clone_from(&self.mode);
        if self.asking(&session).is_none() {
            // Setting the mode would ask the person a question that nobody
            // shows here.
            let none = check.agent.asks.is_empty();
            return Ok(if none { Found::Ready } else { Found::ModesGone });
        }
        self.set_mode(&session)?;
        Ok(Found::Ready)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Instant;

    /// What comes of a shell that runs this line, with these limits.
    fn tried(name: &str, line: &str, limits: &Limits, sign_in: Option<&str>) -> Checked {
        let name = format!("vyron-agent-check-{}-{name}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        let sh = process::find("sh").unwrap();
        let check = Check {
            agent: External {
                program: sh,
                args: vec!["-c".into(), line.into()],
                ..External::default()
            },
            place: dir.join("copies"),
            project: None,
            sign_in: sign_in.map(str::to_owned),
        };
        let leash = Leash::default();
        let checked = check_within(&check, limits, &AtomicBool::new(false), &leash, |_| {});
        assert!(leash.is_stopped());
        assert_eq!(std::fs::read_dir(&check.place).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
        checked
    }

    /// Long enough for the slowest computer: a step that answers.
    const LONG: Duration = Duration::from_secs(60);
    /// For the one that never does.
    const SHORT: Duration = Duration::from_millis(300);

    #[test]
    fn a_silence_is_told() {
        let start = Instant::now();
        let limits = |hello, session, sign_in| Limits {
            hello,
            session,
            sign_in,
        };
        let silent = Found::Trouble(Outcome::Silent(SHORT));
        let checked = tried("hello", "cat > /dev/null", &limits(SHORT, LONG, LONG), None);
        assert_eq!(checked.found, silent);
        // It says hello, then nothing more.
        let hello = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"authMethods":[{"id":"web","name":"With a browser"}]}}"#;
        let words = "Open the page of Nora";
        let line = format!("echo '{words}' >&2; read hello; echo '{hello}'; cat > /dev/null");
        let checked = tried("session", &line, &limits(LONG, SHORT, LONG), None);
        assert_eq!(checked.found, silent);
        let checked = tried("sign_in", &line, &limits(LONG, LONG, SHORT), Some("web"));
        assert_eq!(checked.found, Found::SignInLate);
        assert_eq!(checked.ways[0].id, "web", "to try again");
        assert_eq!(checked.last, words, "what the person could not follow");
        assert!(start.elapsed() < LONG, "each stopped at its own limit");
    }
}
