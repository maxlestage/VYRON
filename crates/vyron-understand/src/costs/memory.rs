//! What heaptrack saw: each piece of memory asked for and given back, with
//! the calls that led to it. What each function holds is told at the moment
//! the program holds the most.

use super::{Costs, Place, Problem, Runner, Said, Scratch, Tally, What};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use vyron_core::process::Ended;

/// The newest form of its files that is read here.
const KNOWN: u32 = 3;

/// The words that start a program and record it: one file for each, by its
/// number.
pub(super) fn recorded_by(heaptrack: &Path, scratch: &Scratch) -> Vec<String> {
    let to = scratch.file("memory.%p");
    let word = |path: &Path| path.to_string_lossy().into_owned();
    vec![
        word(heaptrack),
        "--record-only".to_owned(),
        "-o".to_owned(),
        word(&to),
    ]
}

/// Records a program, and reads what was seen of it: of several, the one
/// that held the most.
pub(super) fn record(
    line: String,
    scratch: &Scratch,
    runs: &Runner,
    say: &mut dyn FnMut(Said),
) -> Result<Costs, Problem> {
    let (_, last) = runs.run(line, Vec::new(), say)?;
    say(Said::Reading);
    let failed = |e: std::io::Error| Problem::Failed(format!("heaptrack: {e}"));
    let mut worst: Option<(PathBuf, Peak)> = None;
    for file in recordings(&scratch.0, runs)? {
        let peak = Peak::of(open(&file).map_err(failed)?)?;
        if worst.as_ref().is_none_or(|(_, w)| w.held < peak.held) {
            worst = Some((file, peak));
        }
    }
    let Some((file, peak)) = worst else {
        let said: Vec<&str> = last.iter().map(|line| line.trim()).collect();
        return Err(Problem::Failed(format!("heaptrack: {}", said.join(" "))));
    };
    tell(open(&file).map_err(failed)?, &peak, runs.dir)
}

/// The files it wrote, those of zstd made readable.
fn recordings(folder: &Path, runs: &Runner) -> Result<Vec<PathBuf>, Problem> {
    let mut found = Vec::new();
    let all = std::fs::read_dir(folder).map_err(|e| Problem::Failed(e.to_string()))?;
    for file in all.flatten().map(|entry| entry.path()) {
        match file.extension().and_then(OsStr::to_str) {
            Some("gz") => found.push(file),
            Some("zst") => {
                let to = file.with_extension("text");
                // It packed them with this program: it is there.
                let line = format!(
                    "zstd -d -q -f {} -o {}",
                    super::word_of(&file),
                    super::word_of(&to)
                );
                let (ended, last) = runs.run(line, Vec::new(), &mut |_| {})?;
                if ended != Ended::Succeeded {
                    return Err(Problem::Failed(format!("zstd: {}", last.join(" "))));
                }
                found.push(to);
            }
            _ => {}
        }
    }
    found.sort();
    Ok(found)
}

fn open(file: &Path) -> std::io::Result<Box<dyn BufRead>> {
    let text = File::open(file)?;
    Ok(match file.extension().is_some_and(|e| e == "gz") {
        true => Box::new(BufReader::new(flate2::read::MultiGzDecoder::new(text))),
        false => Box::new(BufReader::new(text)),
    })
}

/// The moment a program held the most memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Peak {
    /// How much, in bytes.
    held: u64,
    /// How many pieces were asked for or given back until then.
    at: u64,
}

/// The numbers of a line, written in base 16.
fn numbers(line: &str) -> impl Iterator<Item = u64> + '_ {
    line.split_ascii_whitespace()
        .map_while(|word| u64::from_str_radix(word, 16).ok())
}

/// Reads its lines, each with the letter that says what it is. The last one
/// may be cut: a program that was killed.
fn read(text: impl BufRead, mut line: impl FnMut(u8, &str)) -> Result<(), Problem> {
    let mut known = false;
    let mut lines = text.split(b'\n');
    while let Some(Ok(bytes)) = lines.next() {
        let text = String::from_utf8_lossy(&bytes);
        let Some((kind, rest)) = text.split_at_checked(1) else {
            continue;
        };
        if kind == "v" {
            let form = numbers(rest).nth(1).unwrap_or_default();
            if !(1..=u64::from(KNOWN)).contains(&form) {
                let why = format!("heaptrack: format {form}, {KNOWN} at most");
                return Err(Problem::Failed(why));
            }
            known = true;
        }
        line(kind.as_bytes()[0], rest);
    }
    match known {
        true => Ok(()),
        false => Err(Problem::Failed("heaptrack: no version".to_owned())),
    }
}

/// The pieces of memory: how big each kind is, and where it was asked for.
#[derive(Default)]
struct Pieces {
    kinds: Vec<(u64, usize)>,
}

impl Pieces {
    fn learn(&mut self, rest: &str) {
        let mut rest = numbers(rest);
        let (size, calls) = (rest.next(), rest.next());
        let calls = calls.and_then(|calls| usize::try_from(calls).ok());
        // Kept even when it cannot be read: the others are told by their rank.
        let kind = size.zip(calls).unwrap_or_default();
        self.kinds.push(kind);
    }

    fn kind(&self, rest: &str) -> Option<usize> {
        let kind = usize::try_from(numbers(rest).next()?).ok()?;
        (kind < self.kinds.len()).then_some(kind)
    }
}

impl Peak {
    fn of(text: impl BufRead) -> Result<Peak, Problem> {
        let mut pieces = Pieces::default();
        let (mut held, mut at) = (0_u64, 0_u64);
        let mut peak = Peak { held: 0, at: 0 };
        read(text, |kind, rest| match kind {
            b'a' => pieces.learn(rest),
            b'+' | b'-' => {
                at += 1;
                let size = pieces.kind(rest).map_or(0, |kind| pieces.kinds[kind].0);
                if kind == b'+' {
                    held += size;
                } else {
                    held = held.saturating_sub(size);
                }
                if held > peak.held {
                    peak = Peak { held, at };
                }
            }
            _ => {}
        })?;
        Ok(peak)
    }
}

/// What its lines teach of the calls, by their rank from 1.
#[derive(Default)]
struct Calls {
    names: Vec<String>,
    /// The places of each address, the function that was running first.
    addresses: Vec<Vec<Place>>,
    /// An address, and the calls that led to it.
    traces: Vec<(usize, usize)>,
}

impl Calls {
    fn learn(&mut self, kind: u8, rest: &str) {
        let index = |number: u64| usize::try_from(number).unwrap_or_default();
        match kind {
            b's' => {
                // Its length, then the text, that may hold spaces.
                let text = rest.trim_start().split_once(' ').map(|(_, text)| text);
                self.names.push(text.unwrap_or_default().to_owned());
            }
            b'i' => {
                let all: Vec<usize> = numbers(rest).skip(2).map(index).collect();
                let name = |rank: usize| {
                    let name = rank.checked_sub(1).and_then(|at| self.names.get(at));
                    name.filter(|name| !name.is_empty()).cloned()
                };
                let place = |frame: &[usize]| Place {
                    function: name(frame[0]).unwrap_or_default(),
                    file: frame.get(1).and_then(|file| name(*file)),
                    line: frame.get(2).copied().unwrap_or_default(),
                };
                self.addresses.push(all.chunks(3).map(place).collect());
            }
            b't' => {
                let mut rest = numbers(rest).map(index);
                let both = rest.next().zip(rest.next());
                self.traces.push(both.unwrap_or_default());
            }
            _ => {}
        }
    }

    /// The places that led to a trace, the function that was running first.
    fn stack(&self, trace: usize) -> impl Iterator<Item = &Place> {
        let at = |rank: usize| self.traces.get(rank.checked_sub(1)?).copied();
        // A trace comes after those that led to it: this has an end.
        let calls = std::iter::successors(at(trace).map(|t| (trace, t)), move |(rank, (_, by))| {
            let by = *by;
            at(by).filter(|_| by < *rank).map(|t| (by, t))
        });
        calls
            .filter_map(|(_, (address, _))| self.addresses.get(address.checked_sub(1)?))
            .flatten()
    }
}

/// What each function of the project held then.
fn tell(text: impl BufRead, peak: &Peak, root: &Path) -> Result<Costs, Problem> {
    let mut pieces = Pieces::default();
    let mut calls = Calls::default();
    let mut held: HashMap<usize, u64> = HashMap::new();
    let mut at = 0;
    read(text, |kind, rest| match kind {
        b'a' => pieces.learn(rest),
        b'+' | b'-' => {
            at += 1;
            if let Some(piece) = pieces.kind(rest).filter(|_| at <= peak.at) {
                let count = held.entry(piece).or_default();
                *count = match kind {
                    b'+' => *count + 1,
                    _ => count.saturating_sub(1),
                };
            }
        }
        kind => calls.learn(kind, rest),
    })?;
    let mut tally = Tally::new(root);
    let mut held: Vec<(usize, u64)> = held.into_iter().filter(|(_, count)| *count > 0).collect();
    // Always told in the same order.
    held.sort_unstable();
    for (piece, count) in held {
        let (size, trace) = pieces.kinds[piece];
        tally.add(calls.stack(trace), size * count);
    }
    tally.costs(What::Memory)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two functions: one keeps 256 bytes, one 16, and 512 were given back
    /// before.
    const SEEN: &str = "v 10500 3\ns 4 gros\ns 5 petit\ns a src/caisse\ns 6 malloc\n\
        i 10 1 4\ni 20 1 1 3 2\ni 30 1 2 3 6\nt 2 0\nt 1 1\nt 3 0\nt 1 3\n\
        a 200 4\na 100 2\na 10 4\n+ 0\n- 0\n+ 1\n+ 2\n- 1\n- 2\n";

    #[test]
    fn what_is_told_is_what_was_held_at_the_worst_moment() {
        // 512 at once, then 272: the worst is the first.
        let peak = Peak::of(SEEN.as_bytes()).unwrap();
        assert_eq!(peak, Peak { held: 0x200, at: 1 });
        // Without it, the two are held together.
        let seen = SEEN.replace("a 200 4", "a 1 4");
        let peak = Peak::of(seen.as_bytes()).unwrap();
        assert_eq!(peak, Peak { held: 0x110, at: 4 });

        let dir = std::env::temp_dir().join(format!("vyron-costs-m-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/caisse"), "un\ndeux\ntrois\n").unwrap();
        let costs = tell(seen.as_bytes(), &peak, &dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((costs.total, costs.outside), (0x110, 0));
        let told = costs.functions.iter();
        let told = told.map(|f| (f.name.as_str(), f.own, f.worst_line()));
        let told: Vec<_> = told.collect();
        assert_eq!(told, [("gros", 0x100, 2), ("petit", 0x10, 6)]);
    }

    #[test]
    fn a_file_of_another_form_is_said_and_one_that_is_cut_is_read() {
        let newer = SEEN.replace("v 10500 3", "v 10900 4");
        assert!(
            matches!(Peak::of(newer.as_bytes()), Err(Problem::Failed(why)) if why.contains('4'))
        );
        assert!(Peak::of(&b"rien"[..]).is_err());
        let cut = &SEEN.as_bytes()[..SEEN.len() - 8];
        assert_eq!(Peak::of(cut).unwrap().held, 0x200);
    }
}
