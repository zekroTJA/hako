//! Looks for a newer release of Hako on GitHub. Nothing is installed: the user gets a link to the
//! download.

use std::io::Read;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use rune::{Tx, Waker};
use rune_update::transport::{HttpRequest, Transport, UreqTransport};
use serde::Deserialize;

use crate::app::App;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// GitHub's newest release that is neither a draft nor a prerelease.
const LATEST: &str = "https://api.github.com/repos/zekroTJA/hako/releases/latest";
/// What every link we open has to start with.
const RELEASES: &str = "https://github.com/zekroTJA/hako/releases/";
/// The answer is a few KB per asset; anything past this isn't one.
const MAX_ANSWER: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// The installer for this platform, or the release's page when it has none.
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// Not checked since the app started.
    #[default]
    Unknown,
    Checking,
    UpToDate,
    Available(Release),
    Failed(String),
}

#[derive(Default)]
pub struct Updates {
    pub status: Status,
    /// The notification about the available release is showing.
    pub notify: bool,
    answer: Option<Receiver<Result<Option<Release>, String>>>,
    /// The running check is the one on startup.
    startup: bool,
}

impl Updates {
    /// Takes in the result of a check. Only the one on startup brings up the notification: a check by
    /// hand shows its result in the settings.
    pub fn found(&mut self, result: Result<Option<Release>, String>, startup: bool) {
        if startup {
            self.notify = matches!(result, Ok(Some(_)));
        }
        self.status = match result {
            Ok(Some(r)) => Status::Available(r),
            Ok(None) => Status::UpToDate,
            Err(e) => Status::Failed(e),
        };
    }

    pub fn release(&self) -> Option<&Release> {
        match &self.status {
            Status::Available(r) => Some(r),
            _ => None,
        }
    }
}

impl App {
    /// Asks GitHub for the latest release in the background; `poll_updates` picks up the answer.
    pub fn check_updates(&mut self, startup: bool) {
        if self.updates.status == Status::Checking {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let waker: Option<Waker> = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("hako-update".into())
            .spawn(move || {
                let _ = tx.send(fetch());
                if let Some(wake) = waker {
                    wake();
                }
            });
        self.updates.startup = startup;
        match spawned {
            Ok(_) => {
                self.updates.status = Status::Checking;
                self.updates.answer = Some(rx);
            }
            Err(e) => self.updates.found(Err(e.to_string()), startup),
        }
    }

    /// True when a check has finished.
    pub fn poll_updates(&mut self) -> bool {
        let Some(rx) = &self.updates.answer else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("the check stopped unexpectedly".to_owned()),
        };
        self.updates.answer = None;
        let startup = self.updates.startup;
        self.updates.found(result, startup);
        true
    }

    /// Opens the available release's download in the browser.
    pub fn download_update(&mut self, tx: &mut Tx) {
        let Some(url) = self.updates.release().map(|r| r.url.clone()) else {
            return;
        };
        match tx.open_url(&url) {
            Ok(()) => self.updates.notify = false,
            Err(e) => self.toast(format!("Couldn't open the download: {e}"), true),
        }
    }

    pub fn set_auto_update_check(&mut self, on: bool) {
        self.cfg.check_updates = on;
        self.save_config();
    }
}

/// The latest release, when it's newer than this build.
fn fetch() -> Result<Option<Release>, String> {
    let request = HttpRequest {
        url: LATEST.to_owned(),
        headers: [
            ("Accept", "application/vnd.github+json"),
            // GitHub refuses requests without one.
            ("User-Agent", "update-check"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .to_vec(),
        timeout: Some(Duration::from_secs(20)),
    };
    let answer = UreqTransport::new()
        .get(&request)
        .map_err(|e| e.to_string())?;
    if answer.status != 200 {
        return Err(format!("GitHub answered with status {}", answer.status));
    }
    let mut json = String::new();
    answer
        .body
        .take(MAX_ANSWER)
        .read_to_string(&mut json)
        .map_err(|e| e.to_string())?;
    newer_release(&json, VERSION, installer().as_deref())
}

/// The file name the release workflow gives this platform's installer.
fn installer() -> Option<String> {
    let arch = std::env::consts::ARCH;
    match std::env::consts::OS {
        "macos" => Some(format!("hako-macos-{arch}.dmg")),
        "windows" => Some(format!("hako-windows-{arch}-setup.exe")),
        "linux" => Some(format!("hako-linux-{arch}.flatpak")),
        _ => None,
    }
}

fn newer_release(
    json: &str,
    current: &str,
    installer: Option<&str>,
) -> Result<Option<Release>, String> {
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        browser_download_url: String,
    }
    #[derive(Deserialize)]
    struct Latest {
        tag_name: String,
        html_url: String,
        #[serde(default)]
        assets: Vec<Asset>,
    }
    let latest: Latest =
        serde_json::from_str(json).map_err(|_| "GitHub's answer made no sense".to_owned())?;
    let version = latest.tag_name.trim_start_matches('v');
    let theirs = parse(version).ok_or_else(|| format!("unknown version “{}”", latest.tag_name))?;
    if parse(current).is_some_and(|ours| theirs <= ours) {
        return Ok(None);
    }
    let url = latest
        .assets
        .into_iter()
        .find(|a| Some(a.name.as_str()) == installer)
        .map_or(latest.html_url, |a| a.browser_download_url);
    if !url.starts_with(RELEASES) {
        return Err("GitHub's answer has an unexpected download link".to_owned());
    }
    Ok(Some(Release {
        version: version.to_owned(),
        url,
    }))
}

/// A version to compare: its three numbers, and whether it's final (a prerelease comes before the
/// final version with the same numbers).
fn parse(version: &str) -> Option<([u64; 3], bool)> {
    let version = version.split('+').next()?;
    let (numbers, pre) = match version.split_once('-') {
        Some((n, _)) => (n, true),
        None => (version, false),
    };
    let mut parts = numbers.split('.').map(|p| p.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some((numbers, !pre))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DMG: &str = "https://github.com/zekroTJA/hako/releases/download/v0.10.0/hako.dmg";
    const PAGE: &str = "https://github.com/zekroTJA/hako/releases/tag/v0.10.0";

    fn answer(tag: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","html_url":"{PAGE}","draft":false,
            "assets":[{{"name":"hako.dmg","browser_download_url":"{DMG}"}}]}}"#
        )
    }

    fn found(tag: &str, current: &str) -> bool {
        newer_release(&answer(tag), current, None)
            .unwrap()
            .is_some()
    }

    #[test]
    fn only_newer_versions_are_offered() {
        assert!(found("v0.10.0", "0.9.3"), "compared as numbers, not text");
        assert!(!found("v0.10.0", "0.10.0"));
        assert!(!found("v0.10.0", "0.11.0"));
        assert!(found("v1.0.0", "1.0.0-rc.1"));
        assert!(!found("v1.0.0-rc.1", "1.0.0"));
        assert!(found("v0.1.0", "0.0.0-dev.12"));
    }

    #[test]
    fn links_the_platforms_installer_or_the_release_page() {
        let url = |installer| {
            newer_release(&answer("v0.10.0"), "0.9.0", installer)
                .unwrap()
                .unwrap()
                .url
        };
        assert_eq!(url(Some("hako.dmg")), DMG);
        assert_eq!(url(Some("hako.exe")), PAGE);
        assert_eq!(url(None), PAGE);
    }

    #[test]
    fn bad_answers_are_errors() {
        assert!(newer_release("<html>", "0.1.0", None).is_err());
        assert!(newer_release(&answer("nightly"), "0.1.0", None).is_err());
        let elsewhere = answer("v0.10.0").replace("github.com/zekroTJA", "example.com");
        assert!(newer_release(&elsewhere, "0.1.0", None).is_err());
    }

    #[test]
    fn only_the_startup_check_notifies() {
        let new = || {
            Ok(Some(Release {
                version: "9.0.0".into(),
                url: PAGE.into(),
            }))
        };
        let mut u = Updates::default();
        u.found(Ok(None), true);
        assert!(!u.notify && u.status == Status::UpToDate);
        u.found(Err("offline".into()), true);
        assert!(!u.notify);
        u.found(new(), false);
        assert!(!u.notify && u.release().is_some(), "checked by hand");
        u.found(new(), true);
        assert!(u.notify);
        u.found(new(), false);
        assert!(u.notify, "a check by hand leaves it as it is");
        u.notify = false;
        u.found(new(), false);
        assert!(!u.notify, "stays hidden");
    }
}
