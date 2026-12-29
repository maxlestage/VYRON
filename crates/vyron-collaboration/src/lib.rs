//! Working together through a server of one's own.
//!
//! - [`wire`]: what VYRON and the server say to each other, word for word. The
//!   server and the window share these types: neither can say something the
//!   other does not know.
//! - [`proof`]: who is who. A person has a key on each of their computers, that
//!   never leaves it; the server knows the other half.
//!
//! - [`client`]: asking the server of one's team, in the name of the person.
//! - [`live`]: hearing what happens as it does, and saying who is there.
//!
//! The server itself is another program, `vyron-server`, that the window never
//! holds. Nothing here is needed to work alone, and nothing here asks a server
//! the person did not join.

pub mod client;
pub mod live;
pub mod proof;
pub mod remote;
pub mod wire;
