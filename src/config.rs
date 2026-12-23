//! Small JSON config stored next to the WebView2 profile.
//!
//! Windows: `%APPDATA%\Hare\config.json`
//! Every field has a default so old or hand-edited files keep working.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use directories::BaseDirs;
use serde::{Deserialize, Serialize};

use crate::address::START_PAGE;

pub const DEFAULT_SEARCH: &str = "https://duckduckgo.com/?q=";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub window_width: f64,
    pub window_height: f64,
    pub maximized: bool,
    pub homepage: String,
    pub search_engine: String,
    pub zoom: f64,
    /// Windows 11 Mica backdrop behind the title bar. Turn off on very slow VMs.
    pub mica: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            window_width: 1100.0,
            window_height: 760.0,
            maximized: false,
            homepage: START_PAGE.to_string(),
            search_engine: DEFAULT_SEARCH.to_string(),
            zoom: 1.0,
            mica: true,
        }
    }
}

impl Config {
    /// Directory holding config and the WebView2 profile.
    pub fn dir() -> Option<PathBuf> {
        BaseDirs::new().map(|dirs| dirs.config_dir().join("Hare"))
    }

    /// WebView2 profile/cache: local app data, not roaming.
    pub fn webview_dir() -> Option<PathBuf> {
        BaseDirs::new().map(|dirs| dirs.data_local_dir().join("Hare").join("WebView2"))
    }

    pub fn load() -> Self {
        match Self::dir() {
            Some(dir) => Self::load_from(&dir),
            None => Self::default(),
        }
    }

    pub fn load_from(dir: &Path) -> Self {
        let Ok(text) = fs::read_to_string(dir.join("config.json")) else {
            return Self::default();
        };
        let config: Self = serde_json::from_str(&text).unwrap_or_default();
        config.sanitized()
    }

    pub fn save(&self) -> io::Result<()> {
        match Self::dir() {
            Some(dir) => self.save_to(&dir),
            None => Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no config directory available",
            )),
        }
    }

    pub fn save_to(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let path = dir.join("config.json");
        let tmp = dir.join("config.json.tmp");
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        fs::write(&tmp, text)?;
        fs::rename(tmp, path)
    }

    /// Clamp hand-edited or corrupt values into something usable.
    pub fn sanitized(mut self) -> Self {
        self.window_width = if self.window_width.is_finite() {
            self.window_width.clamp(480.0, 10_000.0)
        } else {
            1100.0
        };
        self.window_height = if self.window_height.is_finite() {
            self.window_height.clamp(360.0, 10_000.0)
        } else {
            760.0
        };
        self.zoom = if self.zoom.is_finite() {
            self.zoom.clamp(0.5, 2.0)
        } else {
            1.0
        };
        self.homepage = self.homepage.trim().to_string();
        if self.homepage.is_empty() {
            self.homepage = START_PAGE.to_string();
        }
        self.search_engine = self.search_engine.trim().to_string();
        if !self.search_engine.starts_with("http://") && !self.search_engine.starts_with("https://")
        {
            self.search_engine = DEFAULT_SEARCH.to_string();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let config = Config::default();
        assert_eq!(config.homepage, START_PAGE);
        assert!(config.search_engine.starts_with("https://"));
        assert_eq!(config.zoom, 1.0);
    }

    #[test]
    fn roundtrips_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            window_width: 900.0,
            zoom: 1.25,
            ..Config::default()
        };
        config.save_to(dir.path()).unwrap();

        let loaded = Config::load_from(dir.path());
        assert_eq!(loaded, config);
    }

    #[test]
    fn missing_or_broken_file_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Config::load_from(dir.path()), Config::default());

        fs::write(dir.path().join("config.json"), "{ not json").unwrap();
        assert_eq!(Config::load_from(dir.path()), Config::default());
    }

    #[test]
    fn partial_json_uses_defaults() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("config.json"), r#"{"zoom": 1.5}"#).unwrap();
        let loaded = Config::load_from(dir.path());
        assert_eq!(loaded.zoom, 1.5);
        assert_eq!(loaded.homepage, START_PAGE);
    }

    #[test]
    fn sanitizes_bad_values() {
        let config = Config {
            window_width: f64::NAN,
            window_height: -4.0,
            homepage: "   ".into(),
            search_engine: "javascript:alert(1)".into(),
            zoom: 99.0,
            ..Config::default()
        }
        .sanitized();

        assert_eq!(config.window_width, 1100.0);
        assert_eq!(config.window_height, 360.0);
        assert_eq!(config.homepage, START_PAGE);
        assert_eq!(config.search_engine, DEFAULT_SEARCH);
        assert_eq!(config.zoom, 2.0);
    }
}
