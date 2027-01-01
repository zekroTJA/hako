//! A workspace: a folder of markdown notes (in subfolders too), their titles, tags and links,
//! and the file operations that keep links whole when notes are renamed or moved.
//!
//! Paths inside a workspace are relative, `/`-separated strings (`ideas/garden.md`). Folders and
//! files whose names start with `.` (`.git`, `.assets`) are not notes.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::links::{self, is_external};
use crate::note::{self, NoteFile, normalize_tags, slugify};

pub const ASSETS_DIR: &str = ".assets";

#[derive(Clone, Debug)]
pub struct NoteEntry {
    /// Relative path of the file (`folder/my-note.md`).
    pub rel: String,
    pub title: String,
    pub tags: Vec<String>,
    pub body: String,
    pub updated: String,
    /// The parsed front matter as read, so saving keeps keys Hako doesn't use.
    pub meta: note::Meta,
    /// Wiki link targets in the body, in order, then the related notes in the front matter.
    pub link_targets: Vec<String>,
}

impl NoteEntry {
    pub fn folder(&self) -> &str {
        parent_of(&self.rel)
    }

    pub fn stem(&self) -> &str {
        let name = self.rel.rsplit('/').next().unwrap_or(&self.rel);
        name.strip_suffix(".md").unwrap_or(name)
    }

    /// The note has no text in its body (whatever its title and tags), so there's nothing worth
    /// keeping in the trash when it's deleted.
    pub fn is_blank(&self) -> bool {
        self.body.trim().is_empty()
    }
}

pub struct Workspace {
    pub root: PathBuf,
    pub name: String,
    /// Sorted by `rel`.
    pub notes: Vec<NoteEntry>,
    /// Every folder (relative, sorted), including empty ones.
    pub folders: Vec<String>,
    by_title: HashMap<String, usize>,
    by_path: HashMap<String, usize>,
    /// `outgoing[i]`: notes note `i` links to (resolved, deduplicated).
    pub outgoing: Vec<Vec<usize>>,
    /// `incoming[i]`: notes linking to note `i`.
    pub incoming: Vec<Vec<usize>>,
    /// Bumped on every change to the index, so views can cache derived data.
    pub revision: u64,
}

pub fn parent_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(p, _)| p)
}

pub fn join_rel(folder: &str, name: &str) -> String {
    match (folder.is_empty(), name.is_empty()) {
        (true, _) => name.to_owned(),
        (false, true) => folder.to_owned(),
        _ => format!("{folder}/{name}"),
    }
}

/// Whether `rel` is somewhere inside `folder` (not `folder` itself).
pub fn in_folder(rel: &str, folder: &str) -> bool {
    rel.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Where `rel` is once folder `from` has become `to`; `None` when it isn't `from` or inside it.
pub fn moved_path(rel: &str, from: &str, to: &str) -> Option<String> {
    let rest = rel.strip_prefix(from)?;
    (rest.is_empty() || rest.starts_with('/')).then(|| format!("{to}{rest}"))
}

/// Copies directory `from` to `to`, which mustn't exist yet. Links to other directories are
/// refused, since following them could copy anything.
fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    copy_dir_without(from, to, to)
}

/// `copy_dir`, leaving out `skip`: a copy put inside its original mustn't be copied into itself.
fn copy_dir_without(from: &Path, to: &Path, skip: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (path, dest) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            if path != skip {
                copy_dir_without(&path, &dest, skip)?;
            }
        } else if path.is_dir() {
            return Err(io::Error::other(format!(
                "{} is a link to a folder",
                path.display()
            )));
        } else {
            fs::copy(&path, &dest)?;
        }
    }
    Ok(())
}

/// What a copy of `name` is called: `name copy`, then `name copy 2`, … A copy's copy counts on.
fn copy_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = name
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_end();
    let base = base.strip_suffix(" copy").unwrap_or(name);
    (1..)
        .map(|n| if n == 1 { format!("{base} copy") } else { format!("{base} copy {n}") })
        .find(|n| !taken(n))
        .expect("endless")
}

/// Removes `dir` and the directories in it as far as they hold no files.
fn remove_empty_dirs(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            remove_empty_dirs(&entry.path())?;
        }
    }
    if fs::read_dir(dir)?.next().is_none() {
        fs::remove_dir(dir)?;
    }
    Ok(())
}

/// What a folder typed as `name` is called on disk: without characters file systems refuse, and
/// without leading dots, which would hide it. Empty when nothing is left.
pub fn folder_name(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c })
        .collect();
    clean.trim_matches(['.', ' ']).to_owned()
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

impl Workspace {
    pub fn open(root: &Path) -> io::Result<Workspace> {
        if !root.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} is not a folder", root.display()),
            ));
        }
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.display().to_string());
        let mut ws = Workspace {
            root: root.to_path_buf(),
            name,
            notes: Vec::new(),
            folders: Vec::new(),
            by_title: HashMap::new(),
            by_path: HashMap::new(),
            outgoing: Vec::new(),
            incoming: Vec::new(),
            revision: 0,
        };
        ws.rescan()?;
        Ok(ws)
    }

    /// A workspace of notes that were already read, without a folder on disk.
    pub fn from_notes(notes: Vec<NoteEntry>, folders: Vec<String>) -> Workspace {
        let mut ws = Workspace {
            root: PathBuf::new(),
            name: String::new(),
            notes,
            folders,
            by_title: HashMap::new(),
            by_path: HashMap::new(),
            outgoing: Vec::new(),
            incoming: Vec::new(),
            revision: 0,
        };
        ws.reindex();
        ws
    }

    /// Reads every note from disk again (after a pull, say).
    pub fn rescan(&mut self) -> io::Result<()> {
        let mut notes = Vec::new();
        let mut folders = Vec::new();
        scan(&self.root, "", &mut notes, &mut folders)?;
        notes.sort_by(|a, b| a.rel.cmp(&b.rel));
        folders.sort();
        self.notes = notes;
        self.folders = folders;
        self.reindex();
        Ok(())
    }

    pub fn path_of(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    pub fn index_of(&self, rel: &str) -> Option<usize> {
        self.by_path.get(rel).copied()
    }

    /// Rebuilds lookup tables and the link graph.
    pub fn reindex(&mut self) {
        self.by_title.clear();
        self.by_path.clear();
        for (i, n) in self.notes.iter().enumerate() {
            self.by_path.insert(n.rel.clone(), i);
            // Of notes with the same title the oldest has it, so a copy doesn't take over the
            // links to its original.
            let age = |i: usize| {
                let n = &self.notes[i];
                (&n.meta.created, n.rel.len(), &n.rel)
            };
            self.by_title
                .entry(n.title.to_lowercase())
                .and_modify(|j| {
                    if age(i) < age(*j) {
                        *j = i;
                    }
                })
                .or_insert(i);
        }
        let mut outgoing = vec![Vec::new(); self.notes.len()];
        let mut incoming = vec![Vec::new(); self.notes.len()];
        for (i, n) in self.notes.iter().enumerate() {
            for t in &n.link_targets {
                if let Some(j) = self.resolve(t)
                    && j != i
                    && !outgoing[i].contains(&j)
                {
                    outgoing[i].push(j);
                    incoming[j].push(i);
                }
            }
        }
        self.outgoing = outgoing;
        self.incoming = incoming;
        self.revision += 1;
    }

    /// The note a wiki link target names: its title (any case), its path (with or without
    /// `.md`), or its file name.
    pub fn resolve(&self, target: &str) -> Option<usize> {
        let t = target.trim();
        if t.is_empty() {
            return None;
        }
        if let Some(&i) = self.by_title.get(&t.to_lowercase()) {
            return Some(i);
        }
        let path = t.trim_start_matches('/');
        let with_md = if path.ends_with(".md") { path.to_owned() } else { format!("{path}.md") };
        if let Some(&i) = self.by_path.get(&with_md) {
            return Some(i);
        }
        let lower = with_md.to_lowercase();
        self.notes.iter().position(|n| {
            n.rel.to_lowercase() == lower
                || n.rel
                    .rsplit('/')
                    .next()
                    .is_some_and(|f| f.to_lowercase() == lower)
        })
    }

    /// How a link to note `i` is written: its title, or its path when another note shares it.
    pub fn link_target_for(&self, i: usize) -> String {
        let n = &self.notes[i];
        if self.by_title.get(&n.title.to_lowercase()) == Some(&i) && !n.title.is_empty() {
            n.title.clone()
        } else {
            n.rel.trim_end_matches(".md").to_owned()
        }
    }

    /// The folders right inside `folder`.
    pub fn subfolders(&self, folder: &str) -> Vec<&str> {
        let inside = |f: &&str| !f.is_empty() && parent_of(f) == folder;
        self.folders
            .iter()
            .map(String::as_str)
            .filter(inside)
            .collect()
    }

    /// The notes right inside `folder`, by title.
    pub fn notes_in(&self, folder: &str) -> Vec<&NoteEntry> {
        let mut notes: Vec<_> = self.notes.iter().filter(|n| n.folder() == folder).collect();
        notes.sort_by_key(|n| n.title.to_lowercase());
        notes
    }

    /// The notes linking to note `i`, by title, each with the line of text its link is in.
    pub fn mentions(&self, i: usize) -> Vec<(usize, String)> {
        let mut sources = self.incoming[i].clone();
        sources.sort_by_key(|&j| self.notes[j].title.to_lowercase());
        let links_here = |line: &&str| {
            links::wiki_links(line)
                .iter()
                .any(|w| self.resolve(&w.target) == Some(i))
        };
        let context = |j: usize| {
            let line = self.notes[j].body.lines().find(links_here).unwrap_or("");
            let line = line.trim().trim_start_matches(['-', '*', '>', '#', ' ']);
            line.to_owned()
        };
        sources.into_iter().map(|j| (j, context(j))).collect()
    }

    /// Where a relative link in the note at `note_rel` leads: the note it names, or the file.
    pub fn local_link(&self, note_rel: &str, url: &str) -> Option<(Option<String>, PathBuf)> {
        let path = self.resolve_url(note_rel, url)?;
        let rel = path
            .strip_prefix(&self.root)
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/"));
        Some((rel.filter(|r| self.index_of(r).is_some()), path))
    }

    pub fn all_tags(&self) -> Vec<(String, usize)> {
        let mut counts: HashMap<String, (String, usize)> = HashMap::new();
        for n in &self.notes {
            for t in &n.tags {
                counts
                    .entry(t.to_lowercase())
                    .or_insert_with(|| (t.clone(), 0))
                    .1 += 1;
            }
        }
        let mut v: Vec<(String, usize)> = counts.into_values().collect();
        v.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });
        v
    }

    /// A free `folder/slug.md` for `title`, skipping `except` (the note's own current path).
    fn free_path(&self, folder: &str, title: &str, except: Option<&str>) -> String {
        let slug = slugify(title);
        for n in 1.. {
            let name = if n == 1 { format!("{slug}.md") } else { format!("{slug}-{n}.md") };
            let rel = join_rel(folder, &name);
            if Some(rel.as_str()) == except {
                return rel;
            }
            let taken = self.by_path.contains_key(&rel) || self.path_of(&rel).exists();
            if !taken {
                return rel;
            }
        }
        unreachable!()
    }

    /// A title not used by another note: `Untitled`, `Untitled 2`, …
    pub fn free_title(&self, base: &str) -> String {
        for n in 1.. {
            let t = if n == 1 { base.to_owned() } else { format!("{base} {n}") };
            if !self.by_title.contains_key(&t.to_lowercase()) {
                return t;
            }
        }
        unreachable!()
    }

    pub fn create_note(&mut self, folder: &str, title: &str, body: &str) -> io::Result<usize> {
        let rel = self.free_path(folder, title, None);
        let mut file = NoteFile::new(title);
        file.body = body.to_owned();
        if !folder.is_empty() {
            fs::create_dir_all(self.path_of(folder))?;
            self.add_folder_chain(folder);
        }
        fs::write(self.path_of(&rel), file.serialize())?;
        let entry = entry_from(rel.clone(), file);
        self.notes.push(entry);
        self.notes.sort_by(|a, b| a.rel.cmp(&b.rel));
        self.reindex();
        Ok(self.index_of(&rel).expect("just added"))
    }

    fn add_folder_chain(&mut self, folder: &str) {
        let mut acc = String::new();
        for part in folder.split('/') {
            acc = join_rel(&acc, part);
            if !self.folders.contains(&acc) {
                self.folders.push(acc.clone());
            }
        }
        self.folders.sort();
    }

    /// Saves note `i`'s title, tags, related notes and body. A new title renames the file (to the slug of the
    /// title) and rewrites links to it in every other note. Returns the note's index afterwards
    /// and the paths of other notes whose text changed.
    pub fn save_note(
        &mut self,
        i: usize,
        title: &str,
        tags: &[String],
        related: &[String],
        body: &str,
    ) -> io::Result<(usize, Vec<String>)> {
        let title = title.trim();
        let title = if title.is_empty() { "Untitled" } else { title };
        let old = self.notes[i].clone();
        let tags = normalize_tags(tags.to_vec());
        let related = note::normalize_related(related.to_vec());
        let renamed = old.title != title;
        let body = &note::normalize_body(body);
        let unchanged =
            !renamed && old.tags == tags && old.meta.related == related && old.body == *body;
        if unchanged {
            return Ok((i, Vec::new()));
        }
        let mut meta = old.meta.clone();
        meta.title = title.to_owned();
        meta.tags = tags;
        meta.related = related;
        if meta.created.is_empty() {
            meta.created = note::now_iso();
        }
        meta.updated = note::now_iso();
        let file = NoteFile {
            meta,
            body: body.to_owned(),
        };
        let mut touched = Vec::new();
        let mut rel = old.rel.clone();
        if renamed {
            // Links that reach this note by its old title or path, before the index changes.
            let new_rel = self.free_path(old.folder(), title, Some(&old.rel));
            if new_rel != old.rel {
                fs::rename(self.path_of(&old.rel), self.path_of(&new_rel))?;
                rel = new_rel;
            }
            let new_target = if self
                .by_title
                .get(&title.to_lowercase())
                .is_some_and(|&j| j != i)
            {
                rel.trim_end_matches(".md").to_owned()
            } else {
                title.to_owned()
            };
            touched = self.rewrite_links_to(i, &old.rel, &rel, Some(&new_target))?;
        }
        fs::write(self.path_of(&rel), file.serialize())?;
        self.notes[i] = entry_from(rel.clone(), file);
        self.notes.sort_by(|a, b| a.rel.cmp(&b.rel));
        self.reindex();
        Ok((self.index_of(&rel).expect("saved"), touched))
    }

    /// Rewrites links in other notes that point at note `i` (found while the index still has
    /// its old title and path): wiki links and related notes to `new_wiki` (when given; path-style wiki links move
    /// with the file either way) and relative markdown links to the new path.
    fn rewrite_links_to(
        &mut self,
        i: usize,
        old_rel: &str,
        new_rel: &str,
        new_wiki: Option<&str>,
    ) -> io::Result<Vec<String>> {
        let old_title = self.notes[i].title.clone();
        let mut touched = Vec::new();
        for j in 0..self.notes.len() {
            if j == i {
                continue;
            }
            let body = &self.notes[j].body;
            let note_dir = self.notes[j].folder().to_owned();
            let new_target = |t: &str| {
                if self.resolve(t) != Some(i) {
                    return None;
                }
                let by_title = t.eq_ignore_ascii_case(&old_title);
                match (by_title, new_wiki) {
                    (true, Some(w)) => Some(w.to_owned()),
                    (true, None) => None,
                    (false, _) => Some(new_rel.trim_end_matches(".md").to_owned()),
                }
                .filter(|n| n != t)
            };
            let rewritten_wiki = links::rewrite_wiki_targets(body, new_target);
            let new_related = map_related(&self.notes[j].meta.related, new_target);
            let body2 = rewritten_wiki.as_deref().unwrap_or(body);
            let rewritten_md = links::rewrite_md_urls(body2, |u| {
                if is_external(u) {
                    return None;
                }
                let target = normalize_rel(&join_rel(&note_dir, &links::decode_url(u)))?;
                (target == old_rel).then(|| relative_url(&note_dir, new_rel))
            });
            let new_body = rewritten_md.or(rewritten_wiki);
            if new_body.is_some() || new_related.is_some() {
                let n = &self.notes[j];
                let mut file = NoteFile {
                    meta: n.meta.clone(),
                    body: new_body.unwrap_or_else(|| n.body.clone()),
                };
                if let Some(related) = new_related {
                    file.meta.related = related;
                }
                file.meta.updated = note::now_iso();
                fs::write(self.path_of(&self.notes[j].rel), file.serialize())?;
                let rel = self.notes[j].rel.clone();
                self.notes[j] = entry_from(rel.clone(), file);
                touched.push(rel);
            }
        }
        Ok(touched)
    }

    /// Moves note `i` into `folder`, fixing its own relative asset links and every link to it.
    pub fn move_note(&mut self, i: usize, folder: &str) -> io::Result<(usize, Vec<String>)> {
        let old = self.notes[i].clone();
        if old.folder() == folder {
            return Ok((i, Vec::new()));
        }
        let file_name = format!("{}.md", old.stem());
        let mut new_rel = join_rel(folder, &file_name);
        if self.by_path.contains_key(&new_rel) || self.path_of(&new_rel).exists() {
            new_rel = self.free_path(folder, &old.title, None);
        }
        if !folder.is_empty() {
            fs::create_dir_all(self.path_of(folder))?;
            self.add_folder_chain(folder);
        }
        fs::rename(self.path_of(&old.rel), self.path_of(&new_rel))?;
        let mut touched = self.rewrite_links_to(i, &old.rel, &new_rel, None)?;
        let file = NoteFile {
            meta: old.meta.clone(),
            body: body_from_folder(&old, folder),
        };
        fs::write(self.path_of(&new_rel), file.serialize())?;
        self.notes[i] = entry_from(new_rel.clone(), file);
        self.notes.sort_by(|a, b| a.rel.cmp(&b.rel));
        self.reindex();
        touched.push(new_rel.clone());
        Ok((self.index_of(&new_rel).expect("moved"), touched))
    }

    /// Copies note `i` into `folder`. The copy keeps its title unless a note there has it.
    pub fn copy_note(&mut self, i: usize, folder: &str) -> io::Result<usize> {
        let n = &self.notes[i];
        let file = NoteFile {
            meta: n.meta.clone(),
            body: body_from_folder(n, folder),
        };
        let title = self.copy_title(&n.title, folder);
        self.add_copy(file, title, folder)
    }

    /// `copy_note` for a note of another workspace. Its files come along, as in `import_note`.
    pub fn copy_note_from(&mut self, src: &Workspace, i: usize, folder: &str) -> io::Result<usize> {
        let n = &src.notes[i];
        let title = self.copy_title(&n.title, folder);
        let file = self.imported(src, n, folder);
        self.add_copy(file, title, folder)
    }

    fn copy_title(&self, title: &str, folder: &str) -> String {
        let taken = |t: &str| {
            let t = t.to_lowercase();
            let here = |n: &&NoteEntry| n.folder() == folder;
            self.notes
                .iter()
                .filter(here)
                .any(|n| n.title.to_lowercase() == t)
        };
        if taken(title) { copy_name(title, taken) } else { title.to_owned() }
    }

    fn add_copy(&mut self, mut file: NoteFile, title: String, folder: &str) -> io::Result<usize> {
        let rel = self.free_path(folder, &title, None);
        file.meta.title = title;
        file.meta.created = note::now_iso();
        self.restore_note(&rel, &file.serialize())
    }

    /// Copies folder `from`, with everything in it, into `parent`, which may be inside of it. The
    /// copy keeps its name unless something there has it. Links between the folder's notes lead
    /// to their copies. Returns the copy's path; on failure nothing of it stays behind.
    pub fn copy_folder(&mut self, from: &str, parent: &str) -> io::Result<String> {
        let to = self.copy_folder_path(from, parent);
        let titles = self.titles_in(from, &to);
        let changes: Vec<(String, Option<NoteFile>)> = self
            .notes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let rel = moved_path(&n.rel, from, &to)?;
                Some((rel, self.file_after_folder_move(i, from, &to)))
            })
            .collect();
        let dst = self.path_of(&to);
        let copied = copy_dir(&self.path_of(from), &dst).and_then(|()| {
            self.rescan()?;
            for (rel, file) in changes {
                if let (Some(i), Some(file)) = (self.index_of(&rel), file) {
                    self.notes[i].body = file.body;
                    self.notes[i].meta = file.meta;
                }
            }
            self.finish_copy(&to, &titles)
        });
        self.after_copy(copied, to)
    }

    /// `copy_folder` for a folder of another workspace.
    pub fn copy_folder_from(
        &mut self,
        src: &Workspace,
        from: &str,
        parent: &str,
    ) -> io::Result<String> {
        let to = self.copy_folder_path(from, parent);
        self.import_folder_as(src, from, &to)?;
        let copied = self.finish_copy(&to, &src.titles_in(from, &to));
        self.after_copy(copied, to)
    }

    fn after_copy(&mut self, copied: io::Result<()>, to: String) -> io::Result<String> {
        if let Err(e) = copied {
            let _ = fs::remove_dir_all(self.path_of(&to));
            let _ = self.rescan();
            return Err(e);
        }
        Ok(to)
    }

    fn copy_folder_path(&self, from: &str, parent: &str) -> String {
        let name = from.rsplit('/').next().unwrap_or(from);
        let taken = |n: &str| self.path_of(&join_rel(parent, n)).exists();
        let name = if taken(name) { copy_name(name, taken) } else { name.to_owned() };
        join_rel(parent, &name)
    }

    /// The titles (in lower case) that name a note in folder `from`, and the note's path once the
    /// folder is `to`.
    fn titles_in(&self, from: &str, to: &str) -> HashMap<String, String> {
        self.by_title
            .iter()
            .filter_map(|(t, &i)| Some((t.clone(), moved_path(&self.notes[i].rel, from, to)?)))
            .collect()
    }

    /// Writes the notes just copied to folder `to`. They count as new, and a link among them by a
    /// title that another note has too (the original) names the copy's path instead.
    fn finish_copy(&mut self, to: &str, titles: &HashMap<String, String>) -> io::Result<()> {
        let now = note::now_iso();
        let copies: Vec<usize> = (0..self.notes.len())
            .filter(|&i| in_folder(&self.notes[i].rel, to))
            .collect();
        for &i in &copies {
            self.notes[i].meta.created = now.clone();
        }
        self.reindex();
        for i in copies {
            let n = &self.notes[i];
            let copy_of = |t: &str| {
                let rel = titles.get(&t.trim().to_lowercase())?;
                let other = self.resolve(t).is_none_or(|j| self.notes[j].rel != *rel);
                other.then(|| rel.trim_end_matches(".md").to_owned())
            };
            let mut file = NoteFile {
                meta: n.meta.clone(),
                body: links::redirect_titles(&n.body, copy_of).unwrap_or_else(|| n.body.clone()),
            };
            if let Some(related) = map_related(&n.meta.related, copy_of) {
                file.meta.related = related;
            }
            fs::write(self.path_of(&n.rel), file.serialize())?;
            self.notes[i] = entry_from(n.rel.clone(), file);
        }
        self.reindex();
        Ok(())
    }

    /// Copies note `i` of another workspace `src` into `folder` here, under a free name when its
    /// file name is taken. Files its relative links point at (images, attachments) are copied
    /// into `.assets` and the links rewritten to them. Returns its index here; the caller
    /// deletes the original.
    pub fn import_note(&mut self, src: &Workspace, i: usize, folder: &str) -> io::Result<usize> {
        let n = &src.notes[i];
        let file = self.imported(src, n, folder);
        self.restore_note(
            &join_rel(folder, &format!("{}.md", n.stem())),
            &file.serialize(),
        )
    }

    /// Note `n` of `src` as it goes into `folder` here, its files copied.
    fn imported(&self, src: &Workspace, n: &NoteEntry, folder: &str) -> NoteFile {
        let body = links::rewrite_md_urls(&n.body, |u| {
            if is_external(u) || u.starts_with('#') {
                return None;
            }
            let path = src.resolve_url(&n.rel, u)?;
            let file = path.is_file()
                && path.starts_with(&src.root)
                && path.extension().is_none_or(|e| e != "md");
            if !file {
                return None;
            }
            let copied = self.import_asset(&path).ok()?;
            Some(relative_url(folder, &copied))
        });
        NoteFile {
            meta: n.meta.clone(),
            body: body.unwrap_or_else(|| n.body.clone()),
        }
    }

    pub fn delete_note(&mut self, i: usize) -> io::Result<()> {
        let rel = self.notes[i].rel.clone();
        match fs::remove_file(self.path_of(&rel)) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        self.notes.remove(i);
        self.reindex();
        Ok(())
    }

    /// Puts a note's text back at `rel`, or beside it under a free name when `rel` is taken (or
    /// isn't a plain path inside the workspace). Returns its index.
    pub fn restore_note(&mut self, rel: &str, content: &str) -> io::Result<usize> {
        let plain = rel.ends_with(".md")
            && !rel.starts_with('/')
            && rel.split('/').all(|p| !p.is_empty() && !is_hidden(p));
        let folder = if plain { parent_of(rel) } else { "" };
        let stem = rel
            .rsplit('/')
            .next()
            .unwrap_or(rel)
            .trim_end_matches(".md");
        let taken = !plain || self.by_path.contains_key(rel) || self.path_of(rel).exists();
        let rel = if taken { self.free_path(folder, stem, None) } else { rel.to_owned() };
        if !folder.is_empty() {
            fs::create_dir_all(self.path_of(folder))?;
            self.add_folder_chain(folder);
        }
        fs::write(self.path_of(&rel), content)?;
        self.notes
            .push(entry_from(rel.clone(), NoteFile::parse(content)));
        self.notes.sort_by(|a, b| a.rel.cmp(&b.rel));
        self.reindex();
        Ok(self.index_of(&rel).expect("just restored"))
    }

    /// A path for a folder `name` in `parent` that nothing has yet: `name`, `name 2`, …
    pub fn free_folder(&self, parent: &str, name: &str) -> String {
        let mut rel = join_rel(parent, name);
        let mut n = 2;
        while self.path_of(&rel).exists() {
            rel = join_rel(parent, &format!("{name} {n}"));
            n += 1;
        }
        rel
    }

    pub fn create_folder(&mut self, parent: &str, name: &str) -> io::Result<String> {
        let clean = folder_name(name);
        let clean = if clean.is_empty() { "New folder".to_owned() } else { clean };
        let rel = self.free_folder(parent, &clean);
        fs::create_dir_all(self.path_of(&rel))?;
        self.add_folder_chain(&rel);
        self.revision += 1;
        Ok(rel)
    }

    /// Renames or moves folder `from`, with everything in it, to `to` (links follow). When `to`
    /// is a folder already, the notes are moved into it. Returns the notes whose text changed.
    pub fn move_folder(&mut self, from: &str, to: &str) -> io::Result<Vec<String>> {
        if from == to || in_folder(to, from) {
            return Ok(Vec::new());
        }
        let (src, dst) = (self.path_of(from), self.path_of(to));
        // On a case-insensitive disk, `Notes` "exists" when `notes` is renamed to it.
        let same = || matches!((src.canonicalize(), dst.canonicalize()), (Ok(a), Ok(b)) if a == b);
        if dst.exists() && !same() {
            return self.merge_folder(from, to);
        }
        // Links are looked up while the index and the disk still have the old paths.
        let files: Vec<Option<NoteFile>> = (0..self.notes.len())
            .map(|i| self.file_after_folder_move(i, from, to))
            .collect();
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p)?;
        }
        fs::rename(&src, &dst)?;

        for f in &mut self.folders {
            if let Some(moved) = moved_path(f, from, to) {
                *f = moved;
            }
        }
        self.add_folder_chain(to);
        let mut touched = Vec::new();
        let mut result = Ok(());
        for (n, changed) in self.notes.iter_mut().zip(files) {
            let moved = moved_path(&n.rel, from, to);
            if moved.is_none() && changed.is_none() {
                continue;
            }
            let rewrite = changed.is_some();
            let mut file = changed.unwrap_or_else(|| NoteFile {
                meta: n.meta.clone(),
                body: n.body.clone(),
            });
            let rel = moved.clone().unwrap_or_else(|| n.rel.clone());
            if rewrite {
                if moved.is_none() {
                    file.meta.updated = note::now_iso();
                }
                result = result.and(fs::write(self.root.join(&rel), file.serialize()));
                touched.push(rel.clone());
            }
            *n = entry_from(rel, file);
        }
        self.notes.sort_by(|a, b| a.rel.cmp(&b.rel));
        self.reindex();
        result.map(|()| touched)
    }

    /// Note `i` with its links fixed for folder `from` becoming `to`, if any change.
    fn file_after_folder_move(&self, i: usize, from: &str, to: &str) -> Option<NoteFile> {
        let n = &self.notes[i];
        let note_moves = in_folder(&n.rel, from);
        let dir = moved_path(n.folder(), from, to).unwrap_or_else(|| n.folder().to_owned());
        let wiki = self.wiki_after_folder_move(&n.body, from, to);
        let body = wiki.as_deref().unwrap_or(&n.body);
        let md = links::rewrite_md_urls(body, |u| {
            if is_external(u) || u.starts_with('#') {
                return None;
            }
            let target = self.resolve_rel(&n.rel, u)?;
            let from_note = normalize_rel(&join_rel(n.folder(), &links::decode_url(u)));
            let relative = from_note.as_deref() == Some(target.as_str());
            match moved_path(&target, from, to) {
                // Both move together.
                Some(_) if note_moves && relative => None,
                Some(moved) => Some(relative_url(&dir, &moved)),
                None if note_moves && relative => Some(relative_url(&dir, &target)),
                None => None,
            }
            .filter(|new| new != u)
        });
        let related = self.related_after_folder_move(&n.meta.related, from, to);
        let body = md.or(wiki);
        if body.is_none() && related.is_none() {
            return None;
        }
        let mut file = NoteFile {
            meta: n.meta.clone(),
            body: body.unwrap_or_else(|| n.body.clone()),
        };
        if let Some(related) = related {
            file.meta.related = related;
        }
        Some(file)
    }

    /// Rewrites wiki links in `body` that name a note in folder `from` by its path. Links by
    /// title stay as they are.
    fn wiki_after_folder_move(&self, body: &str, from: &str, to: &str) -> Option<String> {
        links::rewrite_wiki_targets(body, |t| self.target_after_folder_move(t, from, to))
    }

    /// `wiki_after_folder_move` for related notes.
    fn related_after_folder_move(
        &self,
        related: &[String],
        from: &str,
        to: &str,
    ) -> Option<Vec<String>> {
        map_related(related, |t| self.target_after_folder_move(t, from, to))
    }

    fn target_after_folder_move(&self, t: &str, from: &str, to: &str) -> Option<String> {
        if self.by_title.contains_key(&t.trim().to_lowercase()) {
            return None;
        }
        let moved = moved_path(&self.notes[self.resolve(t)?].rel, from, to)?;
        Some(moved.trim_end_matches(".md").to_owned()).filter(|new| new != t)
    }

    /// `resolve_url` as a path inside the workspace.
    fn resolve_rel(&self, note_rel: &str, url: &str) -> Option<String> {
        let path = self.resolve_url(note_rel, url)?;
        let rel = path.strip_prefix(&self.root).ok()?;
        Some(rel.to_string_lossy().replace('\\', "/"))
    }

    /// Moves the notes of folder `from` into the existing folder `to`. Other files stay, and
    /// `from` with them.
    fn merge_folder(&mut self, from: &str, to: &str) -> io::Result<Vec<String>> {
        let inside: Vec<String> = self
            .notes
            .iter()
            .filter(|n| in_folder(&n.rel, from))
            .map(|n| n.rel.clone())
            .collect();
        let mut touched = Vec::new();
        for rel in inside {
            let Some(i) = self.index_of(&rel) else {
                continue;
            };
            let sub = parent_of(&rel)[from.len()..].trim_start_matches('/');
            let (_, t) = self.move_note(i, &join_rel(to, sub))?;
            touched.extend(t);
        }
        remove_empty_dirs(&self.path_of(from))?;
        self.rescan()?;
        Ok(touched)
    }

    /// Copies folder `from` of another workspace `src`, with everything in it, into `parent`
    /// here, under a free name when its name is taken. Files outside the folder that its notes
    /// link to are copied into `.assets`. Returns the folder's path here; the caller deletes the
    /// original. On failure nothing of the folder stays behind here.
    pub fn import_folder(
        &mut self,
        src: &Workspace,
        from: &str,
        parent: &str,
    ) -> io::Result<String> {
        let to = self.free_folder(parent, from.rsplit('/').next().unwrap_or(from));
        self.import_folder_as(src, from, &to)?;
        Ok(to)
    }

    fn import_folder_as(&mut self, src: &Workspace, from: &str, to: &str) -> io::Result<()> {
        let dst = self.path_of(to);
        copy_dir(&src.path_of(from), &dst)
            .and_then(|()| self.adopt_imported_folder(src, from, to))
            .inspect_err(|_| {
                let _ = fs::remove_dir_all(&dst);
            })
    }

    /// Fixes the links of the notes just copied to folder `to` and adds them to the index.
    fn adopt_imported_folder(&mut self, src: &Workspace, from: &str, to: &str) -> io::Result<()> {
        let mut notes = Vec::new();
        let mut folders = Vec::new();
        scan(&self.root, to, &mut notes, &mut folders)?;
        for n in &mut notes {
            let old_rel = moved_path(&n.rel, to, from).expect("scanned inside `to`");
            let wiki = src.wiki_after_folder_move(&n.body, from, to);
            let body = wiki.as_deref().unwrap_or(&n.body);
            let mut failed = None;
            let md = links::rewrite_md_urls(body, |u| {
                if is_external(u) || u.starts_with('#') {
                    return None;
                }
                let target = src.resolve_rel(&old_rel, u)?;
                let from_note =
                    normalize_rel(&join_rel(parent_of(&old_rel), &links::decode_url(u)));
                if let Some(moved) = moved_path(&target, from, to) {
                    // Links between things in the folder still hold, unless written from the root.
                    return (from_note.as_deref() != Some(target.as_str()))
                        .then(|| relative_url(parent_of(&n.rel), &moved));
                }
                let path = src.path_of(&target);
                if !path.is_file() || path.extension().is_some_and(|e| e == "md") {
                    return None;
                }
                match self.import_asset(&path) {
                    Ok(asset) => Some(relative_url(parent_of(&n.rel), &asset)),
                    Err(e) => {
                        failed = Some(e);
                        None
                    }
                }
            });
            if let Some(e) = failed {
                return Err(e);
            }
            let body = md.or(wiki);
            let related = src.related_after_folder_move(&n.meta.related, from, to);
            if body.is_some() || related.is_some() {
                let mut file = NoteFile {
                    meta: n.meta.clone(),
                    body: body.unwrap_or_else(|| n.body.clone()),
                };
                if let Some(related) = related {
                    file.meta.related = related;
                }
                fs::write(self.path_of(&n.rel), file.serialize())?;
                *n = entry_from(n.rel.clone(), file);
            }
        }
        self.notes.extend(notes);
        self.notes.sort_by(|a, b| a.rel.cmp(&b.rel));
        self.folders.extend(folders);
        self.add_folder_chain(to);
        self.reindex();
        Ok(())
    }

    /// Deletes folder `rel` and everything in it.
    pub fn delete_folder(&mut self, rel: &str) -> io::Result<()> {
        let p = self.path_of(rel);
        if p.exists() {
            fs::remove_dir_all(&p)?;
        }
        let prefix = format!("{rel}/");
        self.notes.retain(|n| !n.rel.starts_with(&prefix));
        self.folders.retain(|f| f != rel && !f.starts_with(&prefix));
        self.reindex();
        Ok(())
    }

    /// Copies a media file into `.assets` under a free, file-safe name. Returns its relative path.
    pub fn import_asset(&self, src: &Path) -> io::Result<String> {
        let dir = self.root.join(ASSETS_DIR);
        fs::create_dir_all(&dir)?;
        let stem = src
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = src
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        // The same file dropped twice reuses the first copy.
        let len = fs::metadata(src)?.len();
        let same = |dest: &Path| match (fs::read(src), fs::read(dest)) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        };
        self.add_asset(&stem, &ext, len, same, |dest| fs::copy(src, dest).map(drop))
    }

    /// Writes media bytes (e.g. a pasted image) into `.assets` as `<stem>.<ext>`, or
    /// `<stem>-2.<ext>`, …. The same bytes pasted twice reuse the first file.
    pub fn import_bytes(&self, stem: &str, ext: &str, bytes: &[u8]) -> io::Result<String> {
        let len = bytes.len() as u64;
        let same = |dest: &Path| fs::read(dest).is_ok_and(|b| b == bytes);
        self.add_asset(stem, ext, len, same, |dest| fs::write(dest, bytes))
    }

    /// Puts a file into `.assets` as `<slug>.<ext>`, `<slug>-2.<ext>`, … with `write`, or finds
    /// that one of them of `len` bytes is the `same` already. Returns its relative path.
    fn add_asset(
        &self,
        stem: &str,
        ext: &str,
        len: u64,
        same: impl Fn(&Path) -> bool,
        write: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<String> {
        let dir = self.root.join(ASSETS_DIR);
        fs::create_dir_all(&dir)?;
        let base = slugify(stem);
        for n in 1.. {
            let name = if n == 1 { base.clone() } else { format!("{base}-{n}") };
            let name = if ext.is_empty() { name } else { format!("{name}.{ext}") };
            let dest = dir.join(&name);
            if dest.exists() {
                if fs::metadata(&dest).is_ok_and(|m| m.len() == len) && same(&dest) {
                    return Ok(format!("{ASSETS_DIR}/{name}"));
                }
                continue;
            }
            write(&dest)?;
            return Ok(format!("{ASSETS_DIR}/{name}"));
        }
        unreachable!()
    }

    /// The file a note's markdown url points at: relative to the note's folder, else to the
    /// workspace root.
    pub fn resolve_url(&self, note_rel: &str, url: &str) -> Option<PathBuf> {
        if is_external(url) {
            return None;
        }
        let decoded = links::decode_url(url);
        let from_note =
            normalize_rel(&join_rel(parent_of(note_rel), &decoded)).map(|r| self.path_of(&r));
        if let Some(p) = from_note.as_ref().filter(|p| p.exists()) {
            return Some(p.clone());
        }
        let from_root = normalize_rel(decoded.trim_start_matches('/')).map(|r| self.path_of(&r));
        from_root.filter(|p| p.exists()).or(from_note)
    }
}

/// Resolves `.` and `..` in a relative path; `None` when it climbs out of the root.
pub fn normalize_rel(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for p in path.split(['/', '\\']) {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

/// The relative url from a note in folder `from_dir` to workspace path `target`.
pub fn relative_url(from_dir: &str, target: &str) -> String {
    let from: Vec<&str> = from_dir.split('/').filter(|s| !s.is_empty()).collect();
    let to: Vec<&str> = target.split('/').filter(|s| !s.is_empty()).collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".to_owned(); from.len() - common];
    parts.extend(to[common..].iter().map(|s| (*s).to_owned()));
    let url = parts.join("/");
    url.replace(' ', "%20")
}

/// Note `n`'s body for being in `folder`: its relative links start from there.
fn body_from_folder(n: &NoteEntry, folder: &str) -> String {
    if n.folder() == folder {
        return n.body.clone();
    }
    links::rewrite_md_urls(&n.body, |u| {
        if is_external(u) || u.starts_with('#') {
            return None;
        }
        let target = normalize_rel(&join_rel(n.folder(), &links::decode_url(u)))?;
        Some(relative_url(folder, &target)).filter(|n| n != u)
    })
    .unwrap_or_else(|| n.body.clone())
}

/// Related notes with the targets `map` returns a new one for replaced. Returns `None` when
/// nothing changed.
fn map_related(related: &[String], map: impl Fn(&str) -> Option<String>) -> Option<Vec<String>> {
    let new: Vec<Option<String>> = related.iter().map(|t| map(t)).collect();
    new.iter().any(Option::is_some).then(|| {
        let all = new.into_iter().zip(related);
        note::normalize_related(all.map(|(n, t)| n.unwrap_or_else(|| t.clone())).collect())
    })
}

fn entry_from(rel: String, mut file: NoteFile) -> NoteEntry {
    file.body = note::normalize_body(&file.body);
    let title = if file.meta.title.trim().is_empty() {
        derive_title(&rel, &file.body)
    } else {
        file.meta.title.clone()
    };
    let link_targets = links::wiki_links(&file.body)
        .into_iter()
        .map(|l| l.target)
        .chain(file.meta.related.iter().cloned())
        .collect();
    NoteEntry {
        rel,
        title,
        tags: file.meta.tags.clone(),
        updated: file.meta.updated.clone(),
        link_targets,
        body: file.body,
        meta: file.meta,
    }
}

/// A title for a note without one: its first `# heading`, else its file name.
fn derive_title(rel: &str, body: &str) -> String {
    if let Some(first) = body.lines().map(str::trim).find(|l| !l.is_empty())
        && let Some(h) = first.strip_prefix("# ")
        && !h.is_empty()
    {
        return h.to_owned();
    }

    let name = rel.rsplit('/').next().unwrap_or(rel);
    name.strip_suffix(".md").unwrap_or(name).replace('_', " ")
}

fn scan(
    root: &Path,
    rel: &str,
    notes: &mut Vec<NoteEntry>,
    folders: &mut Vec<String>,
) -> io::Result<()> {
    let dir = if rel.is_empty() { root.to_path_buf() } else { root.join(rel) };
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_hidden(&name) {
            continue;
        }
        let ty = entry.file_type()?;
        let child = join_rel(rel, &name);
        if ty.is_dir() {
            if name == "node_modules" || name == "target" {
                continue;
            }
            folders.push(child.clone());
            scan(root, &child, notes, folders)?;
        } else if ty.is_file() && name.to_lowercase().ends_with(".md") {
            let Ok(src) = fs::read_to_string(entry.path()) else {
                continue;
            };
            notes.push(entry_from(child, NoteFile::parse(&src)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::open(dir.path()).unwrap();
        (dir, ws)
    }

    #[test]
    fn folder_names_stay_visible_and_inside() {
        assert_eq!(folder_name(" a/b: c "), "a-b- c");
        assert_eq!(folder_name(".hidden"), "hidden");
        assert_eq!(folder_name(".."), "");
        assert_eq!(folder_name("  "), "");
    }

    #[test]
    fn creates_notes_with_slug_names_and_resolves_titles() {
        let (_d, mut ws) = ws();
        let a = ws.create_note("", "My First Note", "Hello").unwrap();
        assert_eq!(ws.notes[a].rel, "my-first-note.md");
        let b = ws.create_note("", "My First Note!", "").unwrap();
        assert_eq!(ws.notes[b].rel, "my-first-note-2.md");
        assert_eq!(ws.resolve("my first note"), ws.index_of("my-first-note.md"));
        assert_eq!(
            ws.resolve("my-first-note-2"),
            ws.index_of("my-first-note-2.md")
        );
    }

    #[test]
    fn renaming_updates_file_name_and_backlinks() {
        let (_d, mut ws) = ws();
        let target = ws.create_note("", "Alpha", "").unwrap();
        let _ = target;
        ws.create_note("", "Linker", "See [[Alpha]] and [[alpha#Part|this]].")
            .unwrap();
        let i = ws.resolve("Alpha").unwrap();
        assert_eq!(ws.incoming[i].len(), 1);
        let (i, touched) = ws.save_note(i, "Beta Release", &[], &[], "").unwrap();
        assert_eq!(ws.notes[i].rel, "beta-release.md");
        assert!(!ws.path_of("alpha.md").exists());
        assert_eq!(touched, vec!["linker.md".to_owned()]);
        let linker = &ws.notes[ws.index_of("linker.md").unwrap()];
        assert_eq!(
            linker.body,
            "See [[Beta Release]] and [[Beta Release#Part|this]].\n"
        );
        assert_eq!(ws.incoming[i].len(), 1);
        let on_disk = fs::read_to_string(ws.path_of("linker.md")).unwrap();
        assert!(on_disk.contains("[[Beta Release]]"));
    }

    #[test]
    fn related_notes_link_like_the_body_does() {
        let (_d, mut ws) = ws();
        ws.create_note("", "Alpha", "").unwrap();
        ws.create_note("", "Both", "In text: [[Alpha]]").unwrap();
        ws.create_note("", "Only", "No link here").unwrap();
        let relate = |ws: &mut Workspace, rel: &str, to: &str| {
            let i = ws.index_of(rel).unwrap();
            let n = ws.notes[i].clone();
            ws.save_note(i, &n.title, &n.tags, &[to.to_owned()], &n.body)
                .unwrap();
        };
        relate(&mut ws, "both.md", "alpha");
        relate(&mut ws, "only.md", "Alpha");
        let mentions = |ws: &Workspace, rel: &str| -> Vec<(String, String)> {
            let all = ws.mentions(ws.index_of(rel).unwrap());
            let named = |(j, c): (usize, String)| (ws.notes[j].title.clone(), c);
            all.into_iter().map(named).collect()
        };
        let both = |c: &str| ("Both".to_owned(), c.to_owned());
        let only = ("Only".to_owned(), String::new());
        let expected = [both("In text: [[Alpha]]"), only.clone()];
        assert_eq!(mentions(&ws, "alpha.md"), expected);

        // Renaming the note.
        let i = ws.index_of("alpha.md").unwrap();
        let (_, touched) = ws.save_note(i, "Beta, new", &[], &[], "").unwrap();
        assert_eq!(touched, ["both.md", "only.md"]);
        ws.rescan().unwrap();
        let expected = [both("In text: [[Beta, new]]"), only.clone()];
        assert_eq!(mentions(&ws, "beta-new.md"), expected);
        let related =
            |ws: &Workspace, rel: &str| ws.notes[ws.index_of(rel).unwrap()].meta.related.clone();
        assert_eq!(related(&ws, "only.md"), ["Beta, new"]);

        // Named by its path: moving it, then its folder, then copying the folder.
        relate(&mut ws, "only.md", "beta-new");
        let i = ws.index_of("beta-new.md").unwrap();
        ws.move_note(i, "a").unwrap();
        assert_eq!(related(&ws, "only.md"), ["a/beta-new"]);
        let i = ws.index_of("only.md").unwrap();
        ws.move_note(i, "a").unwrap();
        ws.move_folder("a", "b").unwrap();
        ws.rescan().unwrap();
        assert_eq!(related(&ws, "b/only.md"), ["b/beta-new"]);
        let copy = ws.copy_folder("b", "").unwrap();
        ws.rescan().unwrap();
        let copied = format!("{copy}/beta-new");
        assert_eq!(related(&ws, &format!("{copy}/only.md")), [copied]);
        assert_eq!(related(&ws, "b/only.md"), ["b/beta-new"]);
    }

    #[test]
    fn copied_folders_relate_their_own_notes() {
        let (_d, mut ws) = ws();
        let i = ws.create_note("a", "One", "").unwrap();
        ws.save_note(i, "One", &[], &["Two".into()], "").unwrap();
        ws.create_note("a", "Two", "").unwrap();
        let copy = ws.copy_folder("a", "").unwrap();
        let i = ws.index_of(&format!("{copy}/one.md")).unwrap();
        assert_eq!(ws.notes[i].meta.related, [format!("{copy}/two")]);
        let (_d2, mut other) = self::ws();
        let to = other.import_folder(&ws, &copy, "").unwrap();
        let i = other.index_of(&format!("{to}/one.md")).unwrap();
        assert_eq!(
            other.outgoing[i],
            [other.index_of(&format!("{to}/two.md")).unwrap()]
        );
    }

    #[test]
    fn moving_fixes_paths_and_asset_links() {
        let (d, mut ws) = ws();
        fs::create_dir_all(d.path().join(".assets")).unwrap();
        fs::write(d.path().join(".assets/pic.png"), b"x").unwrap();
        let i = ws.create_note("", "Pics", "![p](.assets/pic.png)").unwrap();
        ws.create_note("", "Refs", "[[pics]], [[pics.md]] and [md](pics.md)")
            .unwrap();
        let (i, _) = ws.move_note(i, "deep/er").unwrap();
        assert_eq!(ws.notes[i].rel, "deep/er/pics.md");
        assert_eq!(ws.notes[i].body, "![p](../../.assets/pic.png)\n");
        assert!(
            ws.resolve_url(&ws.notes[i].rel, "../../.assets/pic.png")
                .unwrap()
                .exists()
        );
        let refs = &ws.notes[ws.index_of("refs.md").unwrap()];
        // Title links still resolve after a move; path links follow the file.
        assert_eq!(
            refs.body,
            "[[pics]], [[deep/er/pics]] and [md](deep/er/pics.md)\n"
        );
        assert!(
            ws.folders.contains(&"deep".to_owned()) && ws.folders.contains(&"deep/er".to_owned())
        );
    }

    #[test]
    fn moving_folders_moves_their_notes() {
        let (_d, mut ws) = ws();
        ws.create_note("a", "One", "").unwrap();
        ws.create_note("a/b", "Two", "[[One]]").unwrap();
        ws.move_folder("a", "z").unwrap();
        let rels: Vec<_> = ws.notes.iter().map(|n| n.rel.clone()).collect();
        assert!(
            ws.index_of("z/one.md").is_some(),
            "{rels:?} {:?}",
            ws.folders
        );
        assert!(ws.index_of("z/b/two.md").is_some());
        assert!(!ws.folders.iter().any(|f| f.starts_with('a')));
    }

    #[test]
    fn imports_assets_once() {
        let (d, ws) = ws();
        let src = d.path().join("My Photo.PNG");
        fs::write(&src, b"img").unwrap();
        let a = ws.import_asset(&src).unwrap();
        assert_eq!(a, ".assets/my-photo.png");
        assert_eq!(ws.import_asset(&src).unwrap(), a);
        fs::write(&src, b"other").unwrap();
        assert_eq!(ws.import_asset(&src).unwrap(), ".assets/my-photo-2.png");
    }

    #[test]
    fn relative_urls() {
        assert_eq!(relative_url("", ".assets/x.png"), ".assets/x.png");
        assert_eq!(relative_url("a/b", ".assets/x.png"), "../../.assets/x.png");
        assert_eq!(relative_url("a/b", "a/c/n.md"), "../c/n.md");
        assert_eq!(normalize_rel("a/../../x"), None);
    }

    #[test]
    fn notes_without_front_matter_get_titles() {
        let (d, _) = ws();
        fs::write(d.path().join("plain-file.md"), "no heading").unwrap();
        fs::write(d.path().join("h.md"), "# Real Title\nx").unwrap();
        fs::create_dir_all(d.path().join(".git")).unwrap();
        fs::write(d.path().join(".git/x.md"), "hidden").unwrap();
        let ws = Workspace::open(d.path()).unwrap();
        let titles: Vec<_> = ws.notes.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, vec!["Real Title", "plain-file"]);
    }

    #[test]
    fn blank_notes_are_those_without_body_text() {
        let (_d, mut ws) = ws();
        let empty = ws.create_note("", "Empty", "").unwrap();
        assert!(ws.notes[empty].is_blank());
        let spaces = ws.create_note("", "Spaces", "  \n\n\t\n").unwrap();
        assert!(ws.notes[spaces].is_blank());
        let text = ws.create_note("", "Text", "\nhello\n").unwrap();
        assert!(!ws.notes[text].is_blank());
    }

    #[test]
    fn restore_puts_notes_back_or_beside() {
        let d = tempfile::tempdir().unwrap();
        let mut ws = Workspace::open(d.path()).unwrap();
        let i = ws
            .restore_note("gone/away.md", "---\ntitle: Away\n---\nback\n")
            .unwrap();
        assert_eq!(ws.notes[i].rel, "gone/away.md");
        assert_eq!(ws.notes[i].title, "Away");
        assert!(ws.folders.contains(&"gone".to_owned()));
        let j = ws.restore_note("gone/away.md", "again").unwrap();
        assert_eq!(ws.notes[j].rel, "gone/away-2.md");
        let k = ws.restore_note("../escape.md", "x").unwrap();
        assert_eq!(ws.notes[k].rel, "escape.md");
    }

    #[test]
    fn importing_a_note_copies_it_and_its_assets() {
        let (_a, mut src) = ws();
        let (_b, mut dst) = ws();
        fs::create_dir_all(src.root.join("sub")).unwrap();
        fs::write(src.root.join("sub/pic.png"), b"png").unwrap();
        let i = src
            .create_note(
                "sub",
                "Trip",
                "![](pic.png) and [site](https://x.y) and [[Other]]",
            )
            .unwrap();
        dst.create_note("", "Trip", "taken").unwrap();
        let j = dst.import_note(&src, i, "").unwrap();
        let n = &dst.notes[j];
        assert_eq!(n.rel, "trip-2.md");
        assert_eq!(n.title, "Trip");
        assert_eq!(
            n.body,
            "![](.assets/pic.png) and [site](https://x.y) and [[Other]]\n"
        );
        assert_eq!(fs::read(dst.root.join(".assets/pic.png")).unwrap(), b"png");
        // Into a folder, the asset link climbs out of it.
        let k = dst.import_note(&src, i, "a/b").unwrap();
        assert_eq!(dst.notes[k].rel, "a/b/trip.md");
        assert!(dst.notes[k].body.starts_with("![](../../.assets/pic.png)"));
        assert!(dst.folders.contains(&"a/b".to_owned()));
    }

    #[test]
    fn moving_a_folder_takes_everything_and_keeps_links() {
        let (_d, mut ws) = ws();
        ws.create_note("a", "One", "![](pic.png) ![](../top.png) [two](b/two.md)")
            .unwrap();
        ws.create_note("a/b", "Two", "[[a/one]] and [[One]]")
            .unwrap();
        ws.create_note("", "Out", "[one](a/one.md) [[a/b/two]] ![](a/pic.png)")
            .unwrap();
        fs::write(ws.root.join("a/pic.png"), b"png").unwrap();
        fs::write(ws.root.join("top.png"), b"png").unwrap();
        ws.create_folder("a", "empty").unwrap();
        ws.create_folder("", "x").unwrap();
        ws.move_folder("a", "x/a").unwrap();

        let body = |ws: &Workspace, r: &str| ws.notes[ws.index_of(r).unwrap()].body.clone();
        assert_eq!(
            body(&ws, "x/a/one.md"),
            "![](pic.png) ![](../../top.png) [two](b/two.md)\n"
        );
        assert_eq!(body(&ws, "x/a/b/two.md"), "[[x/a/one]] and [[One]]\n");
        assert_eq!(
            body(&ws, "out.md"),
            "[one](x/a/one.md) [[x/a/b/two]] ![](x/a/pic.png)\n"
        );
        assert!(ws.root.join("x/a/pic.png").is_file());
        assert!(!ws.root.join("a").exists());
        assert_eq!(ws.folders, ["x", "x/a", "x/a/b", "x/a/empty"]);
        // The index matches what's on disk.
        let fresh = Workspace::open(&ws.root).unwrap();
        assert_eq!(fresh.folders, ws.folders);
        for (a, b) in fresh.notes.iter().zip(&ws.notes) {
            assert_eq!((&a.rel, &a.body), (&b.rel, &b.body));
        }
    }

    #[test]
    fn a_folder_cannot_move_into_itself() {
        let (_d, mut ws) = ws();
        ws.create_note("a/b", "One", "").unwrap();
        ws.move_folder("a", "a/b/a").unwrap();
        assert!(ws.root.join("a/b/one.md").is_file());
        // A name that only starts the same isn't inside.
        ws.create_folder("", "ab").unwrap();
        ws.move_folder("a", "ab/a").unwrap();
        assert!(ws.index_of("ab/a/b/one.md").is_some());
    }

    #[test]
    fn renaming_onto_a_folder_merges_the_notes() {
        let (_d, mut ws) = ws();
        ws.create_note("a", "One", "").unwrap();
        ws.create_note("b", "One", "").unwrap();
        fs::write(ws.root.join("a/pic.png"), b"png").unwrap();
        ws.move_folder("a", "b").unwrap();
        assert!(ws.index_of("b/one.md").is_some() && ws.index_of("b/one-2.md").is_some());
        // The picture stayed, so its folder is still listed.
        assert!(ws.root.join("a/pic.png").is_file());
        assert_eq!(ws.folders, ["a", "b"]);
    }

    #[test]
    fn copies_notes() {
        let (_d, mut ws) = ws();
        let i = ws
            .create_note("a", "Trip", "![](pic.png) [[Trip]]")
            .unwrap();
        ws.create_note("", "Out", "[[Trip]]").unwrap();
        let rel = "a/trip.md";
        let title = |ws: &Workspace, i: usize| (ws.notes[i].rel.clone(), ws.notes[i].title.clone());
        let is = |r: &str, t: &str| (r.to_owned(), t.to_owned());
        let j = ws.copy_note(i, "a").unwrap();
        assert_eq!(title(&ws, j), is("a/trip-copy.md", "Trip copy"));
        let k = ws.copy_note(j, "a").unwrap();
        assert_eq!(title(&ws, k), is("a/trip-copy-2.md", "Trip copy 2"));
        // Elsewhere it keeps its title, and the links to the original stay with it.
        let k = ws.copy_note(ws.index_of(rel).unwrap(), "").unwrap();
        assert_eq!(title(&ws, k), is("trip.md", "Trip"));
        assert_eq!(ws.notes[k].body, "![](a/pic.png) [[Trip]]\n");
        let (_e, mut other) = self::ws();
        let i = ws.index_of(rel).unwrap();
        for t in ["Trip", "Trip copy"] {
            let j = other.copy_note_from(&ws, i, "b").unwrap();
            assert_eq!(other.notes[j].title, t);
        }
        assert_eq!(copy_name("Chapter 3", |_| false), "Chapter 3 copy");
    }

    #[test]
    fn the_oldest_note_has_the_title() {
        let (_d, mut ws) = ws();
        for (rel, created) in [("a.md", "2026-02-01"), ("b/a.md", "2026-01-01")] {
            let text = format!("---\ntitle: Same\ncreated: {created}\n---\n");
            ws.restore_note(rel, &text).unwrap();
        }
        assert_eq!(ws.notes[ws.resolve("same").unwrap()].rel, "b/a.md");
    }

    #[test]
    fn copies_folders() {
        let (_d, mut ws) = ws();
        ws.create_note("a", "One", "![](pic.png) ![](../top.png) [[a/b/two]]")
            .unwrap();
        ws.create_note("a/b", "Two", "[[One]] [[one|x]] [[Out]]\n| [[One]] |")
            .unwrap();
        ws.create_note("", "Out", "[[One]]").unwrap();
        fs::write(ws.root.join("a/pic.png"), b"png").unwrap();
        let body = |ws: &Workspace, r: &str| ws.notes[ws.index_of(r).unwrap()].body.clone();
        assert_eq!(ws.copy_folder("a", "").unwrap(), "a copy");
        assert_eq!(
            body(&ws, "a copy/one.md"),
            "![](pic.png) ![](../top.png) [[a copy/b/two]]\n"
        );
        assert_eq!(
            body(&ws, "a copy/b/two.md"),
            "[[a copy/one|One]] [[a copy/one|x]] [[Out]]\n| [[a copy/one\\|One]] |\n"
        );
        assert_eq!(
            body(&ws, "a/b/two.md"),
            "[[One]] [[one|x]] [[Out]]\n| [[One]] |\n"
        );
        assert_eq!(ws.notes[ws.resolve("One").unwrap()].rel, "a/one.md");
        assert!(ws.root.join("a copy/pic.png").is_file());
        // Into itself, once and not endlessly.
        assert_eq!(ws.copy_folder("a", "a/b").unwrap(), "a/b/a");
        assert!(ws.index_of("a/b/a/b/two.md").is_some());
        assert!(!ws.root.join("a/b/a/b/a").exists());
        assert_eq!(
            body(&ws, "a/b/a/one.md")
                .matches("../../../top.png")
                .count(),
            1
        );
        // The index matches what's on disk.
        let fresh = Workspace::open(&ws.root).unwrap();
        assert_eq!(fresh.folders, ws.folders);
        for (a, b) in fresh.notes.iter().zip(&ws.notes) {
            assert_eq!((&a.rel, &a.body), (&b.rel, &b.body));
        }
        let (_e, mut other) = self::ws();
        other.create_note("", "One", "").unwrap();
        other.notes[0].meta.created = "2020".into();
        assert_eq!(other.copy_folder_from(&ws, "a copy", "").unwrap(), "a copy");
        assert_eq!(
            other.copy_folder_from(&ws, "a copy", "").unwrap(),
            "a copy 2"
        );
        assert!(other.index_of("a copy 2/b/two.md").is_some());
    }

    #[test]
    fn importing_a_folder_copies_everything_in_it() {
        let (_a, mut src) = ws();
        let (_b, mut dst) = ws();
        src.create_note(
            "p/a",
            "One",
            "![](pic.png) ![](../../top.png) [[p/a/b/two]]",
        )
        .unwrap();
        src.create_note("p/a/b", "Two", "[one](../one.md)").unwrap();
        fs::write(src.root.join("p/a/pic.png"), b"in").unwrap();
        fs::write(src.root.join("top.png"), b"out").unwrap();
        src.create_folder("p/a", "empty").unwrap();
        dst.create_note("a", "Mine", "").unwrap();

        assert_eq!(dst.import_folder(&src, "p/a", "").unwrap(), "a 2");
        let body = |r: &str| dst.notes[dst.index_of(r).unwrap()].body.clone();
        assert_eq!(
            body("a 2/one.md"),
            "![](pic.png) ![](../.assets/top.png) [[a 2/b/two]]\n"
        );
        assert_eq!(body("a 2/b/two.md"), "[one](../one.md)\n");
        assert_eq!(fs::read(dst.root.join("a 2/pic.png")).unwrap(), b"in");
        assert_eq!(fs::read(dst.root.join(".assets/top.png")).unwrap(), b"out");
        assert_eq!(dst.folders, ["a", "a 2", "a 2/b", "a 2/empty"]);
        assert!(src.root.join("p/a/one.md").is_file());
    }
}
