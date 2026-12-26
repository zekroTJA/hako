//! Settings kept in a workspace's own folder.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::parse_hex;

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

#[cfg(test)]
mod tests {
    use super::*;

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
