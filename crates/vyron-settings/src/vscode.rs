//! The settings of Visual Studio Code, read as a layer of VYRON's.
//!
//! VYRON reads the `settings.json` of the user (and the
//! `.vscode/settings.json` of a project) and takes from it what it knows:
//! the same file configures both editors. The file is never written.
//!
//! | Visual Studio Code | VYRON |
//! |---|---|
//! | `editor.tabSize` | `editor.tab_size` |
//! | `editor.insertSpaces` | `editor.insert_spaces` |
//! | `editor.fontSize` | `appearance.editor_font_size` |
//! | `editor.lineNumbers` | `editor.line_numbers` (`"off"` hides them) |
//! | `editor.renderLineHighlight` | `editor.highlight_current_line` (`"none"`) |
//! | `editor.cursorBlinking` | `editor.cursor_blink` (`"solid"` stops it) |
//! | `editor.minimap.enabled` | `editor.minimap` |
//! | `editor.guides.indentation` | `editor.indent_guides` |
//! | `editor.cursorSmoothCaretAnimation` | `editor.smooth_caret` (`"off"` stops it) |
//! | `files.exclude` | `files.exclude` (`**/` is dropped) |
//! | `files.insertFinalNewline` | `files.insert_final_newline` |
//! | `files.trimTrailingWhitespace` | `files.trim_trailing_whitespace` |
//! | `explorer.fileNesting.enabled` | `explorer.file_nesting.enabled` |
//! | `explorer.fileNesting.expand` | `explorer.file_nesting.expand` |
//! | `explorer.fileNesting.patterns` | `explorer.file_nesting.patterns` |
//! | `window.zoomLevel` | `appearance.ui_scale` (×1.2 per level) |
//! | `workbench.colorTheme` | `appearance.theme` (light or dark) |

use serde_json::Value;
use std::path::{Path, PathBuf};

/// The `settings.json` of the user, where Visual Studio Code keeps it:
/// `~/.config/Code/User` on Linux, `~/Library/Application Support/Code/User`
/// on macOS, `%APPDATA%\Code\User` on Windows. VSCodium and Code - OSS
/// are looked for too.
pub fn user_file() -> Option<PathBuf> {
    let base = directories::BaseDirs::new()?;
    ["Code", "Code - OSS", "VSCodium", "Code - Insiders"]
        .iter()
        .map(|app| {
            base.config_dir()
                .join(app)
                .join("User")
                .join("settings.json")
        })
        .find(|p| p.is_file())
}

/// The `.vscode/settings.json` of a project.
pub fn project_file(project: &Path) -> PathBuf {
    project.join(".vscode").join("settings.json")
}

/// Removes the comments and the trailing commas that Visual Studio Code
/// allows in its JSON.
pub fn strip_jsonc(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '"' => {
                out.push(c);
                i += 1;
                while i < chars.len() {
                    out.push(chars[i]);
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        out.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                    i += 1;
                    if chars[i - 1] == '"' {
                        break;
                    }
                }
            }
            '/' if chars.get(i + 1) == Some(&'/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '/' if chars.get(i + 1) == Some(&'*') => {
                i += 2;
                while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i += 2;
            }
            ',' => {
                let mut j = i + 1;
                // Skip what follows, comments included, to see if the comma closes nothing.
                loop {
                    while j < chars.len() && chars[j].is_whitespace() {
                        j += 1;
                    }
                    if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'/') {
                        while j < chars.len() && chars[j] != '\n' {
                            j += 1;
                        }
                    } else if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'*') {
                        j += 2;
                        while j < chars.len()
                            && !(chars[j] == '*' && chars.get(j + 1) == Some(&'/'))
                        {
                            j += 1;
                        }
                        j += 2;
                    } else {
                        break;
                    }
                }
                if !matches!(chars.get(j), Some('}') | Some(']')) {
                    out.push(c);
                }
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn set(layer: &mut toml::Table, path: &[&str], value: toml::Value) {
    let (last, tables) = path.split_last().expect("a path has a name");
    let mut table = layer;
    for name in tables {
        table = table
            .entry(name.to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
            .as_table_mut()
            .expect("settings tables are tables");
    }
    table.insert(last.to_string(), value);
}

fn get<'a>(table: &'a toml::Table, path: &[&str]) -> Option<&'a toml::Value> {
    let (last, tables) = path.split_last()?;
    let mut table = table;
    for name in tables {
        table = table.get(*name)?.as_table()?;
    }
    table.get(*last)
}

/// The settings of a Visual Studio Code `settings.json`, as a layer to
/// write over `current` (the settings so far: `files.exclude` adds to them).
/// Keys VYRON does not know are left out; returns how many were taken.
pub fn to_layer(text: &str, current: &toml::Table) -> Result<(toml::Table, usize), String> {
    let json: Value = serde_json::from_str(&strip_jsonc(text)).map_err(|e| e.to_string())?;
    let Value::Object(map) = json else {
        return Err("the settings must be an object: { … }".into());
    };
    let mut layer = toml::Table::new();
    let mut taken = 0;
    for (key, value) in &map {
        let done = match (key.as_str(), value) {
            ("editor.tabSize", Value::Number(n)) => n.as_i64().is_some_and(|n| {
                set(&mut layer, &["editor", "tab_size"], n.into());
                true
            }),
            ("editor.insertSpaces", Value::Bool(b)) => {
                set(&mut layer, &["editor", "insert_spaces"], (*b).into());
                true
            }
            ("editor.fontSize", Value::Number(n)) => n.as_f64().is_some_and(|n| {
                set(&mut layer, &["appearance", "editor_font_size"], n.into());
                true
            }),
            ("editor.lineNumbers", Value::String(s)) => {
                set(&mut layer, &["editor", "line_numbers"], (s != "off").into());
                true
            }
            ("editor.renderLineHighlight", Value::String(s)) => {
                let on = s != "none" && s != "gutter";
                set(&mut layer, &["editor", "highlight_current_line"], on.into());
                true
            }
            ("editor.cursorBlinking", Value::String(s)) => {
                set(
                    &mut layer,
                    &["editor", "cursor_blink"],
                    (s != "solid").into(),
                );
                true
            }
            ("editor.minimap.enabled", Value::Bool(b)) => {
                set(&mut layer, &["editor", "minimap"], (*b).into());
                true
            }
            ("editor.guides.indentation", Value::Bool(b)) => {
                set(&mut layer, &["editor", "indent_guides"], (*b).into());
                true
            }
            ("editor.cursorSmoothCaretAnimation", Value::String(s)) => {
                set(&mut layer, &["editor", "smooth_caret"], (s != "off").into());
                true
            }
            ("files.insertFinalNewline", Value::Bool(b)) => {
                set(&mut layer, &["files", "insert_final_newline"], (*b).into());
                true
            }
            ("files.trimTrailingWhitespace", Value::Bool(b)) => {
                set(
                    &mut layer,
                    &["files", "trim_trailing_whitespace"],
                    (*b).into(),
                );
                true
            }
            ("files.exclude", Value::Object(globs)) => {
                let mut names: Vec<String> = get(current, &["files", "exclude"])
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                for (glob, on) in globs {
                    let name = glob.trim_start_matches("**/").trim_end_matches("/**");
                    // VYRON hides names, not paths.
                    if name.is_empty() || name.contains('/') {
                        continue;
                    }
                    let on = on.as_bool().unwrap_or(true);
                    names.retain(|n| n != name);
                    if on {
                        names.push(name.to_owned());
                    }
                }
                let list = names.into_iter().map(toml::Value::from).collect::<Vec<_>>();
                set(&mut layer, &["files", "exclude"], toml::Value::Array(list));
                true
            }
            ("explorer.fileNesting.enabled", Value::Bool(b)) => {
                set(
                    &mut layer,
                    &["explorer", "file_nesting", "enabled"],
                    (*b).into(),
                );
                true
            }
            ("explorer.fileNesting.expand", Value::Bool(b)) => {
                set(
                    &mut layer,
                    &["explorer", "file_nesting", "expand"],
                    (*b).into(),
                );
                true
            }
            ("explorer.fileNesting.patterns", Value::Object(patterns)) => {
                let table: toml::Table = patterns
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), toml::Value::from(v.as_str()?))))
                    .collect();
                set(
                    &mut layer,
                    &["explorer", "file_nesting", "patterns"],
                    toml::Value::Table(table),
                );
                true
            }
            ("window.zoomLevel", Value::Number(n)) => n.as_f64().is_some_and(|level| {
                let scale = (1.2f64.powf(level) * 100.0).round() / 100.0;
                set(
                    &mut layer,
                    &["appearance", "ui_scale"],
                    scale.clamp(0.5, 3.0).into(),
                );
                true
            }),
            ("workbench.colorTheme", Value::String(name)) => {
                let light = name.to_lowercase().contains("light");
                let key = if light { "light_theme" } else { "dark_theme" };
                let theme = get(current, &["appearance", key])
                    .and_then(|v| v.as_str())
                    .unwrap_or(if light { "VYRON Light" } else { "VYRON Dark" })
                    .to_owned();
                set(&mut layer, &["appearance", "theme"], theme.into());
                true
            }
            _ => false,
        };
        if done {
            taken += 1;
        }
    }
    Ok((layer, taken))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_and_trailing_commas_are_removed() {
        let text = r#"{
            // a comment
            "a": "http://x // not a comment", /* block */
            "b": [1, 2, ],
            "c": "quote \" and /* not a comment */",
        }"#;
        let v: Value = serde_json::from_str(&strip_jsonc(text)).unwrap();
        assert_eq!(v["a"], "http://x // not a comment");
        assert_eq!(v["b"], serde_json::json!([1, 2]));
        assert_eq!(v["c"], "quote \" and /* not a comment */");
    }

    #[test]
    fn the_settings_vyron_knows_are_taken() {
        let current: toml::Table = toml::from_str(
            "[files]\nexclude = [\".git\", \"target\"]\n[appearance]\nlight_theme = \"Paper\"\n",
        )
        .unwrap();
        let text = r#"{
          "editor.tabSize": 2,
          "editor.fontSize": 15.5,
          "editor.lineNumbers": "off",
          "editor.cursorBlinking": "solid",
          "editor.minimap.enabled": false,
          "files.exclude": { "**/.git": false, "**/dist": true, "a/b": true },
          "explorer.fileNesting.enabled": true,
          "explorer.fileNesting.expand": false,
          "explorer.fileNesting.patterns": {
            "*.ts": "${capture}.js, ${capture}.d.ts, ${capture}.js.map",
            "package.json": "package-lock.json, yarn.lock, pnpm-lock.yaml",
          },
          "window.zoomLevel": 1,
          "workbench.colorTheme": "Default Light Modern",
          "git.enableSmartCommit": true,
          "[rust]": { "editor.tabSize": 4 }
        }"#;
        let (layer, taken) = to_layer(text, &current).unwrap();
        assert_eq!(taken, 11);
        let t = |p: &[&str]| get(&layer, p).cloned().unwrap();
        assert_eq!(t(&["editor", "minimap"]).as_bool(), Some(false));
        assert_eq!(t(&["editor", "tab_size"]).as_integer(), Some(2));
        assert_eq!(
            t(&["appearance", "editor_font_size"]).as_float(),
            Some(15.5)
        );
        assert_eq!(t(&["editor", "line_numbers"]).as_bool(), Some(false));
        assert_eq!(t(&["editor", "cursor_blink"]).as_bool(), Some(false));
        let exclude: Vec<_> = t(&["files", "exclude"])
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(exclude, ["target", "dist"]);
        assert_eq!(
            t(&["explorer", "file_nesting", "patterns"])
                .get("package.json")
                .and_then(|v| v.as_str()),
            Some("package-lock.json, yarn.lock, pnpm-lock.yaml")
        );
        assert_eq!(t(&["appearance", "ui_scale"]).as_float(), Some(1.2));
        assert_eq!(t(&["appearance", "theme"]).as_str(), Some("Paper"));
    }

    #[test]
    fn a_broken_file_is_an_error() {
        assert!(to_layer("{ \"a\": }", &toml::Table::new()).is_err());
        assert!(to_layer("[1]", &toml::Table::new()).is_err());
    }
}
