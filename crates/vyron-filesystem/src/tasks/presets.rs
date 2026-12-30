//! What a project of C or C++ says of how it is configured, built and tested:
//! the presets of its `CMakePresets.json`, and those of the person in
//! `CMakeUserPresets.json` (cmake.org, `cmake-presets(7)`).

use super::{Group, MAX_PER_FILE, Task, quote};
use crate::made_of::Source;
use serde_json::{Map, Value};
use std::path::{Component, Path, PathBuf};

/// Those of the person, which read those of the project by themselves.
const FILES: [&str; 2] = ["CMakePresets.json", "CMakeUserPresets.json"];

/// The most files read: they include each other.
const MOST_FILES: usize = 40;

/// How far a preset is followed in those it inherits from, and a condition
/// in those it holds.
const DEEP: usize = 20;

/// The largest file read.
const LARGEST: u64 = 2_000_000;

type Preset = Map<String, Value>;

/// The presets of a project, by kind, in the order they are written.
#[derive(Default)]
struct Presets {
    configure: Vec<Preset>,
    build: Vec<Preset>,
    test: Vec<Preset>,
    workflow: Vec<Preset>,
}

/// The tasks of the presets of a project; none when it has none that this
/// computer can use.
pub(super) fn tasks(folder: &Path) -> Vec<Task> {
    let all = Presets::read(folder);
    let place = Place { folder };
    let task = |group, name: &str, first: Vec<String>, command: String| Task {
        first,
        ..Task::new(Source::CMake, group, name, command)
    };
    let usable = |kind: &'static str, of: &Vec<Preset>| -> Vec<(String, Value)> {
        let mut found = Vec::new();
        for preset in of {
            let field = |name| inherited(of, preset, name, 0);
            let name = preset.get("name").and_then(Value::as_str);
            let hidden = preset.get("hidden") == Some(&Value::Bool(true));
            let Some(name) = name.filter(|_| !hidden) else {
                continue;
            };
            let there = place.holds(field("condition").as_ref(), name, 0);
            if there != Some(false) {
                found.push((name.to_owned(), field(kind).unwrap_or(Value::Null)));
            }
        }
        found
    };
    let configure = usable("binaryDir", &all.configure);
    let set = |name: &str| format!("cmake --preset {}", quote(name));
    // One that needs a preset this computer cannot use is not usable either.
    let with = |of: Vec<(String, Value)>| {
        of.into_iter().filter_map(|(name, on)| {
            let on = on.as_str()?.to_owned();
            configure
                .iter()
                .any(|(c, _)| *c == on)
                .then_some((name, on))
        })
    };
    let builds: Vec<_> = with(usable("configurePreset", &all.build)).collect();
    let build_of = |on: &str| -> Option<String> {
        if let Some((name, _)) = builds.iter().find(|(_, one)| one == on) {
            return Some(format!("cmake --build --preset {}", quote(name)));
        }
        let (name, dir) = configure.iter().find(|(name, _)| name == on)?;
        let dir = place.plain(dir.as_str()?, name)?;
        Some(format!("cmake --build {}", quote(&dir)))
    };
    let mut tasks = Vec::new();
    for (name, on) in &builds {
        let command = format!("cmake --build --preset {}", quote(name));
        let title = format!("build · {name}");
        tasks.push(task(Group::Build, &title, vec![set(on)], command));
    }
    // Configured only: it is built where it says.
    for (name, _) in &configure {
        if !builds.iter().any(|(_, on)| on == name)
            && let Some(command) = build_of(name)
        {
            let title = format!("build · {name}");
            tasks.push(task(Group::Build, &title, vec![set(name)], command));
        }
    }
    for (name, on) in with(usable("configurePreset", &all.test)) {
        let first = std::iter::once(set(&on)).chain(build_of(&on)).collect();
        let command = format!("ctest --preset {} --output-on-failure", quote(&name));
        tasks.push(task(Group::Test, &format!("test · {name}"), first, command));
    }
    for (name, _) in &configure {
        let title = format!("configure · {name}");
        tasks.push(task(Group::Other, &title, Vec::new(), set(name)));
    }
    for (name, _) in usable("steps", &all.workflow) {
        let command = format!("cmake --workflow --preset {}", quote(&name));
        let title = format!("workflow · {name}");
        tasks.push(task(Group::Other, &title, Vec::new(), command));
    }
    tasks.truncate(MAX_PER_FILE);
    tasks
}

impl Presets {
    fn read(folder: &Path) -> Presets {
        let mut presets = Presets::default();
        let mut left: Vec<PathBuf> = FILES.iter().rev().map(PathBuf::from).collect();
        let mut seen: Vec<PathBuf> = Vec::new();
        while let Some(file) = left.pop() {
            if seen.contains(&file) || seen.len() == MOST_FILES {
                continue;
            }
            seen.push(file.clone());
            let path = folder.join(&file);
            let fits = |meta: std::fs::Metadata| meta.is_file() && meta.len() <= LARGEST;
            if !path.metadata().is_ok_and(fits) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let Ok(said) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let take = |kind: &str, to: &mut Vec<Preset>| {
                let all = said.get(kind).and_then(Value::as_array);
                to.extend(
                    all.into_iter()
                        .flatten()
                        .filter_map(Value::as_object)
                        .cloned(),
                );
            };
            take("configurePresets", &mut presets.configure);
            take("buildPresets", &mut presets.build);
            take("testPresets", &mut presets.test);
            take("workflowPresets", &mut presets.workflow);
            let others = said.get("include").and_then(Value::as_array);
            let here = file.parent().unwrap_or(Path::new(""));
            let others = others.into_iter().flatten().filter_map(Value::as_str);
            left.extend(others.filter_map(|one| inside(&here.join(one))));
        }
        presets
    }
}

/// A path without its `..`; none when it leaves the project.
fn inside(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => out.push(name),
            Component::CurDir => {}
            Component::ParentDir if out.pop() => {}
            _ => return None,
        }
    }
    Some(out)
}

/// A field of a preset, or of the first of those it inherits from that has
/// it. A null condition is one that always holds, and is not inherited.
fn inherited(all: &[Preset], preset: &Preset, field: &str, deep: usize) -> Option<Value> {
    if let Some(own) = preset.get(field) {
        return (!own.is_null()).then(|| own.clone());
    }
    let parents = match preset.get("inherits")? {
        Value::String(one) => vec![one.as_str()],
        Value::Array(several) => several.iter().filter_map(Value::as_str).collect(),
        _ => return None,
    };
    let named = |name: &str| all.iter().find(|p| p.get("name") == Some(&name.into()));
    let mut parents = parents.into_iter().filter_map(named);
    if deep == DEEP {
        return None;
    }
    parents.find_map(|parent| inherited(all, parent, field, deep + 1))
}

/// The project, for what the presets say with macros.
struct Place<'a> {
    folder: &'a Path,
}

impl Place<'_> {
    /// Whether a condition holds here. None when it hangs on what VYRON does
    /// not know, a variable of the system for one: CMake will tell.
    fn holds(&self, condition: Option<&Value>, name: &str, deep: usize) -> Option<bool> {
        let condition = match condition {
            None => return Some(true),
            Some(Value::Bool(said)) => return Some(*said),
            Some(condition) => condition,
        };
        if deep == DEEP {
            return None;
        }
        let text = |field| self.written(condition.get(field)?.as_str()?, name);
        let list = |field| condition.get(field).and_then(Value::as_array);
        let same = || Some(text("lhs")? == text("rhs")?);
        let is_in = || {
            let wanted = text("string")?;
            let all = list("list")?.iter();
            let all: Option<Vec<String>> =
                all.map(|one| self.written(one.as_str()?, name)).collect();
            Some(all?.contains(&wanted))
        };
        let each = || {
            let all = list("conditions")?.iter();
            Some(
                all.map(|one| self.holds(Some(one), name, deep + 1))
                    .collect::<Vec<_>>(),
            )
        };
        match condition.get("type")?.as_str()? {
            "const" => condition.get("value")?.as_bool(),
            "equals" => same(),
            "notEquals" => same().map(|same| !same),
            "inList" => is_in(),
            "notInList" => is_in().map(|is_in| !is_in),
            "anyOf" => match each()? {
                all if all.contains(&Some(true)) => Some(true),
                all if all.contains(&None) => None,
                _ => Some(false),
            },
            "allOf" => match each()? {
                all if all.contains(&Some(false)) => Some(false),
                all if all.contains(&None) => None,
                _ => Some(true),
            },
            "not" => (self.holds(condition.get("condition"), name, deep + 1)).map(|holds| !holds),
            _ => None,
        }
    }

    /// A text with its macros replaced; none when one is not known.
    fn written(&self, text: &str, name: &str) -> Option<String> {
        let system = match std::env::consts::OS {
            "windows" => "Windows",
            "macos" => "Darwin",
            "linux" => "Linux",
            _ => return None,
        };
        let own = |path: Option<&Path>| Some(path?.to_string_lossy().replace('\\', "/"));
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find('$') {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            let end = rest.find('}')?;
            out.push_str(&match &rest[..=end] {
                "${hostSystemName}" => system.to_owned(),
                "${sourceDir}" => own(Some(self.folder))?,
                "${sourceParentDir}" => own(self.folder.parent())?,
                "${sourceDirName}" => own(self.folder.file_name().map(Path::new))?,
                "${presetName}" => name.to_owned(),
                "${dollar}" => "$".to_owned(),
                _ => return None,
            });
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        Some(out)
    }

    /// Where a preset builds, from the folder of the project.
    fn plain(&self, dir: &str, name: &str) -> Option<String> {
        let dir = match dir.strip_prefix("${sourceDir}/") {
            Some(inside) => inside,
            None => dir,
        };
        self.written(dir, name).filter(|dir| !dir.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("vyron-cmake-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (file, text) in files {
            let file = root.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        root
    }

    fn lines(root: &Path) -> Vec<String> {
        tasks(root)
            .iter()
            .map(|t| format!("{}: {}", t.name, t.line()))
            .collect()
    }

    const PROJECT: &str = r#"{
  "version": 6,
  "include": ["cmake/common.json", "../outside.json", "${sourceDir}/x.json"],
  "configurePresets": [
    {"name": "dev", "inherits": ["base"], "binaryDir": "${sourceDir}/out/${presetName}"},
    {"name": "elsewhere", "inherits": "base", "condition": {"type": "const", "value": false}},
    {"name": "mine", "inherits": "asks", "binaryDir": "$env{HOME}/out"}
  ],
  "buildPresets": [
    {"name": "fast one", "configurePreset": "dev"},
    {"name": "no", "configurePreset": "elsewhere"}
  ],
  "testPresets": [{"name": "all", "configurePreset": "dev"}],
  "workflowPresets": [{"name": "ship", "steps": []}]
}"#;
    const COMMON: &str = r#"{
  "version": 6,
  "include": ["../CMakePresets.json"],
  "configurePresets": [
    {"name": "base", "hidden": true, "generator": "Ninja"},
    {"name": "asks", "hidden": true, "condition": {"type": "equals", "lhs": "$env{X}", "rhs": "1"}}
  ]
}"#;

    #[test]
    fn the_presets_of_a_project_are_its_tasks() {
        let user = r#"{"version": 6, "configurePresets": [{"name": "own", "binaryDir": "own"}]}"#;
        let files = [
            ("CMakePresets.json", PROJECT),
            ("cmake/common.json", COMMON),
            ("CMakeUserPresets.json", user),
        ];
        let root = project("own", &files);
        let fast = quote("fast one");
        assert_eq!(
            lines(&root),
            [
                format!("build · fast one: cmake --preset dev && cmake --build --preset {fast}"),
                "build · own: cmake --preset own && cmake --build own".into(),
                format!(
                    "test · all: cmake --preset dev && cmake --build --preset {fast} && \
                     ctest --preset all --output-on-failure"
                ),
                // The variable of the system is not known: CMake will tell.
                "configure · dev: cmake --preset dev".into(),
                "configure · mine: cmake --preset mine".into(),
                "configure · own: cmake --preset own".into(),
                "workflow · ship: cmake --workflow --preset ship".into(),
            ]
        );
        let _ = std::fs::remove_dir_all(root);
        let none = project("none", &[("CMakePresets.json", "{ not json")]);
        assert!(tasks(&none).is_empty());
        let _ = std::fs::remove_dir_all(none);
    }

    #[test]
    fn a_condition_says_whether_a_preset_is_for_this_computer() {
        let place = Place {
            folder: Path::new("/work/shop"),
        };
        let holds = |text: &str| {
            let said: Value = serde_json::from_str(text).unwrap();
            place.holds(Some(&said), "dev", 0)
        };
        let system =
            r#"{"type":"inList","string":"${hostSystemName}","list":["Linux","Darwin","Windows"]}"#;
        assert_eq!(holds(system), Some(true));
        assert_eq!(holds(&system.replace("inList", "notInList")), Some(false));
        assert_eq!(
            holds(r#"{"type":"equals","lhs":"${presetName}","rhs":"dev"}"#),
            Some(true)
        );
        assert_eq!(
            holds(r#"{"type":"notEquals","lhs":"${sourceDirName}","rhs":"shop"}"#),
            Some(false)
        );
        let unknown = r#"{"type":"equals","lhs":"$env{X}","rhs":"1"}"#;
        assert_eq!(holds(unknown), None);
        assert_eq!(
            holds(&format!(r#"{{"type":"not","condition":{unknown}}}"#)),
            None
        );
        let several = |kind: &str, sure: bool| {
            format!(r#"{{"type":"{kind}","conditions":[{unknown},{sure}]}}"#)
        };
        assert_eq!(holds(&several("anyOf", true)), Some(true));
        assert_eq!(holds(&several("anyOf", false)), None);
        assert_eq!(holds(&several("allOf", false)), Some(false));
        assert_eq!(holds(&several("allOf", true)), None);
        assert_eq!(
            holds(r#"{"type":"matches","string":"a","regex":"b"}"#),
            None
        );
    }

    /// Presets that inherit from each other go nowhere, and stop nothing.
    #[test]
    fn a_round_of_presets_ends() {
        let text = r#"{"version": 3, "include": ["CMakePresets.json"], "configurePresets": [
            {"name": "a", "inherits": ["b", "a"]}, {"name": "b", "inherits": "a"}]}"#;
        let root = project("round", &[("CMakePresets.json", text)]);
        let names: Vec<_> = tasks(&root).into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["configure · a", "configure · b"]);
        let _ = std::fs::remove_dir_all(root);
    }
}
