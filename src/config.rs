//! App settings and the list of workspaces, kept as JSON in the user's config folder
//! (`%APPDATA%\hako\config.json`, `~/.config/hako/config.json`, `~/Library/Application Support/hako`).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceConfig {
    pub path: PathBuf,
    /// Display name; the folder name when empty.
    pub name: String,
    /// The note open when the workspace was last left.
    pub last_note: Option<String>,
    /// Pull and push automatically when a remote is set.
    pub auto_sync: bool,
    /// Folders expanded in the sidebar.
    pub expanded: Vec<String>,
}

impl Default for WorkspaceConfig {
    fn default() -> Self {
        WorkspaceConfig {
            path: PathBuf::new(),
            name: String::new(),
            last_note: None,
            auto_sync: true,
            expanded: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: ThemeMode,
    /// `#rrggbb`.
    pub accent: String,
    pub auto_commit: bool,
    /// Seconds of no editing before changes are committed.
    pub auto_commit_delay: u32,
    /// Minutes between background pulls of synced workspaces.
    pub sync_interval: u32,
    /// Open notes in the raw markdown editor instead of live preview.
    pub raw_editor: bool,
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    /// The version history panel is shown beside the editor.
    pub history_open: bool,
    /// Every workspace known to the switcher, in order.
    pub workspaces: Vec<WorkspaceConfig>,
    /// Paths of workspaces open in the switcher at last quit; reopened on launch.
    pub open: Vec<PathBuf>,
    /// The workspace showing at last quit.
    pub active: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            theme: ThemeMode::System,
            accent: "#7c6cf0".to_owned(),
            auto_commit: true,
            auto_commit_delay: 30,
            sync_interval: 5,
            raw_editor: false,
            sidebar_open: true,
            sidebar_width: 248.0,
            history_open: false,
            workspaces: Vec::new(),
            open: Vec::new(),
            active: None,
        }
    }
}

pub const ACCENTS: [(&str, &str); 8] = [
    ("Iris", "#7c6cf0"),
    ("Ocean", "#2f80ed"),
    ("Teal", "#1aa39a"),
    ("Moss", "#4f9d48"),
    ("Amber", "#d9932b"),
    ("Coral", "#e5604d"),
    ("Rose", "#d6487e"),
    ("Graphite", "#6b7280"),
];

impl Config {
    pub fn path() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("HAKO_CONFIG") {
            return Some(PathBuf::from(p));
        }
        dirs::config_dir().map(|d| d.join("hako").join("config.json"))
    }

    pub fn load() -> Config {
        let Some(path) = Self::path() else {
            return Config::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
            Err(_) => Config::default(),
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, s);
        }
    }

    pub fn workspace(&self, path: &std::path::Path) -> Option<&WorkspaceConfig> {
        self.workspaces.iter().find(|w| w.path == path)
    }

    pub fn workspace_mut(&mut self, path: &std::path::Path) -> &mut WorkspaceConfig {
        if let Some(i) = self.workspaces.iter().position(|w| w.path == path) {
            return &mut self.workspaces[i];
        }
        self.workspaces.push(WorkspaceConfig {
            path: path.to_path_buf(),
            ..WorkspaceConfig::default()
        });
        self.workspaces.last_mut().expect("pushed")
    }

    /// Where new workspaces (and clones) go by default: `~/Documents/Hako`.
    pub fn default_parent() -> PathBuf {
        dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Hako")
    }
}

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_tolerates_missing_fields() {
        let c: Config =
            serde_json::from_str(r#"{"theme":"dark","workspaces":[{"path":"C:/notes"}]}"#).unwrap();
        assert_eq!(c.theme, ThemeMode::Dark);
        assert!(c.auto_commit);
        assert!(c.workspaces[0].auto_sync);
        assert_eq!(parse_hex("#7c6cf0"), Some([0x7c, 0x6c, 0xf0]));
        assert_eq!(parse_hex("nope"), None);
    }
}
