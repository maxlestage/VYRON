//! The files of an online project that are not on this computer.
//!
//! They are in the project and somebody can download them. The disk knows
//! nothing of them: without this list, the explorer would be silent, a file
//! would look new, and one could be made at the place of another.

use crate::exclude::Exclude;
use crate::tree::Entry;
use std::borrow::Cow;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

/// One file: how its place is compared, and how it is written when that is
/// not the same.
#[derive(Clone, PartialEq, Eq)]
struct Name {
    key: Box<[u8]>,
    written: Option<Box<Path>>,
}

/// The files of a project that are only online, sorted. Asking about one path
/// costs a few comparisons, even among hundreds of thousands.
#[derive(Clone)]
pub struct Away {
    root: PathBuf,
    /// The folder, as the names are compared, and its last separator.
    head: Vec<u8>,
    /// Whether this disk takes `A.md` and `a.md` for one file.
    one_case: bool,
    /// How Git writes a name: some disks give it back in another way.
    git: fn(&str) -> Cow<'_, str>,
    names: Vec<Name>,
}

impl PartialEq for Away {
    /// Whether both say the same of every path.
    fn eq(&self, other: &Away) -> bool {
        (self.root == other.root)
            && (self.one_case == other.one_case)
            && (self.names == other.names)
    }
}

impl Eq for Away {}

impl std::fmt::Debug for Away {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Away")
            .field("root", &self.root)
            .field("files", &self.names.len())
            .finish_non_exhaustive()
    }
}

impl Away {
    /// The list for the folder `root`, as the system names it. `files` are
    /// their paths in that folder. `one_case` says that the disk does not tell
    /// capitals apart, and `git` writes a name as Git does.
    pub fn new(
        root: &Path,
        files: &[PathBuf],
        one_case: bool,
        git: fn(&str) -> Cow<'_, str>,
    ) -> Away {
        let mut away = Away {
            root: root.to_path_buf(),
            head: Vec::new(),
            one_case,
            git,
            names: Vec::with_capacity(files.len()),
        };
        let mut head = away.key(root);
        head.push(b'/');
        away.head = head;
        for file in files {
            let key = away.key(file).into_boxed_slice();
            // Most names are written as they are compared: once is enough.
            let written = (spelt(&key) != Some(file)).then(|| file.clone().into_boxed_path());
            away.names.push(Name { key, written });
        }
        away.names.sort_unstable_by(|a, b| a.key.cmp(&b.key));
        away.names.dedup_by(|a, b| a.key == b.key);
        away
    }

    /// The folder of the project.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// How many files are only online.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Whether every file is on this computer.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Whether this path is that of a file that is only online.
    pub fn contains(&self, path: &Path) -> bool {
        self.place(path).is_some_and(|key| self.holds(&key))
    }

    /// The path of a file that is only online, as the project writes it: a link
    /// can have other capitals.
    pub fn named(&self, path: &Path) -> Option<PathBuf> {
        let key = self.place(path)?;
        let at = (self.names.binary_search_by(|n| (*n.key).cmp(&key))).ok()?;
        let one = &self.names[at];
        let written = one.written.as_deref().or_else(|| spelt(&one.key))?;
        Some(
            written
                .components()
                .fold(self.root.clone(), |p, c| p.join(c)),
        )
    }

    /// Whether this path is in the project, or its folder. One with `..` is
    /// not followed: where it leads is on the disk.
    pub fn covers(&self, path: &Path) -> bool {
        let climbs = path.components().any(|c| c == Component::ParentDir);
        !climbs && self.place(path).is_some()
    }

    /// The files under a folder, as the project writes them, from that folder.
    pub fn files_under(&self, dir: &Path) -> impl Iterator<Item = PathBuf> + '_ {
        let depth = self.place(dir).unwrap_or_default();
        let depth = depth.split(|b| *b == b'/').filter(|p| !p.is_empty());
        let depth = depth.count();
        self.names[self.under(dir)].iter().filter_map(move |one| {
            let path = one.written.as_deref().or_else(|| spelt(&one.key))?;
            Some(path.components().skip(depth).collect())
        })
    }

    /// The files a reading of this folder would have had besides those that
    /// are `here`: named like them, without what the settings hide. It reads
    /// the disk.
    pub fn left_out(&self, dir: &Path, exclude: &Exclude, here: &[PathBuf]) -> Vec<PathBuf> {
        let dir = self.folder(dir);
        let here: HashSet<&Path> = here.iter().map(PathBuf::as_path).collect();
        // The files of a folder follow each other: it is looked at once.
        let mut last: Option<(PathBuf, bool)> = None;
        let hides = |name: &OsStr| {
            let name = name.to_string_lossy();
            exclude.matches(&name) || crate::copies::is_folder(&name)
        };
        let mut shown = |file: &Path| {
            let parent = file.parent().unwrap_or(Path::new(""));
            if last.as_ref().is_none_or(|(known, _)| known != parent) {
                last = Some((parent.to_path_buf(), !parent.iter().any(hides)));
            }
            last.as_ref().is_some_and(|(_, shown)| *shown) && !file.file_name().is_some_and(hides)
        };
        let files = dir.iter().flat_map(|dir| self.files_under(dir));
        files
            .filter(|f| shown(f) && !here.contains(f.as_path()))
            .collect()
    }

    /// How this list writes a folder that is on the disk, whatever leads to
    /// it: a link, or a short name of Windows. None out of the project. It
    /// reads the disk.
    pub fn folder(&self, dir: &Path) -> Option<PathBuf> {
        if self.covers(dir) {
            return Some(dir.to_path_buf());
        }
        let real = dir.canonicalize().ok()?;
        if self.covers(&real) {
            return Some(real);
        }
        let root = self.root.canonicalize().ok()?;
        let inside = real.strip_prefix(root).ok()?;
        Some(
            inside
                .iter()
                .fold(self.root.clone(), |p, name| p.join(name)),
        )
    }

    /// How many files a reading of this folder leaves out, whatever leads to
    /// it: all of them, when the list cannot place it. It reads the disk.
    pub fn missing_from(&self, dir: &Path) -> usize {
        self.folder(dir)
            .map_or(self.len(), |d| self.count_under(&d))
    }

    /// How many files under a folder are only online.
    pub fn count_under(&self, dir: &Path) -> usize {
        self.under(dir).len()
    }

    /// Whether nothing whole can be done with this path, renamed, moved or
    /// deleted: it is only online, or some of what it holds is.
    pub fn is_part_of(&self, path: &Path) -> bool {
        self.contains(path) || self.count_under(path) > 0
    }

    /// Whether something made at this path would take the place of files that
    /// are only online: the file itself, one that is above it, or those of a
    /// folder of this name.
    pub fn in_the_way(&self, path: &Path) -> bool {
        self.is_no_folder(path) || self.count_under(path) > 0
    }

    /// Whether this path cannot be a folder: it is a file that is only online,
    /// or it is under one.
    pub fn is_no_folder(&self, path: &Path) -> bool {
        let Some(key) = self.place(path) else {
            return false;
        };
        let mut above = (key.iter().enumerate()).filter(|(_, byte)| **byte == b'/');
        self.holds(&key) || above.any(|(end, _)| self.holds(&key[..end]))
    }

    /// What a folder holds that is only online: files, and folders with such
    /// files. In no order.
    pub fn children(&self, dir: &Path) -> Vec<Entry> {
        let Some(key) = self.place(dir) else {
            return Vec::new();
        };
        let start = if key.is_empty() { 0 } else { key.len() + 1 };
        let depth = key.split(|b| *b == b'/').filter(|p| !p.is_empty()).count();
        let within = self.range(&key);
        let mut at = within.start;
        let mut found = Vec::new();
        while at < within.end {
            let one = &self.names[at];
            let rest = one.key.get(start..).unwrap_or_default();
            let end = rest.iter().position(|b| *b == b'/');
            // All that is in this folder is passed at once.
            at = match end {
                Some(end) => self.range(&one.key[..start + end]).end,
                None => at + 1,
            };
            let Some(name) = one.part(depth) else {
                continue;
            };
            found.push(Entry {
                path: dir.join(&name),
                name: name.to_string_lossy().into_owned(),
                is_dir: end.is_some(),
                away: true,
                children: Vec::new(),
            });
        }
        found
    }

    /// A name as this disk compares those of one folder.
    pub(crate) fn name_key(&self, name: &OsStr) -> Vec<u8> {
        self.compared(name.as_encoded_bytes().to_vec())
    }

    /// The names under a folder.
    fn under(&self, dir: &Path) -> Range<usize> {
        self.place(dir).map_or(0..0, |key| self.range(&key))
    }

    /// The names that begin with a folder: they follow each other.
    fn range(&self, dir: &[u8]) -> Range<usize> {
        if dir.is_empty() {
            return 0..self.names.len();
        }
        let first = [dir, b"/"].concat();
        // The sign that comes just after `/`.
        let last = [dir, b"0"].concat();
        let start = self.names.partition_point(|n| *n.key < *first);
        let end = self.names.partition_point(|n| *n.key < *last);
        start..end
    }

    fn holds(&self, key: &[u8]) -> bool {
        (self.names.binary_search_by(|n| (*n.key).cmp(key))).is_ok()
    }

    /// A path of the computer as the names of the list are compared; none
    /// outside the project. Empty for its folder.
    fn place(&self, path: &Path) -> Option<Vec<u8>> {
        let key = self.key(path);
        if let Some(rest) = key.strip_prefix(&*self.head) {
            return Some(rest.to_vec());
        }
        // The folder itself has no separator after it.
        (key == self.head[..self.head.len() - 1]).then(Vec::new)
    }

    fn key(&self, path: &Path) -> Vec<u8> {
        let mut key = Vec::new();
        for part in path.components().filter(|c| *c != Component::CurDir) {
            if !key.is_empty() {
                key.push(b'/');
            }
            key.extend_from_slice(part.as_os_str().as_encoded_bytes());
        }
        self.compared(key)
    }

    /// Bytes as they are compared. What is not text stays as it is.
    fn compared(&self, key: Vec<u8>) -> Vec<u8> {
        if key.is_ascii() && !self.one_case {
            return key;
        }
        let Ok(text) = std::str::from_utf8(&key) else {
            return key;
        };
        let text = (self.git)(text);
        if self.one_case {
            return text.to_lowercase().into_bytes();
        }
        match text {
            Cow::Owned(text) => text.into_bytes(),
            Cow::Borrowed(_) => key,
        }
    }
}

impl Name {
    /// Its folder or its own name, `depth` folders down.
    fn part(&self, depth: usize) -> Option<OsString> {
        let path = self.written.as_deref().or_else(|| spelt(&self.key))?;
        let part = path.components().nth(depth)?;
        Some(part.as_os_str().to_os_string())
    }
}

/// A key as a path, when it is text.
fn spelt(key: &[u8]) -> Option<&Path> {
    std::str::from_utf8(key).ok().map(Path::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn away(files: &[&str], one_case: bool) -> Away {
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        Away::new(&root(), &files, one_case, |s| Cow::Borrowed(s))
    }

    fn root() -> PathBuf {
        std::env::temp_dir().join("shop")
    }

    fn at(path: &str) -> PathBuf {
        path.split('/').fold(root(), |p, part| p.join(part))
    }

    fn names(away: &Away, dir: &Path) -> Vec<(String, bool)> {
        let children = away.children(dir);
        assert!(children.iter().all(|e| e.away));
        assert!(children.iter().all(|e| e.path == dir.join(&e.name)));
        children.into_iter().map(|e| (e.name, e.is_dir)).collect()
    }

    #[test]
    fn a_path_is_found_and_so_is_what_a_folder_holds() {
        let list = away(
            &["docs/a.md", "docs/sub/b.md", "docs-old/c.md", "docs.md"],
            false,
        );
        assert_eq!(list.len(), 4);
        assert!(!list.is_empty());
        assert!(list.contains(&at("docs/a.md")));
        assert!(list.contains(&at("docs/./a.md")));
        for other in ["docs", "docs/a", "docs/A.md", "a.md"] {
            assert!(!list.contains(&at(other)), "{other}");
        }
        // Neither out of the project nor in a folder that begins like it.
        let beside = root().with_file_name("shop2").join("docs").join("a.md");
        assert!(!list.contains(&beside) && !list.in_the_way(&beside));
        assert!(!list.contains(Path::new("docs/a.md")));
        assert_eq!(list.count_under(&at("docs")), 2);
        assert_eq!(list.count_under(&root()), 4);
        assert_eq!(list.count_under(&at("doc")), 0);
        let file = |name: &str| (name.to_owned(), false);
        let folder = |name: &str| (name.to_owned(), true);
        let here = [folder("docs-old"), file("docs.md"), folder("docs")];
        assert_eq!(names(&list, &root()), here);
        assert_eq!(names(&list, &at("docs")), [file("a.md"), folder("sub")]);
        assert_eq!(names(&list, &at("docs/sub")), [file("b.md")]);
        assert!(names(&list, &at("src")).is_empty());
    }

    #[test]
    fn the_files_of_a_folder_are_named_from_it() {
        let list = away(&["docs/a.md", "docs/Sub/b.md", "z.md"], true);
        let under = |dir: &Path| list.files_under(dir).collect::<Vec<_>>();
        let sub = PathBuf::from("Sub").join("b.md");
        assert_eq!(under(&at("docs")), [PathBuf::from("a.md"), sub]);
        assert_eq!(under(&root()).len(), 3);
        assert!(under(&at("src")).is_empty());
        assert!(list.covers(&root()) && list.covers(&at("src/new.rs")));
        assert!(!list.covers(&root().with_file_name("shop2")));
        assert!(!list.covers(&at("docs/../../shop2")));
    }

    #[test]
    fn what_a_reading_left_out_is_what_it_would_have_shown() {
        let names = ["docs/a.md", "docs/b.log", "target/x/c.md", "src/d.rs"];
        let list = away(&names, false);
        let exclude = Exclude::new(&["target", "*.log"]);
        // One that came since the list was made is here.
        let here = [PathBuf::from("src").join("d.rs")];
        let left = list.left_out(&root(), &exclude, &here);
        assert_eq!(left, [PathBuf::from("docs").join("a.md")]);
        let left = list.left_out(&at("docs"), &Exclude::default(), &[]);
        assert_eq!(left, ["a.md", "b.log"].map(PathBuf::from));
    }

    #[test]
    fn a_folder_is_known_whatever_leads_to_it() {
        let dir = std::env::temp_dir().join(format!("vyron-away-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("shop/docs")).unwrap();
        let real = dir.join("shop").canonicalize().unwrap();
        let files = [PathBuf::from("docs/a.md")];
        let list = Away::new(&real, &files, false, |s| Cow::Borrowed(s));
        let roundabout = dir.join("shop").join("docs").join("..").join("docs");
        assert_eq!(list.folder(&roundabout), Some(real.join("docs")));
        assert_eq!(list.folder(&dir), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_would_take_the_place_of_an_away_file_is_told() {
        let list = away(&["docs/a.md", "tool"], false);
        for path in ["docs/a.md", "docs", "tool", "tool/new.rs", "docs/a.md/x/y"] {
            assert!(list.in_the_way(&at(path)), "{path}");
        }
        for path in ["docs/new.md", "tools", "doc", "docs/a.mdx"] {
            assert!(!list.in_the_way(&at(path)), "{path}");
        }
        // A folder that is only online can be made: its other names are free.
        assert!(!list.is_no_folder(&at("docs")) && !list.is_no_folder(&root()));
        for path in ["tool", "tool/new", "docs/a.md", "docs/a.md/x"] {
            assert!(list.is_no_folder(&at(path)), "{path}");
        }
        // Not whole here: it, or some of what it holds.
        assert!(list.is_part_of(&at("docs")) && list.is_part_of(&at("tool")));
        assert!(list.is_part_of(&root()));
        assert!(!list.is_part_of(&at("docs/new.md")));
        assert!(!list.is_part_of(&at("tool/new.rs")));
    }

    #[test]
    fn capitals_count_only_where_the_disk_tells_them_apart() {
        let files = ["Docs/\u{c9}t\u{e9}.md", "docs/B.md"];
        let list = away(&files, true);
        assert!(list.contains(&at("docs/\u{e9}t\u{e9}.MD")));
        assert!(list.in_the_way(&at("DOCS")));
        assert_eq!(list.named(&at("docs/b.MD")), Some(at("docs/B.md")));
        assert_eq!(list.named(&at("docs")), None);
        // One folder for the disk: one row, written as Git has it.
        assert_eq!(list.count_under(&at("dOcs")), 2);
        assert_eq!(names(&list, &root()).len(), 1);
        let inside = names(&list, &at("docs"));
        assert!(inside.contains(&("B.md".to_owned(), false)));
        assert!(inside.contains(&("\u{c9}t\u{e9}.md".to_owned(), false)));
        let list = away(&files, false);
        assert!(!list.contains(&at("docs/b.md")));
        assert_eq!(names(&list, &root()).len(), 2);
    }

    #[test]
    fn a_name_is_compared_as_git_writes_it() {
        // As a disk that keeps the accents apart from their letters.
        let files = [PathBuf::from("caf\u{e9}/a.md")];
        let list = Away::new(&root(), &files, false, |s| {
            Cow::Owned(s.replace("e\u{301}", "\u{e9}"))
        });
        assert!(list.contains(&at("cafe\u{301}/a.md")));
        assert_eq!(list.children(&at("cafe\u{301}")).len(), 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_name_that_is_not_text_keeps_its_bytes() {
        use std::os::unix::ffi::OsStrExt;
        let odd = Path::new(std::ffi::OsStr::from_bytes(b"docs/\xff.md"));
        let list = Away::new(&root(), &[odd.to_path_buf()], true, |s| Cow::Borrowed(s));
        assert!(list.contains(&root().join(odd)));
        assert_eq!(list.children(&at("docs"))[0].path, root().join(odd));
    }

    #[test]
    fn hundreds_of_thousands_of_names_are_quick() {
        let files: Vec<PathBuf> = (0..300_000)
            .map(|i| PathBuf::from(format!("part{}/module{}/file{i}.rs", i % 40, i % 900)))
            .collect();
        let list = Away::new(&root(), &files, true, |s| Cow::Borrowed(s));
        let asked = std::time::Instant::now();
        for i in 0..1_000 {
            assert!(
                list.contains(&at(&format!("part{}/module{i}/file{i}.rs", i % 40))) == (i < 900)
            );
        }
        assert_eq!(list.children(&root()).len(), 40);
        // Far more than is needed: this only sees a search through all.
        assert!(asked.elapsed().as_secs() < 5);
    }
}
