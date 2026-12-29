//! The catalog online: more extensions than come with VYRON, published
//! with its website, read when someone asks for it, or when VYRON looks for
//! newer versions of what is installed.
//!
//! The catalog is an index, `index.json`, and beside it each extension in
//! a folder of its own: its `extension.toml`, its module and its README.
//! The index says what each one is, for the list, and the fingerprint
//! (SHA-256) and size of each of its files: what is downloaded is
//! installed only if it is what the index says, and then checked as an
//! extension of a folder is: its manifest, the version of its interface,
//! its module. Nothing is sent but the requests for these files.
//!
//! The index is signed (`index.json.sig`) with a key VYRON trusts, that
//! of its updates: a site that serves another index, with other
//! fingerprints, is refused before anything is downloaded from it.

use crate::api::{API, Api};
use crate::library::{Files, InstallError, Installed, Package, fingerprint};
use crate::manifest::{Category, MANIFEST, Manifest};
use crate::sandbox::Sandbox;
use crate::signature::{MOST_SIGNATURE, SIGNATURE, Signer};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

/// Where the catalog of VYRON is, with its website.
pub const CATALOG_URL: &str = "https://maxlestage.github.io/VYRON/static/catalog/index.json";

/// The signature of the index: beside it, its name and this.
pub const SIGNATURE_SUFFIX: &str = ".sig";

/// What is signed: these bytes, then those of the index, so that the
/// signature of an index is never that of anything else.
pub const SIGNED_AS: &[u8] = b"VYRON catalog\n";

/// The bytes signed for an index.
pub fn signed(index: &[u8]) -> Vec<u8> {
    [SIGNED_AS, index].concat()
}

/// The version of the format of the index this VYRON reads.
pub const FORMAT: u32 = 1;

/// The most a file of the catalog may weigh: the index, or a file of an
/// extension.
pub const MOST_FILE: usize = 16 << 20;

/// The most extensions of a catalog the person added.
pub const MOST_ADDED: usize = 2_000;

/// What downloads a file: its address and the most bytes it may have,
/// to its bytes or why not. [`http_get`] in VYRON; a folder in the tests.
pub type Get<'a> = dyn Fn(&str, usize) -> Result<Vec<u8>, String> + 'a;

/// The index of a catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    /// The version of its format.
    pub format: u32,
    /// Its extensions, by their ids.
    pub extensions: Vec<Entry>,
    /// What was taken back from it: whoever has it is told.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub withdrawn: Vec<Withdrawn>,
}

/// An extension taken back from a catalog, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Withdrawn {
    /// Which.
    pub id: String,
    /// Which versions, as in `[needs]`: `<=1.2.0`. Every one when it does not
    /// say, or says what cannot be read.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub versions: String,
    /// Why, in English.
    pub why: String,
    /// Why, in other languages, by code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub whys: BTreeMap<String, String>,
}

impl Withdrawn {
    /// Why, in a language: in English when it is not said in it.
    pub fn why_in(&self, language: &str) -> &str {
        self.whys.get(language).unwrap_or(&self.why)
    }

    /// Whether this version is taken back.
    pub fn covers(&self, version: &semver::Version) -> bool {
        if self.versions.is_empty() {
            return true;
        }
        let Ok(wanted) = semver::VersionReq::parse(&self.versions) else {
            return true;
        };
        // A requirement leaves out the trials of a version, that are as bad.
        let whole = semver::Version::new(version.major, version.minor, version.patch);
        wanted.matches(version) || wanted.matches(&whole)
    }
}

/// An extension of the catalog, as the index lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Who it is.
    pub id: String,
    /// Its version.
    pub version: String,
    /// The version of the interface it was made for.
    pub api: Api,
    /// Its name, in English.
    pub name: String,
    /// Its name in other languages, by code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
    /// What it does, in English.
    #[serde(default)]
    pub description: String,
    /// What it does in other languages, by code.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub descriptions: BTreeMap<String, String>,
    /// Who made it.
    #[serde(default)]
    pub author: String,
    /// Its `extension.toml`.
    pub manifest: File,
    /// Its module.
    pub module: File,
    /// Its README, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readme: Option<File>,
    /// Its `extension.sig`, if its author signed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<File>,
    /// Where the catalog puts it: among those of the engine, when an index
    /// written before does not say.
    #[serde(
        default,
        deserialize_with = "category",
        skip_serializing_if = "is_default"
    )]
    pub category: Category,
    /// Whether the index it was read from is signed by VYRON. Never written:
    /// an index does not say it of itself.
    #[serde(skip)]
    pub vouched: bool,
    /// The address of the index it was read from, when it is a catalog the
    /// person added. Never written.
    #[serde(skip)]
    pub from: Option<String>,
}

fn is_default(category: &Category) -> bool {
    *category == Category::default()
}

/// A category this VYRON knows; the first one meant for any, when a later one
/// added others.
fn category<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Category, D::Error> {
    use serde::de::IntoDeserializer;
    let word = String::deserialize(from)?;
    let word: serde::de::value::StrDeserializer<'_, serde::de::value::Error> =
        word.as_str().into_deserializer();
    Ok(Category::deserialize(word).unwrap_or_default())
}

/// A file of the catalog: where it is, beside the index, and what it must
/// be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Its path from the folder of the index: `vyron.case/1.0.0/extension.toml`.
    pub path: String,
    /// Its SHA-256, in hexadecimal.
    pub sha256: String,
    /// Its size, in bytes.
    pub size: u64,
}

/// Why the catalog, or an extension of it, could not be had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnlineError {
    /// It could not be downloaded: why.
    Network(String),
    /// The index is not one: what is wrong.
    Unreadable(String),
    /// The index is of a format this VYRON does not read.
    Format(u32),
    /// A path of the index leads outside the catalog.
    BadPath(String),
    /// A file is larger than the index says, or than [`MOST_FILE`].
    TooBig(String),
    /// A file is not what the index says: which.
    Tampered(String),
    /// What was downloaded is another extension than the index says.
    NotTheOne,
    /// It cannot be installed.
    Install(InstallError),
    /// The index is not signed by a key VYRON trusts.
    Unsigned,
}

impl fmt::Display for OnlineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OnlineError::Network(e) => f.write_str(e),
            OnlineError::Unsigned => {
                f.write_str("the index is not signed by VYRON: it may not be the catalog of VYRON")
            }
            OnlineError::Unreadable(e) => write!(f, "the index cannot be read: {e}"),
            OnlineError::Format(v) => {
                write!(
                    f,
                    "the index is of format {v}, this VYRON reads {FORMAT}: update VYRON"
                )
            }
            OnlineError::BadPath(p) => write!(f, "the index leads outside the catalog: {p:?}"),
            OnlineError::TooBig(p) => write!(f, "{p} is too large"),
            OnlineError::Tampered(p) => {
                write!(
                    f,
                    "{p} is not the file the index says: it was not installed"
                )
            }
            OnlineError::NotTheOne => {
                f.write_str("the files are of another extension than the index says")
            }
            OnlineError::Install(e) => e.fmt(f),
        }
    }
}

impl Index {
    /// The index of extensions, their files in a folder each,
    /// `<id>/<version>/`.
    pub fn of(packages: &[Package]) -> Index {
        let file = |p: &Package, name: &str, bytes: &[u8]| File {
            path: format!("{}/{}/{name}", p.manifest.id, p.manifest.version),
            sha256: fingerprint(bytes),
            size: bytes.len() as u64,
        };
        let mut extensions: Vec<Entry> = packages
            .iter()
            .map(|p| {
                let m = &p.manifest;
                Entry {
                    id: m.id.clone(),
                    version: m.version.to_string(),
                    api: m.api,
                    name: m.name.clone(),
                    names: m.names.clone(),
                    description: m.description.clone(),
                    descriptions: m.descriptions.clone(),
                    author: m.author.clone(),
                    manifest: file(p, MANIFEST, p.manifest_text.as_bytes()),
                    module: file(p, &m.main, &p.wasm),
                    readme: p
                        .readme
                        .as_ref()
                        .map(|r| file(p, "README.md", r.as_bytes())),
                    signature: p
                        .signature
                        .as_ref()
                        .map(|s| file(p, SIGNATURE, s.as_bytes())),
                    category: m.category(),
                    vouched: false,
                    from: None,
                }
            })
            .collect();
        extensions.sort_by(|a, b| a.id.cmp(&b.id));
        Index {
            format: FORMAT,
            extensions,
            withdrawn: Vec::new(),
        }
    }

    /// Reads an index, of a format this VYRON reads.
    pub fn parse(bytes: &[u8]) -> Result<Index, OnlineError> {
        #[derive(Deserialize)]
        struct Head {
            format: u32,
        }
        let head: Head =
            serde_json::from_slice(bytes).map_err(|e| OnlineError::Unreadable(e.to_string()))?;
        if head.format != FORMAT {
            return Err(OnlineError::Format(head.format));
        }
        serde_json::from_slice(bytes).map_err(|e| OnlineError::Unreadable(e.to_string()))
    }

    /// Whether this version of an extension was taken back from this catalog:
    /// what it says of it.
    pub fn withdrawn(&self, id: &str, version: &semver::Version) -> Option<&Withdrawn> {
        self.withdrawn
            .iter()
            .find(|one| one.id == id && one.covers(version))
    }

    /// What it has to offer: not what it takes back.
    pub fn offered(&self) -> impl Iterator<Item = &Entry> + Clone {
        self.extensions.iter().filter(|e| {
            e.semver()
                .is_none_or(|version| self.withdrawn(&e.id, &version).is_none())
        })
    }

    /// The index in JSON, as it is published.
    pub fn to_json(&self) -> String {
        // An index is only strings and numbers: it is always written.
        let mut json = serde_json::to_string_pretty(self).unwrap_or_default();
        json.push('\n');
        json
    }

    /// Downloads the index at an address and reads it. That of VYRON
    /// ([`CATALOG_URL`]) must be signed by VYRON; another one, chosen by
    /// the person in its place (`VYRON_CATALOG`), is checked when it has a signature.
    pub fn fetch(url: &str, get: &Get<'_>) -> Result<Index, OnlineError> {
        Index::fetch_signed(url, get, vyron_update::TRUSTED_KEYS, url == CATALOG_URL)
    }

    /// [`Index::fetch`] with these keys; whether a signature is required.
    pub fn fetch_signed(
        url: &str,
        get: &Get<'_>,
        keys: &[&str],
        required: bool,
    ) -> Result<Index, OnlineError> {
        let bytes = get(url, MOST_FILE).map_err(OnlineError::Network)?;
        let vouched = match get(&format!("{url}{SIGNATURE_SUFFIX}"), 4096) {
            Ok(signature) => {
                let signature = String::from_utf8_lossy(&signature);
                if !vyron_update::verify(&signed(&bytes), &signature, keys) {
                    return Err(OnlineError::Unsigned);
                }
                true
            }
            Err(_) if required => return Err(OnlineError::Unsigned),
            Err(_) => false,
        };
        let mut index = Index::parse(&bytes)?;
        for entry in &mut index.extensions {
            entry.vouched = vouched;
        }
        Ok(index)
    }

    /// Downloads the index of a catalog the person added. VYRON answers for
    /// nothing in it, whatever it says: no signature is looked for, and it has
    /// no extension of VYRON.
    pub fn fetch_added(url: &str, get: &Get<'_>) -> Result<Index, OnlineError> {
        let bytes = get(url, MOST_FILE).map_err(OnlineError::Network)?;
        let mut index = Index::parse(&bytes)?;
        if index.extensions.len() > MOST_ADDED {
            let why = format!("it has more than {MOST_ADDED} extensions");
            return Err(OnlineError::Unreadable(why));
        }
        index.extensions.retain(|e| !is_of_vyron(&e.id));
        index.withdrawn.retain(|one| !is_of_vyron(&one.id));
        for entry in &mut index.extensions {
            entry.from = Some(url.to_owned());
        }
        Ok(index)
    }
}

/// Whether an extension has a name of those of VYRON.
fn is_of_vyron(id: &str) -> bool {
    id.split('.').next().is_some_and(|who| who == "vyron")
}

impl Entry {
    /// Its name in a language, in English when it has no translation.
    pub fn name_in(&self, language: &str) -> &str {
        self.names.get(language).unwrap_or(&self.name)
    }

    /// What it does in a language, in English when it has none.
    pub fn description_in(&self, language: &str) -> &str {
        self.descriptions.get(language).unwrap_or(&self.description)
    }

    /// Its version, if it is one.
    pub fn semver(&self) -> Option<semver::Version> {
        semver::Version::parse(&self.version).ok()
    }

    /// Whether it may be of whoever answers for this one: read before it is
    /// downloaded, which says it for sure. Another catalog than the one it came
    /// from has a newer one only when an author signs both: anybody can write
    /// a name in theirs.
    pub fn may_replace(&self, there: &Installed) -> bool {
        if self.from != there.from && !matches!(there.signer, Signer::Author(_)) {
            return false;
        }
        match there.signer {
            Signer::Nobody => true,
            Signer::Vyron => self.vouched,
            Signer::Author(_) => self.signature.is_some(),
        }
    }

    /// Whether this VYRON runs it.
    pub fn runs_here(&self) -> bool {
        self.api.runs_on(API)
    }

    /// Downloads its files beside the index at `index_url`, checks each is
    /// what the index says, then that it is an extension this VYRON can
    /// run: the extension, ready to be offered.
    pub fn download(
        &self,
        sandbox: &Sandbox,
        index_url: &str,
        get: &Get<'_>,
    ) -> Result<Package, OnlineError> {
        let folder = index_url.rsplit_once('/').map_or("", |(folder, _)| folder);
        let fetch = |file: &File| -> Result<Vec<u8>, OnlineError> {
            if !safe_path(&file.path) {
                return Err(OnlineError::BadPath(file.path.clone()));
            }
            if file.size > MOST_FILE as u64 {
                return Err(OnlineError::TooBig(file.path.clone()));
            }
            let bytes = get(&format!("{folder}/{}", file.path), file.size as usize)
                .map_err(OnlineError::Network)?;
            if bytes.len() as u64 > file.size {
                return Err(OnlineError::TooBig(file.path.clone()));
            }
            if bytes.len() as u64 != file.size
                || fingerprint(&bytes) != file.sha256.to_ascii_lowercase()
            {
                return Err(OnlineError::Tampered(file.path.clone()));
            }
            Ok(bytes)
        };
        let manifest = fetch(&self.manifest)?;
        let manifest = String::from_utf8(manifest)
            .map_err(|_| OnlineError::Tampered(self.manifest.path.clone()))?;
        let main = Manifest::parse(&manifest)
            .map_err(|e| OnlineError::Install(InstallError::Manifest(e)))?
            .main;
        let wasm = fetch(&self.module)?;
        let readme = self.readme.as_ref().map(&fetch).transpose()?;
        let signature = match &self.signature {
            Some(file) if file.size > MOST_SIGNATURE as u64 => {
                return Err(OnlineError::TooBig(file.path.clone()));
            }
            Some(file) => Some(String::from_utf8_lossy(&fetch(file)?).into_owned()),
            None => None,
        };
        let files = Files {
            manifest,
            main: (main, wasm),
            readme,
            signature,
        };
        let mut package = files.into_package(sandbox).map_err(OnlineError::Install)?;
        if self.vouched {
            package = package.vouched();
        }
        package.from = self.from.clone();
        if package.manifest.id != self.id || package.manifest.version.to_string() != self.version {
            return Err(OnlineError::NotTheOne);
        }
        Ok(package)
    }
}

/// Whether a path of the index stays in the catalog: plain names, no
/// `..`, no address of its own.
fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && path.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
        })
}

/// Downloads a file, at most `most` bytes: what VYRON reads the catalog
/// with.
pub fn http_get(url: &str, most: usize) -> Result<Vec<u8>, String> {
    let agent = vyron_net::Client::new(vyron_net::Wait::Within(Duration::from_secs(30))).agent();
    let mut response = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let status = response.status().as_u16();
    if status >= 400 {
        return Err(format!("{url}: HTTP {status}"));
    }
    response
        .body_mut()
        .with_config()
        // One more byte than allowed: what is larger is then seen.
        .limit(most as u64 + 1)
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_stays_in_the_catalog() {
        assert!(safe_path("vyron.case/1.0.0/extension.toml"));
        assert!(safe_path("a/1.0.0+build/x_y-z.wasm"));
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../../x",
            "a//b",
            "https://evil.example/x",
            "a/./b",
            "a\\b",
            "a/b c",
        ] {
            assert!(!safe_path(bad), "{bad}");
        }
    }

    #[test]
    fn an_index_of_another_format_is_said_so() {
        assert_eq!(
            Index::parse(br#"{"format": 2, "anything": []}"#),
            Err(OnlineError::Format(2))
        );
        assert!(matches!(
            Index::parse(b"<html>"),
            Err(OnlineError::Unreadable(_))
        ));
        let empty = Index {
            format: FORMAT,
            extensions: Vec::new(),
            withdrawn: Vec::new(),
        };
        // One written before says nothing of what it takes back.
        assert!(!empty.to_json().contains("withdrawn"));
        assert_eq!(Index::parse(empty.to_json().as_bytes()), Ok(empty));
    }

    #[test]
    fn what_is_taken_back_covers_its_versions() {
        let covers = |versions: &str, version: &str| {
            let back = Withdrawn {
                id: "nora.words".into(),
                versions: versions.into(),
                why: "It forgets the last line.".into(),
                whys: BTreeMap::new(),
            };
            back.covers(&semver::Version::parse(version).unwrap())
        };
        assert!(covers("", "3.0.0") && covers("<=1.2.0", "1.2.0") && covers("<=1.2.0", "0.1.0"));
        assert!(!covers("<=1.2.0", "1.2.1") && !covers("=1.1.0", "1.0.0"));
        // A trial of it, too; and all of them when it cannot be read.
        assert!(covers("<=1.2.0", "1.2.0-beta.1") && covers("<=1.2.0", "1.1.0-beta.1"));
        assert!(covers("before the last", "9.0.0"));
    }
}
