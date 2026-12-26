//! What the disk said of a file, to know later that it changed.

use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// When a file was last written, and how long it was. Taken before the file
/// is read: too old, it is read again for nothing; too new, what somebody
/// wrote meanwhile would never be seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    /// The stamp of a file; none if it is not there.
    pub fn of(path: &Path) -> Option<Stamp> {
        let m = std::fs::metadata(path).ok()?;
        m.is_file().then(|| Stamp {
            modified: m.modified().ok(),
            len: m.len(),
        })
    }

    /// To be read by the next launch; none if the disk has no time for it.
    pub fn to_json(self) -> Option<Value> {
        let since = self.modified?.duration_since(UNIX_EPOCH).ok()?;
        Some(json!([since.as_secs(), since.subsec_nanos(), self.len]))
    }

    /// As [`Stamp::to_json`] wrote it.
    pub fn from_json(v: &Value) -> Option<Stamp> {
        let number = |i: usize| v.get(i)?.as_u64();
        let nanos = u32::try_from(number(1)?).ok()?;
        let since = Duration::from_secs(number(0)?).checked_add(Duration::from_nanos(nanos.into()));
        Some(Stamp {
            modified: Some(UNIX_EPOCH.checked_add(since?)?),
            len: number(2)?,
        })
    }
}
