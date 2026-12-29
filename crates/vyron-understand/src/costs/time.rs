//! What samply saw: the calls going on a thousand times a second, by address,
//! in the format of the Firefox Profiler. It tells itself which line is at
//! which address, on this computer only.

use super::{Costs, Place, Problem, Runner, Said, Scratch, Tally, What, word_of};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use vyron_core::process::{self, Ended, Order, Outputs, Step};
use vyron_net::{Client, Wait};
use vyron_platform_core::TaskId;

/// How long the lines at the addresses are waited for: the first time, all
/// that a compiler wrote about a big program is read.
const LINES: Duration = Duration::from_secs(300);

/// What starts a program is not the program.
const STARTS: &[&str] = &[
    "samply", "cargo", "rustup", "rustc", "sh", "bash", "dash", "zsh", "cmd", "conhost",
];

/// Records a program, and reads what was seen of it.
pub(super) fn record(
    samply: &Path,
    run: &str,
    scratch: &Scratch,
    runs: &Runner,
    say: &mut dyn FnMut(Said),
) -> Result<Costs, Problem> {
    let seen = scratch.file("time.json");
    let (samply, file) = (word_of(samply), word_of(&seen));
    let line = format!("{samply} record --save-only -o {file} -- {run}");
    let (_, last) = runs.run(line, Vec::new(), say)?;
    // A program that failed was seen all the same.
    let Ok(text) = std::fs::read(&seen) else {
        return Err(why(&last));
    };
    say(Said::Reading);
    let profile: Profile =
        serde_json::from_slice(&text).map_err(|e| Problem::Failed(format!("samply: {e}")))?;
    drop(text);
    let stacks = profile.stacks();
    if stacks.is_empty() {
        return Err(Problem::NothingSeen);
    }
    let lines = lines(&samply, &file, &profile, &stacks, runs)?;
    tell(&stacks, &lines, runs.dir)
}

/// Why samply recorded nothing.
fn why(last: &[String]) -> Problem {
    const LEVEL: &str = "/proc/sys/kernel/perf_event_paranoid";
    if last.iter().any(|line| line.contains(LEVEL)) {
        let level = std::fs::read_to_string(LEVEL).unwrap_or_default();
        return Problem::Refused(level.trim().to_owned());
    }
    // On macOS, samply 0.13 looks at the program while it starts another one,
    // finds nobody, and gives up: its two threads say so, one after the other.
    const LOST: [&str; 2] = [
        "couldn't create root TaskProfiler",
        "couldn't join sampler thread",
    ];
    if last
        .iter()
        .any(|line| LOST.iter().any(|lost| line.contains(lost)))
    {
        return Problem::NotCaught;
    }
    let said = last.iter().filter(|line| !line.trim().is_empty());
    let said: Vec<&str> = said.map(|line| line.trim()).collect();
    Problem::Failed(format!("samply: {}", said.join(" ")))
}

/// What is read of a recording.
#[derive(Deserialize)]
struct Profile {
    meta: Meta,
    libs: Vec<Lib>,
    threads: Vec<Thread>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meta {
    /// Milliseconds between two looks.
    interval: f64,
    #[serde(default)]
    sample_units: Units,
}

#[derive(Default, Deserialize)]
struct Units {
    #[serde(default, rename = "threadCPUDelta")]
    delta: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lib {
    debug_name: String,
    breakpad_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Thread {
    process_name: Option<String>,
    samples: Samples,
    stack_table: Stacks,
    frame_table: Frames,
    func_table: Funcs,
    resource_table: Resources,
}

#[derive(Deserialize)]
struct Samples {
    stack: Vec<Option<usize>>,
    weight: Option<Vec<f64>>,
    #[serde(default, rename = "threadCPUDelta")]
    delta: Option<Vec<Option<f64>>>,
}

#[derive(Deserialize)]
struct Stacks {
    prefix: Vec<Option<usize>>,
    frame: Vec<usize>,
}

#[derive(Deserialize)]
struct Frames {
    address: Vec<i64>,
    func: Vec<usize>,
}

#[derive(Deserialize)]
struct Funcs {
    resource: Vec<Option<i64>>,
}

#[derive(Deserialize)]
struct Resources {
    lib: Vec<Option<usize>>,
}

/// Where the code of a frame is: which file of the program, and where in it.
type Address = (usize, i64);

/// A stack of calls, the one that was running first, and its microseconds.
type Stack = (Vec<Address>, u64);

impl Profile {
    /// How long each stack of calls was running, in all the threads of the
    /// program.
    fn stacks(&self) -> Vec<Stack> {
        // What a look tells of the time spent since the one before: a thread
        // that waits spends none.
        let unit = match self.meta.sample_units.delta.as_str() {
            "ns" => Some(0.001),
            "µs" => Some(1.0),
            _ => None,
        };
        let interval = self.meta.interval * 1000.0;
        let mut all = Vec::new();
        for thread in &self.threads {
            let name = thread.process_name.as_deref().unwrap_or_default();
            if STARTS.contains(&name.trim_end_matches(".exe")) {
                continue;
            }
            let samples = &thread.samples;
            let mut costs: HashMap<usize, f64> = HashMap::new();
            for (at, stack) in samples.stack.iter().enumerate() {
                let delta = samples.delta.as_ref().zip(unit);
                let cost = match delta {
                    Some((delta, unit)) => {
                        delta.get(at).copied().flatten().unwrap_or_default() * unit
                    }
                    None => {
                        let weight = samples.weight.as_ref().and_then(|w| w.get(at));
                        weight.copied().unwrap_or(1.0) * interval
                    }
                };
                if let Some(stack) = stack
                    && cost > 0.0
                {
                    *costs.entry(*stack).or_default() += cost;
                }
            }
            let costs = costs.into_iter();
            all.extend(costs.map(|(stack, cost)| (thread.frames(stack), cost.round() as u64)));
        }
        // Always told in the same order.
        all.sort();
        all
    }
}

impl Thread {
    /// The addresses of a stack, the one that was running first.
    fn frames(&self, stack: usize) -> Vec<Address> {
        let mut found = Vec::new();
        let mut next = Some(stack);
        // One that goes round, in a file that is broken, has an end.
        while let Some(at) = next.filter(|_| found.len() < self.stack_table.frame.len()) {
            let frame = self.stack_table.frame.get(at).copied();
            let address = frame.and_then(|frame| {
                let func = *self.frame_table.func.get(frame)?;
                let resource = (*self.func_table.resource.get(func)?)?;
                let resource = usize::try_from(resource).ok()?;
                let lib = (*self.resource_table.lib.get(resource)?)?;
                let address = *self.frame_table.address.get(frame)?;
                (address >= 0).then_some((lib, address))
            });
            found.extend(address);
            next = self.stack_table.prefix.get(at).copied().flatten();
        }
        found
    }
}

/// What is at each address, the function that was running first: those the
/// compiler put inside another are told too.
type Lines = HashMap<Address, Vec<Place>>;

/// Asks samply which lines are at the addresses seen.
fn lines(
    samply: &str,
    file: &str,
    profile: &Profile,
    stacks: &[Stack],
    runs: &Runner,
) -> Result<Lines, Problem> {
    let mut wanted: Vec<Address> = stacks
        .iter()
        .flat_map(|(stack, _)| stack)
        .copied()
        .collect();
    wanted.sort_unstable();
    wanted.dedup();
    let libs: Vec<_> = (profile.libs.iter())
        .map(|lib| json!([lib.debug_name, lib.breakpad_id]))
        .collect();
    let question = json!({ "jobs": [{ "memoryMap": libs, "stacks": [wanted] }] }).to_string();
    let failed = |e: String| Problem::Failed(format!("samply: {e}"));
    let order = Order {
        id: TaskId::random().map_err(|e| failed(e.to_string()))?,
        command: format!("{samply} load --no-open {file}"),
        through: Vec::new(),
        folder: runs.dir.to_path_buf(),
        room: None,
        limit: Some(LINES),
        env: Vec::new(),
        outputs: Outputs::Apart,
        may: runs.may,
    };
    // It answers until it is stopped.
    let enough = AtomicBool::new(false);
    let mut address = None;
    let mut ready = false;
    let mut answer = None;
    let mut last = Vec::new();
    let done = process::run(order, &enough, &mut |step| {
        if runs.stop.load(Ordering::Relaxed) {
            enough.store(true, Ordering::Relaxed);
            return;
        }
        if let Step::Line(line) = step {
            let line = String::from_utf8_lossy(line).trim().to_owned();
            address = address.take().or_else(|| server(&line));
            ready |= line.contains("listening");
            last.push(line);
        }
        if let Some(address) = address.as_ref().filter(|_| ready && answer.is_none()) {
            answer = Some(ask(address, &question));
            enough.store(true, Ordering::Relaxed);
        }
    });
    if runs.stop.load(Ordering::Relaxed) {
        return Err(Problem::Stopped);
    }
    let answer = match (answer, done.ended()) {
        (Some(answer), _) => answer.map_err(failed)?,
        (None, Ended::NotStarted(why)) => return Err(Problem::Failed(why.clone())),
        (None, _) => return Err(why(&last)),
    };
    let found = answer.results.into_iter().next();
    let found = found.and_then(|result| result.stacks.into_iter().next());
    let found = found.unwrap_or_default();
    let places = found.into_iter().map(Frame::places);
    Ok(wanted.into_iter().zip(places).collect())
}

/// The address of the server, in the one it gives to a browser.
fn server(line: &str) -> Option<String> {
    let given = line.split("symbolServer=").nth(1)?;
    let address = given.split('&').next()?;
    let address = address.replace("%3A", ":").replace("%2F", "/");
    let here = address.starts_with("http://127.0.0.1:") || address.starts_with("http://localhost:");
    here.then_some(address)
}

fn ask(address: &str, question: &str) -> Result<Answer, String> {
    let agent = Client::new(Wait::Within(LINES)).direct(true).agent();
    let answer = agent
        .post(format!("{address}/symbolicate/v5"))
        .header("Content-Type", "application/json")
        .send(question);
    let mut text = Vec::new();
    let mut answer = answer.map_err(|e| e.to_string())?;
    let read = answer.body_mut().as_reader().read_to_end(&mut text);
    read.map_err(|e| e.to_string())?;
    serde_json::from_slice(&text).map_err(|e| e.to_string())
}

/// An answer, in the format of the symbol servers of Mozilla.
#[derive(Deserialize)]
struct Answer {
    results: Vec<Found>,
}

#[derive(Deserialize)]
struct Found {
    stacks: Vec<Vec<Frame>>,
}

#[derive(Deserialize)]
struct Frame {
    #[serde(default)]
    function: Option<String>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    line: usize,
    /// The functions put inside this one, the one that was running first.
    #[serde(default)]
    inlines: Vec<Frame>,
}

impl Frame {
    fn places(self) -> Vec<Place> {
        let inside = self.inlines.into_iter().flat_map(Frame::places);
        let mut places: Vec<Place> = inside.collect();
        places.push(Place {
            function: self.function.unwrap_or_default(),
            file: self.file,
            line: self.line,
        });
        places
    }
}

fn tell(stacks: &[Stack], lines: &Lines, root: &Path) -> Result<Costs, Problem> {
    let mut tally = Tally::new(root);
    for (stack, cost) in stacks {
        let places = stack.iter().filter_map(|address| lines.get(address));
        tally.add(places.flatten(), *cost);
    }
    tally.costs(What::Time)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_is_found_in_the_address_of_the_browser() {
        let line = "https://profiler.firefox.com/from-url/http%3A%2F%2F127.0.0.1%3A3000%2F2cgz%2Fprofile.json/?symbolServer=http%3A%2F%2F127.0.0.1%3A3000%2F2cgz";
        assert_eq!(server(line).unwrap(), "http://127.0.0.1:3000/2cgz");
        assert_eq!(
            server("Local server listening at http://127.0.0.1:3000"),
            None
        );
        // Nothing is asked of another computer.
        assert_eq!(
            server("x?symbolServer=http%3A%2F%2Fexample.com%2F2cgz"),
            None
        );
    }

    #[test]
    fn what_waits_costs_nothing_and_what_starts_the_program_is_not_it() {
        let thread = |name: &str| {
            json!({
                "processName": name,
                "samples": { "stack": [1, 1, 0, null], "weight": [1, 1, 1, 1],
                    "threadCPUDelta": [1000, 500, 0, 700] },
                "stackTable": { "prefix": [null, 0], "frame": [0, 1] },
                "frameTable": { "address": [16, 32], "func": [0, 1] },
                "funcTable": { "resource": [0, 0] },
                "resourceTable": { "lib": [0] },
            })
        };
        let text = json!({
            "meta": { "interval": 1.0, "sampleUnits": { "threadCPUDelta": "µs" } },
            "libs": [{ "debugName": "caisse", "breakpadId": "AB0" }],
            "threads": [thread("cargo"), thread("cargo.exe"), thread("caisse")],
        });
        let profile: Profile = serde_json::from_value(text).unwrap();
        assert_eq!(profile.stacks(), [(vec![(0, 32), (0, 16)], 1500)]);
    }

    #[test]
    fn linux_that_refuses_is_told_apart() {
        let last = ["'/proc/sys/kernel/perf_event_paranoid' is currently set to 4.".to_owned()];
        assert!(matches!(why(&last), Problem::Refused(_)));
        let last = ["".to_owned(), "error: no such command".to_owned()];
        let said = Problem::Failed("samply: error: no such command".to_owned());
        assert_eq!(why(&last), said);
    }

    /// What samply 0.13.1 wrote on a machine of GitHub; the first lines are
    /// not kept when the program says a lot.
    #[test]
    fn a_program_not_caught_as_it_starts_is_told_apart() {
        let first = "couldn't create root TaskProfiler: Ignorable(\"Could not check process libraries\", MachSendInvalidDest)";
        let last = "couldn't join sampler thread: Any { .. }";
        for line in [first, last] {
            let said = ["test le_total ... ok".to_owned(), line.to_owned()];
            assert_eq!(why(&said), Problem::NotCaught, "{line}");
        }
    }
}
