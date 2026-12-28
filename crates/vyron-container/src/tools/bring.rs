//! Brings a tool from where it is published: a registry of images, as the
//! ones Docker reads, a page of the Web, or a folder of the project. Nothing
//! of it runs here.

use super::{Content, Refused};
use crate::description::hex;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use ureq::ResponseExt;
use vyron_net::{Client, Wait};

/// The most bytes of an answer that says what there is.
const MOST_SAID: usize = 4 * 1024 * 1024;

/// The most bytes of a tool, as it comes.
const MOST_COMES: usize = 64 * 1024 * 1024;

/// How far its description is looked for in it, once it is unfolded.
const MOST_UNFOLDED: u64 = 512 * 1024 * 1024;

const MANIFEST: &str = "application/vnd.oci.image.manifest.v1+json";
const LAYER: &str = "application/vnd.devcontainers.layer.v1+tar";

/// The file that says what a tool is.
const DESCRIBES: &str = "devcontainer-feature.json";

/// A tool that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// What it says of itself.
    pub given: Map<String, Value>,
    /// What tells it from another; none for one of the project.
    pub print: Option<String>,
    pub content: Content,
}

/// Where a tool is.
#[derive(Debug, PartialEq, Eq)]
enum Place {
    Registry {
        host: String,
        path: String,
        /// Its version, or the print of the only one wanted.
        wanted: String,
    },
    Page(String),
    Folder(String),
}

fn place(name: &str) -> Option<Place> {
    if name.starts_with("./") || name.starts_with("../") {
        return Some(Place::Folder(name.to_owned()));
    }
    if name.starts_with("https://") {
        return Some(Place::Page(name.to_owned()));
    }
    let (base, tag) = base_of(name);
    let wanted = match name.rsplit_once('@') {
        Some((_, print)) => is_print(print).then(|| print.to_owned())?,
        None => tag,
    };
    let (host, path) = base.split_once('/')?;
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let is_host = host.contains(['.', ':']) || host == "localhost";
    let part = |p: &str| p.starts_with(|c: char| c.is_ascii_alphanumeric()) && p.chars().all(word);
    let good = is_host
        && host.chars().all(|c| word(c) || c == ':')
        && path.split('/').all(part)
        && wanted.chars().all(|c| word(c) || c == ':');
    good.then(|| Place::Registry {
        host: host.to_owned(),
        path: path.to_owned(),
        wanted,
    })
}

/// The name of a tool without its version, and that version.
pub(crate) fn base_of(name: &str) -> (String, String) {
    if name.starts_with('.') || name.starts_with("https://") {
        return (name.to_owned(), String::new());
    }
    let name = name.to_ascii_lowercase();
    let name = name.split('@').next().unwrap_or_default();
    match name.rsplit_once(':') {
        // The door of a registry has no `/` after it.
        Some((base, tag)) if !tag.contains('/') => (base.to_owned(), tag.to_owned()),
        _ => (name.to_owned(), "latest".to_owned()),
    }
}

fn is_print(print: &str) -> bool {
    let hexadecimal = |h: &str| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit());
    print.strip_prefix("sha256:").is_some_and(hexadecimal)
}

fn print_of(bytes: &[u8]) -> String {
    let mut print = Sha256::new();
    print.update(bytes);
    format!("sha256:{}", hex(print))
}

/// A registry of this computer speaks without a cipher, as it does to Docker.
fn is_here(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    matches!(name, "localhost" | "127.0.0.1")
}

/// Finds the tools of one description.
pub(crate) struct Finder<'a> {
    root: &'a Path,
    /// The folder of the description.
    folder: std::path::PathBuf,
    /// The versions the project keeps to, by name, from the file beside its
    /// description.
    kept: Map<String, Value>,
    found: HashMap<String, Found>,
    stop: &'a AtomicBool,
}

impl<'a> Finder<'a> {
    pub(crate) fn new(root: &'a Path, file: &Path, stop: &'a AtomicBool) -> Finder<'a> {
        let file = root.join(file);
        let folder = file.parent().unwrap_or(root).to_path_buf();
        let hidden = file
            .file_name()
            .is_some_and(|name| name == ".devcontainer.json");
        let lock = match hidden {
            true => ".devcontainer-lock.json",
            false => "devcontainer-lock.json",
        };
        let kept = crate::description::text_of(&folder.join(lock)).ok();
        let kept = kept.and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let kept = kept.and_then(|kept| kept.get("features")?.as_object().cloned());
        Finder {
            root,
            folder,
            kept: kept.unwrap_or_default(),
            found: HashMap::new(),
            stop,
        }
    }

    /// The tool of this name.
    pub(crate) fn find(&mut self, name: &str) -> Result<Found, Refused> {
        if let Some(found) = self.found.get(name) {
            return Ok(found.clone());
        }
        let kept = self.kept.get(&name.to_ascii_lowercase()).cloned();
        let kept_as = |what: &str| kept.as_ref()?.get(what)?.as_str().map(str::to_owned);
        let resolved = kept_as("resolved");
        let place = place(resolved.as_deref().unwrap_or(name)).ok_or(Refused::Name)?;
        let found = match place {
            Place::Folder(folder) => self.of_project(&folder)?,
            Place::Page(url) => {
                let (bytes, print) = self.page(&url)?;
                expected(&print, &[], kept_as("integrity"))?;
                archive(bytes, print)?
            }
            Place::Registry { host, path, wanted } => {
                let (bytes, print, whole) = self.published(&host, &path, &wanted)?;
                expected(&whole, &[&print], kept_as("integrity"))?;
                archive(bytes, whole)?
            }
        };
        self.found.insert(name.to_owned(), found.clone());
        Ok(found)
    }

    fn of_project(&self, folder: &str) -> Result<Found, Refused> {
        let broken = |e: std::io::Error| Refused::Broken(e.to_string());
        let folder = self.folder.join(folder).canonicalize().map_err(broken)?;
        let root = self.root.canonicalize().map_err(broken)?;
        if !folder.starts_with(&root) || folder == root {
            return Err(Refused::Name);
        }
        let text = crate::description::text_of(&folder.join(DESCRIBES)).map_err(Refused::Broken)?;
        if !folder.join("install.sh").is_file() {
            return Err(Refused::Broken("install.sh".into()));
        }
        Ok(Found {
            given: given(&text)?,
            print: None,
            content: Content::Folder(folder),
        })
    }

    /// A tool of a registry: its bytes, their print, and that of the page
    /// that names them.
    fn published(
        &self,
        host: &str,
        path: &str,
        wanted: &str,
    ) -> Result<(Vec<u8>, String, String), Refused> {
        let scheme = if is_here(host) { "http" } else { "https" };
        let base = format!("{scheme}://{host}/v2/{path}");
        let mut key = None;
        let said = self.ask(&format!("{base}/manifests/{wanted}"), host, &mut key)?;
        let whole = print_of(&said);
        if is_print(wanted) && *wanted != whole {
            return Err(Refused::Changed);
        }
        let broken = || Refused::Broken("manifest".into());
        let said: Value = serde_json::from_slice(&said).map_err(|_| broken())?;
        let layers = said["layers"].as_array().ok_or_else(broken)?;
        let layer = layers.iter().find(|layer| layer["mediaType"] == LAYER);
        let print = layer.or(layers.first()).ok_or_else(broken)?["digest"].as_str();
        let print = print.filter(|p| is_print(p)).ok_or_else(broken)?;
        let bytes = self.ask(&format!("{base}/blobs/{print}"), host, &mut key)?;
        if print_of(&bytes) != print {
            return Err(Refused::Changed);
        }
        Ok((bytes, print.to_owned(), whole))
    }

    /// Asks a registry, with the key it gives to anyone who comes.
    fn ask(&self, url: &str, host: &str, key: &mut Option<String>) -> Result<Vec<u8>, Refused> {
        let here = is_here(host);
        for again in [false, true] {
            let answer = self.get(url, here, key.as_deref())?;
            let status = answer.status().as_u16();
            match status {
                200 => return self.whole(answer, MOST_COMES),
                401 if !again => {
                    let asked = answer.headers().get("www-authenticate");
                    let asked = asked.and_then(|v| v.to_str().ok()).unwrap_or_default();
                    *key = Some(self.key(asked, here)?);
                }
                401 | 403 => return Err(Refused::Account),
                _ => return Err(Refused::Answer(format!("{host}: {status}"))),
            }
        }
        Err(Refused::Account)
    }

    /// The key a registry gives to anyone: `Bearer realm="…",service="…"`.
    fn key(&self, asked: &str, here: bool) -> Result<String, Refused> {
        let asked = asked.strip_prefix("Bearer ").ok_or(Refused::Account)?;
        let part = |name: &str| {
            let rest = &asked[asked.find(&format!("{name}=\""))? + name.len() + 2..];
            rest.split('"').next()
        };
        let at = part("realm").ok_or(Refused::Account)?;
        if !at.starts_with("https://") && !(here && at.starts_with("http://")) {
            return Err(Refused::Account);
        }
        let mut request = agent(here).get(at);
        for name in ["service", "scope"] {
            if let Some(value) = part(name) {
                request = request.query(name, value);
            }
        }
        let answer = request.call().map_err(failed)?;
        if answer.status() != 200 {
            return Err(Refused::Account);
        }
        let said = self.whole(answer, MOST_SAID)?;
        let said: Value = serde_json::from_slice(&said).unwrap_or_default();
        let key = said["token"].as_str().or(said["access_token"].as_str());
        key.map(str::to_owned).ok_or(Refused::Account)
    }

    fn page(&self, url: &str) -> Result<(Vec<u8>, String), Refused> {
        let answer = self.get(url, false, None)?;
        // Led to a page anybody on the way can change.
        if answer.get_uri().scheme_str() != Some("https") {
            return Err(Refused::Answer(answer.get_uri().to_string()));
        }
        if answer.status() != 200 {
            return Err(Refused::Answer(answer.status().as_u16().to_string()));
        }
        let bytes = self.whole(answer, MOST_COMES)?;
        let print = print_of(&bytes);
        Ok((bytes, print))
    }

    fn get(&self, url: &str, here: bool, key: Option<&str>) -> Result<Answer, Refused> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(Refused::Answer(String::new()));
        }
        let mut request = agent(here).get(url).header("Accept", MANIFEST);
        if let Some(key) = key {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        request.call().map_err(failed)
    }

    /// All of an answer, up to this size, unless it is stopped.
    fn whole(&self, mut answer: Answer, most: usize) -> Result<Vec<u8>, Refused> {
        let read = answer.body_mut().with_config().limit(most as u64 + 1);
        let mut read = read.reader();
        let mut all = Vec::new();
        let mut some = vec![0; 64 * 1024];
        loop {
            let n = read.read(&mut some);
            let n = n.map_err(|e| Refused::Answer(e.to_string()))?;
            if n == 0 {
                return Ok(all);
            }
            all.extend_from_slice(&some[..n]);
            if all.len() > most || self.stop.load(Ordering::Relaxed) {
                return Err(Refused::Answer(format!("> {most}")));
            }
        }
    }
}

type Answer = ureq::http::Response<ureq::Body>;

fn agent(here: bool) -> ureq::Agent {
    let wait = match here {
        true => Wait::Within(Duration::from_secs(60)),
        false => Wait::Download,
    };
    Client::new(wait).direct(here).agent()
}

fn failed(error: ureq::Error) -> Refused {
    Refused::Answer(error.to_string())
}

/// Whether what came is what the project keeps to: one of these prints.
fn expected(print: &str, others: &[&str], kept: Option<String>) -> Result<(), Refused> {
    match kept {
        Some(kept) if kept != print && !others.contains(&kept.as_str()) => Err(Refused::Changed),
        _ => Ok(()),
    }
}

fn archive(bytes: Vec<u8>, print: String) -> Result<Found, Refused> {
    let text = file_of(&bytes, DESCRIBES);
    let text = text.ok_or_else(|| Refused::Broken(DESCRIBES.into()))?;
    Ok(Found {
        given: given(&String::from_utf8_lossy(&text))?,
        print: Some(print),
        content: Content::Archive(Arc::new(bytes)),
    })
}

/// What a tool says of itself.
fn given(text: &str) -> Result<Map<String, Value>, Refused> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let bare = vyron_core::json::minify(text, true).ok();
    match bare.and_then(|bare| serde_json::from_str(&bare).ok()) {
        Some(Value::Object(given)) => Ok(given),
        _ => Err(Refused::Broken(DESCRIBES.into())),
    }
}

/// A file at the top of an archive, folded or not.
fn file_of(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut read: Box<dyn Read + '_> = match bytes.starts_with(&[0x1f, 0x8b]) {
        true => Box::new(flate2::read::GzDecoder::new(bytes).take(MOST_UNFOLDED)),
        false => Box::new(bytes),
    };
    loop {
        let mut header = [0; 512];
        read.read_exact(&mut header).ok()?;
        let text = |from: usize, to: usize| {
            let part = &header[from..to];
            let end = part.iter().position(|b| *b == 0).unwrap_or(part.len());
            String::from_utf8_lossy(&part[..end]).into_owned()
        };
        let named = text(0, 100);
        if named.is_empty() {
            return None;
        }
        let size = u64::from_str_radix(text(124, 136).trim(), 8).ok()?;
        let is_file = matches!(header[156], b'0' | 0);
        if is_file && named.strip_prefix("./").unwrap_or(&named) == name {
            if size > MOST_SAID as u64 {
                return None;
            }
            let mut file = Vec::new();
            read.by_ref().take(size).read_to_end(&mut file).ok()?;
            return (file.len() as u64 == size).then_some(file);
        }
        let padded = size.checked_next_multiple_of(512)?;
        let skipped = std::io::copy(&mut read.by_ref().take(padded), &mut std::io::sink());
        if skipped.ok()? != padded {
            return None;
        }
    }
}

#[cfg(test)]
mod tests;
