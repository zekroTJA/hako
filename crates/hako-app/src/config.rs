//! App settings and the list of workspaces, kept as JSON in the user's config folder
//! (`%APPDATA%\hako\config.json`, `~/.config/hako/config.json`, `~/Library/Application Support/hako`).

use std::path::{Path, PathBuf};

pub use hako_lib::settings::{SpaceIcon, WorkspaceSettings};
pub use hako_lib::theme::{ACCENTS, parse_hex};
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
    /// Legacy: read only to seed a workspace's `.hako/workspace.json`, never written back.
    #[serde(skip_serializing)]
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
    /// Legacy: read only to seed a workspace's `.hako/workspace.json`, never written back.
    #[serde(skip_serializing)]
    pub auto_commit: bool,
    /// Legacy, like `auto_commit`.
    #[serde(skip_serializing)]
    pub auto_commit_delay: u32,
    /// Minutes between background pulls of synced workspaces.
    pub sync_interval: u32,
    /// Open notes in the raw markdown editor instead of live preview.
    pub raw_editor: bool,
    /// The size of the notes' text in points, as set; `text_size` is the one to show.
    pub font_size: f32,
    /// Where new and cloned workspaces go; `None` is `~/Documents/Hako`.
    pub workspace_dir: Option<PathBuf>,
    /// Hotkeys changed from their defaults.
    pub hotkeys: crate::hotkeys::Hotkeys,
    pub sidebar_open: bool,
    /// As dragged; `sidebar_width_in` is the width to show.
    pub sidebar_width: f32,
    /// The version history panel is shown beside the editor.
    pub history_open: bool,
    /// The history preview shows what a version changed (a diff) instead of the version itself.
    pub history_diff: bool,
    /// Look for a newer version when the app starts.
    pub check_updates: bool,
    /// The chat's model (`chat::models`), once one was picked.
    pub chat_model: Option<String>,
    /// The providers of online models (`Provider::id`) that the user agreed to send notes to.
    /// Their API keys are in the system's keychain, never in here.
    pub chat_online: Vec<String>,
    /// Minutes without a question until the chat's model gives its memory back; 0 is never.
    pub chat_unload: u32,
    /// The workspaces the chat uses; the active one until some are picked.
    pub chat_workspaces: Option<Vec<PathBuf>>,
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
            accent: hako_lib::theme::DEFAULT_ACCENT.to_owned(),
            auto_commit: true,
            auto_commit_delay: 300,
            sync_interval: 5,
            raw_editor: false,
            font_size: crate::theme::BODY_SIZE,
            workspace_dir: None,
            hotkeys: crate::hotkeys::Hotkeys::default(),
            sidebar_open: true,
            sidebar_width: 248.0,
            history_open: false,
            history_diff: false,
            check_updates: true,
            chat_model: None,
            chat_online: Vec::new(),
            chat_unload: 10,
            chat_workspaces: None,
            workspaces: Vec::new(),
            open: Vec::new(),
            active: None,
        }
    }
}

impl Config {
    /// A day.
    pub const MAX_CHAT_UNLOAD: u32 = 1440;
    /// Narrower, and the header's buttons crowd out the workspace's name.
    pub const MIN_SIDEBAR: f32 = 180.0;
    pub const MAX_SIDEBAR: f32 = 480.0;
    pub const MIN_FONT: f32 = 10.0;
    pub const MAX_FONT: f32 = 32.0;

    /// The size of the notes' text, whatever is in the file.
    pub fn text_size(&self) -> f32 {
        self.font_size.clamp(Self::MIN_FONT, Self::MAX_FONT)
    }

    /// The next whole size up or down.
    pub fn next_text_size(&self, larger: bool) -> f32 {
        let size = self.text_size();
        let next = if larger { size.floor() + 1.0 } else { size.ceil() - 1.0 };
        next.clamp(Self::MIN_FONT, Self::MAX_FONT)
    }

    /// The widest the sidebar gets in a window `window` points wide: never more than half of it,
    /// so the note keeps its room.
    pub fn max_sidebar(window: f32) -> f32 {
        (window / 2.0).clamp(Self::MIN_SIDEBAR, Self::MAX_SIDEBAR)
    }

    /// The sidebar's width in a window `window` points wide. The configured width stays as it is
    /// when it doesn't fit, and comes back once the window is wide enough.
    pub fn sidebar_width_in(&self, window: f32) -> f32 {
        self.sidebar_width
            .clamp(Self::MIN_SIDEBAR, Self::max_sidebar(window))
    }
}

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

    pub fn workspace_mut(&mut self, path: &Path) -> &mut WorkspaceConfig {
        if let Some(i) = self.workspaces.iter().position(|w| w.path == path) {
            return &mut self.workspaces[i];
        }
        self.workspaces.push(WorkspaceConfig {
            path: path.to_path_buf(),
            ..WorkspaceConfig::default()
        });
        self.workspaces.last_mut().expect("pushed")
    }

    /// Where new workspaces (and clones) go: the chosen folder, else [`Config::default_parent`].
    pub fn workspace_parent(&self) -> PathBuf {
        self.workspace_dir
            .clone()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(Self::default_parent)
    }

    /// The built-in place for new workspaces: `~/Documents/Hako`.
    pub fn default_parent() -> PathBuf {
        dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Hako")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_width_fits_the_window() {
        let mut c = Config::default();
        assert_eq!(c.sidebar_width_in(1180.0), 248.0);
        c.sidebar_width = 480.0;
        assert_eq!(c.sidebar_width_in(1180.0), 480.0);
        assert_eq!(c.sidebar_width_in(640.0), 320.0);
        assert_eq!(c.sidebar_width_in(100.0), Config::MIN_SIDEBAR);
        c.sidebar_width = 0.0;
        assert_eq!(c.sidebar_width_in(1180.0), Config::MIN_SIDEBAR);
    }

    #[test]
    fn text_size_steps_and_limits() {
        let mut c = Config::default();
        assert_eq!(c.text_size(), 15.5);
        assert_eq!(c.next_text_size(true), 16.0);
        assert_eq!(c.next_text_size(false), 15.0);
        c.font_size = 16.0;
        assert_eq!(c.next_text_size(true), 17.0);
        assert_eq!(c.next_text_size(false), 15.0);
        c.font_size = Config::MAX_FONT;
        assert_eq!(c.next_text_size(true), Config::MAX_FONT);
        c.font_size = Config::MIN_FONT;
        assert_eq!(c.next_text_size(false), Config::MIN_FONT);
        c.font_size = 0.0;
        assert_eq!(c.text_size(), Config::MIN_FONT);
    }

    #[test]
    fn config_tolerates_missing_fields() {
        let c: Config =
            serde_json::from_str(r#"{"theme":"dark","workspaces":[{"path":"C:/notes"}]}"#).unwrap();
        assert_eq!(c.theme, ThemeMode::Dark);
        assert!(c.auto_commit);
        assert!(c.check_updates);
        assert_eq!(c.chat_unload, 10);
        assert_eq!(c.font_size, 15.5);
        assert!(c.chat_online.is_empty());
        assert!(c.workspaces[0].auto_sync);
        assert!(!c.history_diff);
        let on = Config {
            history_diff: true,
            ..Config::default()
        };
        let back: Config = serde_json::from_str(&serde_json::to_string(&on).unwrap()).unwrap();
        assert!(back.history_diff, "the diff view choice is saved");
        assert_eq!(c.workspace_parent(), Config::default_parent());
    }

    #[test]
    fn workspace_dir_overrides_the_default_parent() {
        let mut c = Config {
            workspace_dir: Some(PathBuf::from("/data/notes")),
            ..Config::default()
        };
        assert_eq!(c.workspace_parent(), PathBuf::from("/data/notes"));
        c.workspace_dir = Some(PathBuf::new());
        assert_eq!(c.workspace_parent(), Config::default_parent());
    }

    #[test]
    fn legacy_workspace_settings_are_not_written_back() {
        let c: Config = serde_json::from_str(
            r#"{"auto_commit":false,"auto_commit_delay":90,"workspaces":[{"path":"C:/notes","auto_sync":false}]}"#,
        )
        .unwrap();
        assert!(!c.auto_commit);
        assert_eq!(c.auto_commit_delay, 90);
        assert!(!c.workspaces[0].auto_sync);
        let out = serde_json::to_string(&c).unwrap();
        assert!(
            !out.contains("auto_commit") && !out.contains("auto_sync"),
            "{out}"
        );
    }
}
