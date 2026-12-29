//! What the processes of a command take in another place than this computer:
//! a container has its own, that this computer may not see. A second command
//! looks at them there, and tells.

use super::{Look, Watch, detail};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};
use vyron_core::process::{self, Done, Order, Outputs, Room, Step, descendants};
use vyron_platform_core::TaskId;

/// Tells what each process takes, until those of the command, known by the
/// mark they were given, are gone. Nothing else than the shell and the usual
/// programs of the smallest images.
///
/// No program is started for a process that is not of the command: with
/// hundreds of them, the first look ended after the command, that seemed to
/// take nothing. `ours` says whether one is; `whole`, that `grep` reads past
/// a zero, which that of BusyBox does not.
const EYES: &str = r#"
echo "of $(getconf CLK_TCK 2>/dev/null || echo 100) $(getconf PAGESIZE 2>/dev/null || echo 4096) $(nproc 2>/dev/null || echo 0)"
printf 'a\0b=c\0' | grep -q 'b=c' && whole=yes || whole=
seen=' '
run= told=
ours() {
  up=$1
  while [ "$up" -gt 0 ] 2>/dev/null; do
    case "$run " in *" $up "*) return 0 ;; esac
    { read -r up < "/proc/$up/stat"; } 2>/dev/null || return 1
    up=${up##*) } up=${up#? } up=${up%% *}
  done
  return 1
}
while :; do
  if [ -n "$run" ]; then :
  elif [ -n "$whole" ]; then
    for p in $(grep -ls '=MARK' /proc/[0-9]*/environ 2>/dev/null); do
      p=${p#/proc/}
      run="$run ${p%/environ}"
    done
  else
    for p in /proc/[0-9]*; do
      { read -r name < "$p/comm"; } 2>/dev/null || continue
      case $seen in *" ${p#/proc/}:$name "*) continue ;; esac
      if tr '\0' '\n' < "$p/environ" 2>/dev/null | grep -q '=MARK$'; then
        run="$run ${p#/proc/}"
      else
        seen="$seen${p#/proc/}:$name "
      fi
    done
  fi
  [ -z "$run" ] || for p in /proc/[0-9]*; do
    n=${p#/proc/}
    { read -r name < "$p/comm"; } 2>/dev/null || continue
    case $seen in *" $n:$name "*) continue ;; esac
    seen="$seen$n:$name "
    ours "$n" || continue
    printf 'new %s ' "$n"
    tr '\n' ' ' < "$p/cmdline" 2>/dev/null
    echo
  done
  if [ -n "$run" ] && [ -z "$told" ]; then
    told=yes
    for n in $run; do echo "run $n"; done
  fi
  read -r up rest < /proc/uptime
  echo "at $up"
  cat /proc/[0-9]*/stat 2>/dev/null
  grep -H '^[rw][a-z]*_bytes' /proc/[0-9]*/io 2>/dev/null
  echo end
  if [ -n "$run" ]; then
    left=
    for n in $run; do [ ! -d "/proc/$n" ] || left=yes; done
    [ -n "$left" ] || exit 0
  fi
  sleep 0.25 2>/dev/null || sleep 1
done
"#;

/// Once the command is over, how long what looks at it has to see that.
const TO_SEE: Duration = Duration::from_secs(2);

/// Runs `order` in `room`, and what looks at it there. `step` is what the
/// command says; `watch` learns what it takes.
pub(super) fn run(
    order: Order,
    room: &Arc<dyn Room>,
    stop: &AtomicBool,
    watch: &mut Watch,
    say: &mut dyn FnMut(super::Event),
) -> Result<Done, String> {
    let id = TaskId::random().map_err(|e| e.to_string())?;
    let command = EYES.replace("MARK", &order.id.to_string());
    let folder = order.folder.clone();
    // Asked before: the first of the two that starts is not the command.
    if !(order.may)() {
        return Ok(process::run(order, stop, &mut |_| {}));
    }
    let over = AtomicBool::new(false);
    let (send, looks) = channel();
    thread::scope(|scope| {
        let over = &over;
        let looking = scope.spawn(move || {
            let eyes = Order {
                id,
                command,
                through: Vec::new(),
                folder,
                room: Some(room.clone()),
                limit: None,
                env: Vec::new(),
                outputs: Outputs::Apart,
                may: &|| true,
            };
            let mut told = Told::default();
            let _ = process::run(eyes, over, &mut |step| {
                if let Step::Line(line) = step
                    && let Some(look) = told.line(&String::from_utf8_lossy(line))
                {
                    let _ = send.send(look);
                }
            });
        });
        let done = process::run(order, stop, &mut |step| {
            match step {
                Step::Started(_) => watch.begins(),
                Step::Line(line) => say(super::Event::Output(super::said(line))),
                Step::Tick => {}
            }
            for (cores, look) in looks.try_iter() {
                watch.cores = cores;
                watch.take(look, say);
            }
        });
        let gone = Instant::now();
        while !looking.is_finished() && gone.elapsed() < TO_SEE {
            thread::sleep(Duration::from_millis(10));
        }
        over.store(true, Ordering::Relaxed);
        // The last looks, told since the command ended.
        for (cores, look) in looks.try_iter() {
            watch.cores = cores.or(watch.cores);
            if !look.is_empty() {
                watch.take(look, say);
            }
        }
        Ok(done)
    })
}

/// What is known of a process between two looks.
#[derive(Default, Clone, Copy)]
struct Cost {
    /// In milliseconds.
    cpu_time: u64,
    memory: u64,
    read: u64,
    written: u64,
}

/// Reads what the eyes tell.
#[derive(Default)]
struct Told {
    /// How many ticks of the processor in a second.
    hertz: u64,
    page: u64,
    cores: usize,
    /// The first processes of the command.
    roots: Vec<u32>,
    /// What each one works on.
    details: HashMap<u32, String>,
    /// When the last two looks were, in seconds since the place started.
    at: f64,
    before_at: Option<f64>,
    /// Each process of the look going on: its parent, its name, its cost.
    now: HashMap<u32, (u32, String, Cost)>,
    before: HashMap<u32, Cost>,
}

impl Told {
    /// Takes a line; the look it ends, with the cores of that place.
    fn line(&mut self, line: &str) -> Option<(Option<usize>, Vec<Look>)> {
        let line = line.trim_end_matches(['\n', '\r']);
        let (first, rest) = line.split_once(' ').unwrap_or((line, ""));
        match first {
            "of" => {
                let mut all = rest.split(' ').map(|n| n.parse::<u64>().unwrap_or(0));
                self.hertz = all.next().unwrap_or(0).max(1);
                self.page = all.next().unwrap_or(0);
                self.cores = all.next().unwrap_or(0) as usize;
            }
            "run" => self.roots.extend(rest.parse::<u32>()),
            "new" => {
                let (pid, words) = rest.split_once(' ')?;
                let words: Vec<String> = words.split('\0').map(str::to_owned).collect();
                self.details.insert(pid.parse().ok()?, detail(&words));
            }
            "at" => {
                self.at = rest.parse().ok()?;
                self.now.clear();
            }
            "end" => return Some(self.look()),
            _ if line.starts_with("/proc/") => self.disk(line)?,
            _ => self.process(line)?,
        }
        None
    }

    /// A line of `/proc/<number>/stat`.
    fn process(&mut self, line: &str) -> Option<()> {
        // The name may hold spaces and parentheses.
        let (pid, rest) = line.split_once(" (")?;
        let (name, rest) = rest.rsplit_once(") ")?;
        let values: Vec<&str> = rest.split(' ').collect();
        let value = |at: usize| values.get(at)?.parse::<u64>().ok();
        let cost = Cost {
            cpu_time: (value(11)? + value(12)?) * 1000 / self.hertz.max(1),
            memory: value(21)? * self.page,
            ..Cost::default()
        };
        let known = (value(1)? as u32, name.to_owned(), cost);
        self.now.insert(pid.parse().ok()?, known);
        Some(())
    }

    /// `/proc/<number>/io:read_bytes: 4096`.
    fn disk(&mut self, line: &str) -> Option<()> {
        let mut parts = line.strip_prefix("/proc/")?.split([':', '/']);
        let (pid, _, what) = (parts.next()?, parts.next()?, parts.next()?);
        let bytes = parts.next()?.trim().parse().ok()?;
        let (.., cost) = self.now.get_mut(&pid.parse().ok()?)?;
        match what {
            "read_bytes" => cost.read = bytes,
            _ => cost.written = bytes,
        }
        Some(())
    }

    fn look(&mut self) -> (Option<usize>, Vec<Look>) {
        let since = self.before_at.replace(self.at);
        let since = since.map_or(0.0, |before| self.at - before);
        let parents = || self.now.iter().map(|(pid, (up, ..))| (*pid, Some(*up)));
        let mut tree: Vec<u32> = (self.roots.iter())
            .flat_map(|root| descendants(parents(), *root))
            .collect();
        tree.sort_unstable();
        tree.dedup();
        let mut looks = Vec::with_capacity(tree.len());
        let mut before = HashMap::with_capacity(tree.len());
        for pid in tree {
            let Some((_, name, cost)) = self.now.get(&pid) else {
                continue;
            };
            let was = self.before.get(&pid).copied().unwrap_or_default();
            let spent = cost.cpu_time.saturating_sub(was.cpu_time) as f64;
            looks.push(Look {
                pid,
                name: name.clone(),
                detail: self.details.get(&pid).cloned().unwrap_or_default(),
                cpu: if since > 0.0 {
                    (spent / since / 10.0) as f32
                } else {
                    0.0
                },
                cpu_time: cost.cpu_time,
                memory: cost.memory,
                read: cost.read.saturating_sub(was.read),
                written: cost.written.saturating_sub(was.written),
                read_in_all: cost.read,
                written_in_all: cost.written,
            });
            before.insert(pid, *cost);
        }
        self.before = before;
        (Some(self.cores).filter(|n| *n > 0), looks)
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    use super::EYES;
    use super::{Look, Told};

    fn said(told: &mut Told, lines: &str) -> Vec<Look> {
        let mut looks = lines.lines().filter_map(|line| told.line(line));
        let (cores, looks) = looks.next().unwrap();
        assert_eq!(cores, Some(8));
        looks
    }

    #[test]
    fn what_a_place_tells_is_read() {
        let mut told = Told::default();
        let first = "of 100 4096 8\nrun 7\nnew 7 /bin/sh\0-c\0cargo build\n\
            new 9 rustc\0--crate-name\0shop\0\nat 10.00\n\
            1 (sleep) S 0 1 1 0 -1 4 0 0 0 0 900 900 0 0 20 0 1 0 5 100 50 1\n\
            7 (sh) S 0 7 7 0 -1 4 0 0 0 0 1 1 0 0 20 0 1 0 5 100 10 1\n\
            9 (a) b (c) S 7 7 7 0 -1 4 0 0 0 0 40 10 0 0 20 0 1 0 5 100 1000 1\n\
            /proc/9/io:read_bytes: 4096\n/proc/9/io:write_bytes: 10\n\
            /proc/12/io:read_bytes: 1\nend";
        let looks = said(&mut told, first);
        // What was there before the command is none of its own.
        let names: Vec<_> = looks.iter().map(|l| (l.pid, l.name.as_str())).collect();
        assert_eq!(names, [(7, "sh"), (9, "a) b (c")]);
        assert_eq!((looks[1].cpu, looks[1].cpu_time), (0.0, 500));
        assert_eq!(looks[1].memory, 1000 * 4096);
        assert_eq!((looks[1].read, looks[1].written), (4096, 10));
        assert_eq!(looks[1].detail, "shop");

        let then = "at 10.50\n\
            7 (sh) S 0 7 7 0 -1 4 0 0 0 0 1 1 0 0 20 0 1 0 5 100 10 1\n\
            9 (rustc) S 7 7 7 0 -1 4 0 0 0 0 90 60 0 0 20 0 1 0 5 100 500 1\n\
            /proc/9/io:read_bytes: 5096\nend";
        let looks = said(&mut told, then);
        // A second of the processor in half a second: two cores full.
        assert_eq!((looks[1].cpu, looks[1].cpu_time), (200.0, 1500));
        assert_eq!((looks[1].read, looks[1].read_in_all), (1000, 5096));
    }

    #[test]
    fn what_is_not_understood_is_left_out() {
        let mut told = Told::default();
        for line in ["", "grep: not there", "new", "at noon", "9 (", "/proc/9/io"] {
            assert!(told.line(line).is_none(), "{line}");
        }
        let (cores, looks) = told.line("end").unwrap();
        assert!(cores.is_none() && looks.is_empty());
    }

    /// With a `grep` that reads past a zero, and with one that does not.
    #[cfg(target_os = "linux")]
    #[test]
    fn only_the_processes_of_the_command_are_told() {
        use std::process::{Command, Stdio};
        use vyron_core::process::no_window;
        for (way, eyes) in [
            ("whole", EYES.to_owned()),
            ("one by one", EYES.replace("&& whole=yes ||", "&&")),
        ] {
            let mark = format!("mark-{}-{}", std::process::id(), way.len());
            // One that has nothing to do with it, and the command, with a
            // program of its own.
            let shell = |script: &str| {
                let mut command = Command::new("sh");
                command.args(["-c", script]).stdout(Stdio::piped());
                no_window(&mut command);
                command
            };
            let mut other = shell("exec sleep 30").spawn().unwrap();
            let mut ours = shell("sleep 1; true").env("ITS", &mark).spawn().unwrap();
            // Until it is waited for, a process that ended is still there.
            let id = ours.id();
            let ended = std::thread::spawn(move || ours.wait().unwrap());
            let told = shell(&eyes.replace("MARK", &mark)).output().unwrap();
            other.kill().unwrap();
            other.wait().unwrap();
            assert!(ended.join().unwrap().success());
            let told = String::from_utf8_lossy(&told.stdout).into_owned();
            let new: Vec<&str> = told.lines().filter(|l| l.starts_with("new ")).collect();
            assert!((1..=3).contains(&new.len()), "{way}: {new:?}");
            let its = format!("new {id} ");
            assert!(new.iter().any(|l| l.starts_with(&its)), "{way}: {new:?}");
            let mut read = Told::default();
            let looks: Vec<_> = told.lines().filter_map(|line| read.line(line)).collect();
            assert!(read.roots.contains(&id), "{way}");
            let seen = looks.iter().flat_map(|(_, look)| look);
            assert!(seen.clone().any(|l| l.pid == id && l.memory > 0));
            assert!(seen.clone().all(|l| l.pid != other.id()), "{way}");
        }
    }
}
