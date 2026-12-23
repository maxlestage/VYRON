//! Crash reports: when VYRON panics, a report is written in the log folder.
//!
//! [`install`] puts a panic hook in place at launch. Each panic writes a
//! `crash-<milliseconds>.txt` file: the version, its commit, the system, the thread, the
//! message, the place in the code and the backtrace. Nothing else is in it,
//! no text of the documents. At the next launch, [`pending`] finds the
//! newest report not read yet, and [`mark_read`] marks it read.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// How many reports are kept; the oldest go first.
pub const KEPT: usize = 10;

/// Puts in place the hook that writes a report for every panic, in
/// `folder`. The hook in place before still runs after it (by default, it
/// writes the panic on the error output).
pub fn install(folder: PathBuf) {
    prune(&folder);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info.payload_as_str().unwrap_or("(no message)");
        let place = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "(unknown)".into());
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("(unnamed)");
        let trace = std::backtrace::Backtrace::force_capture();
        let report = report(message, &place, thread, &trace.to_string());
        let _ = write(&folder, &report);
        before(info);
    }));
}

/// The text of a report.
pub fn report(message: &str, place: &str, thread: &str, backtrace: &str) -> String {
    format!(
        "{} {} crash report\n\
         Commit: {}\n\
         System: {} {}\n\
         Thread: {thread}\n\
         Message: {message}\n\
         Place: {place}\n\
         \n\
         Backtrace:\n{backtrace}\n",
        crate::NAME,
        crate::VERSION,
        crate::origin::get().map_or("unknown".to_owned(), |o| o.to_string()),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

/// Writes a report in `folder`, and gives its path.
pub fn write(folder: &Path, report: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    // Two panics in the same millisecond do not share a file.
    let mut n = 0;
    loop {
        let name = match n {
            0 => format!("crash-{now}.txt"),
            n => format!("crash-{now}-{n}.txt"),
        };
        let path = folder.join(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(report.as_bytes())?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// The reports in `folder`, oldest first.
pub fn reports(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter_map(|p| {
            let name = p.file_name()?.to_str()?;
            let stamp = name.strip_prefix("crash-")?.strip_suffix(".txt")?;
            let stamp = stamp.strip_suffix(".read").unwrap_or(stamp);
            // Sorted on the number, padded: 999 comes before 1000.
            let (ms, n) = stamp.split_once('-').unwrap_or((stamp, "0"));
            let key = format!("{:0>24}-{:0>4}", ms, n);
            Some((key, p))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, p)| p).collect()
}

/// The newest report not read yet, if any.
pub fn pending(folder: &Path) -> Option<PathBuf> {
    reports(folder)
        .into_iter()
        .rev()
        .find(|p| !p.to_string_lossy().ends_with(".read.txt"))
}

/// Marks a report read: `crash-1.txt` becomes `crash-1.read.txt`. Every
/// older report not read is marked too. Gives the new path of the report.
pub fn mark_read(report: &Path) -> PathBuf {
    let read = |p: &Path| -> PathBuf {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        match name.strip_suffix(".txt") {
            Some(stem) if !stem.ends_with(".read") => p.with_file_name(format!("{stem}.read.txt")),
            _ => p.to_path_buf(),
        }
    };
    if let Some(folder) = report.parent() {
        for older in reports(folder) {
            if older == report {
                break;
            }
            let _ = std::fs::rename(&older, read(&older));
        }
    }
    let to = read(report);
    match std::fs::rename(report, &to) {
        Ok(()) => to,
        Err(_) => report.to_path_buf(),
    }
}

/// Removes the oldest reports, past [`KEPT`].
fn prune(folder: &Path) {
    let all = reports(folder);
    let extra = all.len().saturating_sub(KEPT);
    for old in &all[..extra] {
        let _ = std::fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vyron-crash-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn the_newest_report_not_read_is_pending_and_marking_it_read_marks_the_older() {
        let dir = temp("pending");
        assert_eq!(pending(&dir), None);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["crash-999.txt", "crash-1000.txt", "crash-1000-1.txt"] {
            std::fs::write(dir.join(name), "boom").unwrap();
        }
        let newest = pending(&dir).unwrap();
        assert!(newest.ends_with("crash-1000-1.txt"));
        let read = mark_read(&newest);
        assert!(read.ends_with("crash-1000-1.read.txt"));
        assert_eq!(std::fs::read_to_string(&read).unwrap(), "boom");
        assert_eq!(pending(&dir), None);
        assert_eq!(reports(&dir).len(), 3);
    }

    #[test]
    fn only_the_last_reports_are_kept() {
        let dir = temp("prune");
        for _ in 0..KEPT + 3 {
            write(&dir, "boom").unwrap();
        }
        prune(&dir);
        assert_eq!(reports(&dir).len(), KEPT);
    }

    #[test]
    fn a_report_says_what_and_where() {
        let r = report("index out of bounds", "src/a.rs:3:9", "main", "0: main");
        assert!(r.starts_with(&format!("{} {} crash report", crate::NAME, crate::VERSION)));
        assert!(r.contains("Message: index out of bounds\n"));
        assert!(r.contains("Place: src/a.rs:3:9\n"));
        assert!(r.contains("Thread: main\n"));
        assert!(r.contains("Backtrace:\n0: main"));
    }
}
