//! Logins for git remotes over HTTPS that Hako asks for itself, for when nothing of the user's
//! own (a credential helper, an askpass program) can answer git: in the Flatpak none of the
//! host's are inside the sandbox, and git can't ask in a terminal.
//!
//! Every git command gets this same binary as its last credential helper
//! (`hako --git-credential get`), so the user's own helpers are asked first. The helper only
//! hands over the login the app passed in its environment, and only to the server it's for. The
//! app keeps logins in memory, and in the system's keychain once a server took one; the helper
//! never touches the keychain, since headless runs keep theirs in the app's memory.

use std::collections::BTreeSet;
use std::io::{BufRead, Write};
use std::sync::Mutex;

use rune::credentials::{CredentialError, Credentials};

/// Makes the program answer git as a credential helper: `hako --git-credential <get|store|erase>`.
pub const FLAG: &str = "--git-credential";
/// The login for one command: hex of the origin, the user and the password, between spaces.
const ENV: &str = "HAKO_GIT_LOGIN";
const SERVICE: &str = "de.zekro.hako.git";

#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    pub user: String,
    pub password: String,
}

impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Login")
            .field("user", &self.user)
            .field("password", &"<redacted>")
            .finish()
    }
}

struct Known {
    origin: String,
    login: Login,
    /// In the keychain already, or tried to be.
    kept: bool,
}

#[derive(Default)]
struct State {
    known: Vec<Known>,
    /// Origins whose keychain entry was looked for this session, found or not.
    looked: BTreeSet<String>,
    /// Why the last login couldn't go into the keychain.
    error: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State {
    known: Vec::new(),
    looked: BTreeSet::new(),
    error: None,
});

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `https://host[:port]` of an HTTP(S) url, lowercased, as git names the server to its helpers.
pub fn origin(url: &str) -> Option<String> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    (!host.is_empty()).then(|| format!("{scheme}://{}", host.to_ascii_lowercase()))
}

/// The user named in the url (`https://me@host/…`), if any.
pub fn url_user(url: &str) -> Option<String> {
    let rest = url.trim().split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let info = authority.rsplit_once('@')?.0;
    let user = info.split(':').next()?;
    (!user.is_empty()).then(|| user.to_owned())
}

/// The server part of an origin, for messages (`git.example.com`).
pub fn host(origin: &str) -> &str {
    origin.split_once("://").map_or(origin, |(_, h)| h)
}

/// Whether git failed for want of a login, or because the server refused the one it had.
pub fn needed(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    [
        "could not read username",
        "could not read password",
        "authentication failed",
        "invalid username or password",
        "returned error: 401",
    ]
    .iter()
    .any(|p| e.contains(p))
}

/// Why a login typed in can't be used, if it can't.
pub fn invalid(user: &str, password: &str) -> Option<&'static str> {
    let bad = |s: &str| s.chars().any(|c| c.is_control());
    if user.is_empty() || password.is_empty() {
        Some("Enter a username and a password or access token")
    } else if bad(user) || bad(password) {
        Some("The login can't contain line breaks or tabs")
    } else {
        None
    }
}

/// Uses `login` for `origin` from now on, in place of any other. It goes into the keychain once
/// a server took it.
pub fn remember(origin: &str, login: Login) {
    let mut st = state();
    st.known.retain(|k| k.origin != origin);
    st.known.push(Known {
        origin: origin.to_owned(),
        login,
        kept: false,
    });
}

/// The login known for `url` this session.
pub fn known(url: &str) -> Option<(String, Login)> {
    let origin = origin(url)?;
    let st = state();
    let k = st.known.iter().find(|k| k.origin == origin)?;
    Some((origin, k.login.clone()))
}

/// The login kept in the keychain for `url`, looked for once a session. Blocks, maybe for a
/// prompt, so only the git worker calls it.
pub fn stored(url: &str) -> Option<(String, Login)> {
    let origin = origin(url)?;
    if !state().looked.insert(origin.clone()) {
        return None;
    }
    let found = Credentials::system()
        .read_account(SERVICE, &origin)
        .ok()
        .flatten()?;
    let secret = String::from_utf8(found.secret().to_vec()).ok()?;
    let (user, password) = secret.split_once('\n')?;
    let login = Login {
        user: user.to_owned(),
        password: password.to_owned(),
    };
    let mut st = state();
    if st.known.iter().any(|k| k.origin == origin) {
        // One was typed in meanwhile; it wins.
        return None;
    }
    st.known.push(Known {
        origin: origin.clone(),
        login: login.clone(),
        kept: true,
    });
    Some((origin, login))
}

/// The server took the login for `origin`: keeps it in the keychain, if it isn't yet.
pub fn accepted(origin: &str) {
    let mut st = state();
    let Some(k) = st.known.iter_mut().find(|k| k.origin == origin) else {
        return;
    };
    if k.kept {
        return;
    }
    k.kept = true;
    let secret = format!("{}\n{}", k.login.user, k.login.password);
    drop(st);
    let saved = Credentials::system().write_account(SERVICE, origin, secret.as_bytes());
    if let Err(e) = saved {
        state().error = Some(match e {
            CredentialError::Denied => "Hako wasn't allowed to use this computer's keychain".into(),
            e => format!("This computer's keychain can't be used ({e})"),
        });
    }
}

/// The server refused the login for `origin`: it isn't offered again.
pub fn refused(origin: &str) {
    state().known.retain(|k| k.origin != origin);
}

/// Why the last accepted login couldn't go into the keychain, once.
pub fn take_error() -> Option<String> {
    state().error.take()
}

/// Makes `command` (a git command) able to use the login for `origin`.
pub fn pass(command: &mut std::process::Command, origin: &str, login: &Login) {
    let value = [origin, &login.user, &login.password]
        .map(|s| hex(s.as_bytes()))
        .join(" ");
    command.env(ENV, value);
}

/// `-c credential.helper=…` naming this binary, for the front of every git command.
pub fn helper_args() -> Option<[String; 2]> {
    let exe = std::env::current_exe().ok()?;
    // Git runs `!` helpers with its shell, also on Windows, where it takes forward slashes.
    let path = exe
        .to_string_lossy()
        .replace('\\', "/")
        .replace('\'', r"'\''");
    Some([
        "-c".to_owned(),
        format!("credential.helper=!'{path}' {FLAG}"),
    ])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<String> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let bytes = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    String::from_utf8(bytes).ok()
}

/// What to answer git's `get` request (`key=value` lines), given the login passed in `env`.
fn answer(request: &str, env: Option<&str>) -> Option<String> {
    let field = |name: &str| {
        request.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k == name).then_some(v)
        })
    };
    let asked = format!(
        "{}://{}",
        field("protocol")?.to_ascii_lowercase(),
        field("host")?.to_ascii_lowercase()
    );
    let mut parts = env?.split(' ').map(unhex);
    let (origin, user, password) = (parts.next()??, parts.next()??, parts.next()??);
    if origin != asked || field("username").is_some_and(|u| u != user) {
        return None;
    }
    Some(format!("username={user}\npassword={password}\n"))
}

/// Answers git as a credential helper if the program was started as one, and never returns then.
pub fn run_if_asked() {
    let mut args = std::env::args().skip(1);
    if args.next().is_none_or(|a| a != FLAG) {
        return;
    }
    let get = args.next().as_deref() == Some("get");
    let mut request = String::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.is_empty() {
            break;
        }
        request.push_str(&line);
        request.push('\n');
    }
    if get && let Some(a) = answer(&request, std::env::var(ENV).ok().as_deref()) {
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(a.as_bytes());
        let _ = out.flush();
    }
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(origin: &str, user: &str, password: &str) -> String {
        [origin, user, password]
            .map(|s| hex(s.as_bytes()))
            .join(" ")
    }

    #[test]
    fn origins_of_urls() {
        assert_eq!(
            origin("https://git.zekro.de/zekro/notes.git").as_deref(),
            Some("https://git.zekro.de")
        );
        assert_eq!(
            origin("HTTP://Me:pw@Example.com:8080/x").as_deref(),
            Some("http://example.com:8080")
        );
        assert_eq!(origin("git@github.com:me/notes.git"), None);
        assert_eq!(origin("ssh://git@host/x"), None);
        assert_eq!(url_user("https://me@host/x").as_deref(), Some("me"));
        assert_eq!(url_user("https://me:pw@host/x").as_deref(), Some("me"));
        assert_eq!(url_user("https://host/a@b"), None);
    }

    #[test]
    fn answers_only_the_server_the_login_is_for() {
        let e = env("https://git.zekro.de", "zekro", "tök€n");
        let req = "protocol=https\nhost=git.zekro.de\npath=zekro/notes.git\n";
        assert_eq!(
            answer(req, Some(&e)).as_deref(),
            Some("username=zekro\npassword=tök€n\n")
        );
        assert_eq!(
            answer("protocol=https\nhost=evil.example\n", Some(&e)),
            None
        );
        assert_eq!(answer("protocol=http\nhost=git.zekro.de\n", Some(&e)), None);
        assert_eq!(
            answer(
                "protocol=https\nhost=git.zekro.de\nusername=other\n",
                Some(&e)
            ),
            None
        );
        assert_eq!(answer(req, None), None);
        assert_eq!(answer(req, Some("zz")), None);
    }

    #[test]
    fn recognises_missing_logins() {
        assert!(needed(
            "fatal: cannot exec '/usr/bin/ksshaskpass': No such file or directory\n\
             fatal: could not read Username for 'https://git.zekro.de': terminal prompts disabled"
        ));
        assert!(needed(
            "fatal: Authentication failed for 'https://host/x.git/'"
        ));
        assert!(!needed("fatal: repository 'https://host/x.git/' not found"));
    }

    #[test]
    fn checks_typed_logins() {
        assert!(invalid("", "x").is_some());
        assert!(invalid("me", "a\tb").is_some());
        assert!(invalid("me", "token").is_none());
    }
}
