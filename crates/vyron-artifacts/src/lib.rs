//! What the workflows of a project make, kept on this computer.
//!
//! A build leaves its files where the next one writes: the installer of
//! yesterday is gone. A [`Shelf`] keeps a copy of those a step names, once it
//! passed. Each group of files is a [`Version`], named after what it holds
//! ([`ArtifactId`]): made again the same, it is the same version; one byte
//! that changes makes another. A content that several versions share is there
//! once.
//!
//! Nothing comes out unchecked: [`Shelf::give`] and [`Shelf::check`] look at
//! the content again, and one that changed is refused.
//!
//! Each time it was made says where it comes from: its commit, its commands,
//! its tools ([`Origin`]).
//!
//! The oldest are cleaned, never one the person keeps ([`Shelf::hold`]), nor
//! the last one of a step.

mod compare;
mod origin;
mod provenance;
mod shelf;
mod version;

pub use compare::{Difference, What, compare};
pub use origin::{MOST_NAMED, Origin, Other, Ran, Tool, differs};
pub use provenance::{PROVENANCE, Release, Told, provenance, told};
pub use shelf::{Cleaned, Kept, MOST, MOST_FILES, MOST_ONE, Making, Shelf, Stands, Trouble};
pub use version::{Made, Piece, Version};
pub use vyron_platform_core::ArtifactId;
