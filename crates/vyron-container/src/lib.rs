//! The development container of a project: what the project says of it, and
//! the Docker of this computer, that makes it and runs it.
//!
//! The files of the project stay on this computer, seen from the container.
//! Nothing starts from here without a person asking for it: what a
//! description asks of the computer is told by [`Description::asks`], to be
//! shown before.

mod compose;
mod description;
mod engine;
mod rooms;
mod run;
mod tools;

pub use compose::{Compose, Unfit};
pub use description::{
    Ask, Build, Command, Description, Moment, Mount, Source, Variable, Wrong, found, id, read,
};
pub use engine::{Again, Docker, Exec, Fault, Inside, Phase, Seen, Step, There, Together, is_mark};
pub use rooms::Rooms;
pub use run::{Joined, Run};
pub use tools::{Refused, Tools, Wanted};
