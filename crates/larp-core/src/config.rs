//! Where the user's files live: each from its environment variable, else
//! the default.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::policy::ensure_outside_repo;

#[derive(Debug, Default, Clone)]
pub struct Config {
    /// The user's dump of the title (`LARP_GAME_DIR`).
    pub game_dir: Option<PathBuf>,
    /// Root for all derived data (`LARP_CACHE_DIR`). Always outside the
    /// repository.
    pub cache_dir: PathBuf,
    /// What titles write and must keep, persistent local storage
    /// (`LARP_DATA_DIR`). Never inside the cache, which may be deleted at
    /// any time.
    pub data_dir: PathBuf,
}

impl Config {
    /// Loads configuration from the environment.
    pub fn load() -> Result<Self> {
        let env_path = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let cache_dir = env_path("LARP_CACHE_DIR").map_or_else(|| default_dir("cache"), Ok)?;
        let data_dir = env_path("LARP_DATA_DIR").map_or_else(|| default_dir("data"), Ok)?;
        Ok(Config { game_dir: env_path("LARP_GAME_DIR"), cache_dir, data_dir })
    }

    /// Returns `<cache>/<sub>`, creating it, after checking that it is outside the source tree.
    pub fn cache_subdir(&self, sub: &str) -> Result<PathBuf> {
        subdir(&self.cache_dir, sub)
    }

    /// Returns `<data>/<sub>`, creating it, after checking that it is outside the source tree.
    pub fn data_subdir(&self, sub: &str) -> Result<PathBuf> {
        subdir(&self.data_dir, sub)
    }
}

/// The first valid startup window mode. The legacy variable is consulted only
/// when the current one does not specify a mode; `true` means borderless.
pub fn display_mode_override() -> Option<(&'static str, bool)> {
    display_mode_from(|key| std::env::var(key).ok())
}

fn display_mode_from(value: impl Fn(&str) -> Option<String>) -> Option<(&'static str, bool)> {
    ["LARP_DISPLAY_MODE", "DARNER_DISPLAY_MODE"].into_iter().find_map(|key| {
        match value(key)?.trim().to_ascii_lowercase().as_str() {
            "windowed" | "window" | "0" => Some((key, false)),
            "borderless" | "borderless-fullscreen" | "borderless_fullscreen" | "fullscreen" | "exclusive" | "1" => Some((key, true)),
            _ => None,
        }
    })
}

#[cfg(test)]
mod display_tests {
    use super::display_mode_from;

    #[test]
    fn display_override_uses_the_first_valid_value() {
        let mode = |current: Option<&str>, legacy: Option<&str>| {
            display_mode_from(|key| {
                (if key == "LARP_DISPLAY_MODE" { current } else { legacy }).map(str::to_owned)
            })
        };
        assert_eq!(mode(Some(" WINDOWED "), Some("fullscreen")), Some(("LARP_DISPLAY_MODE", false)));
        assert_eq!(mode(Some("borderless"), Some("windowed")), Some(("LARP_DISPLAY_MODE", true)));
        assert_eq!(mode(None, Some(" Windowed ")), Some(("DARNER_DISPLAY_MODE", false)));
        assert_eq!(mode(Some("  "), Some(" EXCLUSIVE ")), Some(("DARNER_DISPLAY_MODE", true)));
        assert_eq!(mode(Some("other"), Some("borderless_fullscreen")), Some(("DARNER_DISPLAY_MODE", true)));
        assert_eq!(mode(Some("0"), Some("1")), Some(("LARP_DISPLAY_MODE", false)));
        assert_eq!(mode(None, None), None);
        assert_eq!(mode(Some(""), Some("other")), None);
    }
}

fn subdir(root: &Path, sub: &str) -> Result<PathBuf> {
    let dir = root.join(sub);
    ensure_outside_repo(&dir)?;
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

/// `%LOCALAPPDATA%/larp/<name>` (elsewhere the XDG or home cache).
fn default_dir(name: &str) -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CACHE_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .context("cannot determine a user directory; set LARP_CACHE_DIR and LARP_DATA_DIR")?;
    Ok(base.join("larp").join(name))
}
