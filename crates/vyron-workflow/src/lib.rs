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
//! The file says when a workflow would start by itself ([`Start`]); it does
//! only once the person [`Agreed`] to it as it is.
//!
//! A step that names its [`Files`] is not done again while they are the same
//! ([`Passed`]); in doubt, it is.
//!
//! What a step says it `keep`s is copied once it passed, in a
//! [`vyron_artifacts::Shelf`]: the next build does not take it away.
//!
//! It says where it comes from: [`again`] makes it from there once more, and
//! shows whether it is the same.
//!
//! A workflow that says its [`Target`] puts the project where others see it:
//! the [`Deliveries`] say what is there, and since when.
//!
//! A step that says where it writes works behind a wall ([`Inside`]): it reads
//! none of the files of the person, and changes nothing else of the project.
//!
//! The runs that were kept teach how long it takes, and what would make it
//! quicker or steadier: [`Learnt`].
//!
//! [`starter`] writes a first file from what the project already does, and
//! [`ready()`] deliveries to the services that many use.

mod again;
mod alone;
mod delivery;
mod edit;
mod file;
mod history;
mod keys;
mod learnt;
mod origin;
mod print;
mod ready;
mod run;
mod start;
mod walled;

pub use again::{Again, Doing, Remade, Unmade, again};
pub use alone::{Agreed, Alone};
pub use delivery::{Deliveries, Delivery, Ended, Open, Source, There};
pub use edit::{
    Change, Changed, Cover, Refused, Sheet, Whole, Work, change, change_whole, cover, sheet,
};
pub use file::{
    Act, Check, FILE, FORMAT, Fault, Inside, Start, Step, System, Target, When, Workflow, Wrong,
    read,
};
pub use history::{Book, Passed, Past, PastStep, Pen, Stands};
pub use keys::Keys;
pub use learnt::{Learnt, Lesson, Now, Usual, What};
pub use print::{Doubt, Files, Print};
pub use ready::{Ready, ready};
pub use run::{
    Answers, Aside, Before, Found, How, Left, Over, Said, Seen, Unable, Unkept, Was, Why, With,
    go_on, run,
};
pub use start::starter;
pub use vyron_sandbox::Lack;
