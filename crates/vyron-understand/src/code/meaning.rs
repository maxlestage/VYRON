//! Which definition a name means: what the languages say of it, as far as
//! the text tells.

use super::read::{How, Typed, Use, Words};
use super::{Item, Link};
use crate::graph::Graph;
use crate::symbols;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use vyron_filesystem::project::several;

/// With more definitions of the same name, a call says nothing of which.
const DOUBTS: usize = 3;

/// How a language finds a name that nothing stands before.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// In the file, or among what it imports by name.
    File,
    /// In the folder too: a package.
    Folder,
    /// Anywhere that is joined to the file.
    Project,
}

fn scope(path: &str) -> Scope {
    match path.rsplit_once('.').map_or("", |(_, ext)| ext) {
        "go" | "java" | "kt" | "kts" | "scala" => Scope::Folder,
        "rs" | "py" | "pyi" | "ry" | "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts"
        | "cts" => Scope::File,
        _ => Scope::Project,
    }
}

/// Whether a method is called by its name alone in the others of its class.
fn methods_bare(path: &str) -> bool {
    let ext = path.rsplit_once('.').map_or("", |(_, ext)| ext);
    [
        "java", "kt", "kts", "scala", "cs", "swift", "dart", "rb", "cc", "cpp", "cxx", "h", "hpp",
    ]
    .contains(&ext)
}

/// Kinds of definitions that have methods and fields.
const HOLD: [&str; 12] = [
    "class",
    "struct",
    "type",
    "interface",
    "trait",
    "object",
    "enum",
    "record",
    "protocol",
    "extension",
    "module",
    "union",
];

/// The project, to find what a name means in it.
struct Project<'a> {
    files: &'a [PathBuf],
    words: &'a [Words],
    /// What a file is called where it is imported.
    modules: Vec<String>,
    /// All those names.
    known: HashSet<String>,
    /// The type of the fields, by their type and their name, each with the
    /// file that says it.
    fields: HashMap<(&'a str, &'a str), (usize, &'a Typed)>,
    /// The type of the fields of this name, when all have the same.
    alone: HashMap<&'a str, Option<(usize, &'a Typed)>>,
    paths: Vec<String>,
    items: &'a [Item],
    named: HashMap<&'a str, Vec<usize>>,
    /// The same, those of each family of languages apart: a big project has
    /// thousands of definitions of the same name, and asks for them for
    /// each use.
    kin: HashMap<(Option<usize>, &'a str), Vec<usize>>,
    /// The family of each file.
    families: Vec<Option<usize>>,
    /// The files each one imports, and those these import.
    near: Vec<HashSet<usize>>,
    far: Vec<HashSet<usize>>,
    /// The first definition of each file.
    first: Vec<usize>,
}

/// What a name may mean, and whether it can mean nothing else.
type Meant = (Vec<usize>, bool);

/// What a file is called where it is imported.
fn module(path: &str, words: &Words) -> String {
    if !words.package.is_empty() {
        return words.package.clone();
    }
    let path = Path::new(path);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let folder = matches!(stem, "mod" | "lib" | "main" | "__init__" | "index");
    let dir = path.parent().and_then(Path::file_name);
    match dir.and_then(|d| d.to_str()) {
        Some(dir) if folder => dir.to_owned(),
        _ => stem.to_owned(),
    }
}

/// The methods that so many types of the libraries have that their name alone
/// says nothing.
const COMMON: [&str; 60] = [
    "add",
    "all",
    "any",
    "append",
    "as_ref",
    "as_str",
    "clear",
    "clone",
    "close",
    "contains",
    "copy",
    "count",
    "default",
    "entry",
    "extend",
    "filter",
    "find",
    "first",
    "flush",
    "format",
    "get",
    "index",
    "insert",
    "into",
    "is_empty",
    "items",
    "iter",
    "join",
    "keys",
    "last",
    "len",
    "length",
    "lines",
    "map",
    "match",
    "new",
    "next",
    "open",
    "path",
    "pop",
    "push",
    "read",
    "remove",
    "replace",
    "send",
    "set",
    "size",
    "sort",
    "split",
    "start",
    "stop",
    "strip",
    "to_string",
    "trim",
    "unwrap",
    "update",
    "values",
    "wait",
    "write",
    "flat_map",
];

/// Whether a path starts from the crate or the module itself.
fn is_up(name: &str) -> bool {
    matches!(name, "crate" | "self" | "super")
}

/// The names Python can import from the top: the files and the packages that
/// are not in a package themselves.
fn python_roots(paths: &[String]) -> HashSet<&str> {
    let mut roots = HashSet::new();
    let files = || {
        paths
            .iter()
            .filter(|p| p.ends_with(".py") || p.ends_with(".pyi"))
    };
    let packages: HashSet<&str> = files()
        .filter_map(|p| {
            p.rsplit_once('/')
                .filter(|(_, f)| f.starts_with("__init__."))
        })
        .map(|(dir, _)| dir)
        .collect();
    for path in files() {
        let mut one = path
            .rsplit_once('.')
            .map_or(path.as_str(), |(stem, _)| stem);
        loop {
            let (dir, name) = one.rsplit_once('/').unwrap_or(("", one));
            if !packages.contains(dir) {
                roots.insert(name);
            }
            if dir.is_empty() {
                break;
            }
            one = dir;
        }
    }
    roots
}

/// How far the type of a variable is looked for, through what gives it.
const FAR: usize = 4;

impl Project<'_> {
    /// One place at most: sure when there is one, or when the same file has
    /// all of them, written for each system.
    fn only(&self, places: Vec<usize>) -> Meant {
        let of = |i: usize| (self.items[i].file, self.items[i].owner.as_str());
        let sure = places.windows(2).all(|two| of(two[0]) == of(two[1]));
        let sure = sure && !places.is_empty();
        (places, sure)
    }

    fn folder(&self, file: usize) -> Option<&Path> {
        self.files[file].parent()
    }

    /// Those of `places` whose file is one of these.
    fn among(&self, places: &[usize], files: &HashSet<usize>) -> Vec<usize> {
        let within = |i: &&usize| files.contains(&self.items[**i].file);
        places.iter().filter(within).copied().collect()
    }

    /// The nearest of `places` seen from a file: in it, in what it imports,
    /// in what these import, in its folder when that is its package.
    fn nearest(&self, places: &[usize], file: usize) -> Vec<usize> {
        let here: Vec<usize> = self.among(places, &HashSet::from([file]));
        if !here.is_empty() {
            return here;
        }
        let beside = self.beside(places, file);
        if !beside.is_empty() {
            return beside;
        }
        for files in [&self.near[file], &self.far[file]] {
            let found = self.among(places, files);
            if !found.is_empty() {
                return found;
            }
        }
        Vec::new()
    }

    /// Those of the same package, in the languages where it is a folder.
    fn beside(&self, places: &[usize], file: usize) -> Vec<usize> {
        if scope(&self.paths[file]) != Scope::Folder {
            return Vec::new();
        }
        let folder = self.folder(file);
        let package = |f: usize| self.words[f].package.as_str();
        let beside = |i: &usize| {
            let other = self.items[*i].file;
            self.folder(other) == folder && package(other) == package(file)
        };
        places.iter().copied().filter(beside).collect()
    }

    /// The type of a variable, seen from a definition: written in it, or in
    /// one of those around it.
    fn type_of(&self, file: usize, by: usize, name: &str, far: usize) -> Option<&str> {
        let words = &self.words[file];
        let mut at = Some(by);
        while let Some(n) = at {
            if let Some(of) = words.types.get(&(n, name.to_owned())) {
                return self.typed(file, of, far);
            }
            at = words.items[n].within;
        }
        None
    }

    fn typed<'t>(&'t self, file: usize, of: &'t Typed, far: usize) -> Option<&'t str> {
        match of {
            Typed::Named(name, How::Of(from) | How::Field(from)) => {
                // `fs::File`: of a library.
                let words = &self.words[file];
                let from = words.imported.get(from).unwrap_or(from);
                (is_up(from) || self.known.contains(from))
                    .then_some(name.as_str())
                    .or(Some(""))
            }
            // Imported from a library, it has no name.
            Typed::Named(name, _) => {
                let words = &self.words[file];
                Some(words.imported.get(name).unwrap_or(name))
            }
            Typed::By(one) => {
                let far = far.checked_sub(1)?;
                let made = match self.meant(file, one, far) {
                    (places, true) => places.first().copied(),
                    _ => None,
                };
                let gives = made.and_then(|n| {
                    let file = self.items[n].file;
                    let (words, first) = (&self.words[file], self.first[file]);
                    // A type called is what makes one.
                    let is_type = HOLD.contains(&self.items[n].kind.as_str());
                    match is_type {
                        true => Some(&self.items[n].name),
                        false => words.gives.get(&(n - first)),
                    }
                });
                match (gives, &one.how) {
                    (Some(gives), _) => Some(gives),
                    // `Cart::new()`, whatever makes it.
                    (None, How::Of(of)) if of.starts_with(char::is_uppercase) => {
                        (made.is_none() || one.name == "new").then_some(of)
                    }
                    _ => None,
                }
            }
        }
    }

    /// The type of a field: of this type, or of the only ones of that name.
    fn field(&self, owner: &str, name: &str, far: usize) -> Option<&str> {
        let (file, of) = match self.fields.get(&(owner, name)) {
            Some(of) => *of,
            None => (*self.alone.get(name)?)?,
        };
        self.typed(file, of, far)
    }

    /// The type whose method a definition is, or is written in.
    fn owner(&self, file: usize, by: usize) -> &str {
        let items = &self.words[file].items;
        let mut at = Some(by);
        while let Some(n) = at {
            if !items[n].owner.is_empty() {
                return &items[n].owner;
            }
            at = items[n].within;
        }
        ""
    }

    /// The methods of a type; none when several types have this name and
    /// nothing tells which.
    fn of_type(&self, places: &[usize], of: &str, file: usize) -> Vec<usize> {
        let owned = |i: &&usize| self.items[**i].owner == of;
        let methods: Vec<usize> = places.iter().filter(owned).copied().collect();
        match self.nearest(&methods, file) {
            near if near.is_empty() && self.same_file(self.named.get(of)) => methods,
            near => near,
        }
    }

    /// Whether these are all of one file, or none is of the project.
    fn same_file(&self, places: Option<&Vec<usize>>) -> bool {
        let files = places.into_iter().flatten().map(|i| self.items[*i].file);
        files.collect::<HashSet<_>>().len() <= 1
    }

    fn meant(&self, file: usize, one: &Use, far: usize) -> Meant {
        let words = &self.words[file];
        let nothing = (Vec::new(), false);
        let name = |n: &str| words.imported.get(n).map_or(n.to_owned(), String::clone);
        let real = match one.how {
            How::Bare => name(&one.name),
            _ => one.name.clone(),
        };
        let path = &self.paths[file];
        let Some(places) = self.kin.get(&(self.families[file], real.as_str())) else {
            return nothing;
        };
        let mut places = places.clone();
        let method = |i: &usize| !self.items[*i].owner.is_empty();
        match &one.how {
            How::Key => {
                let value = |i: &usize| matches!(self.items[*i].kind.as_str(), "const" | "var");
                places.retain(value);
                self.bare(file, one, places)
            }
            How::Bare => self.bare(file, one, places),
            How::Own => {
                let own = self.of_type(&places, self.owner(file, one.by), file);
                if !own.is_empty() {
                    return self.only(own);
                }
                // Of the class it comes from, or of a trait.
                places.retain(|i| method(i) && one.called);
                (self.nearest(&places, file), false)
            }
            How::Field(what) => {
                let owner = self.owner(file, one.by);
                let of = self.field(owner, what, far);
                if what.starts_with(char::is_uppercase) {
                    // `shop.Cart.empty()`.
                    return self.only(self.of_type(&places, what, file));
                }
                let own = self.fields.contains_key(&(owner, what.as_str()));
                if !own && self.known.contains(what) {
                    // `shop.cart.total()`: of the file `cart`.
                    let module =
                        |i: &&usize| !method(i) && self.modules[self.items[**i].file] == *what;
                    let of_module: Vec<usize> = places.iter().filter(module).copied().collect();
                    if !of_module.is_empty() {
                        return self.only(of_module);
                    }
                }
                self.of_known(&places, of, file, one)
            }
            How::Of(what) => {
                let of = name(what);
                if of.is_empty() {
                    return nothing;
                }
                if let Some(of) = self.type_of(file, one.by, what, far) {
                    return self.of_known(&places, Some(of), file, one);
                }
                let mut at = Some(one.by);
                while let Some(n) = at {
                    if words.bound.contains(&(n, what.clone())) {
                        return self.unknown(&places, file, one);
                    }
                    at = words.items[n].within;
                }
                let of_type = self.of_type(&places, &of, file);
                if !of_type.is_empty() {
                    return self.only(of_type);
                }
                // `shop::total`: of the file, or of the crate, `shop`.
                places.retain(|i| !method(i));
                if is_up(&of) {
                    return self.only(self.nearest(&places, file));
                }
                if !one.called && self.known.contains(&one.name) {
                    // `shop.cart.total`: `cart` is a file.
                    return nothing;
                }
                let module = |i: &&usize| self.modules[self.items[**i].file] == of;
                let of_module: Vec<usize> = places.iter().filter(module).copied().collect();
                if !of_module.is_empty() {
                    return match self.nearest(&of_module, file) {
                        near if near.is_empty() => {
                            let of = self.modules.iter().filter(|m| **m == of).count();
                            let sure = of == 1 || scope(path) != Scope::File;
                            let (places, one) = self.only(of_module);
                            (places, one && sure)
                        }
                        near => self.only(near),
                    };
                }
                if words.imported.contains_key(what) || self.known.contains(&of) {
                    // Of a library, unless a file of that name gives it.
                    let gives = self.known.contains(&of) && scope(path) == Scope::File;
                    let elsewhere = |i: &usize| self.items[*i].file != file;
                    places.retain(elsewhere);
                    return match gives {
                        true => self.only(self.nearest(&places, file)),
                        false => nothing,
                    };
                }
                if what.starts_with(char::is_uppercase) {
                    return nothing;
                }
                let kin = self.kin.get(&(self.families[file], real.as_str()));
                self.unknown(kin.map_or(&[], Vec::as_slice), file, one)
            }
            How::Unnamed => self.unknown(&places, file, one),
        }
    }

    /// The method of something whose type is `of`, when it is known.
    fn of_known(&self, places: &[usize], of: Option<&str>, file: usize, one: &Use) -> Meant {
        let Some(of) = of else {
            return self.unknown(places, file, one);
        };
        if of.is_empty() {
            return (Vec::new(), false);
        }
        let found = self.of_type(places, of, file);
        if !found.is_empty() {
            return self.only(found);
        }
        // Of a library, unless the type is of the project: then of what it
        // is made from.
        match self.named.contains_key(of) {
            true => self.unknown(places, file, one),
            false => (Vec::new(), false),
        }
    }

    /// The method of something whose type is not written.
    fn unknown(&self, places: &[usize], file: usize, one: &Use) -> Meant {
        let method = |i: &&usize| !self.items[**i].owner.is_empty();
        let methods: Vec<usize> = places.iter().filter(method).copied().collect();
        let common = COMMON.contains(&one.name.as_str());
        if !one.called || common || methods.len() > DOUBTS {
            return (Vec::new(), false);
        }
        match self.nearest(&methods, file) {
            near if near.is_empty() && methods.len() == 1 => (methods, false),
            near => (near, false),
        }
    }

    fn bare(&self, file: usize, one: &Use, mut places: Vec<usize>) -> Meant {
        let words = &self.words[file];
        let path = &self.paths[file];
        // A plain word is a variable when it is one there, and most often
        // when it is not called.
        let mut at = Some(one.by);
        let mut bound = false;
        while let Some(n) = at {
            bound |= words.bound.contains(&(n, one.name.clone()));
            at = words.items[n].within;
        }
        if bound && !one.called {
            return (Vec::new(), false);
        }
        if bound {
            // `let (total, rest) = total(…)`, or a variable that is called.
            let free = |i: &usize| self.items[*i].owner.is_empty();
            places.retain(free);
            return (self.nearest(&places, file), false);
        }
        if !methods_bare(path) {
            // In the class itself, outside of its methods, a method is one of
            // its names.
            let by = &words.items[one.by];
            let own = |i: &Item| i.file == file && i.owner == by.name && by.kind == "class";
            places.retain(|i| self.items[*i].owner.is_empty() || own(&self.items[*i]));
        }
        // One written in a function is seen from it alone.
        places.retain(|i| {
            let mut out = self.items[*i].within;
            while let Some(n) = out {
                let holder = &self.items[n];
                if matches!(
                    holder.kind.as_str(),
                    "fn" | "def" | "function" | "method" | "test"
                ) {
                    let by = self.first[file] + one.by;
                    return holder.file == file && (n == by || self.is_within(by, n));
                }
                out = holder.within;
            }
            true
        });
        let here = self.among(&places, &HashSet::from([file]));
        if !here.is_empty() {
            return self.only(here);
        }
        let brought = words.imported.contains_key(&one.name) || words.all;
        let is_macro = |i: &usize| self.items[*i].kind == "macro";
        match scope(path) {
            Scope::File if places.iter().all(is_macro) => self.only(places),
            Scope::File if brought => self.only(self.nearest(&places, file)),
            Scope::File => (Vec::new(), false),
            // In Go, what is of another package has its name before it.
            Scope::Folder if path.ends_with(".go") => self.only(self.beside(&places, file)),
            Scope::Folder => self.only(self.nearest(&places, file)),
            Scope::Project => match self.nearest(&places, file) {
                near if !near.is_empty() => self.only(near),
                _ => (places, false),
            },
        }
    }

    /// What the definitions of a file use, in their order.
    fn links_of(&self, file: usize) -> Vec<Link> {
        let mut links: BTreeMap<(usize, usize), (usize, bool)> = BTreeMap::new();
        for one in &self.words[file].uses {
            let from = self.first[file] + one.by;
            let (places, sure) = self.meant(file, one, FAR);
            if places.len() > DOUBTS {
                continue;
            }
            for to in places.into_iter().filter(|to| *to != from) {
                let link = links.entry((from, to)).or_insert((one.line + 1, sure));
                if sure && !link.1 {
                    *link = (one.line + 1, true);
                }
            }
        }
        let links = links.into_iter();
        links
            .map(|((from, to), (line, sure))| Link {
                from,
                to,
                line,
                sure,
            })
            .collect()
    }

    fn is_within(&self, item: usize, outer: usize) -> bool {
        let mut at = self.items[item].within;
        while let Some(n) = at {
            if n == outer {
                return true;
            }
            at = self.items[n].within;
        }
        false
    }
}

/// What is known of the definitions once joined.
pub struct Joined {
    pub items: Vec<Item>,
    /// Which uses which, in the order of those that use.
    pub links: Vec<Link>,
    /// The functions that give each type.
    pub givers: HashMap<usize, Vec<usize>>,
}

/// All the definitions, and the links between them.
pub fn join(
    files: &[PathBuf],
    mut all: Vec<Words>,
    graph: &Graph,
    roots: Vec<(PathBuf, String)>,
    cancel: &AtomicBool,
) -> Joined {
    let mut items: Vec<Item> = Vec::new();
    let mut first = Vec::new();
    for (file, words) in all.iter_mut().enumerate() {
        let start = items.len();
        first.push(start);
        items.extend(words.items.iter().map(|i| Item {
            file,
            within: i.within.map(|n| start + n),
            ..i.clone()
        }));
    }
    let place: HashMap<&Path, usize> = files
        .iter()
        .enumerate()
        .map(|(n, f)| (f.as_path(), n))
        .collect();
    let of = |n: usize| place.get(graph.nodes[n].file.as_path()).copied();
    let mut near: Vec<HashSet<usize>> = vec![HashSet::new(); files.len()];
    for (a, b) in &graph.edges {
        if let (Some(a), Some(b)) = (of(*a), of(*b)) {
            near[a].insert(b);
        }
    }
    let far = near
        .iter()
        .map(|n| n.iter().flat_map(|f| &near[*f]).copied().collect())
        .collect();
    let paths: Vec<String> = files
        .iter()
        .map(|f| f.to_string_lossy().replace('\\', "/"))
        .collect();
    let families: Vec<Option<usize>> = paths.iter().map(|p| symbols::family(p)).collect();
    let mut named: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut kin: HashMap<(Option<usize>, &str), Vec<usize>> = HashMap::new();
    for (n, item) in items.iter().enumerate() {
        if !item.test && !matches!(item.kind.as_str(), "file" | "mod" | "namespace" | "module") {
            named.entry(&item.name).or_default().push(n);
            let family = families[item.file];
            kin.entry((family, &item.name)).or_default().push(n);
        }
    }
    let names = paths.iter().zip(&all).map(|(p, w)| module(p, w));
    let mut modules: Vec<String> = names.collect();
    for (root, name) in roots {
        if let Some(n) = place.get(root.as_path()) {
            modules[*n] = name;
        }
    }
    let known: HashSet<String> = modules.iter().cloned().collect();
    let python = python_roots(&paths);
    for (path, words) in paths.iter().zip(&mut all) {
        for (name, origin) in std::mem::take(&mut words.origins) {
            let ours = match path.ends_with(".rs") {
                true => is_up(&origin) || known.contains(&origin),
                false => python.contains(origin.as_str()),
            };
            if !ours {
                words.imported.insert(name, String::new());
            }
        }
    }
    let mut fields = HashMap::new();
    let mut alone: HashMap<&str, Option<(usize, &Typed)>> = HashMap::new();
    for (file, words) in all.iter().enumerate() {
        for ((by, name), of) in &words.types {
            let holder = &words.items[*by];
            if !HOLD.contains(&holder.kind.as_str()) {
                continue;
            }
            fields.insert((holder.name.as_str(), name.as_str()), (file, of));
            let one = alone.entry(name).or_insert(Some((file, of)));
            one.take_if(|(_, one)| *one != of);
        }
    }
    let project = Project {
        files,
        words: &all,
        known,
        modules,
        fields,
        alone,
        paths,
        items: &items,
        named,
        kin,
        families,
        near,
        far,
        first: first.clone(),
    };
    // Each file apart, several at once: what a file uses starts in it, so
    // their links one after another are already in order.
    let numbers: Vec<usize> = (0..files.len()).collect();
    let links = several(&numbers, cancel, |file| Some(project.links_of(*file)));
    let links: Vec<Link> = links.into_iter().flatten().collect();
    // Where the type a function gives is another of the same name, the link
    // that was understood says which.
    let mut givers: HashMap<usize, Vec<usize>> = HashMap::new();
    for (file, words) in all.iter().enumerate() {
        for (by, name) in &words.gives {
            let from = first[file] + by;
            let own = |to: &usize| items[*to].file == file && items[*to].name == *name;
            let is = |link: &&Link| link.sure && items[link.to].name == *name;
            let linked = links[links.partition_point(|l| l.from < from)..]
                .iter()
                .take_while(|link| link.from == from)
                .find(is)
                .map(|link| link.to);
            // `Self` names no type.
            let count = words.items.len();
            let own = || (first[file]..first[file] + count).find(own);
            let owned = items[from].owner == *name;
            if let Some(to) = linked.or_else(|| owned.then(own).flatten()) {
                givers.entry(to).or_default().push(from);
            }
        }
    }
    givers.values_mut().for_each(|all| all.sort_unstable());
    Joined {
        items,
        links,
        givers,
    }
}
