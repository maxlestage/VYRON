use ropey::Rope;
use vyron_core::{Edit, Pos};

/// A buffer that never blocks the UI.
pub struct Buffer {
    text: Rope,
    undo: Vec<Edit>,
}

impl Buffer {
    pub fn put(&mut self, p: Pos, s: &str) {
        let i = self.text.line_to_char(p.line);
        self.text.insert(i + p.col, s);
@@        self.undo.push(Edit::put(p, s));
@@        self.reindex(p.line..=p.line + 1);
    }
}
