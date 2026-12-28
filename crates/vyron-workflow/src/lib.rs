//! The workflows of a project: format, analysis, search of secrets, tests,
//! build, in one gesture.
//!
//! The project writes them in [`FILE`]. [`read`] checks the file whole and
//! tells every fault with its line: nothing starts from a file that has one.
//! [`run`] then goes through the steps, those that wait for nobody at the
//! same time, and starts nothing more once one fails. The commands go through
//! `process::run`, as any program VYRON starts: the caller has asked the
//! person before.
//!
//! A [`Book`] keeps the runs of a project. One that was cut goes on from
//! where it was, with [`go_on`].
//!
//! A step can wait for the person to agree ([`Answers`]), and be given
//! [`Keys`], that are hidden in all it says.
//!
//! [`starter`] writes a first file from what the project already does.

mod file;
mod history;
mod keys;
mod run;
mod start;

pub use file::{Act, Check, FILE, FORMAT, Fault, Step, System, When, Workflow, Wrong, read};
pub use history::{Book, Past, PastStep, Pen, Stands};
pub use keys::Keys;
pub use run::{Answers, Aside, Before, Found, How, Left, Over, Said, Was, With, go_on, run};
pub use start::starter;
