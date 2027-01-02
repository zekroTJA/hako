//! App state and its lifecycle: open workspaces, the note in the editor, saving, timers for
//! auto-commit and sync, and the git worker's answers.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use rune::{Image, ImageCache, MediaSource, Player, TextEdit, Tx, Waker};

use crate::actions::TreeDrag;
use crate::config::{Config, WorkspaceSettings};
use crate::find::Find;
use crate::git::{self, Job, Outcome};
use crate::hotkeys::Action;
use crate::live::{self, Decor};
use crate::search::{FolderHit, Hit, Searcher};
use crate::ui::graph::Graph;
use crate::ui::lightbox::Lightbox;
use crate::ui::table::{TableHover, TableSel};
use crate::workspace::Workspace;

/// Seconds after the last keystroke before a note is written to disk.
pub const SAVE_DELAY: f64 = 0.8;
/// Seconds after the last keystroke in the title before the note is renamed.
pub const TITLE_DELAY: f64 = 2.5;
/// How long a dragged note hovers over a collapsed folder before it opens.
const SPRING_OPEN: f64 = 0.7;
/// How long a dragged note hovers over a workspace badge before that workspace opens.
const SPRING_SWITCH: f64 = 0.6;
/// How long a folder revealed from the breadcrumb stays highlighted in the sidebar.
const FOLDER_FLASH: f64 = 1.2;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitState {
    pub remote: Option<String>,
    pub last: Option<String>,
    pub busy: u32,
    pub error: Option<String>,
    pub dirty: bool,
    pub synced: Option<String>,
}

pub struct Space {
    pub ws: Workspace,
    /// The note last open here.
    pub current: Option<String>,
    pub expanded: BTreeSet<String>,
    pub git: GitState,
    /// When the pending auto-commit is due (window clock seconds).
    pub commit_due: Option<f64>,
    pub next_pull: f64,
    /// When the trash is next cleared of notes past their time (window clock seconds).
    pub next_purge: f64,
    /// This workspace's own settings (`.hako/workspace.json`).
    pub settings: WorkspaceSettings,
    /// The decoded icon image, once loaded, when the icon is an image.
    pub icon: Option<Image>,
    /// Notes to go back and forward to.
    pub nav: crate::nav::NavHistory,
}

impl Space {
    pub fn name(&self) -> &str {
        &self.ws.name
    }

    /// Commits right away what auto-commit still has to, as the workspace is going away.
    pub fn commit_pending(&self) {
        if self.settings.auto_commit && (self.git.dirty || self.commit_due.is_some()) {
            let _ = git::Worker::run_now(&Job::Commit {
                root: self.ws.root.clone(),
                message: String::new(),
            });
        }
    }

    /// Opens `folder` and the folders it's in, in the sidebar.
    pub fn expand(&mut self, folder: &str) {
        let mut acc = String::new();
        for part in folder.split('/').filter(|p| !p.is_empty()) {
            acc = crate::workspace::join_rel(&acc, part);
            self.expanded.insert(acc.clone());
        }
    }
}

/// The notes offered while typing a wiki link after `[[`, or a related note.
#[derive(Clone, Debug, PartialEq)]
pub struct Complete {
    /// Byte offset just after the `[[` (or the `@`, for a related note).
    pub start: usize,
    pub query: String,
    pub hits: Vec<usize>,
    pub sel: usize,
}

impl Complete {
    pub fn step(&mut self, down: bool) {
        self.sel = if down {
            (self.sel + 1).min(self.hits.len().saturating_sub(1))
        } else {
            self.sel.saturating_sub(1)
        };
    }

    pub fn pick(&self) -> Option<usize> {
        self.hits.get(self.sel).copied()
    }
}

pub struct Editor {
    pub rel: String,
    pub title: TextEdit,
    pub body: TextEdit,
    pub tags: Vec<String>,
    /// The field that adds tags and, after an `@` or `[[`, related notes.
    pub tag_input: TextEdit,
    /// Notes linked in the front matter instead of the body, named as in a wiki link.
    pub related: Vec<String>,
    pub related_complete: Option<Complete>,
    pub body_dirty: bool,
    pub title_dirty: bool,
    pub save_due: Option<f64>,
    pub title_due: Option<f64>,
    pub title_focused: bool,
    /// Live preview styling, cached by (text, caret, look) hash.
    pub decor: RefCell<Option<(u64, Rc<Decor>)>>,
    pub complete: Option<Complete>,
    /// The find bar, while it's open.
    pub find: Option<Find>,
    /// Embedded media urls and the files they resolve to.
    pub embeds: HashMap<String, Option<PathBuf>>,
    /// While Ctrl is held: a byte inside the link the pointer is on or near, if any.
    pub hover: Option<usize>,
    /// The pointer over the body, in window points.
    pub pointer: Option<(f32, f32)>,
    /// The hit tests around the pointer in flight: their batch, and the offsets back so far.
    pub probe: (u32, Vec<Option<usize>>),
    /// The embed (its byte offset) whose markup line its "show markdown" button revealed. Any
    /// other click in the note, or an edit, hides it again.
    pub peek: Option<usize>,
    /// The spoilers clicked open.
    pub opened: RefCell<live::Opened>,
    /// The embed whose image the pointer is on (it shows its buttons).
    pub media_hover: Option<usize>,
    /// The code block (its start byte) the pointer is over: it shows its copy button.
    pub code_hover: Option<usize>,
    /// The code block hit test in flight (newer pointer moves drop older answers).
    pub code_probe: u32,
    /// The code block whose copy button was just pressed, and until when it shows a check.
    pub copied: Option<(usize, f64)>,
    /// An image being resized by its corner: the embed and its width so far.
    pub resize: Option<(usize, f32)>,
    /// The body as it was while text was selected (the text and the selection), so an input
    /// method's commit that replaced the selection with `~` or a backtick (dead keys) can be
    /// turned into wrapping it instead. See `format::surround_commit`.
    pub sel_before: Option<(String, (usize, usize))>,
    /// The caret as last seen, to tell where it came from.
    pub caret: usize,
    /// The selected cells of a table, while one has the focus.
    pub table: Option<TableSel>,
    /// The table the pointer is on.
    pub table_hover: Option<TableHover>,
}

impl Editor {
    pub fn load(rel: &str, title: &str, tags: &[String], related: &[String], body: &str) -> Editor {
        Editor {
            rel: rel.to_owned(),
            title: TextEdit::new(title),
            body: TextEdit::new(body),
            tags: tags.to_vec(),
            tag_input: TextEdit::new(""),
            related: related.to_vec(),
            related_complete: None,
            body_dirty: false,
            title_dirty: false,
            save_due: None,
            title_due: None,
            title_focused: false,
            decor: RefCell::new(None),
            complete: None,
            find: None,
            embeds: HashMap::new(),
            hover: None,
            pointer: None,
            probe: (0, Vec::new()),
            peek: None,
            opened: RefCell::default(),
            media_hover: None,
            code_hover: None,
            code_probe: 0,
            copied: None,
            resize: None,
            sel_before: None,
            caret: 0,
            table: None,
            table_hover: None,
        }
    }

    /// The popup with notes to link is open.
    pub fn completing(&self) -> bool {
        self.complete.is_some() || (self.tag_input.focused && self.related_complete.is_some())
    }
}

/// The notes to offer for a link while `query` is typed.
fn notes_to_link(
    searcher: &mut crate::search::Searcher,
    ws: &Workspace,
    query: &str,
    skip: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let mut hits = searcher.search(ws, query, 40);
    hits.retain(|h| !skip(h.note));
    // Title matches first; this is for linking, not full-text search.
    hits.sort_by_key(|h| std::cmp::Reverse(!h.title_hits.is_empty() || query.is_empty()));
    hits.into_iter().take(8).map(|h| h.note).collect()
}

/// The widest an embedded image is decoded for the note, in pixels: the column at 2x.
const MEDIA_MAX_WIDTH: f32 = crate::ui::editor::COLUMN * 2.0;

/// Decodes an image for the note, no larger than it can be shown there: the renderer drops large
/// textures once they scroll out of view, and paints nothing while it uploads them again.
/// `intrinsic_size` is still the file's own size.
fn load_image(cache: &ImageCache, bytes: Vec<u8>) -> Image {
    let wide = rune::probe_raster(&bytes, rune::ImageLimits::new())
        .is_ok_and(|i| i.upright_size.unwrap_or(i.encoded_size)[0] as f32 > MEDIA_MAX_WIDTH);
    // Resizing keeps only an animation's first frame.
    if wide && !live::is_animated(&bytes) {
        let size = [MEDIA_MAX_WIDTH, f32::MAX];
        cache.load_resized(bytes, size, 1.0, rune::SurfaceFit::Fit)
    } else {
        cache.load(bytes)
    }
}

pub enum Media {
    Image(Image),
    Video(Player),
    Missing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    DeleteNote(String),
    DeleteFolder(String),
    CloseWorkspace(PathBuf),
    EmptyTrash,
    /// The downloaded file of the chat model with this id.
    DeleteModel(&'static str),
    /// No longer use a provider of online models.
    ForgetProvider(crate::chat::online::Provider),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PromptKind {
    NewFolder { parent: String },
    RenameFolder { from: String },
    Commit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddMode {
    Create,
    Clone,
    Open,
}

pub enum Overlay {
    None,
    Search,
    /// App settings, plus the active workspace's.
    Settings,
    /// One workspace's settings, from its context menu.
    SpaceSettings(PathBuf),
    /// The active workspace's deleted notes.
    Trash,
    /// The chat's models.
    Models,
    /// What using an online model means for privacy, and the field for its provider's key.
    Online(&'static crate::chat::online::Online),
    Add {
        mode: AddMode,
    },
    /// The login a git server asked for while syncing the workspace at this path.
    Login(PathBuf),
    Confirm(Confirm),
    Prompt {
        kind: PromptKind,
        edit: Box<TextEdit>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Main {
    Editor,
    Graph,
    Chat,
    /// The workspace's commits.
    Commits,
}

pub struct SearchUi {
    pub query: TextEdit,
    pub hits: Vec<Hit>,
    /// Folders found, when the query starts with `/` (then `hits` is empty).
    pub folders: Vec<FolderHit>,
    pub sel: usize,
    pub searcher: Searcher,
}

impl SearchUi {
    /// The query starts with `/`: it searches folders.
    pub fn folders_mode(&self) -> bool {
        self.query.text.trim_start().starts_with('/')
    }
}

pub struct AddUi {
    pub name: TextEdit,
    pub url: TextEdit,
    pub error: Option<String>,
    pub busy: bool,
    /// "Commit automatically" for the workspace being added.
    pub auto_commit: bool,
}

/// The fields to log in to a git server over HTTPS: in the add dialog's clone tab, or in
/// `Overlay::Login`.
pub struct LoginUi {
    /// The server that asked (`https://host`); the clone tab shows the fields while it's set.
    pub origin: Option<String>,
    pub user: TextEdit,
    pub password: TextEdit,
    /// Why it's asked, or what was wrong with the login typed in.
    pub message: Option<String>,
    /// A login was just sent, so failing again means the server refused it.
    pub tried: bool,
    /// Servers the dialog came up for during automatic syncs, so it doesn't come back each time.
    pub asked: HashSet<String>,
}

/// A page of the settings dialog, picked in its sidebar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SettingsPage {
    #[default]
    General,
    Hotkeys,
    /// The settings of the open workspace at this path.
    Workspace(PathBuf),
}

pub struct SettingsUi {
    pub page: SettingsPage,
    pub remote: TextEdit,
    pub accent: TextEdit,
    pub font_size: TextEdit,
    pub delay: TextEdit,
    /// The workspace icon's custom emoji.
    pub emoji: TextEdit,
    /// The workspace badge's custom colour.
    pub tile_color: TextEdit,
    /// Days deleted notes are kept.
    pub trash_days: TextEdit,
    pub chat_unload: TextEdit,
    /// The hotkey waiting for its new keys.
    pub recording: Option<Action>,
    /// Why the last keys pressed for a hotkey (or its reset) were refused.
    pub hotkey_error: Option<(Action, String)>,
}

/// The version history panel: the open note's commits and the one being previewed.
#[derive(Default)]
pub struct HistoryUi {
    /// The workspace root and note the list below belongs to.
    pub of: Option<(PathBuf, String)>,
    pub revs: Vec<git::Revision>,
    /// A history request is in flight.
    pub loading: bool,
    /// The list needs reading again (a commit landed).
    pub stale: bool,
    pub error: Option<String>,
    /// The commit picked in the list; `None` is the current version.
    pub selected: Option<String>,
    /// The picked version, read-only, once loaded.
    pub preview: Option<Editor>,
    /// The text of the version before the picked one (empty when it's the first), once loaded:
    /// (the picked commit, that text).
    pub base: Option<(String, String)>,
    /// A restore is running on the git worker.
    pub restoring: bool,
}

/// A workspace badge held in the rail: pressed on row `from`, now `dy` points from the press.
/// It counts as a drag once it has moved past a small slop (`lifted`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailDrag {
    pub from: usize,
    pub dy: f32,
    pub lifted: bool,
}

impl RailDrag {
    /// Rows are this far apart (badge height plus the rail's gap).
    pub const PITCH: f32 = 44.0;

    /// Where the badge would land among `count` rows if dropped now.
    pub fn target(&self, count: usize) -> usize {
        if !self.lifted || count == 0 {
            return self.from;
        }
        let to = self.from as f32 + (self.dy / Self::PITCH).round();
        to.clamp(0.0, (count - 1) as f32) as usize
    }

    /// How far row `i` sits from its place: the held badge follows the pointer, and the rows
    /// between its old and new place step aside to open the gap.
    pub fn shift(&self, i: usize, count: usize) -> f32 {
        if !self.lifted {
            return 0.0;
        }
        let (from, to) = (self.from, self.target(count));
        if i == from {
            self.dy
        } else if from < i && i <= to {
            -Self::PITCH
        } else if to <= i && i < from {
            Self::PITCH
        } else {
            0.0
        }
    }
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub until: f64,
}

pub struct App {
    pub cfg: Config,
    /// Write config changes to disk (off in headless scenes).
    pub persist: bool,
    pub spaces: Vec<Space>,
    pub active: Option<usize>,
    pub editor: Option<Editor>,
    pub main: Main,
    pub overlay: Overlay,
    /// An image shown maximized over the window.
    pub lightbox: Option<Lightbox>,
    pub search: SearchUi,
    /// What was last searched for in a note's find bar.
    pub find_last: String,
    pub add: AddUi,
    pub login: LoginUi,
    pub settings: SettingsUi,
    pub graph: Graph,
    pub git: Option<git::Worker>,
    /// A second git worker for reads (history, old versions), so a slow sync doesn't hold them up.
    pub git_read: Option<git::Worker>,
    pub history: HistoryUi,
    pub commits: crate::commits::CommitsUi,
    /// The active workspace's trash, read when the trash opens and after changes to it.
    pub trash: Vec<crate::trash::TrashItem>,
    pub images: Option<ImageCache>,
    pub media: HashMap<PathBuf, Media>,
    /// Blurred copies of images in covered spoilers, made when first shown.
    pub blurred: RefCell<HashMap<PathBuf, rune::Pixels>>,
    /// How many images of `media` are decoded: the view is laid out again when more are.
    media_ready: usize,
    pub waker: Option<Waker>,
    pub toast: Option<Toast>,
    pub updates: crate::update::Updates,
    pub chat: crate::chat::Chat,
    pub clock: f64,
    pub drop_hover: bool,
    /// The pointer is on the note's title or tags, which shows the field to add tags.
    pub header_hover: bool,
    /// The folder a note dragged in the sidebar would land in ("" is the top
    /// level), and when the drag arrived there (to spring collapsed folders open).
    pub tree_drop: Option<(String, f64)>,
    /// The workspace badge a dragged note hovers, and since when (to switch to it).
    pub rail_drop: Option<(usize, f64)>,
    /// A workspace badge being dragged to a new place in the rail.
    pub rail_drag: Option<RailDrag>,
    /// The sidebar's edge is being dragged; this is the configured width before the drag.
    pub sidebar_resize: Option<f32>,
    /// A folder revealed from the breadcrumb, highlighted in the sidebar until the given clock.
    pub folder_flash: Option<(String, f64)>,
    /// Ctrl (Cmd on macOS) is held: the link under the pointer shows that it can be followed.
    pub ctrl_held: bool,
    /// Zen mode: only the open note shows; the sidebar slides in over it from the left edge.
    pub zen: bool,
    /// The line last copied or cut whole (nothing was selected): while it's still what the clipboard
    /// holds, it pastes above the caret's line.
    pub line_clip: Option<String>,
    /// The note or folder last copied in the sidebar.
    pub tree_clip: Option<TreeDrag>,
    /// In zen mode, the pointer is at the left edge or over the floating sidebar.
    pub zen_peek: bool,
    /// Errors met while opening workspaces at launch, shown once.
    pub startup_errors: Vec<String>,
    pub started: bool,
}

impl App {
    pub fn new(cfg: Config) -> App {
        let mut app = App {
            cfg,
            persist: true,
            spaces: Vec::new(),
            active: None,
            editor: None,
            main: Main::Editor,
            overlay: Overlay::None,
            lightbox: None,
            search: SearchUi {
                query: TextEdit::new(""),
                hits: Vec::new(),
                folders: Vec::new(),
                sel: 0,
                searcher: Searcher::default(),
            },
            find_last: String::new(),
            add: AddUi {
                name: TextEdit::new(""),
                url: TextEdit::new(""),
                error: None,
                busy: false,
                auto_commit: true,
            },
            login: LoginUi {
                origin: None,
                user: TextEdit::new(""),
                password: TextEdit::new("").secure(),
                message: None,
                tried: false,
                asked: HashSet::new(),
            },
            settings: SettingsUi {
                page: SettingsPage::General,
                remote: TextEdit::new(""),
                accent: TextEdit::new(""),
                font_size: TextEdit::new(""),
                delay: TextEdit::new(""),
                emoji: TextEdit::new(""),
                tile_color: TextEdit::new(""),
                trash_days: TextEdit::new(""),
                chat_unload: TextEdit::new(""),
                recording: None,
                hotkey_error: None,
            },
            graph: Graph::default(),
            git: None,
            git_read: None,
            history: HistoryUi::default(),
            commits: Default::default(),
            trash: Vec::new(),
            images: None,
            media: HashMap::new(),
            blurred: RefCell::default(),
            media_ready: 0,
            waker: None,
            toast: None,
            updates: crate::update::Updates::default(),
            chat: crate::chat::Chat::default(),
            clock: 0.0,
            drop_hover: false,
            header_hover: false,
            tree_drop: None,
            rail_drop: None,
            rail_drag: None,
            sidebar_resize: None,
            folder_flash: None,
            ctrl_held: false,
            zen: false,
            line_clip: None,
            tree_clip: None,
            zen_peek: false,
            startup_errors: Vec::new(),
            started: false,
        };
        let open = app.cfg.open.clone();
        for path in open {
            if let Err(e) = app.open_space(&path) {
                app.startup_errors
                    .push(format!("Couldn't open {}: {e}", path.display()));
            }
        }
        let active = app.cfg.active.clone().and_then(|p| app.space_index(&p));
        if let Some(i) = active.or(if app.spaces.is_empty() { None } else { Some(0) }) {
            app.activate(i, None);
        }
        app
    }

    pub fn space(&self) -> Option<&Space> {
        self.active.and_then(|i| self.spaces.get(i))
    }

    pub fn space_mut(&mut self) -> Option<&mut Space> {
        self.active.and_then(|i| self.spaces.get_mut(i))
    }

    pub fn save_config(&mut self) {
        self.cfg.open = self.spaces.iter().map(|s| s.ws.root.clone()).collect();
        self.cfg.active = self.space().map(|s| s.ws.root.clone());
        for i in 0..self.spaces.len() {
            let (root, current, expanded) = (
                self.spaces[i].ws.root.clone(),
                self.spaces[i].current.clone(),
                self.spaces[i].expanded.iter().cloned().collect(),
            );
            let w = self.cfg.workspace_mut(&root);
            w.last_note = current;
            w.expanded = expanded;
        }
        if self.persist {
            self.cfg.save();
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toast = Some(Toast {
            text: text.into(),
            error,
            until: self.clock + if error { 6.0 } else { 2.5 },
        });
    }

    /// Opens (or focuses) the workspace at `path`. Returns its index.
    pub fn open_space(&mut self, path: &Path) -> std::io::Result<usize> {
        if let Some(i) = self.space_index(path) {
            return Ok(i);
        }
        let mut ws = Workspace::open(path)?;
        let wc = self.cfg.workspace_mut(path).clone();
        if !wc.name.is_empty() {
            ws.name = wc.name.clone();
        }
        let settings = WorkspaceSettings::load(path).unwrap_or_else(|| {
            // No settings file yet: carry over what older versions kept in the app config.
            let seeded = WorkspaceSettings {
                auto_commit: self.cfg.auto_commit,
                auto_commit_delay: self.cfg.auto_commit_delay,
                auto_sync: wc.auto_sync,
                icon: None,
                color: None,
                trash_days: WorkspaceSettings::default().trash_days,
            };
            if seeded != WorkspaceSettings::default() {
                let _ = seeded.save(path);
            }
            seeded
        });
        let current = wc
            .last_note
            .filter(|r| ws.index_of(r).is_some())
            .or_else(|| ws.notes.first().map(|n| n.rel.clone()));
        self.spaces.push(Space {
            ws,
            current,
            expanded: wc.expanded.into_iter().collect(),
            git: GitState::default(),
            commit_due: None,
            next_pull: 0.0,
            next_purge: 0.0,
            settings,
            icon: None,
            nav: Default::default(),
        });
        let i = self.spaces.len() - 1;
        if let Some(g) = &self.git {
            g.send(Job::Ensure {
                root: path.to_path_buf(),
            });
            g.send(Job::Inspect {
                root: path.to_path_buf(),
            });
        }
        Ok(i)
    }

    /// Shows workspace `i`, saving the note being left.
    pub fn activate(&mut self, i: usize, tx: Option<&mut Tx>) {
        if i >= self.spaces.len() {
            return;
        }
        self.flush();
        self.active = Some(i);
        self.editor = None;
        self.graph.reset();
        let rel = self.spaces[i].current.clone();
        if let Some(rel) = rel {
            self.load_editor(&rel);
        }
        if let Some(tx) = tx {
            self.update_title(tx);
        }
    }

    fn load_editor(&mut self, rel: &str) {
        let Some(sp) = self.space_mut() else { return };
        let Some(i) = sp.ws.index_of(rel) else { return };
        let n = &sp.ws.notes[i];
        let editor = Editor::load(&n.rel, &n.title, &n.tags, &n.meta.related, &n.body);
        sp.current = Some(rel.to_owned());
        self.editor = Some(editor);
        self.refresh_embeds();
    }

    pub fn update_title(&self, tx: &mut Tx) {
        let title = match (&self.editor, self.space()) {
            (_, Some(_)) if self.main == Main::Chat => "Chat — Hako".to_owned(),
            (_, Some(sp)) if self.main == Main::Commits => format!("History — {}", sp.name()),
            (Some(e), Some(sp)) => format!("{} — {}", e.title.text.trim(), sp.name()),
            (None, Some(sp)) => format!("{} — Hako", sp.name()),
            _ => "Hako".to_owned(),
        };
        tx.set_title(title);
    }

    pub fn open_note(&mut self, rel: &str, tx: &mut Tx) {
        self.flush();
        let from = self.editor.as_ref().map(|e| e.rel.clone());
        if let (Some(from), Some(sp)) = (from, self.space_mut())
            && from != rel
            // A note that moved away (its old path) or was deleted isn't somewhere to go back to.
            && sp.ws.index_of(&from).is_some()
            && sp.ws.index_of(rel).is_some()
        {
            sp.nav.visit(&from);
        }
        self.show_note(rel, tx);
    }

    /// Goes back to the note open before this one.
    pub fn nav_back(&mut self, tx: &mut Tx) {
        self.nav_step(true, tx);
    }

    /// Goes forward again after `nav_back`.
    pub fn nav_forward(&mut self, tx: &mut Tx) {
        self.nav_step(false, tx);
    }

    fn nav_step(&mut self, back: bool, tx: &mut Tx) {
        // From the chat and the workspace's history, back is the note it was opened from.
        if self.main == Main::Chat {
            if back {
                self.toggle_chat(tx);
            }
            return;
        }
        if self.main == Main::Commits {
            if back {
                self.toggle_commits(tx);
            }
            return;
        }
        self.flush();
        let current = self.editor.as_ref().map(|e| e.rel.clone());
        let Some(sp) = self.space_mut() else { return };
        let ws = &sp.ws;
        let exists = |r: &str| ws.index_of(r).is_some();
        let to = if back {
            sp.nav.back(current.as_deref(), exists)
        } else {
            sp.nav.forward(current.as_deref(), exists)
        };
        if let Some(to) = to {
            self.close_preview();
            self.show_note(&to, tx);
        }
    }

    /// Opens `rel` without recording it in the back/forward history.
    fn show_note(&mut self, rel: &str, tx: &mut Tx) {
        self.load_editor(rel);
        self.main = Main::Editor;
        if let Some(sp) = self.space_mut() {
            sp.expand(crate::workspace::parent_of(rel));
        }
        self.update_title(tx);
        self.save_config();
    }

    /// Breadcrumb click: opens `folder` (and its parents) in the sidebar, scrolls to it and
    /// briefly highlights it.
    pub fn reveal_folder(&mut self, folder: &str, tx: &mut Tx) {
        self.cfg.sidebar_open = true;
        if let Some(sp) = self.space_mut() {
            sp.expand(folder);
        }
        let until = tx.clock() + FOLDER_FLASH;
        self.folder_flash = Some((folder.to_owned(), until));
        tx.wake_at(until);
        tx.scroll_center_unless_visible_in("sb-scroll", format!("folder:{folder}"));
        self.save_config();
    }

    /// Marks the body edited: saved shortly, autocomplete refreshed.
    pub fn body_changed(&mut self, tx: &mut Tx) {
        let clock = tx.clock();
        if let Some(e) = &mut self.editor {
            e.body_dirty = true;
            e.save_due = Some(clock + SAVE_DELAY);
            tx.wake_at(clock + SAVE_DELAY);
        }
        self.remember_selection();
        self.update_complete();
        self.refresh_embeds();
    }

    /// Keeps `Editor::sel_before` up to date while text is selected in the body.
    pub fn remember_selection(&mut self) {
        if let Some(e) = &mut self.editor {
            let sel = (e.body.anchor, e.body.focus);
            e.caret = sel.1;
            e.sel_before = (sel.0 != sel.1).then(|| (e.body.text.clone(), sel));
        }
    }

    pub fn title_changed(&mut self, tx: &mut Tx) {
        let clock = tx.clock();
        if let Some(e) = &mut self.editor {
            e.title_dirty = true;
            e.title_due = Some(clock + TITLE_DELAY);
            tx.wake_at(clock + TITLE_DELAY);
        }
    }

    /// Marks the tags or the related notes edited.
    pub fn meta_changed(&mut self, tx: &mut Tx) {
        let clock = tx.clock();
        if let Some(e) = &mut self.editor {
            e.body_dirty = true;
            e.save_due = Some(clock + 0.1);
            tx.wake_at(clock + 0.1);
        }
    }

    /// Writes the open note if it changed (renaming it when its title did).
    pub fn flush(&mut self) {
        self.flush_with(true);
    }

    fn flush_with(&mut self, with_title: bool) {
        let Some(ai) = self.active else { return };
        let Some(e) = &mut self.editor else { return };
        if !e.body_dirty && !(with_title && e.title_dirty) {
            return;
        }
        let sp = &mut self.spaces[ai];
        let Some(i) = sp.ws.index_of(&e.rel) else {
            return;
        };
        let title = if with_title && e.title_dirty {
            e.title.text.clone()
        } else {
            sp.ws.notes[i].title.clone()
        };
        match sp
            .ws
            .save_note(i, &title, &e.tags, &e.related, &e.body.text)
        {
            Ok((i, touched)) => {
                let saved = &sp.ws.notes[i];
                if e.rel != saved.rel {
                    sp.nav.rename(&e.rel, &saved.rel);
                    if let Some(c) = &mut self.tree_clip {
                        c.follow(&sp.ws.root, &e.rel, &saved.rel);
                    }
                }
                e.rel = saved.rel.clone();
                e.body_dirty = false;
                e.save_due = None;
                if with_title && e.title_dirty {
                    e.title_dirty = false;
                    e.title_due = None;
                    if e.title.text.trim() != saved.title {
                        e.title.text = saved.title.clone();
                        let end = e.title.text.len();
                        e.title.set_caret(end);
                    }
                }
                sp.current = Some(saved.rel.clone());
                if !touched.is_empty() {
                    let notes = crate::ui::plural(touched.len(), "note");
                    self.toast(format!("Updated links in {notes}"), false);
                }
                self.schedule_commit(ai);
            }
            Err(err) => {
                self.toast(format!("Couldn't save: {err}"), true);
            }
        }
    }

    pub fn schedule_commit(&mut self, space: usize) {
        self.commits.stale = true;
        let sp = &mut self.spaces[space];
        sp.git.dirty = true;
        if sp.settings.auto_commit {
            sp.commit_due = Some(self.clock + sp.settings.delay());
        }
    }

    pub fn commit_now(&mut self, space: usize, message: String) {
        self.flush();
        let sp = &mut self.spaces[space];
        sp.commit_due = None;
        if let Some(g) = &self.git {
            sp.git.busy += 1;
            g.send(Job::Commit {
                root: sp.ws.root.clone(),
                message,
            });
        }
    }

    pub fn sync_now(&mut self, space: usize) {
        let sp = &mut self.spaces[space];
        if sp.git.remote.is_none() {
            return;
        }
        if let Some(g) = &self.git {
            sp.git.busy += 1;
            sp.next_pull = self.clock + self.cfg.sync_interval.max(1) as f64 * 60.0;
            g.send(Job::Sync {
                root: sp.ws.root.clone(),
            });
        }
    }

    pub fn auto_sync(&self, space: usize) -> bool {
        let sp = &self.spaces[space];
        sp.git.remote.is_some() && sp.settings.auto_sync
    }

    /// Clears notes past their time out of each workspace's trash, hourly.
    fn purge_trash(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        let now = crate::note::now_secs();
        for i in 0..self.spaces.len() {
            let sp = &mut self.spaces[i];
            if clock < sp.next_purge {
                tx.wake_at(sp.next_purge);
                continue;
            }
            sp.next_purge = clock + 3600.0;
            if crate::trash::purge(&sp.ws.root, sp.settings.trash_days, now) > 0 {
                self.schedule_commit(i);
                if self.active == Some(i) {
                    self.reload_trash();
                }
                changed = true;
            }
        }
        changed
    }

    /// Reads the active workspace's trash again.
    pub fn reload_trash(&mut self) {
        self.trash = self
            .space()
            .map(|sp| crate::trash::list(&sp.ws.root))
            .unwrap_or_default();
    }

    /// Changes the settings of the workspace at `root` and writes its `.hako/workspace.json`.
    pub fn update_space_settings(&mut self, root: &Path, f: impl FnOnce(&mut WorkspaceSettings)) {
        let Some(i) = self.space_index(root) else {
            return;
        };
        let sp = &mut self.spaces[i];
        let before = sp.settings.clone();
        f(&mut sp.settings);
        if sp.settings == before {
            return;
        }
        if sp.settings.icon != before.icon {
            sp.icon = None;
            // An image the icon no longer uses is ours to remove.
            if let Some(old) = before.icon_path(root)
                && sp.settings.icon_path(root).as_ref() != Some(&old)
            {
                let _ = std::fs::remove_file(old);
            }
        }
        if !sp.settings.auto_commit {
            sp.commit_due = None;
        }
        if sp.settings.auto_sync && !before.auto_sync {
            sp.next_pull = self.clock;
        }
        match sp.settings.save(root) {
            // The settings file is part of the workspace: commit it like any other change.
            Ok(()) => self.schedule_commit(i),
            Err(e) => self.toast(format!("Couldn't save workspace settings: {e}"), true),
        }
    }

    /// Per-frame bookkeeping; true when something visible changed.
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        self.clock = clock;
        let mut changed = false;
        if !self.started {
            self.started = true;
            if let Some(err) = self.startup_errors.first().cloned() {
                self.toast(err, true);
                changed = true;
            }
            // Demo scenes stay offline.
            if self.persist && self.cfg.check_updates {
                self.check_updates(true);
            }
        }
        changed |= self.drain_git(tx);
        changed |= self.poll_history();
        changed |= self.poll_commits();
        changed |= self.poll_updates();
        changed |= self.poll_chat(tx);
        changed |= self.load_space_icons();
        changed |= self.purge_trash(clock, tx);
        // Debounced saves.
        let (save_due, title_due, title_focused_now) = match &self.editor {
            Some(e) => (e.save_due, e.title_due, e.title.focused),
            None => (None, None, false),
        };
        let mut title_blurred = false;
        if let Some(e) = &mut self.editor {
            title_blurred = e.title_focused && !title_focused_now;
            e.title_focused = title_focused_now;
        }
        if title_due.is_some_and(|d| clock >= d)
            || (title_blurred && self.editor.as_ref().is_some_and(|e| e.title_dirty))
        {
            self.flush_with(true);
            self.update_title(tx);
            changed = true;
        } else if save_due.is_some_and(|d| clock >= d) {
            self.flush_with(false);
            changed = true;
        }
        for d in [save_due, title_due].into_iter().flatten() {
            if d > clock {
                tx.wake_at(d);
            }
        }
        // Auto-commit and periodic sync.
        for i in 0..self.spaces.len() {
            if let Some(due) = self.spaces[i].commit_due {
                if clock >= due && self.spaces[i].git.busy == 0 {
                    self.commit_now(i, String::new());
                    changed = true;
                } else {
                    tx.wake_at(due.max(clock + 0.5));
                }
            }
            if self.auto_sync(i) && self.spaces[i].git.busy == 0 && self.cfg.sync_interval > 0 {
                if clock >= self.spaces[i].next_pull {
                    self.sync_now(i);
                    changed = true;
                } else {
                    tx.wake_at(self.spaces[i].next_pull);
                }
            }
        }
        if let Some(t) = &self.toast {
            if clock >= t.until {
                self.toast = None;
                changed = true;
            } else {
                tx.wake_at(t.until);
            }
        }
        if let Some((_, until)) = self.editor.as_ref().and_then(|e| e.copied) {
            if clock >= until {
                if let Some(e) = &mut self.editor {
                    e.copied = None;
                }
                changed = true;
            } else {
                tx.wake_at(until);
            }
        }
        if let Some((_, until)) = &self.folder_flash {
            if clock >= *until {
                self.folder_flash = None;
                changed = true;
            } else {
                tx.wake_at(*until);
            }
        }
        if let Some((folder, since)) = self.tree_drop.clone()
            && !folder.is_empty()
            && let Some(sp) = self.space_mut()
            && !sp.expanded.contains(&folder)
        {
            if clock - since >= SPRING_OPEN {
                sp.expanded.insert(folder);
                changed = true;
            } else {
                tx.wake_at(since + SPRING_OPEN);
            }
        }
        if let Some((i, since)) = self.rail_drop
            && self.active != Some(i)
        {
            if clock - since >= SPRING_SWITCH {
                self.switch_space(i, tx);
                changed = true;
            } else {
                tx.wake_at(since + SPRING_SWITCH);
            }
        }
        changed |= self.load_media();
        let ready = self
            .media
            .values()
            .filter(|m| matches!(m, Media::Image(i) if i.is_ready()))
            .count();
        changed |= ready != self.media_ready;
        self.media_ready = ready;
        if let Some(l) = &mut self.lightbox
            && !l.sharp
            && l.full.as_ref().is_some_and(Image::is_resident)
        {
            l.sharp = true;
            changed = true;
        }
        if self
            .media
            .values()
            .any(|m| matches!(m, Media::Video(p) if p.is_playing()))
        {
            tx.wake_after(std::time::Duration::from_millis(33));
            changed = true;
        }
        if self.main == Main::Graph {
            changed |= crate::ui::graph::step(self, tx);
        }
        changed
    }

    fn drain_git(&mut self, tx: &mut Tx) -> bool {
        let outcomes: Vec<Outcome> = [&self.git, &self.git_read]
            .into_iter()
            .flatten()
            .flat_map(|g| g.outcomes.try_iter())
            .collect();
        if outcomes.is_empty() {
            return false;
        }
        for o in outcomes {
            // Commits, syncs and the like change what the workspace's history shows.
            if !o.is_read() {
                self.commits.stale = true;
            }
            self.on_git(o, tx);
        }
        true
    }

    pub fn space_index(&self, root: &Path) -> Option<usize> {
        self.spaces.iter().position(|s| s.ws.root == root)
    }

    fn on_git(&mut self, o: Outcome, tx: &mut Tx) {
        let busy_done = |app: &mut App, root: &Path| {
            if let Some(i) = app.space_index(root) {
                app.spaces[i].git.busy = app.spaces[i].git.busy.saturating_sub(1);
            }
        };
        match o {
            Outcome::Ensured { root, created } => {
                if created
                    && let Some(i) = self.space_index(&root)
                    && self.spaces[i].settings.auto_commit
                {
                    // A fresh repository: record what's already there.
                    self.commit_now(i, "Start notes".to_owned());
                }
            }
            Outcome::Inspected {
                root,
                remote,
                last,
                dirty,
            } => {
                if let Some(i) = self.space_index(&root) {
                    let sp = &mut self.spaces[i];
                    sp.git.remote = remote;
                    sp.git.last = last;
                    sp.git.dirty = dirty;
                    if dirty && sp.settings.auto_commit && sp.commit_due.is_none() {
                        sp.commit_due = Some(self.clock + 2.0);
                    }
                    sp.next_pull = self.clock + 1.0;
                }
            }
            Outcome::Committed { root, summary } => {
                busy_done(self, &root);
                if let Some(i) = self.space_index(&root) {
                    let sp = &mut self.spaces[i];
                    sp.git.error = None;
                    let still_dirty = sp.commit_due.is_some();
                    sp.git.dirty = still_dirty;
                    if let Some(s) = summary {
                        sp.git.last = Some(format!("just now · {s}"));
                        self.history.stale = true;
                        if self.auto_sync(i) {
                            self.sync_now(i);
                        }
                    }
                }
            }
            Outcome::Synced {
                root,
                pulled,
                pushed,
            } => {
                busy_done(self, &root);
                self.login.tried = false;
                if let Some(i) = self.space_index(&root) {
                    self.spaces[i].git.error = None;
                    self.spaces[i].git.synced = Some(match (pulled, pushed) {
                        (true, true) => "Pulled and pushed".to_owned(),
                        (true, false) => "Pulled changes".to_owned(),
                        (false, true) => "Pushed".to_owned(),
                        (false, false) => "Up to date".to_owned(),
                    });
                    if pulled {
                        self.history.stale = true;
                        self.reload_space(i, tx);
                    }
                }
            }
            Outcome::RemoteSet { root, url } => {
                busy_done(self, &root);
                if let Some(i) = self.space_index(&root) {
                    self.spaces[i].git.remote = Some(url).filter(|u| !u.is_empty());
                    self.toast("Remote saved", false);
                    self.sync_now(i);
                }
            }
            Outcome::Cloned { dest } => {
                self.add.busy = false;
                self.login.tried = false;
                self.login.origin = None;
                match self.open_space(&dest) {
                    Ok(i) => {
                        self.apply_add_choices(&dest);
                        self.overlay = Overlay::None;
                        self.activate(i, Some(tx));
                        self.save_config();
                        self.toast("Workspace cloned", false);
                    }
                    Err(e) => self.add.error = Some(e.to_string()),
                }
            }
            Outcome::History { root, rel, revs } => self.history_loaded(&root, &rel, Ok(revs)),
            Outcome::Version {
                root,
                rel,
                hash,
                content,
            } => self.version_loaded(&root, &rel, &hash, &content),
            Outcome::Log { root, log } => self.commits_loaded(&root, log),
            Outcome::Files { root, hash, files } => self.files_loaded(&root, hash, files),
            Outcome::Restored { root, rel, summary } => {
                busy_done(self, &root);
                self.restored(&root, &rel, summary, tx);
            }
            Outcome::Failed { root, job, error } => {
                if job == "history" || job == "show" {
                    // Shown in the history panel, not as a toast.
                    self.history_failed(&root, error);
                    return;
                }
                if job == "restore" {
                    self.history.restoring = false;
                }
                if job == "login" {
                    self.toast(
                        format!(
                            "Couldn't keep the login: {error}. Hako remembers it until it closes."
                        ),
                        true,
                    );
                    return;
                }
                if job == "clone" {
                    self.add.busy = false;
                    let origin = crate::login::origin(&self.add.url.text)
                        .filter(|_| crate::login::needed(&error));
                    self.add.error = match origin {
                        Some(origin) => {
                            // The fields say it needs one; only a refused login needs telling.
                            let refused = self.login.tried;
                            let url = self.add.url.text.clone();
                            let said = self.login_asked(origin, &url);
                            tx.focus(
                                if self.login.user.text.is_empty() {
                                    "login-user"
                                } else {
                                    "login-password"
                                },
                                false,
                            );
                            refused.then_some(said)
                        }
                        None => Some(error),
                    };
                    return;
                }
                if job != "inspect" && job != "init" {
                    busy_done(self, &root);
                }
                if let Some(i) = self.space_index(&root) {
                    self.spaces[i].git.error = Some(error.clone());
                    if job == "sync" && self.sync_login(i, &error, tx) {
                        return;
                    }
                }
                let label = match job {
                    "sync" => "Sync failed",
                    "commit" => "Commit failed",
                    "remote" => "Couldn't set remote",
                    "restore" => "Couldn't restore",
                    _ => "Git error",
                };
                self.toast(format!("{label}: {error}"), true);
            }
        }
    }

    /// Reads workspace `i` from disk again (after a pull), keeping the open note in step.
    pub fn reload_space(&mut self, i: usize, tx: &mut Tx) {
        let sp = &mut self.spaces[i];
        if let Err(e) = sp.ws.rescan() {
            self.toast(format!("Couldn't reload: {e}"), true);
            return;
        }
        if self.active != Some(i) {
            return;
        }
        let Some(e) = &self.editor else { return };
        let rel = e.rel.clone();
        let dirty = e.body_dirty || e.title_dirty;
        let sp = &self.spaces[i];
        match sp.ws.index_of(&rel) {
            Some(idx) if !dirty => {
                let n = &sp.ws.notes[idx];
                if n.body != e.body.text
                    || n.title != e.title.text
                    || n.tags != e.tags
                    || n.meta.related != e.related
                {
                    let caret = e.body.focus.min(n.body.len());
                    let mut ed = Editor::load(&n.rel, &n.title, &n.tags, &n.meta.related, &n.body);
                    ed.body.set_caret(caret);
                    ed.find = self.editor.take().and_then(|e| e.find);
                    self.editor = Some(ed);
                    self.refresh_embeds();
                }
            }
            Some(_) => {}
            None => {
                self.editor = None;
                self.spaces[i].current = None;
            }
        }
        self.update_title(tx);
    }

    /// Recomputes which files the open note's media embeds point at.
    pub fn refresh_embeds(&mut self) {
        let Some(ai) = self.active else { return };
        let Some(e) = &mut self.editor else { return };
        resolve_embeds(&self.spaces[ai].ws, e);
    }
}

/// Records which files `e`'s media embeds point at.
pub fn resolve_embeds(ws: &Workspace, e: &mut Editor) {
    let urls: Vec<String> = crate::links::md_links(&e.body.text)
        .into_iter()
        .filter(|l| l.image && !crate::links::is_external(&l.url))
        .map(|l| l.url)
        .collect();
    e.embeds.retain(|u, _| urls.contains(u));
    for u in urls {
        if !e.embeds.contains_key(&u) {
            let p = ws.resolve_url(&e.rel, &u);
            e.embeds.insert(u, p);
        }
    }
}

impl App {
    /// Decodes workspace icon images that aren't loaded yet.
    fn load_space_icons(&mut self) -> bool {
        let Some(cache) = &self.images else {
            return false;
        };
        let mut changed = false;
        for sp in &mut self.spaces {
            if sp.icon.is_some() {
                continue;
            }
            if let Some(bytes) = sp
                .settings
                .icon_path(&sp.ws.root)
                .and_then(|p| std::fs::read(p).ok())
            {
                sp.icon = Some(cache.load(bytes));
                changed = true;
            }
        }
        changed
    }

    /// Shows an embedded image maximized.
    pub fn open_lightbox(&mut self, path: PathBuf) {
        let full = match (std::fs::read(&path), &self.images) {
            (Ok(bytes), Some(cache)) => Some(cache.load(bytes)),
            _ => None,
        };
        if let Some(img) = &full {
            img.warm();
        }
        self.lightbox = Some(Lightbox::new(path, full));
    }

    /// Decodes media the open note (or the old version previewed) embeds that isn't loaded yet.
    fn load_media(&mut self) -> bool {
        let Some(e) = &self.editor else { return false };
        let shown = [Some(e), self.history.preview.as_ref()];
        let mut wanted: Vec<PathBuf> = shown
            .iter()
            .flatten()
            .flat_map(|e| e.embeds.values().flatten())
            .filter(|p| !self.media.contains_key(*p))
            .cloned()
            .collect();
        wanted.sort();
        wanted.dedup();
        if wanted.is_empty() {
            return false;
        }
        for p in wanted {
            let url = p.to_string_lossy().into_owned();
            let m = if live::is_video(&url) {
                let player = Player::new(MediaSource::from(url));
                if let Some(w) = &self.waker {
                    player.set_waker(w.clone());
                }
                Media::Video(player)
            } else {
                match (std::fs::read(&p), &self.images) {
                    (Ok(bytes), Some(cache)) => Media::Image(load_image(cache, bytes)),
                    _ => Media::Missing,
                }
            };
            self.media.insert(p, m);
        }
        // Keep memory bounded: forget media no open note uses once there's a lot of it.
        if self.media.len() > 64 {
            let keep: Vec<PathBuf> = shown
                .iter()
                .flatten()
                .flat_map(|e| e.embeds.values().flatten())
                .cloned()
                .collect();
            self.media.retain(|p, _| keep.contains(p));
            self.blurred.get_mut().retain(|p, _| keep.contains(p));
        }
        true
    }

    /// Detects an unfinished `[[query` before the caret and lists matching notes.
    pub fn update_complete(&mut self) {
        let Some(ai) = self.active else { return };
        let Some(e) = &mut self.editor else { return };
        let (a, b) = e.body.range();
        let text = &e.body.text;
        let line_start = text[..a].rfind('\n').map_or(0, |i| i + 1);
        let before = &text[line_start..a];
        let found = if a == b && e.body.focused {
            before
                .rfind("[[")
                .filter(|&i| !before[i + 2..].contains("]]") && !before[i + 2..].contains('|'))
                .map(|i| line_start + i + 2)
        } else {
            None
        };
        let Some(start) = found else {
            e.complete = None;
            return;
        };
        let query = text[start..a].to_owned();
        let ws = &self.spaces[ai].ws;
        let own = |i: usize| ws.notes[i].rel == e.rel;
        let hits = notes_to_link(&mut self.search.searcher, ws, &query, own);
        let sel = e
            .complete
            .as_ref()
            .filter(|c| c.start == start)
            .map_or(0, |c| c.sel.min(hits.len().saturating_sub(1)));
        e.complete = Some(Complete {
            start,
            query,
            hits,
            sel,
        });
    }

    /// Finishes the `[[` link with note `note` (or the typed text when `None`).
    pub fn accept_complete(&mut self, note: Option<usize>, tx: &mut Tx) {
        let Some(ai) = self.active else { return };
        let Some(e) = &mut self.editor else { return };
        let Some(c) = e.complete.take() else { return };
        let target = match note {
            Some(i) => self.spaces[ai].ws.link_target_for(i),
            None => c.query.clone(),
        };
        let (a, _) = e.body.range();
        let after = &e.body.text[a..];
        let closing = if after.starts_with("]]") { 2 } else { 0 };
        e.body.set_selection(c.start, a + closing);
        e.body.insert(&format!("{target}]]"));
        self.body_changed(tx);
        if let Some(e) = &mut self.editor {
            e.complete = None;
        }
    }

    /// Lists the notes to link while an `@` or `[[` is typed in the field for tags.
    pub fn update_related_complete(&mut self) {
        let Some(ai) = self.active else { return };
        let Some(e) = &mut self.editor else { return };
        let Some((start, query)) = crate::note::open_link(&e.tag_input.text) else {
            e.related_complete = None;
            return;
        };
        let query = query.trim().to_owned();
        let ws = &self.spaces[ai].ws;
        let related: Vec<usize> = e.related.iter().filter_map(|t| ws.resolve(t)).collect();
        let skip = |i: usize| ws.notes[i].rel == e.rel || related.contains(&i);
        let hits = notes_to_link(&mut self.search.searcher, ws, &query, skip);
        e.related_complete = Some(Complete {
            start,
            query,
            hits,
            sel: 0,
        });
    }

    /// Adds the typed tags and links to the open note. `note` was picked for the link being typed.
    pub fn add_meta(&mut self, note: Option<usize>, tx: &mut Tx) {
        let Some(ai) = self.active else { return };
        let Some(e) = &mut self.editor else { return };
        let mut text = e.tag_input.text.as_str();
        if note.is_some()
            && let Some((start, _)) = crate::note::open_link(text)
        {
            text = &text[..start];
        }
        let (new_tags, mut new_related) = crate::note::tags_and_links(text);
        new_related.extend(note.map(|i| self.spaces[ai].ws.link_target_for(i)));
        e.related_complete = None;
        e.tag_input = TextEdit::new("");
        e.tag_input.focused = true;
        let tags = crate::note::normalize_tags([e.tags.clone(), new_tags].concat());
        let related = crate::note::normalize_related([e.related.clone(), new_related].concat());
        if tags != e.tags || related != e.related {
            e.tags = tags;
            e.related = related;
            self.meta_changed(tx);
        }
    }

    /// Saves everything and commits pending changes synchronously (the app is going away).
    pub fn shutdown(&mut self) {
        self.flush();
        self.save_config();
        for sp in &self.spaces {
            sp.commit_pending();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A blank 32-bit BMP.
    fn bmp(w: u32, h: u32) -> Vec<u8> {
        let len = 54 + w * h * 4;
        let mut b = b"BM".to_vec();
        for n in [len, 0, 54, 40, w, h, 1 | 32 << 16] {
            b.extend(n.to_le_bytes());
        }
        b.resize(len as usize, 0);
        b
    }

    #[test]
    fn wide_images_are_reduced_but_keep_their_size() {
        let cache = ImageCache::new(std::sync::Arc::new(|| {}));
        let wide = load_image(&cache, bmp(2880, 400));
        assert_eq!(wide.wait(), Ok([1440, 200]));
        assert_eq!(wide.intrinsic_size(), Some([2880.0, 400.0]));
        // The width decides: a tall image isn't made narrower than it can be shown.
        let tall = load_image(&cache, bmp(1000, 3000));
        assert_eq!(tall.wait(), Ok([1000, 3000]));
    }
}
