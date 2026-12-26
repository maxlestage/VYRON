//! Which run it is.

use std::fmt;

/// The identity of a run: 128 bits, written as 32 hexadecimal digits.
///
/// It tells a program that runs from all the others, those of another window
/// of VYRON too: what is written for one is never read for another. It gives
/// no right.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaskId([u8; 16]);

impl TaskId {
    /// A new one, that no other run has.
    pub fn random() -> std::io::Result<TaskId> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
        Ok(TaskId(bytes))
    }
}

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl fmt::Debug for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TaskId({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_run_has_its_own_and_a_file_can_bear_it() {
        let id = TaskId::random().unwrap();
        assert_ne!(id, TaskId::random().unwrap());
        let text = id.to_string();
        assert_eq!(text.len(), 32);
        assert!(text.bytes().all(|b| b.is_ascii_hexdigit()), "{text}");
        assert_eq!(format!("{id:?}"), format!("TaskId({text})"));
    }
}
