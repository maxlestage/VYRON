//! A version, and how it is written.

use crate::origin::Origin;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use vyron_core::safe_file::{Parsed, is_newer};
use vyron_platform_core::ArtifactId;

/// The format of the files.
pub(crate) const VERSION: u32 = 1;
/// How many of its makings a version remembers, the last ones.
const MAKINGS: usize = 50;

/// Files a step made together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// What they are, all of them together.
    pub id: ArtifactId,
    /// Each of them, by its path.
    pub files: Vec<Piece>,
    /// Each time it was made, the last one at the end; never empty.
    pub made: Vec<Made>,
    /// Whether the person keeps it: nothing but them takes it away.
    pub held: bool,
}

/// A file of a version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    /// Where it was in the project, from its root, with `/`.
    pub path: String,
    /// The SHA-256 of its content, in hexadecimal digits.
    pub print: String,
    /// Its size in bytes.
    pub size: u64,
    /// Whether it can be run.
    #[serde(default)]
    pub runs: bool,
}

/// A time a version was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    /// When, in milliseconds since 1970.
    pub at: i64,
    /// The id of the workflow.
    pub workflow: String,
    /// The id of its step.
    pub step: String,
    /// Where it comes from; none when nobody looked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

impl Made {
    /// Whether both are of the same step.
    pub(crate) fn beside(&self, other: &Made) -> bool {
        self.workflow == other.workflow && self.step == other.step
    }
}

#[derive(Serialize, Deserialize)]
struct Written {
    version: u32,
    files: Vec<Piece>,
    made: Vec<Made>,
    held: bool,
}

impl Piece {
    /// Whether it can be put in a folder, and stays in it.
    pub(crate) fn is_sound(&self) -> bool {
        let part = |part: &str| !["", ".", ".."].contains(&part);
        let digit = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
        self.path.split('/').all(part)
            && !self.path.contains(['\\', ':', '\0'])
            && self.print.len() == 64
            && self.print.bytes().all(digit)
    }
}

/// What these files are, all together.
fn id(files: &[Piece]) -> ArtifactId {
    let mut sum = Sha256::new();
    // The way it is made, never to be changed: what is kept is named after it.
    sum.update(b"vyron artifact 1");
    let mut adds = |bytes: &[u8]| {
        // Its length first: none can pass for the end of the one before.
        sum.update((bytes.len() as u64).to_le_bytes());
        sum.update(bytes);
    };
    for file in files {
        adds(file.path.as_bytes());
        adds(file.print.as_bytes());
        adds(&[u8::from(file.runs)]);
    }
    ArtifactId::of(sum.finalize().into())
}

impl Version {
    /// That of these files, made now.
    pub(crate) fn new(mut files: Vec<Piece>, made: Made) -> Version {
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Version {
            id: id(&files),
            files,
            made: vec![made],
            held: false,
        }
    }

    /// The one someone else made of these files, that it can keep; none when
    /// one of them has no place in a folder, or when there are too many.
    pub fn told(files: Vec<Piece>, made: Made) -> Option<Version> {
        let version = Version::new(files, made);
        let twice = version
            .files
            .windows(2)
            .any(|two| two[0].path == two[1].path);
        let few = (1..=crate::MOST_FILES).contains(&version.files.len());
        let mut sizes = version.files.iter().map(|file| file.size);
        let size = sizes.try_fold(0_u64, u64::checked_add);
        let light = size.is_some_and(|size| size <= crate::MOST_ONE);
        let sound = version.files.iter().all(Piece::is_sound);
        (few && light && sound && !twice).then_some(version)
    }

    /// The last time it was made.
    pub fn last(&self) -> &Made {
        // Never empty: it is made with one, and read with one.
        &self.made[self.made.len() - 1]
    }

    /// The size of its files, in bytes.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// It was made another time, unless this time is known already. Whether
    /// it was not.
    pub(crate) fn again(&mut self, made: Made) -> bool {
        if self.made.contains(&made) {
            return false;
        }
        self.made.push(made);
        self.made.sort_by_key(|made| made.at);
        if self.made.len() > MAKINGS {
            self.made.remove(0);
        }
        true
    }

    pub(crate) fn write(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec_pretty(&Written {
            version: VERSION,
            files: self.files.clone(),
            made: self.made.clone(),
            held: self.held,
        })
    }

    /// What was written for the version of this name. Damaged when it is not
    /// that of the files it lists: someone, or a disk, changed them.
    pub(crate) fn read(bytes: &[u8], named: ArtifactId) -> Parsed<Version> {
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
            return Parsed::Bad;
        };
        if is_newer(&value, VERSION) {
            return Parsed::Newer;
        }
        let Ok(written) = serde_json::from_value::<Written>(value) else {
            return Parsed::Bad;
        };
        let sound = !written.files.is_empty()
            && !written.made.is_empty()
            && written.files.iter().all(Piece::is_sound)
            && id(&written.files) == named;
        if !sound {
            return Parsed::Bad;
        }
        Parsed::Good(Version {
            id: named,
            files: written.files,
            made: written.made,
            held: written.held,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(path: &str, print: char) -> Piece {
        Piece {
            path: path.into(),
            print: print.to_string().repeat(64),
            size: 3,
            runs: false,
        }
    }

    fn made(at: i64) -> Made {
        Made {
            at,
            workflow: "release".into(),
            step: "build".into(),
            origin: None,
        }
    }

    #[test]
    fn it_is_named_after_all_that_its_files_are() {
        let one = Version::new(vec![piece("a", '1'), piece("b", '2')], made(1));
        let same = Version::new(vec![piece("b", '2'), piece("a", '1')], made(9));
        assert_eq!(one.id, same.id);
        // Written on the disks of the persons: it never changes.
        let known = "31a6762846e6d6d3a43f9bd41a12a658d1a55c58d870afa209cfed8d06e4cb4c";
        assert_eq!(one.id.to_string(), known);
        let mut runs = piece("b", '2');
        runs.runs = true;
        for other in [
            vec![piece("a", '1')],
            vec![piece("a", '1'), piece("c", '2')],
            vec![piece("a", '1'), piece("b", '3')],
            vec![piece("a", '1'), runs],
        ] {
            assert_ne!(Version::new(other, made(1)).id, one.id);
        }
    }

    #[test]
    fn it_is_read_as_it_was_written_and_a_change_shows() {
        let mut version = Version::new(vec![piece("dist/a", '1')], made(1));
        version.held = true;
        assert!(version.again(made(2)));
        assert!(!version.again(made(2)));
        let bytes = version.write().unwrap();
        let read = |text: &str| Version::read(text.as_bytes(), version.id);
        let text = String::from_utf8(bytes).unwrap();
        assert_eq!(read(&text), Parsed::Good(version.clone()));
        for (old, new) in [
            ("dist/a", "dist/b"),
            ("dist/a", "../a"),
            ("1111", "2222"),
            ("{", "["),
        ] {
            assert_eq!(read(&text.replacen(old, new, 1)), Parsed::Bad, "{new}");
        }
        // One that does not say where it comes from is read too.
        assert!(!text.contains("origin"));
        let origin = Origin {
            commit: Some("c".repeat(40)),
            unsaved: vec!["notes.txt".into()],
            unsaved_in_all: 1,
            commands: Vec::new(),
            tools: Vec::new(),
            system: "linux x86_64".into(),
        };
        let mut with = version.clone();
        assert!(with.again(Made {
            origin: Some(origin),
            ..made(3)
        }));
        let text_with = String::from_utf8(with.write().unwrap()).unwrap();
        assert_eq!(read(&text_with), Parsed::Good(with));
        let later = text.replace("\"version\": 1", "\"version\": 2");
        assert_eq!(read(&later), Parsed::Newer);
    }

    /// Named after itself, a list can still ask to write elsewhere.
    #[test]
    fn a_path_that_leads_elsewhere_is_not_read() {
        for path in [
            "../key", "/etc/x", "a/../b", "C:/x", "a\\b", "", "a//b", "./a",
        ] {
            let version = Version::new(vec![piece(path, '1')], made(1));
            let bytes = version.write().unwrap();
            assert_eq!(Version::read(&bytes, version.id), Parsed::Bad, "{path}");
        }
    }

    #[test]
    fn only_its_last_makings_are_remembered() {
        let mut version = Version::new(vec![piece("a", '1')], made(0));
        for at in 1..200 {
            version.again(made(at));
        }
        assert_eq!(version.made.len(), MAKINGS);
        assert_eq!(version.last().at, 199);
    }
}
