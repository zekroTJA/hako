//! What the user does to notes, folders and workspaces.

use std::path::{Path, PathBuf};

use rune::{FileDialogOptions, PointerPress, PopupItem, PopupMenu, TextEdit, Tx};

use crate::app::{AddMode, App, Confirm, Main, Overlay, PromptKind, SettingsPage};
use crate::config::{SpaceIcon, WorkspaceSettings};

use crate::git::{self, Job};
use crate::hotkeys::{Action, Hotkeys};
use crate::live::{LinkKind, is_media};
use crate::login;
use crate::search::Results;
use crate::workspace::{self, relative_url};

/// Image types a workspace icon can be.
const ICON_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "svg"];

/// A note or folder dragged or copied in the sidebar: the root of its workspace and its path there.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeDrag {
    pub space: PathBuf,
    pub rel: String,
    pub folder: bool,
}

impl TreeDrag {
    /// Something in workspace `space` moved: keeps to it if this is it or was inside.
    pub fn follow(&mut self, space: &Path, from: &str, to: &str) {
        if self.space == space
            && let Some(rel) = workspace::moved_path(&self.rel, from, to)
        {
            self.rel = rel;
        }
    }
}

/// Two different elements of `v`, both mutable.
fn pair_mut<T>(v: &mut [T], a: usize, b: usize) -> (&mut T, &mut T) {
    assert_ne!(a, b);
    if a < b {
        let (l, r) = v.split_at_mut(b);
        (&mut l[a], &mut r[0])
    } else {
        let (l, r) = v.split_at_mut(a);
        (&mut r[0], &mut l[b])
    }
}

impl App {
    /// The folder new notes go in: the open note's.
    pub fn current_folder(&self) -> String {
        self.editor
            .as_ref()
            .map(|e| workspace::parent_of(&e.rel).to_owned())
            .unwrap_or_default()
    }

    pub fn new_note(&mut self, folder: Option<String>, tx: &mut Tx) {
        let Some(ai) = self.active else { return };
        self.flush();
        let folder = folder.unwrap_or_else(|| self.current_folder());
        let title = self.spaces[ai].ws.free_title("Untitled");
        match self.spaces[ai].ws.create_note(&folder, &title, "") {
            Ok(i) => {
                let rel = self.spaces[ai].ws.notes[i].rel.clone();
                self.open_note(&rel, tx);
                if let Some(e) = &mut self.editor {
                    // Type over the placeholder title.
                    e.title.set_selection(0, e.title.text.len());
                }
                tx.focus("note-title", false);
                self.schedule_commit(ai);
            }
            Err(e) => self.toast(format!("Couldn't create note: {e}"), true),
        }
    }

    /// Opens the note a wiki link names, creating it when it doesn't exist yet.
    pub fn follow_wiki(&mut self, target: &str, tx: &mut Tx) {
        let Some(ai) = self.active else { return };
        self.flush();
        let found = self.spaces[ai].ws.resolve(target);
        let rel = match found {
            Some(i) => self.spaces[ai].ws.notes[i].rel.clone(),
            None => {
                let title = target.rsplit('/').next().unwrap_or(target).trim();
                match self.spaces[ai].ws.create_note("", title, "") {
                    Ok(i) => {
                        self.schedule_commit(ai);
                        self.toast(format!("Created “{title}”"), false);
                        self.spaces[ai].ws.notes[i].rel.clone()
                    }
                    Err(e) => {
                        self.toast(format!("Couldn't create note: {e}"), true);
                        return;
                    }
                }
            }
        };
        self.open_note(&rel, tx);
    }

    /// Ctrl/Cmd-click or Ctrl/Cmd-Enter in the editor: follow the link or toggle the task under
    /// the caret.
    pub fn activate_at_caret(&mut self, tx: &mut Tx) -> bool {
        let Some(at) = self.editor.as_ref().map(|e| e.body.focus) else {
            return false;
        };
        self.activate_at(at, tx)
    }

    /// A click on the covered spoiler starting at `at` uncovers it, in the note or in the old
    /// version shown in its place.
    pub fn open_spoiler(&mut self, at: usize) {
        if let Some(e) = self.preview().or(self.editor.as_ref()) {
            e.opened.borrow_mut().open(at, &e.body.text);
        }
    }

    /// Covers an uncovered spoiler of the note again.
    pub fn close_spoiler(&mut self, spoiler: &crate::live::Spoiler, tx: &mut Tx) {
        let Some(e) = &mut self.editor else { return };
        e.opened.get_mut().close(spoiler.at, &e.body.text);
        e.peek = None;
        e.media_hover = None;
        // It stays uncovered for as long as the caret is in it.
        let (a, b) = e.body.range();
        if e.body.focused && spoiler.inner.start <= a && b <= spoiler.inner.end {
            tx.blur();
        }
    }

    /// A plain click on a rendered checkbox (`at` is the byte of the glyph clicked) toggles it.
    /// Links only follow on Ctrl+click, so a plain click anywhere else places the caret.
    pub fn click_task(&mut self, at: usize, tx: &mut Tx) -> bool {
        let task = self.editor.as_ref().is_some_and(|e| {
            e.decor
                .borrow()
                .as_ref()
                .is_some_and(|(_, d)| d.on_checkbox(at))
        });
        task && self.activate_at(at, tx)
    }

    pub fn activate_at(&mut self, at: usize, tx: &mut Tx) -> bool {
        let Some(e) = &self.editor else { return false };
        let hit = e
            .decor
            .borrow()
            .as_ref()
            .and_then(|(_, d)| d.link_at(at).cloned());
        let hit = hit.or_else(|| {
            // No cached styling yet: wiki links are still findable.
            crate::links::wiki_links(&e.body.text)
                .into_iter()
                .find(|l| l.range.start <= at && at <= l.range.end)
                .map(|l| crate::live::LinkHit {
                    range: l.range,
                    kind: LinkKind::Wiki(l.target),
                    rendered: false,
                })
        });
        match hit.map(|h| (h.range, h.kind)) {
            Some((_, LinkKind::Wiki(t))) => {
                self.follow_wiki(&t, tx);
                true
            }
            Some((_, LinkKind::Url(u))) => {
                if crate::links::is_external(&u) {
                    let _ = tx.open_url(&u);
                } else if let Some((rel, p)) = self.local_link(&u) {
                    match rel {
                        Some(rel) => self.open_note(&rel, tx),
                        None => {
                            let _ = tx.open_path(p);
                        }
                    }
                }
                true
            }
            Some((r, LinkKind::Task)) => {
                self.toggle_task(r, tx);
                true
            }
            None => false,
        }
    }

    /// A relative link from the open note: the note it names, or the file.
    fn local_link(&self, url: &str) -> Option<(Option<String>, PathBuf)> {
        let sp = self.space()?;
        let e = self.editor.as_ref()?;
        sp.ws.local_link(&e.rel, url)
    }

    pub fn toggle_task(&mut self, r: std::ops::Range<usize>, tx: &mut Tx) {
        let Some(e) = &mut self.editor else { return };
        let Some(marker) = e.body.text.get(r.clone()) else {
            return;
        };
        let next = if marker.contains('x') || marker.contains('X') { "[ ]" } else { "[x]" };
        let caret = e.body.focus;
        e.body.set_selection(r.start, r.end);
        e.body.insert(next);
        e.body.set_caret(caret.min(e.body.text.len()));
        self.body_changed(tx);
    }

    /// Copies dropped media into `.assets` and embeds it at the caret.
    pub fn drop_files(&mut self, paths: &[PathBuf], tx: &mut Tx) {
        let Some(ai) = self.active else { return };
        if self.editor.is_none() {
            self.new_note(None, tx);
        }
        let Some(e) = &self.editor else { return };
        let folder = workspace::parent_of(&e.rel).to_owned();
        let mut inserted = Vec::new();
        let mut skipped = 0;
        for p in paths {
            if !is_media(p) {
                skipped += 1;
                continue;
            }
            match self.spaces[ai].ws.import_asset(p) {
                Ok(asset) => {
                    let url = relative_url(&folder, &asset);
                    let alt = p
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    inserted.push(format!("![{alt}]({url})"));
                }
                Err(err) => self.toast(format!("Couldn't copy {}: {err}", p.display()), true),
            }
        }
        self.insert_embeds(&inserted, tx);
        if skipped > 0 {
            self.toast(
                format!("Only images and videos can be embedded ({skipped} skipped)"),
                true,
            );
        }
    }

    /// Writes an image's width into its markup: `![](pic.png|412)`. `at` is where the image's
    /// `![` starts.
    pub fn set_image_width(&mut self, at: usize, width: u32, tx: &mut Tx) {
        let Some(e) = &mut self.editor else { return };
        let Some(l) = crate::links::md_links(&e.body.text)
            .into_iter()
            .find(|l| l.image && l.range.start == at)
        else {
            return;
        };
        let r = l.width_range;
        let new = format!("|{width}");
        if e.body.text[r.clone()] == new {
            return;
        }
        let (anchor, focus) = (e.body.anchor, e.body.focus);
        let shift = |p: usize| if p >= r.end { p + new.len() - r.len() } else { p.min(r.start) };
        e.body.set_selection(r.start, r.end);
        e.body.insert(&new);
        e.body.set_selection(shift(anchor), shift(focus));
        self.body_changed(tx);
    }

    /// Saves a pasted image to `.assets` and embeds it at the caret.
    pub fn paste_image(&mut self, png: &[u8], tx: &mut Tx) {
        let Some(ai) = self.active else { return };
        let Some(e) = &self.editor else { return };
        match self.spaces[ai].ws.import_bytes("pasted-image", "png", png) {
            Ok(asset) => {
                let url = relative_url(workspace::parent_of(&e.rel), &asset);
                self.insert_embeds(&[format!("![image]({url})")], tx);
            }
            Err(err) => self.toast(format!("Couldn't save the pasted image: {err}"), true),
        }
    }

    /// Inserts embed lines at the caret, each on its own line.
    fn insert_embeds(&mut self, lines: &[String], tx: &mut Tx) {
        let Some(e) = &mut self.editor else { return };
        if lines.is_empty() {
            return;
        }
        let (a, _) = e.body.range();
        let text = &e.body.text;
        let at_line_start = a == 0 || text.as_bytes()[a - 1] == b'\n';
        let mut s = String::new();
        if !at_line_start {
            s.push('\n');
        }
        s.push_str(&lines.join("\n"));
        s.push('\n');
        e.body.insert(&s);
        self.body_changed(tx);
    }

    pub fn delete_note(&mut self, rel: &str, tx: &mut Tx) {
        let Some(ai) = self.active else { return };
        let Some(i) = self.spaces[ai].ws.index_of(rel) else {
            return;
        };
        self.flush();
        let open = self.editor.as_ref().is_some_and(|e| e.rel == rel);
        if open {
            self.editor = None;
        }
        let trashed = self.trash_notes(ai, &[i]);
        match trashed.and_then(|_| self.spaces[ai].ws.delete_note(i)) {
            Ok(()) => {
                if open {
                    let next = self.spaces[ai].ws.notes.first().map(|n| n.rel.clone());
                    self.spaces[ai].current = None;
                    if let Some(next) = next {
                        self.open_note(&next, tx);
                    } else {
                        self.update_title(tx);
                    }
                }
                self.schedule_commit(ai);
            }
            Err(e) => self.toast(format!("Couldn't delete: {e}"), true),
        }
    }

    /// Copies notes `idx` of workspace `ai` into its trash (the caller deletes the originals).
    /// Blank notes are skipped, so deleting them removes them for good.
    fn trash_notes(&mut self, ai: usize, idx: &[usize]) -> std::io::Result<()> {
        let now = crate::note::now_secs();
        let ws = &self.spaces[ai].ws;
        for &i in idx {
            let n = &ws.notes[i];
            if n.is_blank() {
                continue;
            }
            let content = match std::fs::read_to_string(ws.path_of(&n.rel)) {
                Ok(c) => c,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            crate::trash::put(&ws.root, &n.rel, &n.title, &content, now)?;
        }
        if self.active == Some(ai) {
            self.reload_trash();
        }
        Ok(())
    }

    /// Closes the open dialog, going back to the trash from its "Empty trash?" question.
    pub fn cancel_overlay(&mut self) {
        self.overlay = match self.overlay {
            Overlay::Confirm(Confirm::EmptyTrash) => Overlay::Trash,
            Overlay::Confirm(Confirm::DeleteModel(_) | Confirm::ForgetProvider(_))
            | Overlay::Online(_) => Overlay::Models,
            _ => Overlay::None,
        };
    }

    pub fn open_trash(&mut self) {
        if self.space().is_none() {
            return;
        }
        self.reload_trash();
        self.overlay = Overlay::Trash;
    }

    /// Puts a trashed note back where it was and opens it.
    pub fn restore_trashed(&mut self, id: &str, tx: &mut Tx) {
        let Some(ai) = self.active else { return };
        let Some(item) = self.trash.iter().find(|i| i.id == id).cloned() else {
            return;
        };
        let root = self.spaces[ai].ws.root.clone();
        let restored = crate::trash::read(&root, id)
            .and_then(|c| self.spaces[ai].ws.restore_note(&item.rel, &c))
            .and_then(|i| crate::trash::remove(&root, id).map(|_| i));
        match restored {
            Ok(i) => {
                let rel = self.spaces[ai].ws.notes[i].rel.clone();
                self.reload_trash();
                self.schedule_commit(ai);
                self.overlay = Overlay::None;
                self.open_note(&rel, tx);
            }
            Err(e) => self.toast(format!("Couldn't restore the note: {e}"), true),
        }
    }

    /// Deletes a trashed note for good.
    pub fn delete_trashed(&mut self, id: &str) {
        let Some(ai) = self.active else { return };
        match crate::trash::remove(&self.spaces[ai].ws.root, id) {
            Ok(()) => {
                self.reload_trash();
                self.schedule_commit(ai);
            }
            Err(e) => self.toast(format!("Couldn't delete the note: {e}"), true),
        }
    }

    pub fn empty_trash(&mut self) {
        let Some(ai) = self.active else { return };
        let root = self.spaces[ai].ws.root.clone();
        let failed = crate::trash::list(&root)
            .iter()
            .filter(|i| crate::trash::remove(&root, &i.id).is_err())
            .count();
        self.reload_trash();
        self.schedule_commit(ai);
        if failed > 0 {
            self.toast(
                format!(
                    "Couldn't delete {} from the trash",
                    crate::ui::plural(failed, "note")
                ),
                true,
            );
        }
    }

    pub fn move_note(&mut self, rel: &str, folder: &str, tx: &mut Tx) {
        let Some(ai) = self.active else { return };
        self.flush();
        let Some(i) = self.spaces[ai].ws.index_of(rel) else {
            return;
        };
        match self.spaces[ai].ws.move_note(i, folder) {
            // The sidebar shows the result; no confirmation needed.
            Ok((i, _)) => {
                let new_rel = self.spaces[ai].ws.notes[i].rel.clone();
                self.spaces[ai].nav.rename(rel, &new_rel);
                self.clip_moved(ai, rel, &new_rel);
                if self.editor.as_ref().is_some_and(|e| e.rel == rel) {
                    self.open_note(&new_rel, tx);
                }
                self.schedule_commit(ai);
            }
            Err(e) => self.toast(format!("Couldn't move: {e}"), true),
        }
    }

    fn clip_moved(&mut self, space: usize, from: &str, to: &str) {
        if let Some(c) = &mut self.tree_clip {
            c.follow(&self.spaces[space].ws.root, from, to);
        }
    }

    /// Whether there's a copied note or folder to paste.
    fn can_paste(&self) -> bool {
        self.tree_clip.as_ref().is_some_and(|c| self.drag_valid(c))
    }

    /// The sidebar's note or folder `rel` of the active workspace.
    fn tree_item(&self, rel: &str, folder: bool) -> Option<TreeDrag> {
        Some(TreeDrag {
            space: self.space()?.ws.root.clone(),
            rel: rel.to_owned(),
            folder,
        })
    }

    pub fn copy_in_tree(&mut self, rel: &str, folder: bool) {
        self.tree_clip = self.tree_item(rel, folder);
    }

    /// Pastes the copied note or folder onto one in the sidebar: into a folder, or beside a note.
    /// Onto the copied folder itself, the copy goes beside it.
    pub fn paste_in_tree(&mut self, rel: &str, folder: bool, tx: &mut Tx) {
        let Some(clip) = self.tree_clip.clone() else {
            return;
        };
        let itself = self.tree_item(rel, folder).as_ref() == Some(&clip);
        let into = if folder && !itself { rel } else { workspace::parent_of(rel) };
        self.copy_to(&clip, into, tx);
    }

    /// Puts a copy of a note or folder beside it.
    pub fn duplicate(&mut self, rel: &str, folder: bool, tx: &mut Tx) {
        if let Some(item) = self.tree_item(rel, folder) {
            self.copy_to(&item, workspace::parent_of(rel), tx);
        }
    }

    /// Copies a note or folder, of any open workspace, into `folder` of the active one. A copied
    /// note opens; a folder shows in the sidebar.
    fn copy_to(&mut self, item: &TreeDrag, folder: &str, tx: &mut Tx) {
        // Saving may rename the open note.
        let open = self.editor.as_ref().map(|e| e.rel.clone());
        self.flush();
        let mut item = item.clone();
        if let (Some(sp), Some(old), Some(e)) = (self.space(), open, &self.editor) {
            item.follow(&sp.ws.root, &old, &e.rel);
        }
        let (Some(to), Some(from)) = (self.active, self.space_index(&item.space)) else {
            return;
        };
        if !self.drag_valid(&item) {
            return self.toast("What you copied isn't there anymore", true);
        }
        let copied = if item.folder {
            if from == to {
                self.spaces[to].ws.copy_folder(&item.rel, folder)
            } else {
                let (src, dst) = pair_mut(&mut self.spaces, from, to);
                dst.ws.copy_folder_from(&src.ws, &item.rel, folder)
            }
        } else {
            let i = self.spaces[from].ws.index_of(&item.rel).expect("valid");
            let copied = if from == to {
                self.spaces[to].ws.copy_note(i, folder)
            } else {
                let (src, dst) = pair_mut(&mut self.spaces, from, to);
                dst.ws.copy_note_from(&src.ws, i, folder)
            };
            copied.map(|i| self.spaces[to].ws.notes[i].rel.clone())
        };
        match copied {
            Ok(rel) => {
                self.schedule_commit(to);
                if item.folder {
                    self.reveal_folder(&rel, tx);
                } else {
                    self.close_preview();
                    self.open_note(&rel, tx);
                }
            }
            Err(e) => self.toast(format!("Couldn't copy: {e}"), true),
        }
    }

    /// A note or folder dragged in the sidebar was dropped on `folder` ("" is the top level) of the active
    /// workspace. It may come from another workspace, opened by hovering its badge mid-drag.
    pub fn drop_in_tree(&mut self, drag: &TreeDrag, folder: &str, tx: &mut Tx) {
        self.tree_drop = None;
        self.rail_drop = None;
        let (Some(to), Some(from)) = (self.active, self.space_index(&drag.space)) else {
            return;
        };
        if from != to {
            if drag.folder {
                self.move_folder_across(from, &drag.rel, to, folder, tx);
            } else {
                self.move_note_across(from, &drag.rel, to, folder, tx);
            }
            return;
        }
        if !self.can_drop(drag, folder) {
            return;
        }
        if !folder.is_empty()
            && let Some(sp) = self.space_mut()
        {
            sp.expanded.insert(folder.to_owned());
        }
        if drag.folder {
            let name = drag.rel.rsplit('/').next().unwrap_or(&drag.rel);
            let dest = self.spaces[to].ws.free_folder(folder, name);
            self.move_folder(&drag.rel, &dest, tx);
        } else {
            self.move_note(&drag.rel, folder, tx);
        }
    }

    /// A dragged note or folder was dropped on workspace `i`'s badge: it goes to that workspace's top
    /// level, and the workspace opens.
    pub fn drop_on_space(&mut self, drag: &TreeDrag, i: usize, tx: &mut Tx) {
        self.switch_space(i, tx);
        self.drop_in_tree(drag, "", tx);
    }

    /// Moves note `rel` of workspace `from` into `folder` of workspace `to`, switches to `to`
    /// and opens the note there.
    fn move_note_across(&mut self, from: usize, rel: &str, to: usize, folder: &str, tx: &mut Tx) {
        self.flush();
        let Some(i) = self.spaces[from].ws.index_of(rel) else {
            return;
        };
        let (src, dst) = pair_mut(&mut self.spaces, from, to);
        let j = match dst.ws.import_note(&src.ws, i, folder) {
            Ok(j) => j,
            Err(e) => return self.toast(format!("Couldn't move: {e}"), true),
        };
        let new_rel = dst.ws.notes[j].rel.clone();
        if !folder.is_empty() {
            dst.expanded.insert(folder.to_owned());
        }
        self.schedule_commit(to);
        if let Err(e) = self.spaces[from].ws.delete_note(i) {
            self.toast(
                format!("Copied the note, but couldn't remove the original: {e}"),
                true,
            );
        }
        let src = &mut self.spaces[from];
        if src.current.as_deref() == Some(rel) {
            src.current = None;
        }
        if self.active == Some(from) && self.editor.as_ref().is_some_and(|e| e.rel == rel) {
            self.editor = None;
        }
        self.schedule_commit(from);
        self.switch_space(to, tx);
        self.open_note(&new_rel, tx);
    }

    /// Moves folder `rel` of workspace `from` into `folder` of workspace `to` and switches to `to`.
    /// The note open in `from` stays open when it was in the folder.
    fn move_folder_across(&mut self, from: usize, rel: &str, to: usize, folder: &str, tx: &mut Tx) {
        self.flush();
        let (src, dst) = pair_mut(&mut self.spaces, from, to);
        let new_rel = match dst.ws.import_folder(&src.ws, rel, folder) {
            Ok(r) => r,
            Err(e) => return self.toast(format!("Couldn't move: {e}"), true),
        };
        if !folder.is_empty() {
            dst.expanded.insert(folder.to_owned());
        }
        dst.expanded.extend(
            src.expanded
                .iter()
                .filter_map(|f| workspace::moved_path(f, rel, &new_rel)),
        );
        let open = src
            .current
            .as_deref()
            .and_then(|c| workspace::moved_path(c, rel, &new_rel));
        if open.is_some() {
            src.current = None;
        }
        let deleted = src.ws.delete_folder(rel);
        if deleted.is_ok() {
            src.expanded
                .retain(|f| f != rel && !workspace::in_folder(f, rel));
        } else {
            // Some of it may be gone.
            let _ = src.ws.rescan();
        }
        if let Err(e) = deleted {
            self.toast(
                format!("Copied the folder, but couldn't remove the original: {e}"),
                true,
            );
        }
        self.schedule_commit(to);
        self.schedule_commit(from);
        self.switch_space(to, tx);
        match open {
            Some(open) => self.open_note(&open, tx),
            None => self.save_config(),
        }
    }

    /// Tracks which folder a sidebar drag hovers, for highlighting and spring-open.
    pub fn hover_drop(&mut self, folder: &str, over: bool, clock: f64) {
        match (&self.tree_drop, over) {
            (Some((f, _)), true) if f == folder => {}
            (_, true) => self.tree_drop = Some((folder.to_owned(), clock)),
            (Some((f, _)), false) if f == folder => self.tree_drop = None,
            _ => {}
        }
    }

    /// Tracks which workspace badge a sidebar drag hovers, to switch to it after a moment.
    pub fn hover_space_drop(&mut self, i: usize, over: bool, clock: f64) {
        match (self.rail_drop, over) {
            (Some((j, _)), true) if j == i => {}
            (_, true) => self.rail_drop = Some((i, clock)),
            (Some((j, _)), false) if j == i => self.rail_drop = None,
            _ => {}
        }
    }

    /// Whether the dragged note or folder still exists in the workspace it came from.
    pub fn drag_valid(&self, drag: &TreeDrag) -> bool {
        self.space_index(&drag.space).is_some_and(|i| {
            let ws = &self.spaces[i].ws;
            if drag.folder {
                ws.folders.contains(&drag.rel)
            } else {
                ws.index_of(&drag.rel).is_some()
            }
        })
    }

    /// Whether dropping `drag` on `folder` of the active workspace would move anything. A folder
    /// can't go into itself.
    pub fn can_drop(&self, drag: &TreeDrag, folder: &str) -> bool {
        self.drag_valid(drag)
            && (self.space().is_none_or(|sp| sp.ws.root != drag.space)
                || (workspace::parent_of(&drag.rel) != folder
                    && !(drag.folder
                        && (folder == drag.rel || workspace::in_folder(folder, &drag.rel)))))
    }

    pub fn create_folder(&mut self, parent: &str, name: &str) {
        let Some(ai) = self.active else { return };
        match self.spaces[ai].ws.create_folder(parent, name) {
            Ok(rel) => {
                let sp = &mut self.spaces[ai];
                if !parent.is_empty() {
                    sp.expanded.insert(parent.to_owned());
                }
                sp.expanded.insert(rel);
            }
            Err(e) => self.toast(format!("Couldn't create folder: {e}"), true),
        }
    }

    pub fn rename_folder(&mut self, from: &str, name: &str, tx: &mut Tx) {
        let clean = workspace::folder_name(name);
        if clean.is_empty() {
            return;
        }
        let to = workspace::join_rel(workspace::parent_of(from), &clean);
        self.move_folder(from, &to, tx);
    }

    /// Moves folder `from` of the active workspace to the path `to`. The open note, the
    /// back/forward history and the folders open in the sidebar follow.
    fn move_folder(&mut self, from: &str, to: &str, tx: &mut Tx) {
        let Some(ai) = self.active else { return };
        self.flush();
        let sp = &mut self.spaces[ai];
        let touched = match sp.ws.move_folder(from, to) {
            Ok(touched) => touched,
            Err(e) => {
                self.toast(format!("Couldn't move the folder: {e}"), true);
                // It may have moved all the same, with only a link left to fix.
                if self.spaces[ai].ws.folders.iter().any(|f| f == from) {
                    return;
                }
                Vec::new()
            }
        };
        let sp = &mut self.spaces[ai];
        sp.nav.rename(from, to);
        sp.expanded = std::mem::take(&mut sp.expanded)
            .into_iter()
            .map(|f| workspace::moved_path(&f, from, to).unwrap_or(f))
            .collect();
        self.clip_moved(ai, from, to);
        self.schedule_commit(ai);
        self.save_config();
        let Some(open) = self.editor.as_ref().map(|e| e.rel.clone()) else {
            return;
        };
        let rel = workspace::moved_path(&open, from, to).unwrap_or_else(|| open.clone());
        if self.spaces[ai].ws.index_of(&rel).is_none() {
            // Merged into a folder that had a note of that name, so it got another one.
            self.editor = None;
            self.spaces[ai].current = None;
        } else if rel != open || touched.contains(&rel) {
            self.open_note(&rel, tx);
        }
    }

    pub fn delete_folder(&mut self, rel: &str, tx: &mut Tx) {
        let Some(ai) = self.active else { return };
        let open_inside = self
            .editor
            .as_ref()
            .is_some_and(|e| workspace::in_folder(&e.rel, rel));
        self.flush();
        if open_inside {
            self.editor = None;
            self.spaces[ai].current = None;
        }
        // The notes inside go to the trash; the folder and anything else in it go.
        let notes = &self.spaces[ai].ws.notes;
        let inside: Vec<usize> = (0..notes.len())
            .filter(|&i| workspace::in_folder(&notes[i].rel, rel))
            .collect();
        let trashed = self.trash_notes(ai, &inside);
        match trashed.and_then(|_| self.spaces[ai].ws.delete_folder(rel)) {
            Ok(()) => {
                self.schedule_commit(ai);
                if open_inside
                    && let Some(n) = self.spaces[ai].ws.notes.first().map(|n| n.rel.clone())
                {
                    self.open_note(&n, tx);
                }
            }
            Err(e) => self.toast(format!("Couldn't delete folder: {e}"), true),
        }
    }

    pub fn note_menu(&mut self, rel: &str, press: PointerPress, tx: &mut Tx) {
        let Some(sp) = self.space() else { return };
        let here = workspace::parent_of(rel).to_owned();
        let mut moves = PopupMenu::new();
        if !here.is_empty() {
            moves = moves.item(PopupItem::new("move:", "Top level"));
        }
        for f in &sp.ws.folders {
            if *f != here {
                moves = moves.item(PopupItem::new(format!("move:{f}"), f.clone()));
            }
        }
        let menu = PopupMenu::new()
            .item(PopupItem::new("open", "Open"))
            .item(PopupItem::new("duplicate", "Duplicate"))
            .item(PopupItem::new("copy", "Copy"))
            .item(PopupItem::new("paste", "Paste").enabled(self.can_paste()))
            .submenu("Move to", moves)
            .item(PopupItem::new("reveal", "Show in file manager"))
            .separator()
            .item(PopupItem::new("delete", "Delete…"));
        let rel = rel.to_owned();
        tx.popup_menu(
            menu,
            press,
            move |s: &mut App, picked, tx: &mut Tx| match picked {
                Some("open") => s.open_note(&rel, tx),
                Some("duplicate") => s.duplicate(&rel, false, tx),
                Some("copy") => s.copy_in_tree(&rel, false),
                Some("paste") => s.paste_in_tree(&rel, false, tx),
                Some("reveal") => {
                    if let Some(sp) = s.space() {
                        let _ = tx.reveal_path(sp.ws.path_of(&rel));
                    }
                }
                Some("delete") => s.overlay = Overlay::Confirm(Confirm::DeleteNote(rel.clone())),
                Some(m) if m.starts_with("move:") => s.move_note(&rel, &m["move:".len()..], tx),
                _ => {}
            },
        );
    }

    /// The menu for the sidebar's empty space: new things at the top level.
    pub fn tree_menu(&mut self, press: PointerPress, tx: &mut Tx) {
        if self.active.is_none() {
            return;
        }
        let menu = PopupMenu::new()
            .item(PopupItem::new("note", "New note"))
            .item(PopupItem::new("folder", "New folder…"))
            .item(PopupItem::new("paste", "Paste").enabled(self.can_paste()));
        tx.popup_menu(
            menu,
            press,
            |s: &mut App, picked, tx: &mut Tx| match picked {
                Some("note") => s.new_note(Some(String::new()), tx),
                Some("paste") => s.paste_in_tree("", true, tx),
                Some("folder") => s.prompt(
                    PromptKind::NewFolder {
                        parent: String::new(),
                    },
                    "",
                    tx,
                ),
                _ => {}
            },
        );
    }

    pub fn folder_menu(&mut self, rel: &str, press: PointerPress, tx: &mut Tx) {
        let menu = PopupMenu::new()
            .item(PopupItem::new("note", "New note here"))
            .item(PopupItem::new("folder", "New folder inside…"))
            .item(PopupItem::new("rename", "Rename…"))
            .item(PopupItem::new("duplicate", "Duplicate"))
            .item(PopupItem::new("copy", "Copy"))
            .item(PopupItem::new("paste", "Paste").enabled(self.can_paste()))
            .item(PopupItem::new("reveal", "Show in file manager"))
            .separator()
            .item(PopupItem::new("delete", "Delete…"));
        let rel = rel.to_owned();
        tx.popup_menu(
            menu,
            press,
            move |s: &mut App, picked, tx: &mut Tx| match picked {
                Some("note") => s.new_note(Some(rel.clone()), tx),
                Some("duplicate") => s.duplicate(&rel, true, tx),
                Some("copy") => s.copy_in_tree(&rel, true),
                Some("paste") => s.paste_in_tree(&rel, true, tx),
                Some("folder") => s.prompt(
                    PromptKind::NewFolder {
                        parent: rel.clone(),
                    },
                    "",
                    tx,
                ),
                Some("rename") => {
                    let name = rel.rsplit('/').next().unwrap_or(&rel).to_owned();
                    s.prompt(PromptKind::RenameFolder { from: rel.clone() }, &name, tx);
                }
                Some("reveal") => {
                    if let Some(sp) = s.space() {
                        let _ = tx.reveal_path(sp.ws.path_of(&rel));
                    }
                }
                Some("delete") => s.overlay = Overlay::Confirm(Confirm::DeleteFolder(rel.clone())),
                _ => {}
            },
        );
    }

    pub fn space_menu(&mut self, i: usize, press: PointerPress, tx: &mut Tx) {
        let Some(sp) = self.spaces.get(i) else { return };
        let root = sp.ws.root.clone();
        let menu = PopupMenu::new()
            .item(PopupItem::new("reveal", "Show in file manager"))
            .item(PopupItem::new("sync", "Sync now").enabled(sp.git.remote.is_some()))
            .item(PopupItem::new("settings", "Workspace settings…"))
            .separator()
            .item(PopupItem::new("close", "Close workspace…"));
        tx.popup_menu(
            menu,
            press,
            move |s: &mut App, picked, tx: &mut Tx| match picked {
                Some("reveal") => {
                    let _ = tx.reveal_path(&root);
                }
                Some("sync") => {
                    if let Some(i) = s.space_index(&root) {
                        s.sync_by_hand(i);
                    }
                }
                Some("settings") => s.open_space_settings(&root),
                Some("close") => {
                    s.overlay = Overlay::Confirm(Confirm::CloseWorkspace(root.clone()))
                }
                _ => {}
            },
        );
    }

    pub fn prompt(&mut self, kind: PromptKind, initial: &str, tx: &mut Tx) {
        let mut edit = TextEdit::new(initial);
        edit.set_selection(0, edit.text.len());
        edit.focused = true;
        self.overlay = Overlay::Prompt {
            kind,
            edit: Box::new(edit),
        };
        tx.focus("prompt-input", false);
    }

    pub fn submit_prompt(&mut self, tx: &mut Tx) {
        let Overlay::Prompt { kind, edit } = std::mem::replace(&mut self.overlay, Overlay::None)
        else {
            return;
        };
        let value = edit.text.trim().to_owned();
        match kind {
            PromptKind::NewFolder { parent } => {
                if !value.is_empty() {
                    self.create_folder(&parent, &value);
                }
            }
            PromptKind::RenameFolder { from } => self.rename_folder(&from, &value, tx),
            PromptKind::Commit => {
                if let Some(ai) = self.active {
                    self.commit_now(ai, value);
                }
            }
        }
    }

    pub fn confirm(&mut self, tx: &mut Tx) {
        let Overlay::Confirm(c) = std::mem::replace(&mut self.overlay, Overlay::None) else {
            return;
        };
        match c {
            Confirm::DeleteNote(rel) => self.delete_note(&rel, tx),
            Confirm::DeleteFolder(rel) => self.delete_folder(&rel, tx),
            Confirm::CloseWorkspace(root) => self.close_space(&root, tx),
            Confirm::DeleteModel(id) => {
                if let Some(m) = crate::chat::models::Model::find(id) {
                    self.remove_model(m);
                }
            }
            Confirm::ForgetProvider(provider) => {
                self.forget_provider(provider);
                self.overlay = Overlay::Models;
            }
            Confirm::EmptyTrash => {
                self.empty_trash();
                self.overlay = Overlay::Trash;
            }
        }
    }

    pub fn close_space(&mut self, root: &Path, tx: &mut Tx) {
        let Some(i) = self.space_index(root) else {
            return;
        };
        if self.active == Some(i) {
            self.flush();
        }
        self.spaces[i].commit_pending();
        self.spaces.remove(i);
        self.cfg.workspaces.retain(|w| w.path != root);
        self.editor = None;
        self.active = None;
        if !self.spaces.is_empty() {
            self.activate(i.min(self.spaces.len() - 1), Some(tx));
        } else {
            self.update_title(tx);
        }
        self.save_config();
    }

    pub fn switch_space(&mut self, i: usize, tx: &mut Tx) {
        // Its badge brings a workspace back from the chat, the active one's too.
        let chat = self.main == Main::Chat;
        if chat {
            self.main = Main::Editor;
        }
        if self.active == Some(i) {
            if chat {
                self.update_title(tx);
            }
            return;
        }
        self.activate(i, Some(tx));
        self.save_config();
    }

    /// Moves the workspace at `from` to `to` in the rail, keeping the same one active.
    pub fn move_space(&mut self, from: usize, to: usize) {
        if from == to || from >= self.spaces.len() || to >= self.spaces.len() {
            return;
        }
        let sp = self.spaces.remove(from);
        self.spaces.insert(to, sp);
        self.active = self.active.map(|a| moved_index(a, from, to));
        self.save_config();
    }

    pub fn open_add(&mut self, mode: AddMode, tx: &mut Tx) {
        // Switching tabs keeps the choices made so far.
        if !matches!(self.overlay, Overlay::Add { .. }) {
            self.add.auto_commit = true;
        }
        self.add.error = None;
        self.add.busy = false;
        self.add.name = TextEdit::new("");
        self.add.url = TextEdit::new("");
        self.login.origin = None;
        self.login.tried = false;
        self.login.user = TextEdit::new("");
        self.login.password = TextEdit::new("").secure();
        self.overlay = Overlay::Add { mode };
        match mode {
            AddMode::Create => tx.focus("add-name", false),
            AddMode::Clone => tx.focus("add-url", false),
            AddMode::Open => {}
        }
    }

    /// Applies what the add-workspace dialog asked for to the workspace just added at `root`.
    pub fn apply_add_choices(&mut self, root: &Path) {
        let auto = self.add.auto_commit;
        self.update_space_settings(root, |w| w.auto_commit = auto);
    }

    /// A workspace from an existing folder chosen in the system dialog.
    pub fn pick_folder(&mut self, tx: &mut Tx) {
        let opts = FileDialogOptions {
            title: "Open a folder as a workspace".into(),
            ..Default::default()
        };
        tx.open_folder(opts, |s: &mut App, result, tx: &mut Tx| match result {
            Ok(Some(path)) => s.add_space(&path, tx),
            Ok(None) => {}
            Err(e) => s.toast(format!("Couldn't open the folder dialog: {e}"), true),
        });
    }

    /// Asks for an image to use as the icon of the workspace at `root`.
    pub fn pick_space_icon(&mut self, root: &Path, tx: &mut Tx) {
        let opts = FileDialogOptions {
            title: "Choose an icon image".into(),
            filters: vec![(
                "Images".into(),
                ICON_EXTS.iter().map(|e| (*e).to_owned()).collect(),
            )],
            ..Default::default()
        };
        let root = root.to_path_buf();
        tx.open_file(opts, move |s: &mut App, result, _: &mut Tx| match result {
            Ok(Some(path)) => s.set_space_icon_image(&root, &path),
            Ok(None) => {}
            Err(e) => s.toast(format!("Couldn't open the file dialog: {e}"), true),
        });
    }

    /// Copies the image at `src` into the workspace's `.hako` folder and makes it the icon.
    pub fn set_space_icon_image(&mut self, root: &Path, src: &Path) {
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .filter(|e| ICON_EXTS.contains(&e.as_str()));
        let Some(ext) = ext else {
            self.toast("Pick a PNG, JPEG, GIF, WebP or SVG image", true);
            return;
        };
        // A new name each time, so the old file can be removed and the cache can't mix them up.
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let name = format!("icon-{stamp}.{ext}");
        let dir = WorkspaceSettings::dir(root);
        let copied =
            std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(src, dir.join(&name)));
        match copied {
            Ok(_) => self.update_space_settings(root, |w| w.icon = Some(SpaceIcon::Image(name))),
            Err(e) => self.toast(format!("Couldn't copy the image: {e}"), true),
        }
    }

    /// Asks for the folder new and cloned workspaces go into.
    pub fn pick_workspace_dir(&mut self, tx: &mut Tx) {
        let opts = FileDialogOptions {
            title: "Choose where new workspaces go".into(),
            directory: Some(self.cfg.workspace_parent()).filter(|p| p.is_dir()),
            ..Default::default()
        };
        tx.open_folder(opts, |s: &mut App, result, _: &mut Tx| match result {
            Ok(Some(path)) => {
                s.cfg.workspace_dir = Some(path);
                s.save_config();
            }
            Ok(None) => {}
            Err(e) => s.toast(format!("Couldn't open the folder dialog: {e}"), true),
        });
    }

    pub fn add_space(&mut self, path: &Path, tx: &mut Tx) {
        match self.open_space(path) {
            Ok(i) => {
                self.apply_add_choices(path);
                self.overlay = Overlay::None;
                self.activate(i, Some(tx));
                self.save_config();
            }
            Err(e) => self.add.error = Some(format!("Couldn't open {}: {e}", path.display())),
        }
    }

    pub fn create_space(&mut self, tx: &mut Tx) {
        let name = workspace::folder_name(&self.add.name.text);
        if name.is_empty() {
            self.add.error = Some("Give the workspace a name".to_owned());
            return;
        }
        let path = self.cfg.workspace_parent().join(name);
        if path.exists()
            && std::fs::read_dir(&path)
                .map(|mut d| d.next().is_some())
                .unwrap_or(false)
        {
            self.add.error = Some(format!("{} already exists", path.display()));
            return;
        }
        if let Err(e) = std::fs::create_dir_all(&path) {
            self.add.error = Some(e.to_string());
            return;
        }
        let welcome = welcome_note(&self.cfg.hotkeys);
        match self.open_space(&path) {
            Ok(i) => {
                self.apply_add_choices(&path);
                let _ = self.spaces[i].ws.create_note("", "Welcome", &welcome);
                self.spaces[i].current = self.spaces[i].ws.notes.first().map(|n| n.rel.clone());
                self.overlay = Overlay::None;
                self.activate(i, Some(tx));
                self.save_config();
            }
            Err(e) => self.add.error = Some(e.to_string()),
        }
    }

    pub fn clone_space(&mut self) {
        let url = self.add.url.text.trim().to_owned();
        if url.is_empty() {
            self.add.error = Some("Paste the repository's URL".to_owned());
            return;
        }
        let name = workspace::folder_name(&self.add.name.text);
        let folder = if name.is_empty() { git::repo_name(&url) } else { name };
        let dest = self.cfg.workspace_parent().join(folder);
        if let Some(i) = self.space_index(&dest) {
            self.add.error = Some(format!("{} is already open", self.spaces[i].name()));
            return;
        }
        // The login fields are for the server that asked; a url for another one starts over.
        let origin = login::origin(&url);
        if self.login.origin.is_some() && self.login.origin != origin {
            self.login.origin = None;
        }
        if self.login.origin.is_some()
            && let Err(e) = self.take_login()
        {
            self.add.error = Some(e.to_owned());
            return;
        }
        self.add.error = None;
        self.add.busy = true;
        if let Some(g) = &self.git {
            g.send(Job::Clone { url, dest });
        }
    }

    /// Shows the login fields for `origin`, which git failed to log in to with `url`. Returns
    /// what to tell the user.
    pub fn login_asked(&mut self, origin: String, url: &str) -> String {
        if self.login.origin.as_ref() != Some(&origin) {
            self.login.user = TextEdit::new(login::url_user(url).unwrap_or_default());
            self.login.tried = false;
        }
        self.login.password = TextEdit::new("").secure();
        let host = login::host(&origin).to_owned();
        let said = if self.login.tried {
            format!("{host} didn't accept this login.")
        } else {
            format!("{host} needs a login.")
        };
        self.login.tried = false;
        self.login.origin = Some(origin);
        said
    }

    /// Asks for a login after syncing workspace `i` failed for want of one (`error`), unless the
    /// user saw the dialog for this server since they last synced by hand. False if it doesn't.
    pub fn sync_login(&mut self, i: usize, error: &str, tx: &mut Tx) -> bool {
        let Some(url) = self.spaces[i].git.remote.clone() else {
            return false;
        };
        let Some(origin) = login::origin(&url).filter(|_| login::needed(error)) else {
            return false;
        };
        if !matches!(self.overlay, Overlay::None)
            || !(self.login.tried || self.login.asked.insert(origin.clone()))
        {
            return false;
        }
        // The dialog says it needs one; only a refused login needs telling.
        let refused = self.login.tried;
        let said = self.login_asked(origin, &url);
        self.login.message = refused.then_some(said);
        self.overlay = Overlay::Login(self.spaces[i].ws.root.clone());
        let field = if self.login.user.text.is_empty() { "login-user" } else { "login-password" };
        tx.focus(field, false);
        true
    }

    /// Syncs workspace `i` because the user asked to, which may ask for a login again.
    pub fn sync_by_hand(&mut self, i: usize) {
        if let Some(origin) = self.spaces[i].git.remote.as_deref().and_then(login::origin) {
            self.login.asked.remove(&origin);
        }
        self.sync_now(i);
    }

    /// Hands the login typed in to git for the server that asked for it.
    fn take_login(&mut self) -> Result<(), &'static str> {
        let Some(origin) = self.login.origin.clone() else {
            return Err("No server asked for a login");
        };
        let user = self.login.user.text.trim().to_owned();
        let password = self.login.password.text.clone();
        if let Some(e) = login::invalid(&user, &password) {
            return Err(e);
        }
        login::remember(&origin, login::Login { user, password });
        self.login.password = TextEdit::new("").secure();
        self.login.tried = true;
        Ok(())
    }

    /// The login dialog's "Log in": syncs the workspace at `root` with it.
    pub fn log_in(&mut self, root: &Path) {
        if let Err(e) = self.take_login() {
            self.login.message = Some(e.to_owned());
            return;
        }
        self.overlay = Overlay::None;
        if let Some(i) = self.space_index(root) {
            self.sync_by_hand(i);
        }
    }

    pub fn set_remote(&mut self, root: &Path) {
        let Some(i) = self.space_index(root) else {
            return;
        };
        let url = self.settings.remote.text.trim().to_owned();
        let root = root.to_path_buf();
        if let Some(g) = &self.git {
            self.spaces[i].git.busy += 1;
            g.send(Job::SetRemote { root, url });
        }
    }

    pub fn toggle_sidebar(&mut self) {
        self.cfg.sidebar_open = !self.cfg.sidebar_open;
        self.save_config();
    }

    /// Enters or leaves zen mode. Zen shows the note, so it leaves the graph, the chat and the
    /// workspace's history.
    pub fn toggle_zen(&mut self) {
        self.zen = !self.zen;
        self.zen_peek = false;
        if self.zen {
            self.main = Main::Editor;
        }
    }

    pub fn toggle_graph(&mut self) {
        self.flush();
        self.main = if self.main == Main::Graph { Main::Editor } else { Main::Graph };
        if self.main == Main::Graph {
            self.graph.reset();
            self.zen = false;
        }
    }

    pub fn open_search(&mut self, query: &str, tx: &mut Tx) {
        self.flush();
        self.search.query = TextEdit::new(query);
        let end = self.search.query.text.len();
        self.search.query.set_caret(end);
        self.search.sel = 0;
        self.run_search();
        self.overlay = Overlay::Search;
        tx.focus("search-input", false);
    }

    pub fn run_search(&mut self) {
        self.search.hits.clear();
        self.search.folders.clear();
        let Some(ai) = self.active else { return };
        let ws = &self.spaces[ai].ws;
        let results = self.search.searcher.run(ws, &self.search.query.text);
        let n = match results {
            Results::Folders(f) => {
                self.search.folders = f;
                self.search.folders.len()
            }
            Results::Notes(h) => {
                self.search.hits = h;
                self.search.hits.len()
            }
        };
        self.search.sel = self.search.sel.min(n.saturating_sub(1));
    }

    /// The number of results the search shows: folders for a `/` query, else notes.
    pub fn search_len(&self) -> usize {
        self.search.hits.len() + self.search.folders.len()
    }

    /// Opens search hit `i`, placing the caret on its matching line; or for a folder search,
    /// shows folder `i` in the sidebar.
    pub fn open_hit(&mut self, i: usize, tx: &mut Tx) {
        if let Some(f) = self.search.folders.get(i).map(|f| f.path.clone()) {
            self.overlay = Overlay::None;
            self.reveal_folder(&f, tx);
            return;
        }
        let Some(hit) = self.search.hits.get(i).cloned() else {
            return;
        };
        let Some(sp) = self.space() else { return };
        let rel = sp.ws.notes[hit.note].rel.clone();
        self.overlay = Overlay::None;
        self.open_note(&rel, tx);
        if let (Some(off), Some(e)) = (hit.line_offset, &mut self.editor) {
            e.body.set_caret(off.min(e.body.text.len()));
            tx.focus("note-body", false);
        }
    }

    /// Sets the size of the notes' text, in points.
    pub fn set_font_size(&mut self, size: f32) {
        if self.cfg.font_size != size {
            self.cfg.font_size = size;
            self.save_config();
        }
    }

    pub fn open_settings(&mut self) {
        self.settings.accent = TextEdit::new(self.cfg.accent.clone());
        self.settings.font_size = TextEdit::new(self.cfg.text_size().to_string());
        self.settings.chat_unload = TextEdit::new(self.cfg.chat_unload.to_string());
        self.show_settings_page(SettingsPage::General);
        self.overlay = Overlay::Settings;
    }

    pub fn show_settings_page(&mut self, page: SettingsPage) {
        if let SettingsPage::Workspace(root) = &page {
            self.load_space_fields(root);
        }
        self.settings.page = page;
        self.settings.recording = None;
        self.settings.hotkey_error = None;
    }

    /// Opens the settings of the workspace at `root` on their own.
    pub fn open_space_settings(&mut self, root: &Path) {
        if self.space_index(root).is_none() {
            return;
        }
        self.load_space_fields(root);
        self.overlay = Overlay::SpaceSettings(root.to_path_buf());
    }

    /// Fills the workspace fields of the settings dialog from the workspace at `root`.
    fn load_space_fields(&mut self, root: &Path) {
        let Some(sp) = self.space_index(root).map(|i| &self.spaces[i]) else {
            return;
        };
        self.settings.remote = TextEdit::new(sp.git.remote.clone().unwrap_or_default());
        self.settings.delay = TextEdit::new(sp.settings.auto_commit_delay.to_string());
        self.settings.trash_days = TextEdit::new(sp.settings.trash_days.to_string());
        let emoji = match &sp.settings.icon {
            // The field is for emoji the grid doesn't offer.
            Some(SpaceIcon::Emoji(e)) if !crate::ui::dialogs::EMOJI.contains(&e.as_str()) => {
                e.clone()
            }
            _ => String::new(),
        };
        self.settings.emoji = TextEdit::new(emoji);
        self.settings.tile_color = TextEdit::new(sp.settings.color.clone().unwrap_or_default());
    }
}

fn welcome_note(keys: &Hotkeys) -> String {
    let k = |a| keys.label(a);
    let (search, new, graph, raw, commit) = (
        k(Action::Search),
        k(Action::NewNote),
        k(Action::Graph),
        k(Action::Raw),
        k(Action::Commit),
    );
    let follow = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    format!(
        "This is your new workspace. Notes are plain markdown files in this folder, and every change is \
committed to git in the background.\n\n## Getting around\n\n- **{search}** searches every note\n- **{new}** \
makes a new note\n- **{graph}** shows the graph of links\n- **{raw}** switches between live preview and raw markdown\n- \
**{commit}** commits now\n\nLink notes by typing `[[` and a title, like [[Ideas]]. {follow}+click a link to follow it; \
notes that don't exist yet are created when you do.\n\n- [ ] Drop an image into a note\n- [ ] Link a remote \
repository in Settings to sync\n"
    )
}

/// Where the item at index `i` ends up after the item at `from` moves to `to`.
fn moved_index(i: usize, from: usize, to: usize) -> usize {
    if i == from {
        to
    } else if from < i && i <= to {
        i - 1
    } else if to <= i && i < from {
        i + 1
    } else {
        i
    }
}

#[cfg(test)]
mod tests {
    use super::moved_index;

    #[test]
    fn moved_index_follows_a_move() {
        // [a, b, c, d]: b (1) moves to 3 gives [a, c, d, b].
        assert_eq!(moved_index(1, 1, 3), 3);
        assert_eq!(moved_index(0, 1, 3), 0);
        assert_eq!(moved_index(2, 1, 3), 1);
        assert_eq!(moved_index(3, 1, 3), 2);
        // d (3) moves to 0 gives [d, a, b, c].
        assert_eq!(moved_index(3, 3, 0), 0);
        assert_eq!(moved_index(0, 3, 0), 1);
        assert_eq!(moved_index(2, 3, 0), 3);
    }
}
