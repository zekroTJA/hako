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
    /// Wiki link targets in the body, in order.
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
            self.by_title.entry(n.title.to_lowercase()).or_insert(i);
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

    /// Saves note `i`'s title, tags and body. A new title renames the file (to the slug of the
    /// title) and rewrites links to it in every other note. Returns the note's index afterwards
    /// and the paths of other notes whose text changed.
    pub fn save_note(
        &mut self,
        i: usize,
        title: &str,
        tags: &[String],
        body: &str,
    ) -> io::Result<(usize, Vec<String>)> {
        let title = title.trim();
        let title = if title.is_empty() { "Untitled" } else { title };
        let old = self.notes[i].clone();
        let tags = normalize_tags(tags.to_vec());
        let renamed = old.title != title;
        let body = &note::normalize_body(body);
        let unchanged = !renamed && old.tags == tags && old.body == *body;
        if unchanged {
            return Ok((i, Vec::new()));
        }
        let mut meta = old.meta.clone();
        meta.title = title.to_owned();
        meta.tags = tags;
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
    /// its old title and path): wiki links to `new_wiki` (when given; path-style wiki links move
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
            let rewritten_wiki = links::rewrite_wiki_targets(body, |t| {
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
            });
            let body2 = rewritten_wiki.as_deref().unwrap_or(body);
            let rewritten_md = links::rewrite_md_urls(body2, |u| {
                if is_external(u) {
                    return None;
                }
                let target = normalize_rel(&join_rel(&note_dir, &links::decode_url(u)))?;
                (target == old_rel).then(|| relative_url(&note_dir, new_rel))
            });
            let new_body = rewritten_md.or(rewritten_wiki);
            if let Some(new_body) = new_body {
                let mut file = NoteFile {
                    meta: self.notes[j].meta.clone(),
                    body: new_body,
                };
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
        // The note's own relative links now start from another folder.
        let old_dir = old.folder().to_owned();
        let own = links::rewrite_md_urls(&old.body, |u| {
            if is_external(u) || u.starts_with('#') {
                return None;
            }
            let target = normalize_rel(&join_rel(&old_dir, &links::decode_url(u)))?;
            Some(relative_url(folder, &target)).filter(|n| n != u)
        });
        let body = own.unwrap_or(old.body.clone());
        let file = NoteFile {
            meta: old.meta.clone(),
            body,
        };
        fs::write(self.path_of(&new_rel), file.serialize())?;
        self.notes[i] = entry_from(new_rel.clone(), file);
        self.notes.sort_by(|a, b| a.rel.cmp(&b.rel));
        self.reindex();
        touched.push(new_rel.clone());
        Ok((self.index_of(&new_rel).expect("moved"), touched))
    }

    /// Copies note `i` of another workspace `src` into `folder` here, under a free name when its
    /// file name is taken. Files its relative links point at (images, attachments) are copied
    /// into `.assets` and the links rewritten to them. Returns its index here; the caller
    /// deletes the original.
    pub fn import_note(&mut self, src: &Workspace, i: usize, folder: &str) -> io::Result<usize> {
        let n = &src.notes[i];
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
        let file = NoteFile {
            meta: n.meta.clone(),
            body: body.unwrap_or_else(|| n.body.clone()),
        };
        self.restore_note(
            &join_rel(folder, &format!("{}.md", n.stem())),
            &file.serialize(),
        )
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

    pub fn create_folder(&mut self, parent: &str, name: &str) -> io::Result<String> {
        let clean: String = name
            .trim()
            .chars()
            .map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c })
            .collect();
        let clean = clean.trim_matches(['.', ' ']).to_owned();
        let clean = if clean.is_empty() { "New folder".to_owned() } else { clean };
        let mut rel = join_rel(parent, &clean);
        let mut n = 2;
        while self.path_of(&rel).exists() {
            rel = join_rel(parent, &format!("{clean} {n}"));
            n += 1;
        }
        fs::create_dir_all(self.path_of(&rel))?;
        self.add_folder_chain(&rel);
        self.revision += 1;
        Ok(rel)
    }

    /// Renames or moves folder `from` to `to`, moving every note inside (links follow).
    pub fn move_folder(&mut self, from: &str, to: &str) -> io::Result<Vec<String>> {
        if from == to || to.starts_with(&format!("{from}/")) {
            return Ok(Vec::new());
        }
        let inside: Vec<String> = self
            .notes
            .iter()
            .filter(|n| n.rel.starts_with(&format!("{from}/")))
            .map(|n| n.rel.clone())
            .collect();
        let mut touched = Vec::new();
        for rel in inside {
            let Some(i) = self.index_of(&rel) else {
                continue;
            };
            let sub = parent_of(&rel)[from.len()..].trim_start_matches('/');
            let dest = join_rel(to, sub);
            let (_, t) = self.move_note(i, &dest)?;
            touched.extend(t);
        }
        // Whatever is left (assets, empty subfolders) moves as a directory when possible.
        let src = self.path_of(from);
        if src.exists() {
            let dst = self.path_of(to);
            if !dst.exists() {
                if let Some(p) = dst.parent() {
                    fs::create_dir_all(p)?;
                }
                fs::rename(&src, &dst)?;
            } else if fs::read_dir(&src)?.next().is_none() {
                fs::remove_dir(&src)?;
            }
        }
        let prefix = format!("{from}/");
        let mut folders: Vec<String> = self
            .folders
            .iter()
            .map(|f| {
                if f == from {
                    to.to_owned()
                } else if let Some(rest) = f.strip_prefix(&prefix) {
                    join_rel(to, rest)
                } else {
                    f.clone()
                }
            })
            .collect();
        folders.sort();
        folders.dedup();
        self.folders = folders;
        self.add_folder_chain(to);
        self.reindex();
        Ok(touched)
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
        let base = slugify(&stem);
        // The same file dropped twice reuses the first copy.
        let src_len = fs::metadata(src)?.len();
        for n in 1.. {
            let name = if n == 1 { base.clone() } else { format!("{base}-{n}") };
            let name = if ext.is_empty() { name } else { format!("{name}.{ext}") };
            let dest = dir.join(&name);
            if dest.exists() {
                if fs::metadata(&dest).map(|m| m.len()).ok() == Some(src_len)
                    && same_contents(src, &dest)
                {
                    return Ok(format!("{ASSETS_DIR}/{name}"));
                }
                continue;
            }
            fs::copy(src, &dest)?;
            return Ok(format!("{ASSETS_DIR}/{name}"));
        }
        unreachable!()
    }

    /// Writes media bytes (e.g. a pasted image) into `.assets` as `<stem>.<ext>`, or
    /// `<stem>-2.<ext>`, …. The same bytes pasted twice reuse the first file.
    pub fn import_bytes(&self, stem: &str, ext: &str, bytes: &[u8]) -> io::Result<String> {
        let dir = self.root.join(ASSETS_DIR);
        fs::create_dir_all(&dir)?;
        let base = slugify(stem);
        for n in 1.. {
            let name = if n == 1 { format!("{base}.{ext}") } else { format!("{base}-{n}.{ext}") };
            let dest = dir.join(&name);
            if dest.exists() {
                if fs::metadata(&dest).map(|m| m.len()).ok() == Some(bytes.len() as u64)
                    && fs::read(&dest).is_ok_and(|b| b == bytes)
                {
                    return Ok(format!("{ASSETS_DIR}/{name}"));
                }
                continue;
            }
            fs::write(&dest, bytes)?;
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

fn same_contents(a: &Path, b: &Path) -> bool {
    match (fs::read(a), fs::read(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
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
        let (i, touched) = ws.save_note(i, "Beta Release", &[], "").unwrap();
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
}
