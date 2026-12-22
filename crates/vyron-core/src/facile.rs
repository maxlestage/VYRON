//! Facile, the web framework of Rythme: its applications are run and
//! tested by `facile`, not by `rythme`, which does not know their words.

use std::path::{Path, PathBuf};

/// Whether the text of an `app.ry` makes an application of Facile: it
/// calls `app(…)`. Any other program may have that file name.
pub fn is_app(text: &str) -> bool {
    text.lines().any(|line| {
        let code = line.split('#').next().unwrap_or_default();
        code.match_indices("app(").any(|(at, _)| {
            !code[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || "_.".contains(c))
        })
    })
}

/// Whether a folder holds an application of Facile.
pub fn is_app_folder(folder: &Path) -> bool {
    std::fs::read_to_string(folder.join("app.ry")).is_ok_and(|text| is_app(&text))
}

/// The folder of the application a file belongs to: the nearest above it,
/// inside `top`.
pub fn app_folder(file: &Path, top: Option<&Path>) -> Option<PathBuf> {
    file.ancestors()
        .skip(1)
        .take_while(|d| top.is_none_or(|top| d.starts_with(top)))
        .find(|d| is_app_folder(d))
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_application_calls_app() {
        assert!(is_app(
            "use \"pages\"\n\napp(\"Shop\")\n  |> on_get(\"/\" home)\n"
        ));
        assert!(is_app("site = app(\"Shop\")\n"));
        assert!(!is_app("fn run_app(x) = x\nrun_app(1)\n"));
        assert!(!is_app("# app(\"Shop\") comes later\nprint(1)\n"));
        assert!(!is_app("store.app(1)\n"));
    }

    #[test]
    fn a_file_belongs_to_the_nearest_application() {
        let top = std::env::temp_dir().join(format!("vyron-facile-{}", std::process::id()));
        let tests = top.join("site/tests");
        std::fs::create_dir_all(&tests).unwrap();
        std::fs::write(top.join("site/app.ry"), "app(\"a\")\n").unwrap();
        let site = Some(top.join("site"));
        assert_eq!(app_folder(&tests.join("a_test.ry"), Some(&top)), site);
        assert_eq!(app_folder(&top.join("site/app.ry"), None), site);
        assert_eq!(app_folder(&top.join("tool.ry"), Some(&top)), None);
        // Not above the project.
        assert_eq!(app_folder(&tests.join("a_test.ry"), Some(&tests)), None);
        std::fs::remove_dir_all(&top).ok();
    }
}
