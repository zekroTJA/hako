//! Hako: a calm, local-first markdown notes app with live preview, backlinks, a graph,
//! workspaces and seamless git history.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod app;
mod app_icon;
mod config;
mod demo;
mod format;
mod git;
mod history;
mod links;
mod lists;
mod live;
mod nav;
mod note;
mod search;
mod theme;
mod trash;
mod ui;
mod workspace;

use rune::{AppSpec, ImageCache, Key, KeyEvent, Tx, Waker};

use crate::app::{App, Overlay};
use crate::config::{Config, ThemeMode};

fn init() -> App {
    App::new(Config::load())
}

fn setup(s: &mut App, waker: Waker) {
    s.images = Some(ImageCache::new(waker.clone()));
    let w = waker.clone();
    s.git = Some(git::Worker::new(move || w()));
    let w = waker.clone();
    s.git_read = Some(git::Worker::new(move || w()));
    s.waker = Some(waker);
    // Make sure every open workspace is a repository and learn about its remote.
    if let Some(g) = &s.git {
        for sp in &s.spaces {
            g.send(git::Job::Ensure {
                root: sp.ws.root.clone(),
            });
            g.send(git::Job::Inspect {
                root: sp.ws.root.clone(),
            });
        }
    }
}

fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    s.poll(clock, tx)
}

/// Window-wide shortcuts.
fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = ev.mods;
    if ev.key == Key::Escape {
        if s.lightbox.take().is_some() {
            return true;
        }
        if !matches!(s.overlay, Overlay::None) {
            s.cancel_overlay();
            return true;
        }
        if s.main == app::Main::Graph {
            s.toggle_graph();
            return true;
        }
        if s.history.selected.is_some() {
            s.close_preview();
            return true;
        }
        // Leaves zen mode, unless the link autocomplete wants the key to close itself.
        if s.zen && s.editor.as_ref().is_none_or(|e| e.complete.is_none()) {
            s.toggle_zen();
            tx.animated();
            return true;
        }
        return false;
    }
    // Tab in a list item indents it; taken here, before focus navigation can claim it.
    if ev.key == Key::Tab && matches!(s.overlay, Overlay::None) && ui::editor::list_key(s, ev, tx) {
        return true;
    }
    if let Some(back) = nav_key(ev) {
        if !matches!(s.overlay, Overlay::None) || s.spaces.is_empty() {
            return false;
        }
        if back {
            s.nav_back(tx);
        } else {
            s.nav_forward(tx);
        }
        return true;
    }
    if !m.cmd {
        return false;
    }
    let digit = match &ev.key {
        Key::Command(c) if c.is_ascii_digit() && *c != '0' => Some(*c as usize - '1' as usize),
        _ => None,
    };
    if let Some(i) = digit {
        if i < s.spaces.len() {
            s.switch_space(i, tx);
        }
        return true;
    }
    if ev.is_command('k') || ev.is_command('p') || ev.is_command('o') {
        if matches!(s.overlay, Overlay::Search) {
            s.overlay = Overlay::None;
        } else {
            s.open_search("", tx);
        }
        return true;
    }
    if !matches!(s.overlay, Overlay::None) {
        return false;
    }
    if s.spaces.is_empty() {
        return false;
    }
    if ev.is_command('n') {
        s.new_note(None, tx);
        true
    } else if ev.is_command('h') && m.shift == cfg!(target_os = "macos") {
        // ⌘H hides the app on macOS, so history takes ⇧⌘H there (Ctrl+H elsewhere).
        s.toggle_history();
        true
    } else if ev.is_command('g') {
        s.toggle_graph();
        true
    } else if ev.is_command('e') {
        s.cfg.raw_editor = !s.cfg.raw_editor;
        s.save_config();
        true
    } else if ev.is_command('s') {
        if let Some(i) = s.active {
            s.commit_now(i, String::new());
            if m.shift {
                s.sync_now(i);
            }
            s.toast(
                if m.shift { "Committing and syncing…" } else { "Committing…" },
                false,
            );
        }
        true
    } else if ev.is_command('f') && m.shift {
        s.toggle_zen();
        true
    } else if ev.is_command('\\') || (ev.is_command('b') && m.shift) {
        s.cfg.sidebar_open = !s.cfg.sidebar_open;
        s.save_config();
        true
    } else if ev.is_command(',') {
        s.open_settings();
        true
    } else {
        false
    }
}

/// Browser back/forward shortcuts: `Some(true)` for back, `Some(false)` for forward.
/// The keyboard's Back/Forward keys, Alt+←/→ (⌘[ / ⌘] on macOS, where Option+← moves by word).
fn nav_key(ev: &KeyEvent) -> Option<bool> {
    let m = ev.mods;
    match &ev.key {
        Key::BrowserBack => Some(true),
        Key::BrowserForward => Some(false),
        Key::Left | Key::Right if !cfg!(target_os = "macos") && m.alt && !m.cmd && !m.shift => {
            Some(ev.key == Key::Left)
        }
        Key::Command('[') if cfg!(target_os = "macos") && !m.shift => Some(true),
        Key::Command(']') if cfg!(target_os = "macos") && !m.shift => Some(false),
        _ => None,
    }
}

fn on_mods(s: &mut App, m: rune::Mods, tx: &mut Tx) {
    let was = s.ctrl_held;
    s.ctrl_held = m.cmd;
    if was != s.ctrl_held {
        // Pressing Ctrl over a link shows its cue without moving the pointer first.
        ui::editor::probe_link(s, tx);
    }
}

fn on_close(s: &mut App, _: &mut Tx) {
    s.shutdown();
}

/// Windows: when this exe is the `setup.exe` from `rune bundle --format win-setup` (or was run
/// with `--install-windows` / `--uninstall`), installs or uninstalls the app and exits. Returns
/// straight away on a normal launch.
#[cfg(windows)]
fn run_windows_installer() {
    use rune_update::win_install::{ProductSpec, run_if_asked_with_product};
    let data_dir = || dirs::config_dir().map(|d| d.join("hako"));
    run_if_asked_with_product(
        || {
            let mut spec = ProductSpec::new(
                "Hako",
                "de.zekro.hako",
                "hako.exe",
                env!("CARGO_PKG_VERSION"),
            );
            spec.publisher = "zekroTJA".into();
            spec.homepage = "https://github.com/zekrotja/hako".into();
            spec.protected_data_dirs = data_dir().into_iter().collect();
            Some(spec)
        },
        data_dir,
    );
}

fn main() {
    #[cfg(windows)]
    run_windows_installer();
    let cfg = Config::load();
    let scheme = match cfg.theme {
        ThemeMode::System => rune::ColorScheme::System,
        ThemeMode::Light => rune::ColorScheme::Light,
        ThemeMode::Dark => rune::ColorScheme::Dark,
    };
    let spec = AppSpec {
        setup: Some(setup),
        poll: Some(poll),
        scenes: demo::SCENES,
        min_size: Some((640.0, 420.0)),
        ..AppSpec::new("Hako", (1180.0, 760.0), init, ui::view)
    };
    rune::App::new(spec)
        // macOS: a standard titled window, so the traffic lights sit in their own bar instead
        // of over the workspace rail. Other platforms keep their native frame either way.
        .chrome(rune::Chrome {
            full_size_content: false,
            ..rune::Chrome::DEFAULT
        })
        .color_scheme(scheme)
        .on_key_capture(on_key)
        .on_modifiers(on_mods)
        .on_window(app_icon::apply)
        .on_close(on_close)
        .on_quit(on_close)
        .run();
}
