//! User preferences (%APPDATA%\FOMD\settings.json). Tiny and optional.

use crate::types::{Grouping, Mode};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub grouping: Grouping,
    /// Allow FOMD to move items on the shared Public desktop. Off unless the user opts in.
    pub allow_public_desktop: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { mode: Mode::Shortcuts, grouping: Grouping::Automatic, allow_public_desktop: false }
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Settings {
        std::fs::read(dir.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let tmp = dir.join("settings.json.tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(tmp, dir.join("settings.json"));
            }
        }
    }
}
