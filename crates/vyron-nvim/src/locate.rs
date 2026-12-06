//! Finding the `nvim` of the user, and what Neovide's own settings say.
//!
//! VYRON looks where Neovide looks, so that both run the same Neovim with
//! the same configuration: the path of the settings, `$NEOVIM_BIN`, the
//! `neovim-bin` of Neovide's `config.toml`, then the `PATH` and the usual
//! install folders (a program started from the Dock or the Start menu does
//! not always get the `PATH` of the shell).

use std::path::{Path, PathBuf};

/// Neovide's `config.toml`: `~/.config/neovide` (or `$XDG_CONFIG_HOME`) on
/// Linux and macOS, `%APPDATA%\neovide` on Windows.
pub fn neovide_config_file() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("neovide").join("config.toml"));
    }
    let base = directories::BaseDirs::new()?;
    if cfg!(windows) {
        Some(base.config_dir().join("neovide").join("config.toml"))
    } else {
        Some(
            base.home_dir()
                .join(".config")
                .join("neovide")
                .join("config.toml"),
        )
    }
}

/// What VYRON takes from Neovide's `config.toml`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NeovideConfig {
    /// `neovim-bin`: the Neovim to run.
    pub neovim_bin: Option<PathBuf>,
    /// `[font] normal`: the font families.
    pub font: Vec<String>,
    /// `[font] size`.
    pub font_size: Option<f32>,
    /// `wsl`: Neovim runs inside WSL (Windows).
    pub wsl: bool,
    /// `idle = false`: draws without stopping, as `--no-idle`.
    pub no_idle: bool,
    /// `theme`: `auto`, `light` or `dark`, for `'background'`.
    pub theme: Option<String>,
}

impl NeovideConfig {
    /// Reads a `config.toml` of Neovide; nothing when it is missing or broken.
    pub fn read(path: &Path) -> NeovideConfig {
        let Ok(text) = std::fs::read_to_string(path) else {
            return NeovideConfig::default();
        };
        NeovideConfig::parse(&text)
    }

    /// Reads the text of a `config.toml` of Neovide.
    pub fn parse(text: &str) -> NeovideConfig {
        let Ok(table) = text.parse::<toml::Table>() else {
            return NeovideConfig::default();
        };
        let font = table.get("font").and_then(|f| f.as_table());
        let families = font
            .and_then(|f| f.get("normal"))
            .map(|n| match n {
                toml::Value::String(s) => vec![s.clone()],
                toml::Value::Array(a) => a
                    .iter()
                    .filter_map(|v| match v {
                        toml::Value::String(s) => Some(s.clone()),
                        toml::Value::Table(t) => t.get("family")?.as_str().map(String::from),
                        _ => None,
                    })
                    .collect(),
                toml::Value::Table(t) => t
                    .get("family")
                    .and_then(|f| f.as_str())
                    .map(|f| vec![f.to_owned()])
                    .unwrap_or_default(),
                _ => Vec::new(),
            })
            .unwrap_or_default();
        NeovideConfig {
            neovim_bin: table
                .get("neovim-bin")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(expand_home),
            font: families,
            font_size: font
                .and_then(|f| f.get("size"))
                .and_then(|s| s.as_float().or_else(|| s.as_integer().map(|i| i as f64)))
                .map(|s| s as f32),
            wsl: table.get("wsl").and_then(|v| v.as_bool()).unwrap_or(false),
            no_idle: table.get("idle").and_then(|v| v.as_bool()) == Some(false),
            theme: table
                .get("theme")
                .and_then(|v| v.as_str())
                .map(|t| t.trim().to_ascii_lowercase())
                .filter(|t| !t.is_empty()),
        }
    }
}

/// `~/x` → the home folder joined with `x`.
pub fn expand_home(path: &str) -> PathBuf {
    let path = path.trim();
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"))
        && let Some(base) = directories::BaseDirs::new()
    {
        return base.home_dir().join(rest);
    }
    PathBuf::from(path)
}

fn program_name() -> &'static str {
    if cfg!(windows) { "nvim.exe" } else { "nvim" }
}

/// The folders where Neovim is often installed, after the `PATH`.
fn usual_folders() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf());
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Ok(root) = std::env::var(var) {
                dirs.push(PathBuf::from(&root).join("Neovim").join("bin"));
                dirs.push(
                    PathBuf::from(&root)
                        .join("Programs")
                        .join("Neovim")
                        .join("bin"),
                );
            }
        }
        if let Some(home) = &home {
            dirs.push(home.join("scoop").join("shims"));
        }
        dirs.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
    } else {
        for d in [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/usr/bin",
            "/snap/bin",
            "/run/current-system/sw/bin",
            "/opt/local/bin",
        ] {
            dirs.push(PathBuf::from(d));
        }
        if let Some(home) = &home {
            for d in [
                ".local/bin",
                "bin",
                ".nix-profile/bin",
                ".cargo/bin",
                ".local/share/bob/nvim-bin",
            ] {
                dirs.push(home.join(d));
            }
        }
    }
    dirs
}

/// The Neovim to run: `configured` if it is not empty, then `$NEOVIM_BIN`,
/// Neovide's `neovim-bin`, the `PATH`, and the usual folders.
pub fn find_program(configured: &str, neovide: &NeovideConfig) -> Option<PathBuf> {
    if !configured.trim().is_empty() {
        return Some(expand_home(configured));
    }
    if let Ok(bin) = std::env::var("NEOVIM_BIN")
        && !bin.trim().is_empty()
    {
        return Some(expand_home(&bin));
    }
    if let Some(bin) = &neovide.neovim_bin {
        return Some(bin.clone());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(usual_folders())
        .map(|d| d.join(program_name()))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_neovide_writes() {
        let c = NeovideConfig::parse(
            "neovim-bin = \"/opt/nvim/bin/nvim\"\nfork = true\n[font]\nnormal = [\"JetBrainsMono Nerd Font\", { family = \"Noto Color Emoji\" }]\nsize = 13\n",
        );
        assert_eq!(c.neovim_bin, Some(PathBuf::from("/opt/nvim/bin/nvim")));
        assert_eq!(c.font, ["JetBrainsMono Nerd Font", "Noto Color Emoji"]);
        assert_eq!(c.font_size, Some(13.0));
        assert!(!c.wsl && !c.no_idle && c.theme.is_none());
        let c = NeovideConfig::parse("wsl = true\nidle = false\ntheme = \"Light\"\n");
        assert!(c.wsl && c.no_idle);
        assert_eq!(c.theme.as_deref(), Some("light"));
        let c = NeovideConfig::parse("[font]\nnormal = \"Iosevka\"\nsize = 14.5\n");
        assert_eq!(
            (c.font, c.font_size),
            (vec!["Iosevka".to_owned()], Some(14.5))
        );
        assert_eq!(NeovideConfig::parse("not toml ["), NeovideConfig::default());
    }

    #[test]
    fn the_setting_comes_first() {
        let n = NeovideConfig {
            neovim_bin: Some("/from/neovide".into()),
            ..Default::default()
        };
        assert_eq!(
            find_program("/my/nvim", &n),
            Some(PathBuf::from("/my/nvim"))
        );
        if std::env::var_os("NEOVIM_BIN").is_none() {
            assert_eq!(find_program(" ", &n), Some(PathBuf::from("/from/neovide")));
        }
    }
}
