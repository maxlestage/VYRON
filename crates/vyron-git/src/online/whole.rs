//! A project cloned: an ordinary folder of the person, where they want it,
//! with all the history and all the branches. Git does it as in a terminal;
//! only the sign-in is that of the window, and it is written nowhere.

use super::access::{armed, branches, clean, fault, long, ready, top};
use super::copy::{delete_folder, folder_name, next, rename};
use super::{Access, Address, Fault, OnProgress, Step};
use std::path::{Path, PathBuf};

/// Where a project cloned in `parent` goes: a folder of its name.
pub fn place(parent: &Path, address: &Address) -> PathBuf {
    parent.join(folder_name(address.name()))
}

/// Takes away what was begun, unless it is whole.
struct Begun(Option<PathBuf>);

impl Drop for Begun {
    fn drop(&mut self) {
        if let Some(dir) = &self.0 {
            let _ = delete_folder(dir);
        }
    }
}

/// Clones a project in a new folder of `parent`, on this branch, and gives
/// that folder. Nothing that is there is replaced; stopped or failed, it
/// leaves nothing.
///
/// The caller opens it as any folder, one not trusted yet.
pub fn clone_in(
    parent: &Path,
    address: &Address,
    branch: &str,
    access: &Access,
    on: OnProgress,
) -> Result<PathBuf, Fault> {
    ready()?;
    if !crate::valid_branch_name(branch) {
        return Err(Fault::BadBranch(branch.to_owned()));
    }
    let parent = std::path::absolute(parent)?;
    let free = |place: PathBuf| match std::fs::symlink_metadata(&place) {
        Ok(_) => Err(Fault::InTheWay(place)),
        Err(_) => Ok(place),
    };
    free(place(&parent, address))?;
    // The host first: with no answer, nothing is written.
    let remote = branches(address, access, on)?;
    if remote.commit(branch).is_none() {
        return Err(Fault::NoBranch(branch.to_owned()));
    }
    // The project may have another name now.
    let address = &remote.address;
    let place = free(place(&parent, address))?;
    // Under another name until it is whole.
    let making = parent.join(format!(".vyron-clone-{}-{}", std::process::id(), next()));
    let mut begun = Begun(Some(free(making.clone())?));
    // From no project: the settings of one around would be read.
    let mut c = crate::git(&top());
    clean(&mut c);
    let mut c = armed(c, address, access)?;
    c.args(["clone", "--progress", "--no-recurse-submodules"])
        .args(["--branch", branch, "--", address.url()])
        .arg(&making);
    let said = long(c, access, Step::Asking, on)?;
    if !said.ok {
        return Err(fault(&said.err, address));
    }
    let place = free(place)?;
    rename(&making, &place)?;
    begun.0 = None;
    Ok(place)
}
