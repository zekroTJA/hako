//! The website's files: which there are, what they're called, and writing them.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use hako_lib::links::is_external;
use hako_lib::live::is_video;
use hako_lib::settings::{SpaceIcon, WorkspaceSettings};
use hako_lib::workspace::{Workspace, in_folder, normalize_rel};

use crate::render::{Media, Targets};
use crate::{Args, image, page};

/// Lists the files of a website, so the next run can remove those of notes that are gone.
const MANIFEST: &str = ".hako-static";

pub struct Done {
    pub notes: usize,
    pub files: usize,
}

pub enum Content {
    Text(String),
    Copy(PathBuf),
}

pub struct Site {
    pub ws: Workspace,
    pub settings: WorkspaceSettings,
    pub accent: [u8; 3],
    /// The page of each note.
    pub pages: Vec<String>,
    /// The note `index.html` shows.
    pub home: Option<usize>,
    /// The attached files met so far, and where they go.
    files: RefCell<HashMap<PathBuf, String>>,
    taken: RefCell<HashSet<String>>,
}

impl Site {
    pub fn new(
        ws: Workspace,
        settings: WorkspaceSettings,
        accent: [u8; 3],
        home: Option<&str>,
    ) -> Result<Site, String> {
        let home = match home {
            Some(h) => Some(ws.resolve(h).ok_or_else(|| format!("no note \"{h}\""))?),
            None => first_note(&ws),
        };
        let mut site = Site {
            ws,
            settings,
            accent,
            pages: Vec::new(),
            home,
            files: RefCell::default(),
            taken: RefCell::new(HashSet::from(["index.html".to_owned()])),
        };
        site.pages = (site.ws.notes.iter().enumerate())
            .map(|(i, n)| {
                if home == Some(i) {
                    return "index.html".to_owned();
                }
                let path = n.rel.rsplit_once('.').map_or(n.rel.as_str(), |(p, _)| p);
                site.free(&format!("{path}.html"))
            })
            .collect();
        Ok(site)
    }

    /// `path`, or one like it that isn't taken yet. Case doesn't tell files apart everywhere.
    fn free(&self, path: &str) -> String {
        let (stem, ext) = path.rsplit_once('.').unwrap_or((path, ""));
        let dot = if ext.is_empty() { "" } else { "." };
        let mut free = path.to_owned();
        let mut n = 2;
        while !self.taken.borrow_mut().insert(free.to_lowercase()) {
            free = format!("{stem}-{n}{dot}{ext}");
            n += 1;
        }
        free
    }

    /// Where the workspace's file `path` goes on the website. Only files that notes use are put
    /// on it, and none of git's or Hako's own.
    pub fn file(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(&self.ws.root).ok()?;
        let parts: Vec<_> = rel.iter().map(|p| p.to_string_lossy()).collect();
        if !path.is_file() || matches!(parts.first()?.as_ref(), ".git" | ".hako") {
            return None;
        }
        Some(self.put(path, &parts.join("/")))
    }

    fn put(&self, path: &Path, name: &str) -> String {
        if let Some(out) = self.files.borrow().get(path) {
            return out.clone();
        }
        // Some hosts leave out files whose names start with a dot (`.assets`).
        let name: Vec<_> = name.split('/').map(|p| p.trim_start_matches('.')).collect();
        let out = self.free(&format!("files/{}", name.join("/")));
        let mut files = self.files.borrow_mut();
        files.insert(path.to_path_buf(), out.clone());
        out
    }

    /// The image on the workspace's badge, if it has one.
    pub fn icon(&self) -> Option<String> {
        let path = self.settings.icon_path(&self.ws.root)?;
        let name = path.file_name()?.to_string_lossy().into_owned();
        path.is_file().then(|| self.put(&path, &name))
    }

    pub fn emoji(&self) -> Option<&str> {
        match &self.settings.icon {
            Some(SpaceIcon::Emoji(e)) => Some(e.trim()).filter(|e| !e.is_empty()),
            _ => None,
        }
    }

    /// Every file of the website.
    fn contents(&self) -> Vec<(String, Content)> {
        let mut out: Vec<_> = (0..self.ws.notes.len())
            .map(|i| (self.pages[i].clone(), page::note(self, i)))
            .collect();
        if self.home.is_none() {
            out.push(("index.html".into(), page::empty(self)));
        }
        out.extend(page::shared(self));
        let mut out: Vec<_> = out
            .into_iter()
            .map(|(path, text)| (path, Content::Text(text)))
            .collect();
        let files = self.files.borrow();
        out.extend(
            files
                .iter()
                .map(|(from, to)| (to.clone(), Content::Copy(from.clone()))),
        );
        out
    }
}

/// The note to start on: an index or readme at the top level, else the first note there, else
/// the first of all.
fn first_note(ws: &Workspace) -> Option<usize> {
    let top = ws.notes_in("");
    let named = |name: &str| {
        top.iter()
            .find(|n| n.stem().eq_ignore_ascii_case(name))
            .copied()
    };
    let note = named("index")
        .or_else(|| named("readme"))
        .or(top.first().copied())
        .or(ws.notes.first())?;
    ws.index_of(&note.rel)
}

/// The url to `to` from the page `from`, both paths on the website.
pub fn href(from: &str, to: &str) -> String {
    let mut out = "../".repeat(from.matches('/').count());
    for b in to.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// What the links and embeds of note `note` lead to.
pub struct From<'a> {
    pub site: &'a Site,
    pub note: usize,
}

impl From<'_> {
    fn href(&self, to: &str) -> String {
        href(&self.site.pages[self.note], to)
    }

    fn rel(&self) -> &str {
        &self.site.ws.notes[self.note].rel
    }
}

impl Targets for From<'_> {
    fn wiki(&self, target: &str) -> Option<String> {
        let i = self.site.ws.resolve(target)?;
        Some(self.href(&self.site.pages[i]))
    }

    fn url(&self, url: &str) -> Option<String> {
        if is_external(url) {
            // These would run in the page.
            let scheme = url.split(':').next()?.to_ascii_lowercase();
            let runs = matches!(scheme.as_str(), "javascript" | "data" | "vbscript");
            return (!runs).then(|| url.to_owned());
        }
        let ws = &self.site.ws;
        let to = match ws.local_link(self.rel(), url)? {
            (Some(rel), _) => self.site.pages[ws.index_of(&rel)?].clone(),
            (None, path) => self.site.file(&path)?,
        };
        Some(self.href(&to))
    }

    fn media(&self, url: &str) -> Media {
        let path = self.site.ws.resolve_url(self.rel(), url);
        let Some((path, file)) = path.and_then(|p| Some((self.site.file(&p)?, p))) else {
            return Media::Missing;
        };
        let src = self.href(&path);
        if is_video(url) {
            return Media::Video { src };
        }
        let size = fs::read(&file).ok().and_then(|b| image::size(&b));
        Media::Image { src, size }
    }
}

pub fn build(args: &Args) -> Result<Done, String> {
    let in_dir = |e: io::Error, dir: &Path| format!("{}: {e}", dir.display());
    let root = std::path::absolute(&args.workspace).map_err(|e| in_dir(e, &args.workspace))?;
    // Without `.` and `..`, as paths in it are compared to it.
    let root = if args.workspace.components().any(|c| c.as_os_str() == "..") {
        root.canonicalize().map_err(|e| in_dir(e, &root))?
    } else {
        root.components().collect()
    };
    let mut ws = Workspace::open(&root).map_err(|e| e.to_string())?;
    if let Some(title) = &args.title {
        ws.name = title.clone();
    }
    let old = prepare(&args.output, args.force).map_err(|e| match e.kind() {
        io::ErrorKind::DirectoryNotEmpty => format!(
            "{} has other files in it; use --force to write there anyway",
            args.output.display()
        ),
        _ => in_dir(e, &args.output),
    })?;
    leave_out(&mut ws, &args.output)?;
    let settings = WorkspaceSettings::load(&root).unwrap_or_default();
    let site = Site::new(ws, settings, args.accent, args.home.as_deref())?;
    let contents = site.contents();
    write(&args.output, &contents, old).map_err(|e| in_dir(e, &args.output))?;
    let files = site.files.borrow().len();
    Ok(Done {
        notes: site.ws.notes.len(),
        files,
    })
}

/// Makes the output folder and returns the files an earlier run wrote there. Fails with
/// `DirectoryNotEmpty` when there are only others, unless `force` is set.
fn prepare(dir: &Path, force: bool) -> io::Result<Vec<String>> {
    fs::create_dir_all(dir)?;
    match fs::read_to_string(dir.join(MANIFEST)) {
        Ok(s) => Ok(s.lines().map(str::to_owned).collect()),
        Err(_) if force || fs::read_dir(dir)?.next().is_none() => Ok(Vec::new()),
        Err(_) => Err(io::ErrorKind::DirectoryNotEmpty.into()),
    }
}

/// Leaves the output folder out of the workspace, if it is in there.
fn leave_out(ws: &mut Workspace, output: &Path) -> Result<(), String> {
    let real = |p: &Path| {
        p.canonicalize()
            .map_err(|e| format!("{}: {e}", p.display()))
    };
    let (root, output) = (real(&ws.root)?, real(output)?);
    let Ok(rel) = output.strip_prefix(&root) else {
        return Ok(());
    };
    let rel = rel.to_string_lossy().replace('\\', "/");
    if rel.is_empty() {
        return Err("the output folder can't be the workspace itself".into());
    }
    ws.notes.retain(|n| !in_folder(&n.rel, &rel));
    ws.folders.retain(|f| *f != rel && !in_folder(f, &rel));
    ws.reindex();
    Ok(())
}

fn write(dir: &Path, contents: &[(String, Content)], old: Vec<String>) -> io::Result<()> {
    let mut paths: Vec<&str> = contents.iter().map(|(p, _)| p.as_str()).collect();
    paths.sort_unstable();
    // Both, until it's done, so nothing is forgotten if it fails half way.
    let old_paths = old.iter().map(String::as_str);
    let both: Vec<&str> = paths.iter().copied().chain(old_paths).collect();
    fs::write(dir.join(MANIFEST), both.join("\n") + "\n")?;
    for (path, content) in contents {
        let to = dir.join(path);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        match content {
            Content::Text(s) => fs::write(&to, s)?,
            Content::Copy(from) => {
                fs::copy(from, &to)?;
            }
        }
    }
    let kept: HashSet<String> = paths.iter().map(|p| p.to_lowercase()).collect();
    for path in &old {
        // Only what could have been written: nothing outside of the folder.
        if kept.contains(&path.to_lowercase()) || normalize_rel(path).as_ref() != Some(path) {
            continue;
        }
        let file = dir.join(path);
        if file.is_file() {
            fs::remove_file(&file)?;
        }
        // Folders that are empty now. The others can't be removed this way.
        let mut parent = Path::new(path).parent();
        while let Some(p) = parent.filter(|p| !p.as_os_str().is_empty()) {
            if fs::remove_dir(dir.join(p)).is_err() {
                break;
            }
            parent = p.parent();
        }
    }
    fs::write(dir.join(MANIFEST), paths.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    fn run(ws: &Path, out: &Path, more: &[&str]) -> Result<Done, String> {
        let args = [
            "hako-static".as_ref(),
            ws.as_os_str(),
            "-o".as_ref(),
            out.as_os_str(),
        ];
        let more = more.iter().map(AsRef::as_ref);
        build(&Args::parse_from(args.into_iter().chain(more)))
    }

    fn put(dir: &Path, rel: &str, text: &str) {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    #[test]
    fn writes_pages_and_only_the_files_they_use() {
        let d = tempfile::tempdir().unwrap();
        let (ws, out) = (d.path().join("ws"), d.path().join("out"));
        put(
            &ws,
            "start.md",
            "# Start\n[[Deep #1]] ![](.assets/a.svg) [l](.hako/workspace.json)",
        );
        put(
            &ws,
            "a b/deep.md",
            "---\ntitle: \"Deep #1\"\ntags: [x]\n---\n[[Start]] ![](../.assets/a.svg) [pdf](x.pdf)",
        );
        put(&ws, "a b/x.pdf", "pdf");
        put(&ws, ".assets/a.svg", "<svg width=\"10\" height=\"10\"/>");
        put(&ws, ".assets/unused.svg", "<svg/>");
        put(&ws, ".hako/workspace.json", "{}");
        let done = run(&ws, &out, &[]).unwrap();
        assert_eq!((done.notes, done.files), (2, 2));
        let read = |p: &str| fs::read_to_string(out.join(p)).unwrap();
        let start = read("index.html");
        assert!(start.contains(r#"href="a%20b/deep.html""#));
        assert!(start.contains(r#"src="files/assets/a.svg""#));
        assert!(!start.contains("workspace.json\""));
        // Each links to the other.
        assert!(read("hako/graph.js").contains(r#""links":[[1],[0]]"#));
        let deep = read("a b/deep.html");
        assert!(deep.contains(r#"href="../index.html""#));
        assert!(deep.contains(r#"src="../files/assets/a.svg""#));
        assert!(deep.contains(r#"href="../files/a%20b/x.pdf""#));
        assert!(deep.contains("1 linked mention"));
        assert!(!out.join("files/assets/unused.svg").exists());
        assert!(!out.join("files/hako").exists());
    }

    #[test]
    fn removes_only_what_it_wrote() {
        let d = tempfile::tempdir().unwrap();
        // Right in the workspace, which must not take it for a part of itself.
        let (ws, out) = (d.path().to_path_buf(), d.path().join("site"));
        put(&ws, "a.md", "a");
        put(&ws, "sub/b.md", "b");
        run(&ws, &out, &[]).unwrap();
        assert!(out.join("sub/b.html").exists());
        put(&out, "CNAME", "x.y");
        put(&out, "sub2/note.md", "not a note");
        fs::remove_dir_all(ws.join("sub")).unwrap();
        let done = run(&ws, &out, &[]).unwrap();
        assert_eq!(done.notes, 1);
        assert!(!out.join("sub").exists());
        assert!(out.join("CNAME").exists() && out.join("index.html").exists());
        assert!(
            !fs::read_to_string(out.join("hako/nav.js"))
                .unwrap()
                .contains("site")
        );
    }

    #[test]
    fn keeps_out_of_folders_with_other_things() {
        let d = tempfile::tempdir().unwrap();
        let (ws, out) = (d.path().join("ws"), d.path().join("out"));
        put(&ws, "a.md", "a");
        put(&out, "index.html", "mine");
        assert!(run(&ws, &out, &[]).is_err());
        assert_eq!(fs::read(out.join("index.html")).unwrap(), b"mine");
        assert!(run(&ws, &out, &["--force"]).is_ok());
        assert!(run(&ws, &ws, &["--force"]).is_err());
        assert!(run(&ws, &out, &["--home", "nope"]).is_err());
        assert!(run(&d.path().join("gone"), &out, &[]).is_err());
    }

    #[test]
    fn picks_where_to_start_and_keeps_paths_apart() {
        let d = tempfile::tempdir().unwrap();
        let (ws, out) = (d.path().join("ws"), d.path().join("out"));
        for (rel, title) in [("a.md", "A"), ("README.md", "R"), ("sub/index.md", "S")] {
            put(&ws, rel, &format!("---\ntitle: {title}\n---\n"));
        }
        let title = || {
            let html = fs::read_to_string(out.join("index.html")).unwrap();
            let at = html.find("<title>").unwrap() + 7;
            html[at..at + 1].to_owned()
        };
        run(&ws, &out, &[]).unwrap();
        assert_eq!(title(), "R");
        assert!(out.join("sub/index.html").exists());
        run(&ws, &out, &["--home", "a"]).unwrap();
        assert_eq!(title(), "A");
        assert!(out.join("README.html").exists() && !out.join("a.html").exists());
        // A note called index that isn't where it starts.
        put(&ws, "index.md", "---\ntitle: I\n---\n");
        run(&ws, &out, &["--home", "a"]).unwrap();
        assert_eq!(title(), "A");
        assert!(out.join("index-2.html").exists());
    }

    #[test]
    fn related_notes_are_linked() {
        let d = tempfile::tempdir().unwrap();
        let (ws, out) = (d.path().join("ws"), d.path().join("out"));
        put(&ws, "a.md", "---\ntitle: A\nrelated: [B, Gone]\n---\n");
        put(&ws, "sub/b.md", "---\ntitle: B\n---\n");
        run(&ws, &out, &["--home", "a"]).unwrap();
        let read = |p: &str| fs::read_to_string(out.join(p)).unwrap();
        let a = read("index.html");
        assert!(a.contains(r#"<a class="chip" href="sub/b.html">"#));
        assert!(a.contains(r#"<span class="chip no">"#) && a.contains("Gone</span>"));
        let b = read("sub/b.html");
        assert!(b.contains("1 linked mention") && b.contains("<b>A</b></a>"));
    }

    #[test]
    fn an_empty_workspace_has_a_page_too() {
        let d = tempfile::tempdir().unwrap();
        let (ws, out) = (d.path().join("ws"), d.path().join("out"));
        fs::create_dir_all(&ws).unwrap();
        run(&ws, &out, &[]).unwrap();
        assert!(out.join("index.html").exists());
    }

    #[test]
    fn urls_are_relative_and_encoded() {
        assert_eq!(href("index.html", "a/ü #?.html"), "a/%C3%BC%20%23%3F.html");
        assert_eq!(href("a/b/c.html", "hako/site.js"), "../../hako/site.js");
    }
}
