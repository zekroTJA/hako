//! A workspace's trash: deleted notes kept in `.hako/trash` until they're restored, deleted for
//! good, or older than the workspace's `trash_days`.
//!
//! Each note is two files: `<id>.md`, the note exactly as it was, and `<id>.json`, where it was,
//! its title and when it was deleted. Separate files per note keep syncs between machines from
//! conflicting over one shared index.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::WorkspaceSettings;
use crate::note::slugify;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrashItem {
    /// The file stem of both files in the trash folder.
    #[serde(skip)]
    pub id: String,
    /// Where the note was in the workspace (`folder/note.md`).
    pub rel: String,
    pub title: String,
    /// Unix seconds.
    pub deleted: u64,
}

pub fn dir(root: &Path) -> PathBuf {
    WorkspaceSettings::dir(root).join("trash")
}

fn note_path(root: &Path, id: &str) -> PathBuf {
    dir(root).join(format!("{id}.md"))
}

fn meta_path(root: &Path, id: &str) -> PathBuf {
    dir(root).join(format!("{id}.json"))
}

/// Ids name files, so only plain ones (as `put` makes them) are accepted.
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Puts the note at `rel` (with text `content`) in the trash. The caller removes the original.
pub fn put(root: &Path, rel: &str, title: &str, content: &str, now: u64) -> io::Result<TrashItem> {
    let d = dir(root);
    fs::create_dir_all(&d)?;
    let stem = rel
        .rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md");
    let slug = slugify(stem);
    let base = format!("{now}-{}", if slug.is_empty() { "note" } else { &slug });
    let mut id = base.clone();
    let mut n = 2;
    while note_path(root, &id).exists() || meta_path(root, &id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    let item = TrashItem {
        id: id.clone(),
        rel: rel.to_owned(),
        title: title.to_owned(),
        deleted: now,
    };
    fs::write(note_path(root, &id), content)?;
    let json = serde_json::to_string_pretty(&item).map_err(io::Error::other)?;
    fs::write(meta_path(root, &id), json + "\n")?;
    Ok(item)
}

/// Everything in the trash, most recently deleted first. Entries missing either file are skipped.
pub fn list(root: &Path) -> Vec<TrashItem> {
    let Ok(rd) = fs::read_dir(dir(root)) else {
        return Vec::new();
    };
    let mut items: Vec<TrashItem> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".json")?.to_owned();
            if !valid_id(&id) || !note_path(root, &id).is_file() {
                return None;
            }
            let mut item: TrashItem =
                serde_json::from_str(&fs::read_to_string(e.path()).ok()?).ok()?;
            item.id = id;
            Some(item)
        })
        .collect();
    items.sort_by(|a, b| b.deleted.cmp(&a.deleted).then_with(|| a.id.cmp(&b.id)));
    items
}

/// The trashed note's text, exactly as it was.
pub fn read(root: &Path, id: &str) -> io::Result<String> {
    if !valid_id(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad trash id"));
    }
    fs::read_to_string(note_path(root, id))
}

/// Deletes a trashed note for good.
pub fn remove(root: &Path, id: &str) -> io::Result<()> {
    if !valid_id(id) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad trash id"));
    }
    for p in [note_path(root, id), meta_path(root, id)] {
        match fs::remove_file(p) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Deletes notes trashed more than `days` days before `now`; `days == 0` keeps everything.
/// Returns how many were removed.
pub fn purge(root: &Path, days: u32, now: u64) -> usize {
    if days == 0 {
        return 0;
    }
    let cutoff = now.saturating_sub(days as u64 * 86_400);
    list(root)
        .into_iter()
        .filter(|i| i.deleted < cutoff)
        .filter(|i| remove(root, &i.id).is_ok())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_list_read_remove() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        assert!(list(root).is_empty());
        let a = put(
            root,
            "notes/ideas.md",
            "Ideas",
            "---\ntitle: Ideas\n---\nhi\n",
            100,
        )
        .unwrap();
        let b = put(root, "ideas.md", "Ideas", "other", 100).unwrap();
        assert_ne!(a.id, b.id, "same name and second get distinct ids");
        let c = put(root, "x.md", "X", "x", 200).unwrap();
        let ids: Vec<_> = list(root).into_iter().map(|i| i.id).collect();
        assert_eq!(ids[0], c.id, "newest first");
        assert_eq!(ids.len(), 3);
        assert_eq!(read(root, &a.id).unwrap(), "---\ntitle: Ideas\n---\nhi\n");
        assert_eq!(
            list(root).iter().find(|i| i.id == a.id).unwrap().rel,
            "notes/ideas.md"
        );
        remove(root, &a.id).unwrap();
        assert_eq!(list(root).len(), 2);
        assert!(read(root, "../workspace").is_err());
    }

    #[test]
    fn purge_removes_only_old_notes() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let day = 86_400;
        let now = 100 * day;
        put(root, "old.md", "Old", "o", now - 31 * day).unwrap();
        put(root, "new.md", "New", "n", now - 2 * day).unwrap();
        assert_eq!(purge(root, 0, now), 0, "0 keeps everything");
        assert_eq!(purge(root, 30, now), 1);
        let left: Vec<_> = list(root).into_iter().map(|i| i.rel).collect();
        assert_eq!(left, ["new.md"]);
    }
}
