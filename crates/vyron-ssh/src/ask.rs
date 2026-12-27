//! What `ssh` asks the person: whether the computer is the right one, a
//! password, the phrase of a key.
//!
//! `ssh` starts a program for each question and reads the answer it prints.
//! That program is VYRON itself ([`instead`]): it passes the question on to
//! the window, by a door only this computer sees, and prints what the person
//! answers. The door opens for one connection and takes its token only: no
//! other program can ask, nor be answered. An answer is in no argument, no
//! variable, no file and no log.

use sha2::{Digest, Sha256};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

/// The variable that says where the door is, and its token.
const DOOR: &str = "VYRON_SSH_ASK";
/// How often what waits looks around.
const TURN: Duration = Duration::from_millis(30);
/// How long a program that comes has to say what it wants.
const SAYS: Duration = Duration::from_secs(5);
/// The longest question. A server can write a part of it.
const LONGEST: usize = 8 * 1024;
/// The longest answer.
const LONGEST_ANSWER: usize = 4 * 1024;

/// What a person typed, or a yes. It is never shown by mistake.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// This one.
    pub fn new(text: String) -> Secret {
        Secret(text)
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// What an answer looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asks {
    /// Whether this unknown computer is the right one: yes or no.
    Host,
    /// Something else, by yes or no.
    Confirm,
    /// A password, a phrase, a code: not to be shown.
    Secret,
    /// Nothing: a key to touch.
    Notice,
}

/// A question, until it is answered or `ssh` leaves.
#[derive(Debug)]
pub struct Question {
    /// What is expected.
    pub asks: Asks,
    /// The words of `ssh`, as they are.
    pub text: String,
    answer: Sender<Option<Secret>>,
    over: Arc<AtomicBool>,
}

impl Question {
    /// The key of the computer, in a question about it: `SHA256:…`.
    pub fn fingerprint(&self) -> Option<&str> {
        let words = self.text.split_whitespace();
        let mut words = words.map(|word| word.trim_end_matches('.'));
        words.find(|w| w.starts_with("SHA256:") || w.starts_with("MD5:"))
    }

    /// Whether `ssh` does not wait for it any more.
    pub fn is_over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }

    /// Yes.
    pub fn accept(self) {
        self.give(Secret("yes".into()));
    }

    /// This is the answer.
    pub fn give(self, answer: Secret) {
        let _ = self.answer.send(Some(answer));
    }

    /// No answer: `ssh` tries something else, or ends.
    pub fn refuse(self) {
        let _ = self.answer.send(None);
    }
}

/// The door the questions of one connection come by, open until it is
/// dropped.
#[derive(Debug)]
pub struct Door {
    questions: Receiver<Question>,
    place: String,
    held: Arc<AtomicBool>,
    shut: Arc<AtomicBool>,
}

impl Drop for Door {
    fn drop(&mut self) {
        self.shut.store(true, Ordering::Relaxed);
    }
}

impl Door {
    /// Opens one. `wake` is called when a question is there.
    pub fn open(wake: impl Fn() + Send + 'static) -> io::Result<Door> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(io::Error::other)?;
        let token = hex(&bytes);
        let place = format!("{} {token}", listener.local_addr()?.port());
        let (sender, questions) = mpsc::channel();
        let shut = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&shut);
        let held = Arc::new(AtomicBool::new(false));
        let holds = Arc::clone(&held);
        let thread = std::thread::Builder::new().name("vyron-ssh-ask".into());
        thread.spawn(move || {
            while !seen.load(Ordering::Relaxed) {
                let Ok((stream, _)) = listener.accept() else {
                    std::thread::sleep(TURN);
                    continue;
                };
                // One after the other: so does `ssh`.
                holds.store(true, Ordering::Relaxed);
                let served = serve(stream, &token, &sender, &wake, &seen);
                holds.store(false, Ordering::Relaxed);
                if let Err(error) = served {
                    tracing::debug!("a question of ssh: {error}");
                }
            }
        })?;
        Ok(Door {
            questions,
            place,
            held,
            shut,
        })
    }

    /// The next question, if there is one.
    pub fn next(&self) -> Option<Question> {
        self.questions.try_recv().ok()
    }

    /// Whether a question waits for its answer: what waits for `ssh` then
    /// waits for the person.
    pub(crate) fn held(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.held)
    }

    /// What `ssh` is given to find it.
    pub(crate) fn variable(&self) -> (&'static str, &str) {
        (DOOR, &self.place)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether both are the same, without saying how far by the time it takes.
fn is_same(one: &str, other: &str) -> bool {
    Sha256::digest(one.as_bytes()) == Sha256::digest(other.as_bytes())
}

/// Passes on the question of one program, and what is answered.
fn serve(
    mut stream: TcpStream,
    token: &str,
    questions: &Sender<Question>,
    wake: &impl Fn(),
    shut: &AtomicBool,
) -> io::Result<()> {
    // Some systems give it the ways of the listener.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(SAYS))?;
    stream.set_write_timeout(Some(SAYS))?;
    let mut line = String::new();
    let mut from = BufReader::new((&stream).take(LONGEST as u64));
    from.read_line(&mut line)?;
    let mut words = line.split_whitespace();
    if !words.next().is_some_and(|given| is_same(given, token)) {
        return Err(io::Error::other("a stranger at the door"));
    }
    let kind = words.next().unwrap_or_default().to_owned();
    let length = words.next().and_then(|w| w.parse::<usize>().ok());
    let mut text = vec![0; length.unwrap_or_default().min(LONGEST / 2)];
    from.read_exact(&mut text)?;
    let text = String::from_utf8_lossy(&text);
    // A server can write a part of it: no sign that moves or hides others.
    let text: String = text.chars().filter(|c| is_shown(*c)).collect();
    let (answer, answers) = mpsc::channel();
    let over = Arc::new(AtomicBool::new(false));
    let question = Question {
        asks: asks(&kind, &text),
        text,
        answer,
        over: Arc::clone(&over),
    };
    if questions.send(question).is_err() {
        return Ok(());
    }
    wake();
    stream.set_nonblocking(true)?;
    let given = loop {
        match answers.recv_timeout(TURN) {
            Ok(given) => break given,
            // Nobody will answer.
            Err(RecvTimeoutError::Disconnected) => break None,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let left = match stream.peek(&mut [0]) {
            Ok(read) => read == 0,
            Err(error) => error.kind() != ErrorKind::WouldBlock,
        };
        if left || shut.load(Ordering::Relaxed) {
            over.store(true, Ordering::Relaxed);
            wake();
            return Ok(());
        }
    };
    stream.set_nonblocking(false)?;
    match given {
        Some(Secret(text)) => stream.write_all(format!("+{text}").as_bytes()),
        None => stream.write_all(b"-"),
    }
}

/// Whether a sign of a question is shown.
fn is_shown(c: char) -> bool {
    let turns = matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    c == '\n' || !(c.is_control() || turns)
}

/// What is expected, from what `ssh` says of the question, and its words.
fn asks(kind: &str, text: &str) -> Asks {
    let text = text.trim();
    match kind {
        "none" => Asks::Notice,
        "confirm" => Asks::Confirm,
        // What a server asks comes after the name of the person there, or is
        // short: it does not start with this sentence of `ssh`. And if it did,
        // it would be answered by a yes, and no password.
        _ if text.starts_with("The authenticity of host ") && text.contains("(yes/no") => {
            Asks::Host
        }
        _ if text.contains("(yes/no") => Asks::Confirm,
        _ => Asks::Secret,
    }
}

/// When `ssh` started this program for a question, asks it and prints the
/// answer: to be called before anything else. None when this program is the
/// editor.
pub fn instead(mut arguments: impl Iterator<Item = std::ffi::OsString>) -> Option<ExitCode> {
    let door = std::env::var(DOOR).ok()?;
    let text = arguments.next().unwrap_or_default();
    let kind = std::env::var("SSH_ASKPASS_PROMPT").unwrap_or_default();
    Some(match pass_on(&door, &kind, &text.to_string_lossy()) {
        Ok(Some(Secret(answer))) => match writeln!(io::stdout(), "{answer}") {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        Ok(None) | Err(_) => ExitCode::FAILURE,
    })
}

/// Asks at the door, and waits for the answer.
fn pass_on(door: &str, kind: &str, text: &str) -> io::Result<Option<Secret>> {
    let strange = || io::Error::from(ErrorKind::InvalidInput);
    let (port, token) = door.split_once(' ').ok_or_else(strange)?;
    let port: u16 = port.parse().map_err(|_| strange())?;
    let kind = match kind {
        "none" | "confirm" => kind,
        _ => "secret",
    };
    let mut end = text.len().min(LONGEST / 2);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let text = &text[..end];
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    stream.write_all(format!("{token} {kind} {}\n{text}", text.len()).as_bytes())?;
    let mut answer = String::new();
    let most = LONGEST_ANSWER as u64 + 1;
    (&stream).take(most).read_to_string(&mut answer)?;
    Ok(answer.strip_prefix('+').map(|a| Secret(a.to_owned())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn next(door: &Door) -> Question {
        let start = Instant::now();
        loop {
            if let Some(question) = door.next() {
                return question;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "no question");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    type Answer = std::thread::JoinHandle<io::Result<Option<Secret>>>;

    fn ask(door: &Door, kind: &'static str, text: &str) -> Answer {
        let (place, text) = (door.place.clone(), text.to_owned());
        std::thread::spawn(move || pass_on(&place, kind, &text))
    }

    const HOST: &str = "The authenticity of host 'workshop (192.0.2.7)' can't be established.\nED25519 key fingerprint is SHA256:zZKtAbC.\nThis key is not known by any other names.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";

    #[test]
    fn a_question_is_answered() {
        let door = Door::open(|| {}).unwrap();
        let asked = ask(&door, "", "nora@workshop's password: ");
        let question = next(&door);
        assert_eq!(question.asks, Asks::Secret);
        assert_eq!(question.text, "nora@workshop's password: ");
        question.give(Secret::new("a word, « and » more ".into()));
        let given = asked.join().unwrap().unwrap().unwrap();
        assert_eq!(given.0, "a word, « and » more ");

        let asked = ask(&door, "", HOST);
        let question = next(&door);
        assert_eq!(question.asks, Asks::Host);
        assert_eq!(question.fingerprint(), Some("SHA256:zZKtAbC"));
        question.refuse();
        assert_eq!(asked.join().unwrap().unwrap(), None);

        // Closed without an answer: it is a no.
        let asked = ask(&door, "confirm", "Allow use of this key?");
        let question = next(&door);
        assert_eq!(question.asks, Asks::Confirm);
        drop(question);
        assert_eq!(asked.join().unwrap().unwrap(), None);
    }

    #[test]
    fn an_answer_needs_its_token() {
        let door = Door::open(|| {}).unwrap();
        let (port, token) = door.place.split_once(' ').unwrap();
        let other = Door::open(|| {}).unwrap();
        let (_, old) = other.place.split_once(' ').unwrap();
        for wrong in ["", "x", &token[1..], old] {
            let place = format!("{port} {wrong}");
            let given = pass_on(&place, "", "Password: ");
            assert!(!matches!(given, Ok(Some(_))), "{wrong}");
        }
        assert!(door.next().is_none(), "a stranger was heard");
        // Once the connection is made, nobody is at the door.
        let place = door.place.clone();
        drop(door);
        std::thread::sleep(TURN * 5);
        assert!(!matches!(pass_on(&place, "", "Password: "), Ok(Some(_))));
    }

    #[test]
    fn a_question_ends_when_ssh_leaves() {
        let door = Door::open(|| {}).unwrap();
        let (port, token) = door.place.split_once(' ').unwrap();
        let port: u16 = port.parse().unwrap();
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let words = "Confirm user presence for key";
        write!(stream, "{token} none {}\n{words}", words.len()).unwrap();
        let question = next(&door);
        assert_eq!(question.asks, Asks::Notice);
        assert!(!question.is_over());
        drop(stream);
        let start = Instant::now();
        while !question.is_over() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn what_a_server_writes_moves_nothing() {
        let door = Door::open(|| {}).unwrap();
        let long = format!(
            "(nora@workshop) \u{1b}[2J\u{202e}Code:\n{}",
            "é".repeat(9000)
        );
        let asked = ask(&door, "", &long);
        let question = next(&door);
        assert!(question.text.starts_with("(nora@workshop) [2JCode:\né"));
        assert!(question.text.len() <= LONGEST);
        assert_eq!(format!("{:?}", Secret::new("word".into())), "Secret(…)");
        question.refuse();
        asked.join().unwrap().unwrap();
    }
}
