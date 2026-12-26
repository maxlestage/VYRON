//! Code Tours: guided walks through the code, step by step, each step a
//! line of a file and what to know about it. In the format of CodeTour —
//! `.tours/*.tour` — so that the tours of a project are shared by Git, and
//! open in VYRON as in Visual Studio Code. What VYRON does not know of the
//! format is kept as it is.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use vyron_filesystem::Door;

/// Where the tours of a project are, the first one first.
pub const FOLDERS: [&str; 3] = [".tours", ".vscode/tours", ".github/tours"];

/// The schema written at the top of a new tour.
const SCHEMA: &str = "https://aka.ms/codetour-schema";

/// A step of a tour.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// The file, from the root of the project, with `/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Or a folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    /// The line, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// Its title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What to know, in Markdown.
    #[serde(default)]
    pub description: String,
    /// A regular expression that finds the line again when it moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// The rest, kept.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// A tour.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Tour {
    /// The schema.
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Its title.
    #[serde(default)]
    pub title: String,
    /// What it shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Its steps.
    #[serde(default)]
    pub steps: Vec<Step>,
    /// The tour to take first.
    #[serde(rename = "isPrimary", default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<bool>,
    /// The rest, kept.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// A tour of a project, and its file.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Its file, from the root of the project.
    pub path: PathBuf,
    /// The tour, or why it could not be read.
    pub tour: Result<Tour, String>,
}

impl Found {
    /// The title to show: that of the tour, or else the name of its file.
    pub fn title(&self) -> String {
        match &self.tour {
            Ok(t) if !t.title.trim().is_empty() => t.title.clone(),
            _ => self
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }
}

/// The tours of a project: the primary one first, then by title.
pub fn load(root: &Path) -> Vec<Found> {
    let mut found = Vec::new();
    for folder in FOLDERS {
        let Ok(entries) = std::fs::read_dir(root.join(folder)) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "tour"))
            .collect();
        paths.sort();
        for path in paths {
            let tour = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| serde_json::from_str::<Tour>(&text).map_err(|e| e.to_string()));
            let path = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            found.push(Found { path, tour });
        }
    }
    found.sort_by_key(|f| {
        let primary = f.tour.as_ref().is_ok_and(|t| t.primary == Some(true));
        (!primary, f.title().to_lowercase())
    });
    found
}

/// Writes a tour, readable, with its schema.
pub fn save(door: &mut Door, root: &Path, path: &Path, tour: &Tour) -> std::io::Result<()> {
    let mut tour = tour.clone();
    tour.schema.get_or_insert_with(|| SCHEMA.to_owned());
    let mut text = serde_json::to_string_pretty(&tour).map_err(std::io::Error::other)?;
    text.push('\n');
    door.write(&root.join(path), text.as_bytes(), None)
}

/// Where a new tour with this title is written: `.tours/its-title.tour`,
/// with a number when the name is taken. Every system can open it.
pub fn new_path(root: &Path, title: &str) -> PathBuf {
    let mut slug = String::new();
    for c in title.trim().to_lowercase().chars() {
        if c.is_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    let slug = if slug.is_empty() { "tour" } else { slug };
    let slug = vyron_core::paths::usable(slug.to_owned(), "tour");
    let mut path = PathBuf::from(".tours").join(format!("{slug}.tour"));
    let mut n = 2;
    while root.join(&path).exists() {
        path = PathBuf::from(".tours").join(format!("{slug}-{n}.tour"));
        n += 1;
    }
    path
}

/// The pattern that finds a line again: its text, whatever the indent.
pub fn pattern_for(line: &str) -> Option<String> {
    let text = line.trim();
    (!text.is_empty()).then(|| format!(r"^\s*{}", regex::escape(text)))
}

/// The line of a step in the text of its file, from 0: found again by its
/// pattern (the match nearest to where it was), or else where it was.
pub fn locate(step: &Step, text: &str) -> Option<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let was = step.line.map(|l| l.saturating_sub(1));
    if let Some(pattern) = &step.pattern
        && let Ok(re) = regex::Regex::new(pattern)
    {
        let near = was.unwrap_or(0);
        if let Some(found) = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| re.is_match(l))
            .map(|(i, _)| i)
            .min_by_key(|i| i.abs_diff(near))
        {
            return Some(found);
        }
    }
    let was = was?;
    Some(was.min(lines.len().saturating_sub(1)))
}

/// The file of a step, from the root of the project, written with `/`.
pub fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_filesystem::By;

    fn put(root: &Path, path: &Path, tour: &Tour) {
        let mut door = Door::of_project(root, By::Person, None);
        save(&mut door, root, path, tour).unwrap();
        assert!(!door.close().is_empty());
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-tours-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_the_tours_of_codetour_and_keeps_what_it_does_not_know() {
        let root = temp("read");
        std::fs::create_dir_all(root.join(".tours")).unwrap();
        std::fs::create_dir_all(root.join(".vscode/tours")).unwrap();
        std::fs::write(
            root.join(".tours/b.tour"),
            r#"{"$schema": "https://aka.ms/codetour-schema", "title": "Build", "ref": "main",
               "steps": [{"file": "src/main.rs", "line": 3, "description": "The **start**.", "selection": {"start": {"line": 3, "character": 1}}},
                         {"directory": "src", "description": "The code."}]}"#,
        )
        .unwrap();
        std::fs::write(
            root.join(".vscode/tours/a.tour"),
            r#"{"title": "Architecture", "isPrimary": true, "steps": []}"#,
        )
        .unwrap();
        std::fs::write(root.join(".tours/broken.tour"), "{").unwrap();
        std::fs::write(root.join(".tours/notes.txt"), "").unwrap();
        let found = load(&root);
        let titles: Vec<String> = found.iter().map(Found::title).collect();
        assert_eq!(titles, ["Architecture", "broken", "Build"]);
        assert!(found[1].tour.is_err());
        assert_eq!(found[0].path, Path::new(".vscode/tours/a.tour"));
        let build = found[2].tour.clone().unwrap();
        assert_eq!(build.steps[0].line, Some(3));
        assert_eq!(build.steps[1].directory.as_deref(), Some("src"));
        // Written back: what VYRON does not know is still there.
        put(&root, &found[2].path, &build);
        let text = std::fs::read_to_string(root.join(".tours/b.tour")).unwrap();
        assert!(text.contains("\"ref\": \"main\""), "{text}");
        assert!(text.contains("\"selection\""), "{text}");
        assert!(!text.contains("\"pattern\""), "{text}");
        let again: Tour = serde_json::from_str(&text).unwrap();
        assert_eq!(again, build);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn new_tours_get_a_name_of_their_own() {
        let root = temp("new");
        assert_eq!(
            new_path(&root, "  Getting Started!  "),
            Path::new(".tours/getting-started.tour")
        );
        assert_eq!(new_path(&root, "?!"), Path::new(".tours/tour.tour"));
        // Windows keeps these names for its devices: the tour would be lost,
        // and the project could not be cloned there.
        for (title, file) in [
            ("Con", ".tours/tour-con.tour"),
            ("LPT1", ".tours/tour-lpt1.tour"),
            ("Console", ".tours/console.tour"),
        ] {
            assert_eq!(new_path(&root, title), Path::new(file));
        }
        let tour = Tour {
            title: "Getting started".into(),
            ..Tour::default()
        };
        put(&root, Path::new(".tours/getting-started.tour"), &tour);
        assert_eq!(
            new_path(&root, "Getting started"),
            Path::new(".tours/getting-started-2.tour")
        );
        let text = std::fs::read_to_string(root.join(".tours/getting-started.tour")).unwrap();
        assert!(
            text.starts_with("{\n  \"$schema\": \"https://aka.ms/codetour-schema\""),
            "{text}"
        );
        assert_eq!(
            relative(&root, &root.join("src").join("main.rs")),
            "src/main.rs"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn finds_a_step_again_when_its_line_moved() {
        let step = Step {
            line: Some(2),
            pattern: pattern_for("    run(config);"),
            ..Step::default()
        };
        assert_eq!(step.pattern.as_deref(), Some(r"^\s*run\(config\);"));
        assert_eq!(locate(&step, "fn main() {\n    run(config);\n}"), Some(1));
        // Lines came above it.
        assert_eq!(
            locate(&step, "// one\n// two\nfn main() {\n  run(config);\n}"),
            Some(3)
        );
        // Twice: the one nearest to where it was.
        assert_eq!(
            locate(&step, "run(config);\nx\nx\nx\nx\nx\nrun(config);"),
            Some(0)
        );
        // Gone: where it was, in the file.
        assert_eq!(locate(&step, "a\nb\nc"), Some(1));
        assert_eq!(
            locate(
                &Step {
                    line: Some(40),
                    ..Step::default()
                },
                "a\nb"
            ),
            Some(1)
        );
        assert_eq!(locate(&Step::default(), "a"), None);
        assert_eq!(pattern_for("   "), None);
    }
}
