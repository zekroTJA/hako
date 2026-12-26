//! Version control through the `git` command line, so the user's own credential helpers, SSH keys
//! and config apply. Every call blocks; the app runs them on [`Worker`], one at a time.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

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
    Failed {
        root: PathBuf,
        job: &'static str,
        error: String,
    },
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
    let out = output(c)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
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
fn ok_net(make: impl Fn() -> Command) -> Result<String, String> {
    match ok(make()) {
        Err(e) if auth_failed(&e) => ok(make()),
        r => r,
    }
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

pub fn status(root: &Path) -> Result<Vec<String>, String> {
    let mut c = git(root);
    c.args(["status", "--porcelain", "-uall"]);
    Ok(ok(c)?
        .lines()
        .map(|l| l.get(3..).unwrap_or(l).trim_matches('"').to_owned())
        .collect())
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
    if remote_url(root).is_none() {
        return Err("No remote repository is set for this workspace".to_owned());
    }
    let branch = branch(root)?;
    ok_net(|| {
        let mut c = git(root);
        c.args(["fetch", "-q", "origin"]);
        c
    })?;
    let remote_has_branch = !ok_net(|| {
        let mut c = git(root);
        c.args(["ls-remote", "--heads", "origin", &branch]);
        c
    })?
    .is_empty();
    let mut pulled = false;
    if remote_has_branch {
        if has_commits(root) {
            let before = head(root);
            let pull = ok_net(|| {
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
            ok_net(|| {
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
    ok_net(|| {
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
