//! What the extensions written in Go ask besides: Go builds for a system, WASI,
//! even a program that needs nothing of it. VYRON is that system, and it is an
//! empty one: no file, no network, no variable, no argument. The time does not
//! go by, but for a program that sleeps, which is woken at once at the moment
//! it asked for; what it writes on its outputs is logged. Chance alone is
//! real: what is drawn from it may be a key or a password.
//!
//! No other extension is given more than before: a module that imports nothing
//! of WASI has nothing of this.

use crate::sandbox::{Host, some_text};
use std::collections::BTreeSet;
use wasmtime::{Caller, Extern, ExternType, Linker, Module, Val};

/// Where the functions of WASI are, for a module.
pub(crate) const WASI: &str = "wasi_snapshot_preview1";

/// What starts such a module, before anything of it is called.
pub(crate) const STARTS: &str = "_initialize";

/// The functions that answer something; none of the others does anything.
const ANSWERED: [&str; 10] = [
    "sched_yield",
    "proc_exit",
    "args_get",
    "args_sizes_get",
    "environ_get",
    "environ_sizes_get",
    "clock_time_get",
    "random_get",
    "fd_write",
    "poll_oneoff",
];

/// Those Go asks for as soon as a program prints or reads, and that are told
/// there is no such file.
const NOTHING: [&str; 36] = [
    "clock_res_get",
    "fd_advise",
    "fd_allocate",
    "fd_close",
    "fd_datasync",
    "fd_fdstat_get",
    "fd_fdstat_set_flags",
    "fd_fdstat_set_rights",
    "fd_filestat_get",
    "fd_filestat_set_size",
    "fd_filestat_set_times",
    "fd_pread",
    "fd_prestat_dir_name",
    "fd_prestat_get",
    "fd_pwrite",
    "fd_read",
    "fd_readdir",
    "fd_renumber",
    "fd_seek",
    "fd_sync",
    "fd_tell",
    "path_create_directory",
    "path_filestat_get",
    "path_filestat_set_times",
    "path_link",
    "path_open",
    "path_readlink",
    "path_remove_directory",
    "path_rename",
    "path_symlink",
    "path_unlink_file",
    "proc_raise",
    "sock_accept",
    "sock_recv",
    "sock_send",
    "sock_shutdown",
];

/// What WASI calls a file that is not open, and an address outside the memory.
const NO_FILE: i32 = 8;
const NO_ADDRESS: i32 = 21;
/// What it calls something that cannot be done.
const NOT_DONE: i32 = 58;

/// What a module of Go has while it runs.
#[derive(Default)]
pub(crate) struct Alone {
    /// How long it slept, in nanoseconds.
    slept: u64,
    /// The end of what it wrote, that is not a whole line yet.
    written: String,
    /// What it wrote that is said by a program that is about to stop.
    alarm: Option<String>,
    /// Why it stopped by itself, once it did.
    ended: Option<String>,
}

impl Alone {
    /// The moment it is: one second after the first of 1970, for Go does not
    /// take 0 for a time.
    fn now(&self) -> u64 {
        1_000_000_000_u64.saturating_add(self.slept)
    }

    /// Why it stopped by itself. After a panic, Go either ends the program or
    /// goes where nothing leads (`unreachable`).
    pub(crate) fn why(&self, unreachable: bool) -> Option<&str> {
        let alarm = self.alarm.as_deref().filter(|_| unreachable);
        self.ended.as_deref().or(alarm)
    }
}

/// Whether it is a function of WASI a module may import.
pub(crate) fn offers(name: &str) -> bool {
    ANSWERED.contains(&name) || NOTHING.contains(&name)
}

/// Whether a module asks for a system.
pub(crate) fn is_of(module: &Module) -> bool {
    module.imports().any(|import| import.module() == WASI)
}

/// Whether a module may draw by chance: two runs of it can answer two things.
/// It is read in its bytes, where the name of what it imports is.
pub(crate) fn draws(module: &[u8]) -> bool {
    const NAME: &[u8] = b"random_get";
    module.starts_with(b"\0asm") && module.windows(NAME.len()).any(|bytes| bytes == NAME)
}

/// Offers a module of Go the system it asks for.
pub(crate) fn link(linker: &mut Linker<Host>, module: &Module) -> wasmtime::Result<()> {
    linker.func_wrap(WASI, "sched_yield", || 0_i32)?;
    linker.func_wrap(
        WASI,
        "proc_exit",
        |mut caller: Caller<'_, Host>, code: i32| -> wasmtime::Result<()> {
            let alone = &mut caller.data_mut().alone;
            let why = alone.alarm.take();
            let why = why.unwrap_or_else(|| format!("it ended by itself, with the code {code}"));
            alone.ended = Some(why.clone());
            Err(wasmtime::Error::msg(why))
        },
    )?;
    linker.func_wrap(WASI, "args_get", |_: u32, _: u32| 0_i32)?;
    linker.func_wrap(WASI, "environ_get", |_: u32, _: u32| 0_i32)?;
    let none = |mut caller: Caller<'_, Host>, count: u32, size: u32| {
        let done = put(&mut caller, count, &[0; 4]) && put(&mut caller, size, &[0; 4]);
        if done { 0 } else { NO_ADDRESS }
    };
    linker.func_wrap(WASI, "args_sizes_get", none)?;
    linker.func_wrap(WASI, "environ_sizes_get", none)?;
    linker.func_wrap(
        WASI,
        "clock_time_get",
        |mut caller: Caller<'_, Host>, _: u32, _: u64, at: u32| {
            let now = caller.data().alone.now().to_le_bytes();
            if put(&mut caller, at, &now) {
                0
            } else {
                NO_ADDRESS
            }
        },
    )?;
    linker.func_wrap(WASI, "random_get", random)?;
    linker.func_wrap(WASI, "fd_write", write)?;
    linker.func_wrap(WASI, "poll_oneoff", sleep)?;
    // A program may ask for the same one twice: for its files, and for its system.
    let mut offered = BTreeSet::new();
    for import in module.imports() {
        if import.module() == WASI
            && NOTHING.contains(&import.name())
            && let ExternType::Func(kind) = import.ty()
            && offered.insert(import.name())
        {
            linker.func_new(WASI, import.name(), kind, |_, _, answer| {
                answer.fill(Val::I32(NO_FILE));
                Ok(())
            })?;
        }
    }
    Ok(())
}

/// Writes bytes in the memory of a module: false when they do not fit there.
fn put(caller: &mut Caller<'_, Host>, at: u32, bytes: &[u8]) -> bool {
    let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
        return false;
    };
    memory.write(&mut *caller, at as usize, bytes).is_ok()
}

/// Reads bytes of the memory of a module.
fn get<const N: usize>(caller: &mut Caller<'_, Host>, at: u32) -> Option<[u8; N]> {
    let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
        return None;
    };
    let mut bytes = [0; N];
    memory.read(&*caller, at as usize, &mut bytes).ok()?;
    Some(bytes)
}

fn random(mut caller: Caller<'_, Host>, at: u32, len: u32) -> i32 {
    let mut done = 0;
    let mut bytes = [0; 256];
    while done < len {
        let part = &mut bytes[..(len - done).min(256) as usize];
        if getrandom::fill(part).is_err() {
            return NOT_DONE;
        }
        let part = part.len();
        let Some(to) = at.checked_add(done) else {
            return NO_ADDRESS;
        };
        if !put(&mut caller, to, &bytes[..part]) {
            return NO_ADDRESS;
        }
        done += part as u32;
    }
    0
}

/// What a program writes on one of its two outputs is logged, a line at a time.
fn write(mut caller: Caller<'_, Host>, fd: u32, parts: u32, count: u32, wrote: u32) -> i32 {
    if !matches!(fd, 1 | 2) {
        return NO_FILE;
    }
    if count > MOST_PARTS {
        return NOT_DONE;
    }
    let mut total = 0_u32;
    for part in 0..count {
        let place = part.checked_mul(8).and_then(|p| parts.checked_add(p));
        let Some(place) = place.and_then(|place| get::<8>(&mut caller, place)) else {
            return NO_ADDRESS;
        };
        let [a, b, c, d, e, f, g, h] = place;
        let (at, len) = (
            u32::from_le_bytes([a, b, c, d]),
            u32::from_le_bytes([e, f, g, h]),
        );
        let text = some_text(&mut caller, at, len, LINE);
        caller.data_mut().wrote(&text);
        total = total.saturating_add(len);
    }
    if put(&mut caller, wrote, &total.to_le_bytes()) {
        0
    } else {
        NO_ADDRESS
    }
}

/// The most of a line, and of what is written at once, that is kept.
const LINE: usize = 4096;
/// The most pieces written at once: Go writes one.
const MOST_PARTS: u32 = 1024;

impl Host {
    fn wrote(&mut self, text: &str) {
        for part in text.split_inclusive('\n') {
            let room = LINE.saturating_sub(self.alone.written.len());
            let cut = part.floor_char_boundary(room.min(part.len()));
            self.alone.written.push_str(&part[..cut]);
            if part.ends_with('\n') {
                self.whole_line();
            }
        }
    }

    /// Logs what it wrote last, even without the end of its line.
    pub(crate) fn whole_line(&mut self) {
        let line = std::mem::take(&mut self.alone.written);
        let line = line.trim_end();
        if line.is_empty() {
            return;
        }
        // What Go writes before it stops says why better than its number.
        let stops = ["panic: ", "fatal error: "];
        if self.alone.alarm.is_none() && stops.iter().any(|stop| line.starts_with(stop)) {
            self.alone.alarm = Some(line.to_owned());
        }
        self.log(line.to_owned());
    }
}

/// A program that waits is woken at once: the moment it is becomes the one it
/// waited for. It has nothing else to wait for than the time.
fn sleep(mut caller: Caller<'_, Host>, asked: u32, events: u32, count: u32, given: u32) -> i32 {
    let now = caller.data().alone.now();
    let mut first: Option<(u64, [u8; 8])> = None;
    for one in 0..count {
        let place = one.checked_mul(48).and_then(|p| asked.checked_add(p));
        let Some(sent) = place.and_then(|place| get::<48>(&mut caller, place)) else {
            return NO_ADDRESS;
        };
        let word = |at: usize| {
            let mut bytes = [0; 8];
            bytes.copy_from_slice(&sent[at..at + 8]);
            bytes
        };
        // 0: a clock; its time is a moment when the first bit of what follows
        // says so, else how long.
        if sent[8] != 0 {
            continue;
        }
        let time = u64::from_le_bytes(word(24));
        let until = if sent[40] & 1 == 1 {
            time
        } else {
            now.saturating_add(time)
        };
        if first.is_none_or(|(soonest, _)| until < soonest) {
            first = Some((until, word(0)));
        }
    }
    let Some((until, who)) = first else {
        return NOT_DONE;
    };
    let alone = &mut caller.data_mut().alone;
    alone.slept = alone.slept.saturating_add(until.saturating_sub(now));
    let mut event = [0; 32];
    event[..8].copy_from_slice(&who);
    let done = put(&mut caller, events, &event) && put(&mut caller, given, &1_u32.to_le_bytes());
    if done { 0 } else { NO_ADDRESS }
}
