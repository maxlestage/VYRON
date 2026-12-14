//! The requests of an HTTP file, found again when its text changes.

use vyron_insight::http;

/// The lines of the requests of a document, read again when it changes.
#[derive(Debug, Default)]
pub struct DocHttp {
    version: Option<u64>,
    lines: Vec<usize>,
}

impl DocHttp {
    /// The lines of its requests.
    pub fn lines(&mut self, text: impl FnOnce() -> String, version: u64) -> &[usize] {
        if self.version != Some(version) {
            self.lines = http::parse(&text())
                .requests
                .iter()
                .map(|r| r.line)
                .collect();
            self.version = Some(version);
        }
        &self.lines
    }
}
