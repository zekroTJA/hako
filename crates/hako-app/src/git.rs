//! Version control through the `git` command line, so the user's own credential helpers, SSH keys
//! and config apply. Every call blocks; the app runs them on [`Worker`], one at a time.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use crate::login;

#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    /// Initialise a repository if the folder isn't one yet.
    Ensure {
        root: PathBuf,
    },
    /// Stage everything and commit, if anything changed.
    Commit {
        root: PathBuf,
        message: String,
    },
    /// Pull (rebasing local commits) and push.
    Sync {
        root: PathBuf,
    },
    SetRemote {
        root: PathBuf,
        url: String,
    },
    Clone {
        url: String,
        dest: PathBuf,
    },
    /// Read the remote url and last commit.
    Inspect {
        root: PathBuf,
    },
    /// List the commits that changed note `rel`, following renames.
    History {
        root: PathBuf,
        rel: String,
    },
    /// Read note `rel` as it was at commit `hash`, where it was stored at `path`.
    Show {
        root: PathBuf,
        rel: String,
        hash: String,
        path: String,
    },
    /// List the newest `limit` commits of the whole workspace, and what isn't committed yet.
    Log {
        root: PathBuf,
        limit: usize,
    },
    /// List the files commit `hash` changed.
    Files {
        root: PathBuf,
        hash: String,
    },
    /// Commit anything pending, write `content` to `rel` and commit that as `message`.
    Restore {
        root: PathBuf,
        rel: String,
        content: String,
        message: String,
    },
}

/// One commit in a note's history.
#[derive(Debug, Clone, PartialEq)]
pub struct Revision {
    pub hash: String,
    /// Commit time, seconds since the Unix epoch.
    pub time: u64,
    pub subject: String,
    /// Where the note was stored in that commit (it may have been renamed since).
    pub path: String,
}

/// One commit of the workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    pub hash: String,
    /// Commit time, seconds since the Unix epoch.
    pub time: u64,
    pub author: String,
    pub subject: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
}

/// A file changed by a commit, or since the last one.
#[derive(Debug, Clone, PartialEq)]
pub struct FileChange {
    pub kind: ChangeKind,
    pub path: String,
    /// Where a renamed file was before.
    pub from: Option<String>,
}

/// The workspace's commits, newest first, and its uncommitted changes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Log {
    pub commits: Vec<Commit>,
    /// There are older commits than the ones listed.
    pub more: bool,
    /// A remote repository is linked.
    pub remote: bool,
    /// The commits that aren't on the remote, as of the last sync (all of them, listed or not).
    pub unpushed: HashSet<String>,
    pub uncommitted: Vec<FileChange>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Ensured {
        root: PathBuf,
        created: bool,
    },
    Committed {
        root: PathBuf,
        summary: Option<String>,
    },
    Synced {
        root: PathBuf,
        pulled: bool,
        pushed: bool,
    },
    RemoteSet {
        root: PathBuf,
        url: String,
    },
    Cloned {
        dest: PathBuf,
    },
    Inspected {
        root: PathBuf,
        remote: Option<String>,
        last: Option<String>,
        dirty: bool,
    },
    History {
        root: PathBuf,
        rel: String,
        revs: Vec<Revision>,
    },
    Version {
        root: PathBuf,
        rel: String,
        hash: String,
        content: String,
    },
    Restored {
        root: PathBuf,
        rel: String,
        summary: Option<String>,
    },
    Log {
        root: PathBuf,
        log: Result<Log, String>,
    },
    Files {
        root: PathBuf,
        hash: String,
        files: Result<Vec<FileChange>, String>,
    },
    Failed {
        root: PathBuf,
        job: &'static str,
        error: String,
    },
}

impl Outcome {
    /// It only answers a question about the history: the repository is as it was.
    pub fn is_read(&self) -> bool {
        matches!(
            self,
            Outcome::History { .. }
                | Outcome::Version { .. }
                | Outcome::Log { .. }
                | Outcome::Files { .. }
        )
    }
}

impl Job {
    fn root(&self) -> &Path {
        match self {
            Job::Ensure { root }
            | Job::Commit { root, .. }
            | Job::Sync { root }
            | Job::SetRemote { root, .. }
            | Job::Inspect { root }
            | Job::History { root, .. }
            | Job::Show { root, .. }
            | Job::Log { root, .. }
            | Job::Files { root, .. }
            | Job::Restore { root, .. } => root,
            Job::Clone { dest, .. } => dest,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Job::Ensure { .. } => "init",
            Job::Commit { .. } => "commit",
            Job::Sync { .. } => "sync",
            Job::SetRemote { .. } => "remote",
            Job::Clone { .. } => "clone",
            Job::Inspect { .. } => "inspect",
            Job::History { .. } => "history",
            Job::Show { .. } => "show",
            Job::Log { .. } => "log",
            Job::Files { .. } => "files",
            Job::Restore { .. } => "restore",
        }
    }
}

/// One background thread running git jobs in order; outcomes come back on a channel and the
/// `wake` callback tells the UI to look.
pub struct Worker {
    jobs: Sender<Job>,
    pub outcomes: Receiver<Outcome>,
}

impl Worker {
    pub fn new(wake: impl Fn() + Send + 'static) -> Worker {
        let (jobs, rx) = mpsc::channel::<Job>();
        let (tx, outcomes) = mpsc::channel();
        thread::Builder::new()
            .name("hako-git".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let outcome = run(&job).unwrap_or_else(|error| Outcome::Failed {
                        root: job.root().to_path_buf(),
                        job: job.name(),
                        error,
                    });
                    if tx.send(outcome).is_err() {
                        break;
                    }
                    if let Some(error) = login::take_error() {
                        let _ = tx.send(Outcome::Failed {
                            root: job.root().to_path_buf(),
                            job: "login",
                            error,
                        });
                    }
                    wake();
                }
            })
            .expect("spawn git worker");
        Worker { jobs, outcomes }
    }

    pub fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    /// Runs `job` on the calling thread (used on quit, when there's no later frame to report to).
    pub fn run_now(job: &Job) -> Result<Outcome, String> {
        run(job)
    }
}

fn run(job: &Job) -> Result<Outcome, String> {
    match job {
        Job::Ensure { root } => {
            let created = ensure_repo(root)?;
            Ok(Outcome::Ensured {
                root: root.clone(),
                created,
            })
        }
        Job::Commit { root, message } => {
            ensure_repo(root)?;
            let summary = commit_all(root, message)?;
            Ok(Outcome::Committed {
                root: root.clone(),
                summary,
            })
        }
        Job::Sync { root } => {
            ensure_repo(root)?;
            let (pulled, pushed) = sync(root)?;
            Ok(Outcome::Synced {
                root: root.clone(),
                pulled,
                pushed,
            })
        }
        Job::SetRemote { root, url } => {
            ensure_repo(root)?;
            set_remote(root, url)?;
            Ok(Outcome::RemoteSet {
                root: root.clone(),
                url: url.clone(),
            })
        }
        Job::Clone { url, dest } => {
            clone(url, dest)?;
            Ok(Outcome::Cloned { dest: dest.clone() })
        }
        Job::Inspect { root } => {
            let repo = is_repo(root);
            let remote = if repo { remote_url(root) } else { None };
            let last = if repo { last_commit(root) } else { None };
            let dirty = repo && !status(root).unwrap_or_default().is_empty();
            Ok(Outcome::Inspected {
                root: root.clone(),
                remote,
                last,
                dirty,
            })
        }
        Job::History { root, rel } => Ok(Outcome::History {
            root: root.clone(),
            rel: rel.clone(),
            revs: history(root, rel)?,
        }),
        Job::Show {
            root,
            rel,
            hash,
            path,
        } => Ok(Outcome::Version {
            root: root.clone(),
            rel: rel.clone(),
            hash: hash.clone(),
            content: show(root, hash, path)?,
        }),
        Job::Log { root, limit } => Ok(Outcome::Log {
            root: root.clone(),
            log: log(root, *limit),
        }),
        Job::Files { root, hash } => Ok(Outcome::Files {
            root: root.clone(),
            hash: hash.clone(),
            files: commit_files(root, hash),
        }),
        Job::Restore {
            root,
            rel,
            content,
            message,
        } => {
            ensure_repo(root)?;
            // Keep the version being replaced in history first.
            commit_all(root, "")?;
            std::fs::write(root.join(rel), content).map_err(|e| e.to_string())?;
            let summary = commit_all(root, message)?;
            Ok(Outcome::Restored {
                root: root.clone(),
                rel: rel.clone(),
                summary,
            })
        }
    }
}

fn git(root: &Path) -> Command {
    let mut c = Command::new("git");
    // Hako answers last, after the user's own credential helpers (`login.rs`).
    if let Some(args) = login::helper_args() {
        c.args(args);
    }
    // An askpass program that isn't there (the host's, named in a Flatpak's environment) only
    // adds an error of its own to git's.
    for var in ["GIT_ASKPASS", "SSH_ASKPASS"] {
        if std::env::var_os(var).is_some_and(|p| {
            let p = Path::new(&p);
            p.is_absolute() && !p.exists()
        }) {
            c.env_remove(var);
        }
    }
    c.current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up for each command.
        c.creation_flags(0x0800_0000);
    }
    c
}

fn output(mut c: Command) -> Result<Output, String> {
    c.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "git is not installed or not on PATH".to_owned()
        } else {
            e.to_string()
        }
    })
}

/// Runs and returns trimmed stdout, or stderr as the error.
fn ok(c: Command) -> Result<String, String> {
    ok_raw(c).map(|s| s.trim().to_owned())
}

/// `ok` with stdout as it is, for output where spaces at its ends mean something.
fn ok_raw(c: Command) -> Result<String, String> {
    let out = output(c)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let err = if err.is_empty() {
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        } else {
            err
        };
        Err(first_lines(&err))
    }
}

/// Runs a network command, retrying once when the server turned its credentials away. A
/// credential helper can hand out a stored OAuth token that has since expired (Git Credential
/// Manager's generic provider doesn't check); git then erases it, and the retry gets a fresh
/// one from the refresh token. Without this the first sync after a while always failed.
///
/// A login Hako asked for (`login.rs`) is passed along for `url`'s server. Without one, a login
/// kept in the keychain is tried after the first attempt failed for want of one, so the keychain
/// isn't opened for remotes the user's own credentials serve.
fn ok_net(url: &str, make: impl Fn() -> Command) -> Result<String, String> {
    let attempt = |login: Option<&(String, login::Login)>| {
        let mut c = make();
        if let Some((origin, l)) = login {
            login::pass(&mut c, origin, l);
        }
        match ok(c) {
            Err(e) if auth_failed(&e) => {
                let mut c = make();
                if let Some((origin, l)) = login {
                    login::pass(&mut c, origin, l);
                }
                ok(c)
            }
            r => r,
        }
    };
    let mut used = login::known(url);
    let mut r = attempt(used.as_ref());
    if used.is_none()
        && matches!(&r, Err(e) if login::needed(e))
        && let Some(stored) = login::stored(url)
    {
        r = attempt(Some(&stored));
        used = Some(stored);
    }
    if let Some((origin, _)) = &used {
        match &r {
            Ok(_) => login::accepted(origin),
            Err(e) if login::needed(e) => login::refused(origin),
            Err(_) => {}
        }
    }
    r
}

fn auth_failed(err: &str) -> bool {
    let e = err.to_ascii_lowercase();
    e.contains("authentication failed") || e.contains("failed to authenticate")
}

/// The lines of git's stderr worth showing: its warnings (line endings and
/// the like) are noise next to the actual error.
fn first_lines(s: &str) -> String {
    let useful =
        |l: &&str| !l.trim().is_empty() && !l.starts_with("hint:") && !l.starts_with("warning:");
    let lines: Vec<&str> = s.lines().filter(useful).take(3).collect();
    if lines.is_empty() {
        s.lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .to_owned()
    } else {
        lines.join("\n")
    }
}

pub fn is_repo(root: &Path) -> bool {
    root.join(".git").exists()
}

/// Makes `root` a repository (branch `main`) with a `.gitignore`; true when newly created.
pub fn ensure_repo(root: &Path) -> Result<bool, String> {
    if is_repo(root) {
        return Ok(false);
    }
    let mut c = git(root);
    c.args(["init", "-q", "-b", "main"]);
    if ok(c).is_err() {
        // Older git without `-b`.
        let mut c = git(root);
        c.args(["init", "-q"]);
        ok(c)?;
    }
    let ignore = root.join(".gitignore");
    if !ignore.exists() {
        let _ = std::fs::write(ignore, ".DS_Store\nThumbs.db\n.trash/\n");
    }
    Ok(true)
}

/// `git -c user.name=… -c user.email=…` when the user has no identity configured, so commits
/// work out of the box without writing to their config.
fn identity_args(root: &Path) -> Vec<String> {
    let has = |key: &str| {
        let mut c = git(root);
        c.args(["config", "--get", key]);
        ok(c).is_ok_and(|v| !v.is_empty())
    };
    let mut args = Vec::new();
    if !has("user.name") {
        args.extend(["-c".to_owned(), "user.name=Hako".to_owned()]);
    }
    if !has("user.email") {
        args.extend(["-c".to_owned(), "user.email=hako@localhost".to_owned()]);
    }
    args
}

/// The paths of the files changed since the last commit.
pub fn status(root: &Path) -> Result<Vec<String>, String> {
    Ok(uncommitted(root)?.into_iter().map(|f| f.path).collect())
}

/// What changed since the last commit.
pub fn uncommitted(root: &Path) -> Result<Vec<FileChange>, String> {
    let mut c = git(root);
    // Without the optional locks, reading can't get in the way of a commit on the other worker.
    c.args([
        "--no-optional-locks",
        "status",
        "--porcelain",
        "-uall",
        "-z",
    ]);
    Ok(parse_status(&ok_raw(c)?))
}

/// Parses `git status --porcelain -z`: `XY path`, and for a rename its old path as the next field.
fn parse_status(out: &str) -> Vec<FileChange> {
    let mut fields = out.split('\0');
    let mut files = Vec::new();
    while let Some(f) = fields.next() {
        let (Some(code), Some(path)) = (f.get(..2), f.get(3..)) else {
            continue;
        };
        let from = if code.contains(['R', 'C']) { fields.next() } else { None };
        let kind = match code {
            c if c.contains('D') => ChangeKind::Deleted,
            c if c.contains(['?', 'A', 'C']) => ChangeKind::Added,
            c if c.contains('R') => ChangeKind::Renamed,
            _ => ChangeKind::Modified,
        };
        files.push(FileChange {
            kind,
            path: path.to_owned(),
            from: from
                .filter(|_| kind == ChangeKind::Renamed)
                .map(str::to_owned),
        });
    }
    files
}

/// Stages everything and commits. `Some(summary)` when a commit was made.
pub fn commit_all(root: &Path, message: &str) -> Result<Option<String>, String> {
    // Files can be renamed or saved while git reads them; a moment later
    // the tree is consistent again.
    let mut tries = 0;
    loop {
        match commit_once(root, message) {
            Err(_) if tries < 2 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            done => return done,
        }
    }
}

fn commit_once(root: &Path, message: &str) -> Result<Option<String>, String> {
    let changed = status(root)?;
    if changed.is_empty() {
        return Ok(None);
    }
    let mut add = git(root);
    add.args(["add", "-A"]);
    ok(add)?;
    let message = if message.trim().is_empty() {
        auto_message(&changed)
    } else {
        message.to_owned()
    };
    let mut c = git(root);
    c.args(identity_args(root))
        .args(["commit", "-q", "--no-verify", "-m", &message]);
    ok(c)?;
    Ok(Some(message))
}

/// `Update garden.md, ideas/x.md and 3 more`.
pub fn auto_message(changed: &[String]) -> String {
    let names: Vec<&str> = changed.iter().map(|s| s.as_str()).collect();
    match names.len() {
        0 => "Update notes".to_owned(),
        1 => format!("Update {}", names[0]),
        2 => format!("Update {} and {}", names[0], names[1]),
        n => format!("Update {}, {} and {} more", names[0], names[1], n - 2),
    }
}

pub fn remote_url(root: &Path) -> Option<String> {
    let mut c = git(root);
    c.args(["remote", "get-url", "origin"]);
    ok(c).ok().filter(|s| !s.is_empty())
}

pub fn set_remote(root: &Path, url: &str) -> Result<(), String> {
    let url = url.trim();
    if url.is_empty() {
        if remote_url(root).is_some() {
            let mut c = git(root);
            c.args(["remote", "remove", "origin"]);
            ok(c)?;
        }
        return Ok(());
    }
    let mut c = git(root);
    if remote_url(root).is_some() {
        c.args(["remote", "set-url", "origin", url]);
    } else {
        c.args(["remote", "add", "origin", url]);
    }
    ok(c).map(|_| ())
}

fn branch(root: &Path) -> Result<String, String> {
    let mut c = git(root);
    c.args(["symbolic-ref", "--short", "HEAD"]);
    ok(c)
}

fn has_commits(root: &Path) -> bool {
    let mut c = git(root);
    c.args(["rev-parse", "--verify", "-q", "HEAD"]);
    ok(c).is_ok()
}

/// Pulls with rebase (stashing anything uncommitted) and pushes. A conflicting rebase is
/// aborted, leaving local work as it was, and reported.
pub fn sync(root: &Path) -> Result<(bool, bool), String> {
    let Some(url) = remote_url(root) else {
        return Err("No remote repository is set for this workspace".to_owned());
    };
    let branch = branch(root)?;
    ok_net(&url, || {
        let mut c = git(root);
        c.args(["fetch", "-q", "origin"]);
        c
    })?;
    let remote_has_branch = !ok_net(&url, || {
        let mut c = git(root);
        c.args(["ls-remote", "--heads", "origin", &branch]);
        c
    })?
    .is_empty();
    let mut pulled = false;
    if remote_has_branch {
        if has_commits(root) {
            let before = head(root);
            let pull = ok_net(&url, || {
                let mut c = git(root);
                c.args(identity_args(root)).args([
                    "pull",
                    "-q",
                    "--rebase",
                    "--autostash",
                    "origin",
                    &branch,
                ]);
                c
            });
            if let Err(e) = pull {
                let mut abort = git(root);
                abort.args(["rebase", "--abort"]);
                let _ = ok(abort);
                return Err(format!("Pull failed (local changes kept): {e}"));
            }
            pulled = head(root) != before;
        } else {
            // A fresh local repository: take the remote's history as ours.
            let mut reset = git(root);
            reset.args(["reset", "-q", &format!("origin/{branch}")]);
            ok(reset)?;
            let mut checkout = git(root);
            checkout.args(["checkout", "-q", "--", "."]);
            let _ = ok(checkout);
            pulled = true;
        }
    }
    let mut pushed = false;
    if has_commits(root) {
        let ahead = if remote_has_branch {
            let mut c = git(root);
            c.args(["rev-list", "--count", &format!("origin/{branch}..HEAD")]);
            ok(c)?.parse::<u32>().unwrap_or(1) > 0
        } else {
            true
        };
        if ahead {
            ok_net(&url, || {
                let mut c = git(root);
                c.args(["push", "-q", "-u", "origin", &branch]);
                c
            })?;
            pushed = true;
        }
    }
    Ok((pulled, pushed))
}

fn head(root: &Path) -> Option<String> {
    let mut c = git(root);
    c.args(["rev-parse", "HEAD"]);
    ok(c).ok()
}

pub fn last_commit(root: &Path) -> Option<String> {
    let mut c = git(root);
    c.args(["log", "-1", "--format=%cr · %s"]);
    ok(c).ok().filter(|s| !s.is_empty())
}

pub fn clone(url: &str, dest: &Path) -> Result<(), String> {
    if dest.exists()
        && std::fs::read_dir(dest)
            .map(|mut d| d.next().is_some())
            .unwrap_or(false)
    {
        return Err(format!("{} already exists and isn't empty", dest.display()));
    }
    let parent = dest.parent().ok_or("invalid destination")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    ok_net(url, || {
        let mut c = git(parent);
        c.arg("clone").arg("-q").arg(url).arg(dest);
        c
    })
    .map(|_| ())
}

/// A folder name for a clone of `url` (`git@host:me/notes.git` → `notes`).
pub fn repo_name(url: &str) -> String {
    let tail = url
        .trim()
        .trim_end_matches('/')
        .rsplit(['/', ':', '\\'])
        .next()
        .unwrap_or("notes");
    let name = tail.strip_suffix(".git").unwrap_or(tail);
    if name.is_empty() { "notes".to_owned() } else { name.to_owned() }
}

/// The commits that changed `rel`, newest first, following it across renames. Empty when the
/// folder isn't a repository yet or the note was never committed.
pub fn history(root: &Path, rel: &str) -> Result<Vec<Revision>, String> {
    if !is_repo(root) || !has_commits(root) {
        return Ok(Vec::new());
    }
    let mut c = git(root);
    c.args([
        "-c",
        "core.quotepath=off",
        "log",
        "--follow",
        "--format=%x1e%H%x1f%ct%x1f%s",
        "--name-only",
        "--",
        rel,
    ]);
    Ok(parse_log(&ok(c)?))
}

/// Parses `git log --format=%x1e%H%x1f%ct%x1f%s --name-only` output.
fn parse_log(out: &str) -> Vec<Revision> {
    out.split('\u{1e}')
        .filter_map(|rec| {
            let mut lines = rec.lines().map(str::trim).filter(|l| !l.is_empty());
            let mut head = lines.next()?.split('\u{1f}');
            let hash = head.next()?.to_owned();
            let time = head.next()?.parse().ok()?;
            let subject = head.next().unwrap_or("").to_owned();
            let path = lines.next()?.to_owned();
            Some(Revision {
                hash,
                time,
                subject,
                path,
            })
        })
        .collect()
}

/// The workspace's newest `limit` commits, which of them the remote has, and what's uncommitted.
pub fn log(root: &Path, limit: usize) -> Result<Log, String> {
    if !is_repo(root) {
        return Ok(Log::default());
    }
    let mut log = Log {
        remote: remote_url(root).is_some(),
        uncommitted: uncommitted(root)?,
        ..Log::default()
    };
    if !has_commits(root) {
        return Ok(log);
    }
    let mut c = git(root);
    c.args([
        "log",
        "--no-show-signature",
        "--format=%H%x1f%ct%x1f%an%x1f%s",
        // One more than asked for tells whether there are more.
        &format!("--max-count={}", limit + 1),
    ]);
    log.commits = parse_commits(&ok(c)?);
    log.more = log.commits.len() > limit;
    log.commits.truncate(limit);
    if log.remote {
        let mut c = git(root);
        c.args(["rev-list", "HEAD", "--not", "--remotes=origin"]);
        log.unpushed = ok(c)?.lines().map(str::to_owned).collect();
    }
    Ok(log)
}

/// Parses `git log --format=%H%x1f%ct%x1f%an%x1f%s` output.
fn parse_commits(out: &str) -> Vec<Commit> {
    out.lines()
        .filter_map(|l| {
            let mut f = l.splitn(4, '\u{1f}');
            Some(Commit {
                hash: f.next()?.to_owned(),
                time: f.next()?.parse().ok()?,
                author: f.next()?.to_owned(),
                subject: f.next()?.to_owned(),
            })
        })
        .collect()
}

/// The files commit `hash` changed (a merge: compared to the branch it was merged into).
pub fn commit_files(root: &Path, hash: &str) -> Result<Vec<FileChange>, String> {
    let mut c = git(root);
    c.args([
        "show",
        "--no-show-signature",
        "-m",
        "--first-parent",
        "--format=",
        "--name-status",
        "-M",
        "-z",
        hash,
    ]);
    Ok(parse_name_status(&ok_raw(c)?))
}

/// Parses `--name-status -z`: a letter and a path as fields of their own, for a rename the old path
/// and the new one.
fn parse_name_status(out: &str) -> Vec<FileChange> {
    let mut fields = out.split('\0');
    let mut files = Vec::new();
    while let (Some(code), Some(path)) = (fields.next(), fields.next()) {
        let (kind, renamed) = match code.trim_start().chars().next() {
            Some('A') => (ChangeKind::Added, false),
            Some('D') => (ChangeKind::Deleted, false),
            Some('R') => (ChangeKind::Renamed, true),
            _ => (ChangeKind::Modified, false),
        };
        let (path, from) = match renamed.then(|| fields.next()).flatten() {
            Some(to) => (to, Some(path.to_owned())),
            None => (path, None),
        };
        files.push(FileChange {
            kind,
            path: path.to_owned(),
            from,
        });
    }
    files
}

/// The contents of `path` at commit `hash`.
pub fn show(root: &Path, hash: &str, path: &str) -> Result<String, String> {
    let mut c = git(root);
    c.args(["show", &format!("{hash}:{path}")]);
    let out = output(c)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(first_lines(&String::from_utf8_lossy(&out.stderr)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git_available() -> bool {
        Command::new("git").arg("--version").output().is_ok()
    }

    #[test]
    fn parses_file_log_across_a_rename() {
        let out = "\u{1e}aaa\u{1f}1700000100\u{1f}Rename to b\n\nnotes/b.md\n\u{1e}bbb\u{1f}1700000000\u{1f}Start notes\n\nnotes/a.md\n";
        let revs = parse_log(out);
        assert_eq!(revs.len(), 2);
        assert_eq!(
            (revs[0].hash.as_str(), revs[0].time, revs[0].path.as_str()),
            ("aaa", 1_700_000_100, "notes/b.md")
        );
        assert_eq!(
            (revs[1].subject.as_str(), revs[1].path.as_str()),
            ("Start notes", "notes/a.md")
        );
    }

    #[test]
    fn history_follows_renames_and_shows_old_versions() {
        if !git_available() {
            return;
        }
        let root = std::env::temp_dir().join(format!("hako-history-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        ensure_repo(&root).unwrap();
        let base = "a line that stays the same\n".repeat(8);
        std::fs::write(root.join("a.md"), &base).unwrap();
        commit_all(&root, "first").unwrap();
        std::fs::rename(root.join("a.md"), root.join("b.md")).unwrap();
        std::fs::write(root.join("b.md"), format!("{base}two\n")).unwrap();
        commit_all(&root, "second").unwrap();
        let revs = history(&root, "b.md").unwrap();
        assert_eq!(
            revs.iter().map(|r| r.subject.as_str()).collect::<Vec<_>>(),
            ["second", "first"]
        );
        assert_eq!(revs[1].path, "a.md");
        assert_eq!(
            show(&root, &revs[1].hash, &revs[1].path)
                .unwrap()
                .replace("\r\n", "\n"),
            base
        );
        assert!(history(&root, "never.md").unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn commits_and_syncs_with_a_local_remote() {
        if !git_available() {
            return;
        }
        let remote = tempfile::tempdir().unwrap();
        let mut c = git(remote.path());
        c.args(["init", "-q", "--bare", "-b", "main"]);
        ok(c).unwrap();
        let a = tempfile::tempdir().unwrap();
        assert!(ensure_repo(a.path()).unwrap());
        std::fs::write(a.path().join("one.md"), "hi").unwrap();
        let msg = commit_all(a.path(), "").unwrap();
        assert!(msg.is_some());
        assert_eq!(
            commit_all(a.path(), "").unwrap(),
            None,
            "nothing left to commit"
        );
        set_remote(a.path(), remote.path().to_str().unwrap()).unwrap();
        assert_eq!(sync(a.path()).unwrap(), (false, true));

        let b_parent = tempfile::tempdir().unwrap();
        let b = b_parent.path().join("clone");
        clone(remote.path().to_str().unwrap(), &b).unwrap();
        assert_eq!(std::fs::read_to_string(b.join("one.md")).unwrap(), "hi");
        std::fs::write(b.join("two.md"), "there").unwrap();
        commit_all(&b, "add two").unwrap();
        assert_eq!(sync(&b).unwrap(), (false, true));
        assert_eq!(sync(a.path()).unwrap(), (true, false));
        assert!(a.path().join("two.md").exists());
    }

    #[test]
    fn reads_changed_files() {
        let change = |kind, path: &str, from: Option<&str>| FileChange {
            kind,
            path: path.to_owned(),
            from: from.map(str::to_owned),
        };
        // The first line's leading space is part of its code.
        assert_eq!(
            parse_status(" M a.md\0?? üb er.md\0 D c.md\0R  new.md\0old.md\0AM d.md\0"),
            [
                change(ChangeKind::Modified, "a.md", None),
                change(ChangeKind::Added, "üb er.md", None),
                change(ChangeKind::Deleted, "c.md", None),
                change(ChangeKind::Renamed, "new.md", Some("old.md")),
                change(ChangeKind::Added, "d.md", None),
            ]
        );
        assert_eq!(
            parse_name_status("M\0a.md\0R090\0old.md\0new.md\0D\0c.md\0A\0d.md\0"),
            [
                change(ChangeKind::Modified, "a.md", None),
                change(ChangeKind::Renamed, "new.md", Some("old.md")),
                change(ChangeKind::Deleted, "c.md", None),
                change(ChangeKind::Added, "d.md", None),
            ]
        );
        assert!(parse_status("").is_empty() && parse_name_status("").is_empty());
    }

    #[test]
    fn logs_the_workspace() {
        if !git_available() {
            return;
        }
        let remote = tempfile::tempdir().unwrap();
        let mut c = git(remote.path());
        c.args(["init", "-q", "--bare", "-b", "main"]);
        ok(c).unwrap();
        let a = tempfile::tempdir().unwrap();
        assert_eq!(log(a.path(), 10).unwrap(), Log::default());
        ensure_repo(a.path()).unwrap();
        let write = |name: &str, s: &str| std::fs::write(a.path().join(name), s).unwrap();
        write("one.md", "a line that stays the same\n");
        let fresh = log(a.path(), 10).unwrap();
        assert!(fresh.commits.is_empty() && fresh.uncommitted.len() == 2);
        commit_all(a.path(), "first").unwrap();
        assert!(log(a.path(), 10).unwrap().unpushed.is_empty(), "no remote");
        set_remote(a.path(), remote.path().to_str().unwrap()).unwrap();
        assert_eq!(log(a.path(), 10).unwrap().unpushed.len(), 1);
        sync(a.path()).unwrap();
        std::fs::rename(a.path().join("one.md"), a.path().join("two.md")).unwrap();
        commit_all(a.path(), "second").unwrap();
        write("two.md", "changed\n");
        assert_eq!(status(a.path()).unwrap(), ["two.md"]);

        let l = log(a.path(), 10).unwrap();
        let subjects: Vec<_> = l.commits.iter().map(|c| c.subject.as_str()).collect();
        assert_eq!(subjects, ["second", "first"]);
        assert!(l.remote && !l.more);
        assert_eq!(l.unpushed.len(), 1);
        assert!(l.unpushed.contains(&l.commits[0].hash));
        assert_eq!(l.uncommitted.len(), 1);
        let files = commit_files(a.path(), &l.commits[0].hash).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].kind, ChangeKind::Renamed);
        assert_eq!(files[0].from.as_deref(), Some("one.md"));
        // The first commit has no parent to compare with.
        assert_eq!(commit_files(a.path(), &l.commits[1].hash).unwrap().len(), 2);
        let l = log(a.path(), 1).unwrap();
        assert!(l.more && l.commits.len() == 1);
    }

    #[test]
    fn recognises_rejected_credentials() {
        assert!(auth_failed(
            "remote: Failed to authenticate user\nfatal: Authentication failed for 'https://example.com/me/notes.git/'"
        ));
        assert!(!auth_failed(
            "fatal: unable to access 'https://example.com/': Could not resolve host"
        ));
    }

    #[test]
    fn names_clones() {
        assert_eq!(repo_name("git@github.com:me/notes.git"), "notes");
        assert_eq!(repo_name("https://example.com/a/b-c/"), "b-c");
        assert_eq!(
            auto_message(&["a.md".into(), "b.md".into(), "c.md".into()]),
            "Update a.md, b.md and 1 more"
        );
    }
}
