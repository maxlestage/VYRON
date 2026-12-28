//! The commands of a mission in a copy, behind the wall of the system where
//! there is one: see [`vyron_sandbox`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vyron_core::process::{self, Room};
use vyron_sandbox::{Network, Person, Wall};

/// How a command starts: as it is, by default.
#[derive(Default)]
pub(crate) struct Start {
    /// What starts it, before the shell: see [`process::Order::through`].
    pub(crate) through: Vec<OsString>,
    /// The variables that change for it.
    pub(crate) env: Vec<(OsString, Option<OsString>)>,
    /// Its own temporary folder, when that of VYRON is out of its reach.
    pub(crate) temp: Option<PathBuf>,
    /// Another place than this computer to run it in.
    pub(crate) room: Option<Arc<dyn Room>>,
}

/// What puts up the wall around the commands of a mission.
#[derive(Debug, Clone)]
pub(crate) struct Behind {
    /// The program of VYRON, that puts it up.
    pub(crate) vyron: PathBuf,
    /// The folder of what they keep aside: it goes away with the copy.
    pub(crate) own: PathBuf,
}

impl Behind {
    /// How a command starts in `copy`, with the network of the computer when
    /// it is `online`.
    pub(crate) fn start(&self, copy: &Path, online: bool) -> Result<Start, String> {
        let failed = |why: String| format!("The wall could not be put up: {why}. Nothing was run.");
        let home = std::env::home_dir().filter(|home| home.is_absolute());
        let home = home.ok_or_else(|| failed("the folder of the person is not known".into()))?;
        // The same folders of programs as the command will have.
        let var = |name: &str| match name {
            "PATH" => process::wide_path().or_else(|| std::env::var_os("PATH")),
            name => std::env::var_os(name),
        };
        let person = Person {
            home: &home,
            var: &var,
        };
        let network = match online {
            true => Network::Computer,
            false => Network::Own,
        };
        let wall = Wall::around(copy, &self.own, &person, network);
        let wall = wall.map_err(|e| failed(e.to_string()))?;
        Ok(Start {
            through: wall.before(&self.vyron),
            env: wall.env().to_vec(),
            temp: Some(wall.temp().to_path_buf()),
            room: None,
        })
    }
}
