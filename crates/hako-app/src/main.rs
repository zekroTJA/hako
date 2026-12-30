//! Hako: a calm, local-first markdown notes app with live preview, backlinks, a graph,
//! workspaces and seamless git history.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod app;
mod app_icon;
mod blur;
mod chat;
mod commits;
mod config;
mod demo;
mod find;
mod format;
mod git;
mod history;
mod hotkeys;
mod lists;
mod live;
mod nav;
mod theme;
mod trash;
mod ui;
mod update;

use hako_lib::{links, note, search, table, workspace};
use rune::{AppSpec, ImageCache, Key, KeyEvent, Tx, Waker};

use crate::app::{App, Overlay};
use crate::config::{Config, ThemeMode};
use crate::hotkeys::Action;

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
    if s.record_key(ev, tx) {
        return true;
    }
    if ev.key == Key::Escape {
        if s.lightbox.take().is_some() {
            return true;
        }
        if !matches!(s.overlay, Overlay::None) {
            s.cancel_overlay();
            return true;
        }
        if s.main == app::Main::Graph {
            if s.graph.find.is_some() {
                s.close_find(tx);
            } else {
                s.toggle_graph();
            }
            return true;
        }
        if s.main == app::Main::Chat {
            if s.chat.run.is_some() {
                s.stop_chat();
            } else {
                s.toggle_chat(tx);
            }
            return true;
        }
        if s.main == app::Main::Commits {
            s.toggle_commits(tx);
            return true;
        }
        if s.table_escape(tx) {
            return true;
        }
        // The link autocomplete closes first when it's open.
        let completing = s.editor.as_ref().is_some_and(app::Editor::completing);
        if s.find_open() && !completing {
            s.close_find(tx);
            return true;
        }
        if s.history.selected.is_some() {
            s.close_preview();
            return true;
        }
        // Leaves zen mode, unless the link autocomplete wants the key to close itself.
        if s.zen && !completing {
            s.toggle_zen();
            tx.animated();
            return true;
        }
        return false;
    }
    if ev.key == Key::Tab
        && !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt)
        && matches!(s.overlay, Overlay::None)
        && s.main == app::Main::Editor
        && s.table_tab(ev.mods.shift, tx)
    {
        return true;
    }
    // Tab in a list item indents it; taken here, before focus navigation can claim it.
    if ev.key == Key::Tab && matches!(s.overlay, Overlay::None) && ui::editor::list_key(s, ev, tx) {
        return true;
    }
    let action = match ev.key {
        // The keyboard's own Back and Forward keys always work.
        Key::BrowserBack => Some(Action::Back),
        Key::BrowserForward => Some(Action::Forward),
        _ => s.cfg.hotkeys.action(ev, tx),
    };
    if let Some(a) = action {
        return run_action(s, a, tx);
    }
    // Ctrl+1 to Ctrl+9 (⌘ on macOS) switch workspaces.
    if ev.mods.cmd
        && let Key::Command(c @ '1'..='9') = ev.key
    {
        let i = c as usize - '1' as usize;
        if i < s.spaces.len() {
            s.switch_space(i, tx);
        }
        return true;
    }
    false
}

/// Does what a hotkey asks for; false when it doesn't apply right now.
fn run_action(s: &mut App, action: Action, tx: &mut Tx) -> bool {
    if action == Action::Search {
        if matches!(s.overlay, Overlay::Search) {
            s.overlay = Overlay::None;
        } else {
            s.open_search("", tx);
        }
        return true;
    }
    // The focused editor takes the formatting ones itself.
    if action.formats() || !matches!(s.overlay, Overlay::None) || s.spaces.is_empty() {
        return false;
    }
    match action {
        Action::Find => return s.open_find(tx),
        Action::NewNote => s.new_note(None, tx),
        Action::Raw => s.toggle_raw(tx),
        Action::Graph => s.toggle_graph(),
        Action::Chat => s.toggle_chat(tx),
        Action::History => s.toggle_history(),
        Action::Sidebar => {
            s.cfg.sidebar_open = !s.cfg.sidebar_open;
            s.save_config();
        }
        Action::Zen => s.toggle_zen(),
        // They would do nothing visible in the graph or the chat.
        Action::LargerText | Action::SmallerText | Action::ResetText
            if s.main != app::Main::Editor =>
        {
            return false;
        }
        Action::LargerText => s.set_font_size(s.cfg.next_text_size(true)),
        Action::SmallerText => s.set_font_size(s.cfg.next_text_size(false)),
        Action::ResetText => s.set_font_size(theme::BODY_SIZE),
        Action::Back => s.nav_back(tx),
        Action::Forward => s.nav_forward(tx),
        Action::Commit | Action::Sync => {
            if let Some(i) = s.active {
                let sync = action == Action::Sync;
                s.commit_now(i, String::new());
                if sync {
                    s.sync_now(i);
                }
                s.toast(
                    if sync { "Committing and syncing…" } else { "Committing…" },
                    false,
                );
            }
        }
        Action::Settings => s.open_settings(),
        Action::Search
        | Action::Bold
        | Action::Italic
        | Action::Strikethrough
        | Action::BulletList
        | Action::NumberedList
        | Action::CheckboxList
        | Action::Table => return false,
    }
    true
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
    chat::engine::run_if_asked();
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
        // Keep the textures of images scrolled out of view: by default large ones are dropped at
        // once, and blink when they come back, since they're uploaded again in the background.
        .image_gpu_budget(Some(rune::GpuBudget {
            resident: 192 * 1024 * 1024,
            volatile: 192 * 1024 * 1024,
        }))
        .color_scheme(scheme)
        .on_key_capture(on_key)
        .on_modifiers(on_mods)
        .on_window(app_icon::apply)
        .on_close(on_close)
        .on_quit(on_close)
        .run();
}
