//! The modules of Go a project holds: each `go.mod` says a name, and the
//! package `example.com/shop/cart` is the folder `cart` beside the one that
//! says `example.com/shop`. A project may hold several, in any folder.

use std::path::{Path, PathBuf};

/// A module: its name, and its folder in the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Module {
    name: String,
    folder: PathBuf,
}

/// The modules of the project in `root`, of those of its `files`, relative
/// to it, that are a `go.mod`.
pub(crate) fn modules(root: &Path, files: &[PathBuf]) -> Vec<Module> {
    let manifests = files
        .iter()
        .filter(|f| f.file_name().is_some_and(|name| name == "go.mod"));
    let mut found: Vec<Module> = manifests
        .filter_map(|f| {
            Some(Module {
                name: name(&std::fs::read_to_string(root.join(f)).ok()?)?,
                folder: f.parent().unwrap_or(Path::new("")).to_path_buf(),
            })
        })
        .collect();
    // A module may be inside another: the longest name is the right one.
    found.sort_by_key(|m| std::cmp::Reverse(m.name.len()));
    found
}

/// The name a `go.mod` gives.
fn name(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.split("//").next()?.trim();
        let name = line.strip_prefix("module")?;
        let name = name.strip_prefix([' ', '\t'])?.trim().trim_matches('"');
        (!name.is_empty()).then(|| name.to_owned())
    })
}

/// The folder of a package, from the root of the project; none when it is
/// of no module of the project.
pub(crate) fn folder_of(package: &str, modules: &[Module]) -> Option<PathBuf> {
    modules.iter().find_map(|m| {
        let inside = package.strip_prefix(m.name.as_str())?;
        match inside.strip_prefix('/') {
            Some(inside) => Some(m.folder.join(inside)),
            None => inside.is_empty().then(|| m.folder.clone()),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_is_the_folder_of_the_module_that_names_it() {
        assert_eq!(
            name("// Nora's\nmodule \"example.com/shop\" // the shop\n\ngo 1.27\n").as_deref(),
            Some("example.com/shop")
        );
        assert_eq!(name("modules x\n"), None);
        let module = |name: &str, folder: &str| Module {
            name: name.into(),
            folder: folder.into(),
        };
        let modules = [
            module("example.com/shop/tools", "scripts"),
            module("example.com/shop", "server"),
        ];
        let of = |package| folder_of(package, &modules);
        assert_eq!(of("example.com/shop"), Some("server".into()));
        assert_eq!(of("example.com/shop/cart"), Some("server/cart".into()));
        assert_eq!(of("example.com/shop/tools/a"), Some("scripts/a".into()));
        // Another module whose name starts the same.
        assert_eq!(of("example.com/shopping/cart"), None);
        assert_eq!(of("fmt"), None);
    }
}
