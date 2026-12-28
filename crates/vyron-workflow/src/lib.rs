//! The workflows of a project: format, analysis, search of secrets, tests,
//! build, in one gesture.
//!
//! The project writes them in [`FILE`]. [`read`] checks the file whole and
//! tells every fault with its line: nothing starts from a file that has one.
//! [`run`] then goes through the steps, those that wait for nobody at the
//! same time, and starts nothing more once one fails. The commands go through `process::run`, as any program
//! VYRON starts: the caller has asked the person before.
//!
//! [`starter`] writes a first file from what the project already does.

mod file;
mod run;
mod start;

pub use file::{Act, Check, FILE, FORMAT, Fault, Step, System, When, Workflow, Wrong, read};
pub use run::{Aside, Found, How, Left, Over, Said, With, run};
pub use start::starter;
