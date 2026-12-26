//! App settings and the list of workspaces, kept as JSON in the user's config folder
//! (`%APPDATA%\hako\config.json`, `~/.config/hako/config.json`, `~/Library/Application Support/hako`).

use std::path::{Path, PathBuf};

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
            auto_commit_delay: 300,
            sync_interval: 5,
            raw_editor: false,
            workspace_dir: None,
            hotkeys: crate::hotkeys::Hotkeys::default(),
            sidebar_open: true,
            sidebar_width: 248.0,
            history_open: false,
            history_diff: false,
            check_updates: true,
            workspaces: Vec::new(),
            open: Vec::new(),
            active: None,
        }
    }
}

impl Config {
    /// Narrower, and the header's buttons crowd out the workspace's name.
    pub const MIN_SIDEBAR: f32 = 180.0;
    pub const MAX_SIDEBAR: f32 = 480.0;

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

/// Settings that belong to one workspace, kept in `<workspace>/.hako/workspace.json` so they
/// travel with the folder (and its git repository).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceSettings {
    /// Commit changes to git after editing stops, and when Hako closes.
    pub auto_commit: bool,
    /// Seconds of no editing before changes are committed.
    pub auto_commit_delay: u32,
    /// Pull and push automatically when a remote is set.
    pub auto_sync: bool,
    /// The workspace's badge in the rail; its initials when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<SpaceIcon>,
    /// Days a deleted note stays in the trash before it's removed for good; 0 keeps it.
    pub trash_days: u32,
    /// The badge's background, `#rrggbb`; a colour picked from the folder path when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// What a workspace's rail badge shows instead of its initials.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum SpaceIcon {
    /// An emoji (or a couple of characters).
    Emoji(String),
    /// An image file in the workspace's `.hako` folder, by file name.
    Image(String),
}

impl Default for WorkspaceSettings {
    fn default() -> Self {
        WorkspaceSettings {
            auto_commit: true,
            auto_commit_delay: 300,
            auto_sync: true,
            icon: None,
            color: None,
            trash_days: 30,
        }
    }
}

impl WorkspaceSettings {
    pub const MIN_DELAY: u32 = 3;
    pub const MAX_DELAY: u32 = 3600;

    pub fn dir(root: &Path) -> PathBuf {
        root.join(".hako")
    }

    pub fn path(root: &Path) -> PathBuf {
        Self::dir(root).join("workspace.json")
    }

    /// The icon image's path, when the icon is an image. Only a bare file name inside `.hako`
    /// counts, so a hand-edited settings file can't point elsewhere.
    pub fn icon_path(&self, root: &Path) -> Option<PathBuf> {
        let Some(SpaceIcon::Image(name)) = &self.icon else {
            return None;
        };
        let name = Path::new(name);
        let bare = name.file_name().is_some_and(|f| f == name.as_os_str());
        bare.then(|| Self::dir(root).join(name))
    }

    /// The workspace's settings, or `None` when it has no settings file yet. A file that
    /// doesn't parse gives the defaults (missing fields take theirs).
    pub fn load(root: &Path) -> Option<WorkspaceSettings> {
        let s = std::fs::read_to_string(Self::path(root)).ok()?;
        Some(serde_json::from_str(&s).unwrap_or_default())
    }

    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        let path = Self::path(root);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut s = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        s.push('\n');
        std::fs::write(path, s)
    }

    /// The badge colour, when one is set and valid.
    pub fn color(&self) -> Option<[u8; 3]> {
        self.color.as_deref().and_then(parse_hex)
    }

    /// The commit delay in seconds, clamped to what the app accepts.
    pub fn delay(&self) -> f64 {
        self.auto_commit_delay
            .clamp(Self::MIN_DELAY, Self::MAX_DELAY) as f64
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
    fn config_tolerates_missing_fields() {
        let c: Config =
            serde_json::from_str(r#"{"theme":"dark","workspaces":[{"path":"C:/notes"}]}"#).unwrap();
        assert_eq!(c.theme, ThemeMode::Dark);
        assert!(c.auto_commit);
        assert!(c.check_updates);
        assert!(c.workspaces[0].auto_sync);
        assert_eq!(parse_hex("#7c6cf0"), Some([0x7c, 0x6c, 0xf0]));
        assert_eq!(parse_hex("nope"), None);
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

    #[test]
    fn workspace_settings_round_trip() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(WorkspaceSettings::load(d.path()), None);
        let w = WorkspaceSettings {
            auto_commit: false,
            auto_commit_delay: 120,
            auto_sync: false,
            icon: Some(SpaceIcon::Emoji("📓".into())),
            color: Some("#d9932b".into()),
            trash_days: 7,
        };
        w.save(d.path()).unwrap();
        assert!(d.path().join(".hako/workspace.json").is_file());
        assert_eq!(WorkspaceSettings::load(d.path()), Some(w));
        std::fs::write(WorkspaceSettings::path(d.path()), r#"{"auto_sync":false}"#).unwrap();
        let partial = WorkspaceSettings::load(d.path()).unwrap();
        assert!(partial.auto_commit && !partial.auto_sync);
        assert_eq!(partial.auto_commit_delay, 300);
        assert_eq!(partial.icon, None);
        assert_eq!(partial.color(), None);
        assert_eq!(partial.trash_days, 30);
        let coloured = WorkspaceSettings {
            color: Some("#1aa39a".into()),
            ..WorkspaceSettings::default()
        };
        assert_eq!(coloured.color(), Some([0x1a, 0xa3, 0x9a]));
    }

    #[test]
    fn icon_images_stay_inside_the_hako_folder() {
        let root = Path::new("/notes");
        let with = |name: &str| WorkspaceSettings {
            icon: Some(SpaceIcon::Image(name.into())),
            ..WorkspaceSettings::default()
        };
        assert_eq!(
            with("icon.png").icon_path(root),
            Some(root.join(".hako").join("icon.png"))
        );
        assert_eq!(with("../secret.png").icon_path(root), None);
        assert_eq!(with("/etc/x.png").icon_path(root), None);
        let json = serde_json::to_string(&with("icon.png")).unwrap();
        assert!(
            json.contains(r#""icon":{"kind":"image","value":"icon.png"}"#),
            "{json}"
        );
    }
}
