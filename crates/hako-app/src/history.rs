//! The open note's version history: listing its commits, previewing an old version read-only,
//! and restoring one (as a new commit, so restoring can itself be undone).

use std::path::Path;

use rune::Tx;

use crate::app::{App, Editor, Main, resolve_embeds};
use crate::git::{Job, Revision};
use crate::note::{self, NoteFile};

impl App {
    pub fn toggle_history(&mut self) {
        self.cfg.history_open = !self.cfg.history_open;
        if self.cfg.history_open {
            self.history.stale = true;
        } else {
            self.close_preview();
        }
        self.save_config();
    }

    /// Back to editing the current version.
    pub fn close_preview(&mut self) {
        self.history.selected = None;
        self.history.preview = None;
        self.history.base = None;
    }

    /// The version listed before the picked one (the next older commit), if there is one.
    fn base_rev(&self) -> Option<&Revision> {
        let h = self.history.selected.as_ref()?;
        let i = self.history.revs.iter().position(|r| &r.hash == h)?;
        self.history.revs.get(i + 1)
    }

    /// The text of the version before the picked one, to diff against, once loaded.
    pub fn diff_base(&self) -> Option<&str> {
        let (of, text) = self.history.base.as_ref()?;
        (self.history.selected.as_ref() == Some(of)).then_some(text.as_str())
    }

    /// The old version shown instead of the editor, if one is picked (and still belongs to the
    /// open note).
    pub fn preview(&self) -> Option<&Editor> {
        let p = self.history.preview.as_ref()?;
        (self.cfg.history_open && self.main == Main::Editor && self.editor.as_ref()?.rel == p.rel)
            .then_some(p)
    }

    /// The revision picked in the list.
    pub fn selected_rev(&self) -> Option<&Revision> {
        let h = self.history.selected.as_ref()?;
        self.history.revs.iter().find(|r| &r.hash == h)
    }

    /// Per frame while the panel is open: (re)reads the open note's history when it's for
    /// another note or a commit has landed. True when something visible changed.
    pub fn poll_history(&mut self) -> bool {
        if !self.cfg.history_open || self.main != Main::Editor {
            return false;
        }
        let (Some(sp), Some(e)) = (self.space(), &self.editor) else {
            return false;
        };
        let of = (sp.ws.root.clone(), e.rel.clone());
        let switched = self.history.of.as_ref() != Some(&of);
        if switched {
            // Another note (or this one renamed): start over.
            self.history.of = Some(of.clone());
            self.history.revs.clear();
            self.history.error = None;
            self.history.restoring = false;
            self.close_preview();
            self.history.stale = true;
        }
        if !self.history.stale || self.history.loading {
            return switched;
        }
        let Some(g) = &self.git_read else {
            return switched;
        };
        self.history.stale = false;
        self.history.loading = true;
        g.send(Job::History {
            root: of.0,
            rel: of.1,
        });
        true
    }

    pub fn history_loaded(&mut self, root: &Path, rel: &str, revs: Result<Vec<Revision>, String>) {
        let ours = self
            .history
            .of
            .as_ref()
            .is_some_and(|(r, n)| r == root && n == rel);
        self.history.loading = false;
        if !ours {
            return;
        }
        match revs {
            Ok(revs) => {
                self.history.error = None;
                // A picked version that's no longer listed (history rewritten by a pull) closes.
                if self
                    .history
                    .selected
                    .as_ref()
                    .is_some_and(|h| !revs.iter().any(|r| &r.hash == h))
                {
                    self.close_preview();
                }
                self.history.revs = revs;
            }
            Err(e) => self.history.error = Some(e),
        }
    }

    pub fn history_failed(&mut self, root: &Path, error: String) {
        if self.history.of.as_ref().is_some_and(|(r, _)| r == root) {
            self.history.loading = false;
            self.history.error = Some(error);
        }
    }

    /// Shows the version at commit `hash`, read-only, in place of the editor.
    pub fn pick_version(&mut self, hash: &str) {
        if self.history.selected.as_deref() == Some(hash) || self.history.restoring {
            return;
        }
        let Some(rev) = self.history.revs.iter().find(|r| r.hash == hash).cloned() else {
            return;
        };
        let Some((root, rel)) = self.history.of.clone() else {
            return;
        };
        // Edits made so far belong to the current version, which stays one click away.
        self.flush();
        self.history.selected = Some(rev.hash.clone());
        self.history.preview = None;
        self.history.base = None;
        // The version before it too, for showing what this one changed.
        let base = self.base_rev().cloned();
        if base.is_none() {
            self.history.base = Some((rev.hash.clone(), String::new()));
        }
        if let Some(g) = &self.git_read {
            g.send(Job::Show {
                root: root.clone(),
                rel: rel.clone(),
                hash: rev.hash,
                path: rev.path,
            });
            if let Some(b) = base {
                g.send(Job::Show {
                    root,
                    rel,
                    hash: b.hash,
                    path: b.path,
                });
            }
        }
    }

    pub fn version_loaded(&mut self, root: &Path, rel: &str, hash: &str, content: &str) {
        let ours = self
            .history
            .of
            .as_ref()
            .is_some_and(|(r, n)| r == root && n == rel);
        if !ours {
            return;
        }
        if self.base_rev().is_some_and(|b| b.hash == hash)
            && let Some(selected) = self.history.selected.clone()
        {
            let body = note::normalize_body(&NoteFile::parse(content).body);
            self.history.base = Some((selected, body));
            return;
        }
        if self.history.selected.as_deref() != Some(hash) {
            return;
        }
        let Some(sp) = self.space() else { return };
        let Some(i) = sp.ws.index_of(rel) else { return };
        let file = NoteFile::parse(content);
        // Old files without front matter have no title of their own.
        let title = if file.meta.title.trim().is_empty() {
            sp.ws.notes[i].title.clone()
        } else {
            file.meta.title.clone()
        };
        let body = note::normalize_body(&file.body);
        let mut e = Editor::load(rel, &title, &file.meta.tags, &file.meta.related, &body);
        resolve_embeds(&sp.ws, &mut e);
        self.history.preview = Some(e);
    }

    /// Makes the previewed version the current one. The note keeps its current title and file
    /// name (so links to it keep working); its tags, related notes and text go back to the old version's.
    pub fn restore_version(&mut self) {
        if self.history.restoring {
            return;
        }
        let (Some(ai), Some(p), Some(rev)) =
            (self.active, &self.history.preview, self.selected_rev())
        else {
            return;
        };
        let (tags, related) = (p.tags.clone(), p.related.clone());
        let body = p.body.text.clone();
        let when = stamp(rev.time);
        self.flush();
        let Some(e) = &self.editor else { return };
        let rel = e.rel.clone();
        let sp = &mut self.spaces[ai];
        let Some(i) = sp.ws.index_of(&rel) else {
            return;
        };
        let mut meta = sp.ws.notes[i].meta.clone();
        meta.tags = note::normalize_tags(tags);
        meta.related = related;
        meta.updated = note::now_iso();
        let content = NoteFile {
            meta,
            body: note::normalize_body(&body),
        }
        .serialize();
        let message = format!("Restore {rel} to the version from {when}");
        let Some(g) = &self.git else { return };
        // The worker commits what's pending first, so the version being replaced stays in history.
        sp.commit_due = None;
        sp.git.busy += 1;
        g.send(Job::Restore {
            root: sp.ws.root.clone(),
            rel,
            content,
            message,
        });
        self.history.restoring = true;
    }

    pub fn restored(&mut self, root: &Path, rel: &str, summary: Option<String>, tx: &mut Tx) {
        self.history.restoring = false;
        let Some(i) = self.spaces.iter().position(|s| s.ws.root == root) else {
            return;
        };
        let sp = &mut self.spaces[i];
        sp.git.error = None;
        sp.git.dirty = sp.commit_due.is_some();
        if let Some(s) = &summary {
            sp.git.last = Some(format!("just now · {s}"));
        }
        if let Err(e) = sp.ws.rescan() {
            self.toast(format!("Couldn't reload: {e}"), true);
            return;
        }
        if self.active == Some(i) && self.editor.as_ref().is_some_and(|e| e.rel == rel) {
            let sp = &self.spaces[i];
            if let Some(n) = sp.ws.index_of(rel).map(|j| &sp.ws.notes[j]) {
                self.editor = Some(Editor::load(
                    &n.rel,
                    &n.title,
                    &n.tags,
                    &n.meta.related,
                    &n.body,
                ));
                self.refresh_embeds();
            }
            self.close_preview();
            tx.blur();
            self.update_title(tx);
        }
        self.history.stale = true;
        if summary.is_some() && self.auto_sync(i) {
            self.sync_now(i);
        }
    }
}

/// `just now`, `5 min ago`, `3 h ago`, `yesterday`, `4 days ago`, then the date.
pub fn ago(then: u64, now: u64) -> String {
    let s = now.saturating_sub(then);
    match s {
        0..60 => "just now".to_owned(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86_400 => format!("{} h ago", s / 3600),
        86_400..172_800 => "yesterday".to_owned(),
        172_800..604_800 => format!("{} days ago", s / 86_400),
        _ => note::iso_from_secs(then)[..10].to_owned(),
    }
}

/// `2026-12-20 10:04 UTC`, for tooltips.
pub fn stamp(secs: u64) -> String {
    let iso = note::iso_from_secs(secs);
    format!("{} {} UTC", &iso[..10], &iso[11..16])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_times() {
        let now = 1_800_000_000;
        assert_eq!(ago(now - 5, now), "just now");
        assert_eq!(ago(now - 125, now), "2 min ago");
        assert_eq!(ago(now - 3 * 3600, now), "3 h ago");
        assert_eq!(ago(now - 30 * 3600, now), "yesterday");
        assert_eq!(ago(now - 4 * 86_400, now), "4 days ago");
        assert_eq!(ago(1_700_000_000, now), "2023-11-14");
        // A clock behind the commit's doesn't underflow.
        assert_eq!(ago(now + 10, now), "just now");
        assert_eq!(stamp(1_700_000_000), "2023-11-14 22:13 UTC");
    }
}
