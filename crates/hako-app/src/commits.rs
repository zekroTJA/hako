//! The workspace's history: its commits with the files each one changed, which of them the remote
//! has, and what isn't committed yet. `ui/commits.rs` shows it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rune::Tx;

use crate::app::{App, Main};
use crate::git::{FileChange, Job, Log};

/// How many commits are listed at first, and how many more each time older ones are asked for.
const PAGE: usize = 100;

#[derive(Default)]
pub struct CommitsUi {
    /// The workspace root the rest belongs to.
    pub of: Option<PathBuf>,
    /// The commits, once they're read.
    pub log: Option<Log>,
    /// The list is being read.
    pub loading: bool,
    /// The list needs reading again.
    pub stale: bool,
    pub error: Option<String>,
    limit: usize,
    /// The commits whose files show.
    pub open: HashSet<String>,
    /// The files of the commits opened so far. They're missing while they're being read.
    pub files: HashMap<String, Result<Vec<FileChange>, String>>,
    /// The pointer is on the status in the sidebar, which opens the page.
    pub footer_hover: bool,
}

impl App {
    /// Opens the workspace's history, or goes back to the note.
    pub fn toggle_commits(&mut self, tx: &mut Tx) {
        if self.main == Main::Commits {
            self.main = Main::Editor;
        } else {
            self.show_commits();
        }
        self.update_title(tx);
    }

    pub fn show_commits(&mut self) {
        self.flush();
        self.zen = false;
        self.main = Main::Commits;
        self.commits.stale = true;
    }

    /// Per frame while the page is open: (re)reads the commits when it's another workspace or
    /// something changed. True when something visible changed.
    pub fn poll_commits(&mut self) -> bool {
        if self.main != Main::Commits {
            return false;
        }
        let Some(root) = self.space().map(|sp| sp.ws.root.clone()) else {
            return false;
        };
        let c = &mut self.commits;
        let switched = c.of.as_ref() != Some(&root);
        if switched {
            *c = CommitsUi {
                of: Some(root.clone()),
                loading: c.loading,
                stale: true,
                limit: PAGE,
                footer_hover: c.footer_hover,
                ..CommitsUi::default()
            };
        }
        if !c.stale || c.loading {
            return switched;
        }
        let Some(g) = &self.git_read else {
            return switched;
        };
        c.stale = false;
        c.loading = true;
        g.send(Job::Log {
            root,
            limit: c.limit,
        });
        true
    }

    pub fn commits_loaded(&mut self, root: &Path, log: Result<Log, String>) {
        let c = &mut self.commits;
        c.loading = false;
        if c.of.as_deref() != Some(root) {
            return;
        }
        match log {
            Ok(log) => {
                c.error = None;
                c.log = Some(log);
            }
            Err(e) => c.error = Some(e),
        }
    }

    pub fn files_loaded(
        &mut self,
        root: &Path,
        hash: String,
        files: Result<Vec<FileChange>, String>,
    ) {
        if self.commits.of.as_deref() == Some(root) {
            self.commits.files.insert(hash, files);
        }
    }

    /// Shows or hides the files commit `hash` changed.
    pub fn toggle_commit(&mut self, hash: &str) {
        let c = &mut self.commits;
        if c.open.remove(hash) {
            return;
        }
        c.open.insert(hash.to_owned());
        // A commit never changes, so its files are read only once, unless that failed.
        if !matches!(c.files.get(hash), Some(Ok(_)))
            && let (Some(g), Some(root)) = (&self.git_read, &c.of)
        {
            c.files.remove(hash);
            g.send(Job::Files {
                root: root.clone(),
                hash: hash.to_owned(),
            });
        }
    }

    pub fn older_commits(&mut self) {
        self.commits.limit += PAGE;
        self.commits.stale = true;
    }
}
