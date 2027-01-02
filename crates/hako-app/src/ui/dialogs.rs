//! Dialogs: settings, adding a workspace, confirmations and one-line prompts.

use rune::{El, TextEdit, Tx, col, el, icon, row, spacer, text, text_input};
use rune_kit::{SegmentedControl, Switch};

use crate::app::{AddMode, App, Confirm, Overlay, PromptKind, SettingsPage};
use crate::config::{ACCENTS, Config, ThemeMode, WorkspaceSettings};
use crate::hotkeys::{Action, button_key};
use crate::theme::Theme;
use crate::ui::{button, card, path_label};

pub fn field(
    t: &Theme,
    key: &str,
    label: &str,
    edit: &TextEdit,
    placeholder: &str,
    lens: fn(&mut App) -> &mut TextEdit,
) -> El {
    text_input(edit, t.ui())
        .key(key)
        .label(label)
        .w_full()
        .single_line()
        .px(10.0)
        .py(7.0)
        .radius(8.0)
        .fill(t.code_bg)
        .border(1.0, t.border)
        .color(t.text)
        .caret(t.accent, t.selected)
        .placeholder(placeholder, t.faint)
        .on_edit(move |s: &mut App| lens(s))
}

/// A short field for a number in the settings, whose text is `color`.
fn number_field(
    t: &Theme,
    key: &str,
    label: &str,
    edit: &TextEdit,
    color: rune::Color,
    lens: fn(&mut App) -> &mut TextEdit,
) -> El {
    text_input(edit, t.ui())
        .key(key)
        .label(label)
        .w(56.0)
        .single_line()
        .px(8.0)
        .py(4.0)
        .radius(6.0)
        .fill(t.bg)
        .border(1.0, t.border)
        .color(color)
        .caret(t.accent, t.selected)
        .on_edit(move |s: &mut App| lens(s))
}

pub fn section(t: &Theme, title: &str) -> El {
    text(title.to_uppercase())
        .font(t.caps())
        .color(t.faint)
        .mt(18.0)
        .mb(4.0)
}

pub fn setting(t: &Theme, title: &str, detail: &str, control: El) -> El {
    row()
        .w_full()
        .py(8.0)
        .gap(16.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title.to_owned()).font(t.ui_medium()).color(t.text))
                .child(
                    text(detail.to_owned())
                        .font(t.small())
                        .color(t.muted)
                        .wrap(),
                ),
        )
        .child(control)
}

pub fn header(t: &Theme, title: &str) -> El {
    row()
        .w_full()
        .items_center()
        .child(
            text(title.to_owned())
                .font(rune::TextStyle::new(17.0, 650.0))
                .color(t.text)
                .truncate()
                .min_w(0.0),
        )
        .child(spacer())
        .child(crate::ui::icon_btn(
            t,
            "dialog-close",
            &crate::ui::icons::CLOSE,
            "Close (Esc)",
            false,
            |s: &mut App, _| s.overlay = Overlay::None,
        ))
}

/// The app's settings: a sidebar to pick a page, and that page beside it.
pub fn settings(s: &App, t: &Theme) -> El {
    let page = &s.settings.page;
    let item = |p: SettingsPage, key: &str, label: &str| {
        let on = p == *page;
        settings_tab(t, p, key, label, on)
    };
    let mut nav = col()
        .key("settings-nav")
        .role("tablist")
        .label("Settings")
        .w(172.0)
        .h_full()
        .px(10.0)
        .pt(18.0)
        .gap(2.0)
        .fill(t.code_bg)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.border)
        .child(
            text("Settings")
                .font(rune::TextStyle::new(17.0, 650.0))
                .color(t.text)
                .px(10.0)
                .mb(12.0),
        )
        .child(item(SettingsPage::General, "settings-general", "General"))
        .child(item(SettingsPage::Hotkeys, "settings-hotkeys", "Hotkeys"));
    if !s.spaces.is_empty() {
        let list = s.spaces.iter().enumerate().map(|(i, sp)| {
            let root = &sp.ws.root;
            let key = format!("settings-workspace-{i}");
            // The path tells workspaces with the same name apart.
            item(SettingsPage::Workspace(root.clone()), &key, sp.name()).help(path_label(root))
        });
        nav = nav.child(section(t, "Workspaces").px(10.0)).child(
            col()
                .key("settings-workspaces")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(col().w_full().gap(2.0).pb(10.0).children(list))
                .scroll(rune::ScrollSpec::default()),
        );
    }
    let space = match page {
        SettingsPage::Workspace(root) => s.space_index(root),
        _ => None,
    };
    let (title, body) = match (page, space) {
        (SettingsPage::Hotkeys, _) => ("Hotkeys", hotkeys(s, t)),
        (SettingsPage::Workspace(root), Some(i)) => {
            let mut body = vec![space_where(t, root)];
            body.extend(space_fields(s, t, root));
            (s.spaces[i].name(), body)
        }
        _ => ("General", general(s, t)),
    };
    let content = col()
        .key("settings-page")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(header(t, title).px(22.0).pt(14.0).pb(8.0))
        .child(
            col()
                // Keyed by page, so each one starts at its top.
                .key(format!("settings-scroll-{page:?}"))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(col().w_full().px(22.0).pb(22.0).children(body))
                .scroll(rune::ScrollSpec::default()),
        );
    // One height for every page, so the dialog doesn't jump when switching.
    card(t, "settings", 740.0)
        .h(600.0)
        .max_h_full()
        .clip_rounded(14.0)
        .child(row().w_full().h_full().child(nav).child(content))
}

/// An entry of the settings sidebar.
fn settings_tab(t: &Theme, page: SettingsPage, key: &str, label: &str, on: bool) -> El {
    row()
        .key(key)
        .role("tab")
        .label(label)
        .a11y_selected(on)
        .w_full()
        .h(30.0)
        .px(10.0)
        .items_center()
        .radius(7.0)
        .fill(if on { t.selected } else { t.bg.alpha(0.0) })
        .hover_fill(if on { t.selected } else { t.hover })
        .focusable(true)
        .child(
            text(label.to_owned())
                .font(t.ui_medium())
                .color(if on { t.accent } else { t.text })
                .truncate()
                .min_w(0.0),
        )
        .on_press(move |s: &mut App| s.show_settings_page(page.clone()))
}

/// The settings page for the app itself.
fn general(s: &App, t: &Theme) -> Vec<El> {
    let k = &t.kit;
    let theme_idx = match s.cfg.theme {
        ThemeMode::System => 0,
        ThemeMode::Light => 1,
        ThemeMode::Dark => 2,
    };
    let theme = SegmentedControl::new(&["System", "Light", "Dark"], Some(theme_idx))
        .key("theme-mode")
        .label("Theme")
        .on_pick(|s: &mut App, i: usize, tx: &mut Tx| {
            s.cfg.theme = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark][i];
            tx.set_color_scheme(match s.cfg.theme {
                ThemeMode::System => rune::ColorScheme::System,
                ThemeMode::Light => rune::ColorScheme::Light,
                ThemeMode::Dark => rune::ColorScheme::Dark,
            });
            s.save_config();
        })
        .build(k);
    let mut swatches = row().key("accents").gap(7.0).items_center();
    for (name, hex) in ACCENTS {
        let color = rune::color::hex(hex).expect("valid");
        let on = s.cfg.accent.eq_ignore_ascii_case(hex);
        swatches = swatches.child(
            el().key(format!("accent-{name}"))
                .role("radio")
                .label(name)
                .help(name)
                .checked(on)
                .size(22.0, 22.0)
                .radius(11.0)
                .fill(color)
                .outline(2.0, 2.0, if on { color } else { color.alpha(0.0) })
                .focusable(true)
                .on_press(move |s: &mut App| {
                    s.cfg.accent = hex.to_owned();
                    s.settings.accent = TextEdit::new(hex);
                    s.save_config();
                }),
        );
    }
    let custom = text_input(&s.settings.accent, t.code())
        .key("accent-hex")
        .label("Custom accent colour")
        .w(86.0)
        .single_line()
        .px(8.0)
        .py(4.0)
        .radius(6.0)
        .fill(t.code_bg)
        .color(t.text)
        .caret(t.accent, t.selected)
        .on_edit(|s: &mut App| &mut s.settings.accent)
        .on_input_change(|s: &mut App, _| {
            let v = s.settings.accent.text.trim().to_owned();
            let v = if v.starts_with('#') { v } else { format!("#{v}") };
            if crate::config::parse_hex(&v).is_some() {
                s.cfg.accent = v;
                s.save_config();
            }
        });
    let raw = Switch::new(s.cfg.raw_editor)
        .key("raw-default")
        .label("Raw markdown editor")
        .hide_label()
        .on_toggle(|s: &mut App| {
            s.cfg.raw_editor = !s.cfg.raw_editor;
            s.save_config();
        })
        .build(k);
    let mut out = vec![
        section(t, "Appearance").mt(6.0),
        setting(
            t,
            "Theme",
            "Follow the system, or always light or dark.",
            theme,
        ),
        setting(
            t,
            "Accent colour",
            "Links, selection and highlights.",
            row().gap(10.0).items_center().child(swatches).child(custom),
        ),
        section(t, "Editor"),
        setting(
            t,
            "Font size",
            &font_size_detail(&s.cfg.hotkeys),
            font_size(s, t),
        ),
        setting(
            t,
            "Raw markdown",
            &format!(
                "{}.",
                s.cfg.hotkeys.hint(
                    "Show every markdown character instead of the live preview",
                    Action::Raw,
                )
            ),
            raw,
        ),
        section(t, "Workspaces"),
        setting(
            t,
            "Default location",
            &format!(
                "New and cloned workspaces go in {}.",
                path_label(&s.cfg.workspace_parent())
            ),
            workspace_dir(s, t),
        ),
    ];
    if crate::chat::engine::AVAILABLE {
        out.push(section(t, "Chat"));
        out.push(setting(
            t,
            "Unload the model after",
            "Frees its memory when the chat wasn't used for this long. 0 keeps it loaded until Hako quits.",
            chat_unload(s, t),
        ));
    }
    out.extend(crate::ui::update::settings(s, t));
    out.extend(config_location(t));
    out
}

fn font_size_detail(keys: &crate::hotkeys::Hotkeys) -> String {
    let (min, max) = (Config::MIN_FONT, Config::MAX_FONT);
    let hotkeys = [Action::LargerText, Action::SmallerText]
        .map(|a| keys.label(a))
        .into_iter()
        .filter(|k| !k.is_empty())
        .collect::<Vec<_>>()
        .join(" and ");
    let mut out = format!("The text of notes, from {min} to {max} points.");
    if !hotkeys.is_empty() {
        out.push_str(&format!(" {hotkeys} change it too."));
    }
    out
}

/// The size of the notes' text.
fn font_size(s: &App, t: &Theme) -> El {
    let field = number_field(
        t,
        "font-size",
        "Font size of notes in points",
        &s.settings.font_size,
        t.text,
        |s| &mut s.settings.font_size,
    )
    .on_input_change(|s: &mut App, _| {
        let typed = s.settings.font_size.text.trim().replace(',', ".");
        // Below the minimum it's likely the start of a longer number.
        if let Ok(v) = typed.parse::<f32>()
            && v >= Config::MIN_FONT
        {
            s.set_font_size(v.min(Config::MAX_FONT));
        }
    });
    row()
        .gap(8.0)
        .items_center()
        .child(field)
        .child(text("points").font(t.small()).color(t.muted))
}

/// The minutes until an unused model is unloaded.
fn chat_unload(s: &App, t: &Theme) -> El {
    let field = number_field(
        t,
        "chat-unload-after",
        "Minutes until the chat's model is unloaded",
        &s.settings.chat_unload,
        t.text,
        |s| &mut s.settings.chat_unload,
    )
    .on_input_change(|s: &mut App, _| {
        if let Ok(v) = s.settings.chat_unload.text.trim().parse::<u32>() {
            s.set_chat_unload(v);
        }
    });
    row()
        .gap(8.0)
        .items_center()
        .child(field)
        .child(text("minutes").font(t.small()).color(t.muted))
}

/// The hotkeys: a row for each, whose button records new keys.
fn hotkeys(s: &App, t: &Theme) -> Vec<El> {
    let keys = &s.cfg.hotkeys;
    let mut head = row()
        .w_full()
        .mb(6.0)
        .gap(12.0)
        .items_center()
        .child(
            text("Click a hotkey, then press the new keys. Esc cancels.")
                .font(t.small())
                .color(t.muted),
        )
        .child(spacer());
    if keys.any_custom() {
        head = head.child(
            text("Reset all")
                .key("hotkeys-reset")
                .role("button")
                .font(t.small())
                .color(t.accent)
                .focusable(true)
                .cursor(rune::Cursor::Pointer)
                .on_press(|s: &mut App| s.reset_hotkeys()),
        );
    }
    let mut out = vec![head];
    out.extend(Action::ALL.map(|a| hotkey(s, t, a)));
    out
}

fn hotkey(s: &App, t: &Theme, a: Action) -> El {
    let recording = s.settings.recording == Some(a);
    let label = if recording { "Press keys…".to_owned() } else { s.cfg.hotkeys.full_label(a) };
    let mut r = row()
        .w_full()
        .h(36.0)
        .gap(8.0)
        .items_center()
        .child(text(a.title()).font(t.ui_medium()).color(t.text))
        .child(spacer());
    if let Some((_, e)) = s.settings.hotkey_error.as_ref().filter(|(b, _)| *b == a) {
        r = r.child(
            text(e.clone())
                .key("hotkey-error")
                .font(t.small())
                .color(t.danger)
                .truncate()
                .min_w(0.0),
        );
    }
    if s.cfg.hotkeys.is_custom(a) {
        r = r.child(crate::ui::icon_btn(
            t,
            &format!("hotkey-reset-{}", a.id()),
            &crate::ui::icons::RESET,
            &format!("Reset to {}", a.default_keys().label()),
            false,
            move |s: &mut App, _| s.reset_hotkey(a),
        ));
    }
    r.child(
        row()
            .key(button_key(a))
            .role("button")
            .label(format!("{}: {label}", a.title()))
            .min_w(96.0)
            .h(28.0)
            .px(10.0)
            .center()
            .radius(7.0)
            .fill(if recording { t.selected } else { t.code_bg })
            .hover_fill(if recording { t.selected } else { t.hover })
            .border(1.0, if recording { t.accent } else { t.border })
            .focusable(true)
            .child(
                text(label)
                    .font(t.small())
                    .color(if recording { t.accent } else { t.text }),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| s.record_hotkey(a, tx)),
    )
}

/// The buttons that pick (or reset) the folder new workspaces go into.
fn workspace_dir(s: &App, t: &Theme) -> El {
    let mut r = row().gap(8.0).items_center();
    if s.cfg.workspace_dir.is_some() {
        r = r.child(button(
            t,
            "workspace-dir-reset",
            "Reset",
            false,
            |s: &mut App, _| {
                s.cfg.workspace_dir = None;
                s.save_config();
            },
        ));
    }
    r.child(button(
        t,
        "workspace-dir",
        "Choose…",
        false,
        |s: &mut App, tx| s.pick_workspace_dir(tx),
    ))
}

/// Where the app's own settings file is, with a link that shows it in the file manager.
fn config_location(t: &Theme) -> Option<El> {
    let path = crate::config::Config::path()?;
    let label = format!("Settings are saved in {}", path_label(&path));
    let link = text("Show in file manager")
        .key("config-reveal")
        .role("link")
        .font(t.small())
        .color(t.accent)
        .focusable(true)
        .cursor(rune::Cursor::Pointer)
        .on_press(move |_: &mut App, tx: &mut Tx| {
            // Before the first save there's no file yet: show the nearest folder that exists.
            if let Some(p) = path.ancestors().find(|p| p.exists()) {
                let _ = tx.reveal_path(p);
            }
        });
    Some(
        row()
            .w_full()
            .mt(14.0)
            .gap(6.0)
            .items_center()
            .child(
                text(label)
                    .font(t.small())
                    .color(t.faint)
                    .truncate()
                    .min_w(0.0),
            )
            .child(text("·").font(t.small()).color(t.faint))
            .child(link),
    )
}

/// Where a workspace lives and where its settings are kept.
fn space_where(t: &Theme, root: &std::path::Path) -> El {
    text(format!(
        "{} · saved in .hako/workspace.json, only for this workspace",
        path_label(root)
    ))
    .font(t.small())
    .color(t.faint)
    .wrap()
    .mt(2.0)
}

/// The settings that belong to the workspace at `root`: committing and syncing.
fn space_fields(s: &App, t: &Theme, root: &std::path::Path) -> Vec<El> {
    let k = &t.kit;
    let Some(sp) = s.space_index(root).map(|i| &s.spaces[i]) else {
        return Vec::new();
    };
    let ws = &sp.settings;
    let icon = space_icon(s, t, sp, root);
    let r = root.to_path_buf();
    let auto_commit = Switch::new(ws.auto_commit)
        .key("auto-commit")
        .label("Commit automatically")
        .hide_label()
        .on_toggle(move |s: &mut App| {
            s.update_space_settings(&r, |w| w.auto_commit = !w.auto_commit)
        })
        .build(k);
    let r = root.to_path_buf();
    let delay = number_field(
        t,
        "commit-delay",
        "Seconds before committing",
        &s.settings.delay,
        if ws.auto_commit { t.text } else { t.faint },
        |s| &mut s.settings.delay,
    )
    .on_input_change(move |s: &mut App, _| {
        if let Ok(v) = s.settings.delay.text.trim().parse::<u32>()
            && v >= WorkspaceSettings::MIN_DELAY
        {
            let v = v.min(WorkspaceSettings::MAX_DELAY);
            s.update_space_settings(&r, |w| w.auto_commit_delay = v);
        }
    });
    let r = root.to_path_buf();
    let trash_days = number_field(
        t,
        "trash-days",
        "Days to keep deleted notes",
        &s.settings.trash_days,
        t.text,
        |s| &mut s.settings.trash_days,
    )
    .on_input_change(move |s: &mut App, _| {
        if let Ok(v) = s.settings.trash_days.text.trim().parse::<u32>() {
            let v = v.min(3650);
            s.update_space_settings(&r, |w| w.trash_days = v);
            // A shorter time may already make some notes due.
            if let Some(i) = s.space_index(&r) {
                s.spaces[i].next_purge = 0.0;
            }
        }
    });
    let r = root.to_path_buf();
    let sync = Switch::new(ws.auto_sync)
        .key("auto-sync")
        .label("Sync automatically")
        .hide_label()
        .on_toggle(move |s: &mut App| s.update_space_settings(&r, |w| w.auto_sync = !w.auto_sync))
        .build(k);
    let status = match (&sp.git.remote, &sp.git.error) {
        (_, Some(e)) => e.lines().next().unwrap_or("").to_owned(),
        (Some(_), None) => sp.git.synced.clone().unwrap_or_else(|| "Linked".to_owned()),
        (None, None) => "Not linked to a remote".to_owned(),
    };
    let r = root.to_path_buf();
    let remote = col()
        .w_full()
        .gap(6.0)
        .py(6.0)
        .child(text("Remote repository").font(t.ui_medium()).color(t.text))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    field(
                        t,
                        "remote-url",
                        "Remote repository URL",
                        &s.settings.remote,
                        "https://github.com/you/notes.git",
                        |s| &mut s.settings.remote,
                    )
                    .grow(1.0)
                    .shrink(),
                )
                .child(button(
                    t,
                    "remote-save",
                    "Link",
                    true,
                    move |s: &mut App, _| s.set_remote(&r),
                )),
        )
        .child(
            text(status)
                .font(t.small())
                .color(if sp.git.error.is_some() { t.danger } else { t.muted }),
        );
    vec![
        section(t, "Icon"),
        icon,
        section(t, "Version history"),
        setting(
            t,
            "Commit automatically",
            "Commit changes to git after you stop editing, and when Hako closes.",
            auto_commit,
        ),
        setting(
            t,
            "Wait before committing",
            "Seconds of quiet after the last edit.",
            delay,
        ),
        section(t, "Trash"),
        setting(
            t,
            "Keep deleted notes",
            "Days before a deleted note is removed from the trash for good. 0 keeps them.",
            trash_days,
        ),
        section(t, "Sync"),
        remote,
        setting(
            t,
            "Sync automatically",
            "Pull and push in the background when a remote is linked.",
            sync,
        ),
    ]
}

/// Emoji offered for a workspace's icon.
pub const EMOJI: [&str; 16] = [
    "📓", "📚", "💼", "🏠", "🌱", "💡", "🎨", "🧪", "🎵", "✈️", "🍳", "⭐", "🔒", "🧠", "📝", "🗂️",
];

/// The icon picker: a preview, emoji to pick from, any other emoji, or an image.
fn space_icon(s: &App, t: &Theme, sp: &crate::app::Space, root: &std::path::Path) -> El {
    use crate::config::SpaceIcon;
    // Rows don't wrap, so the emoji go in rows of eight.
    let mut grid = col().key("icon-emoji").gap(4.0);
    let mut line = row().gap(4.0);
    for (n, e) in EMOJI.iter().enumerate() {
        if n > 0 && n % 8 == 0 {
            grid = grid.child(std::mem::replace(&mut line, row().gap(4.0)));
        }
        let on = matches!(&sp.settings.icon, Some(SpaceIcon::Emoji(x)) if x == e);
        let r = root.to_path_buf();
        line = line.child(
            row()
                .key(format!("icon-emoji-{n}"))
                .role("radio")
                .label(*e)
                .checked(on)
                .size(30.0, 30.0)
                .center()
                .radius(7.0)
                .fill(if on { t.selected } else { t.bg.alpha(0.0) })
                .hover_fill(t.hover)
                .focusable(true)
                .child(text((*e).to_owned()).font(rune::TextStyle::new(17.0, 400.0)))
                .on_press(move |s: &mut App| {
                    s.settings.emoji = TextEdit::new("");
                    s.update_space_settings(&r, |w| {
                        w.icon = Some(SpaceIcon::Emoji((*e).to_owned()))
                    });
                }),
        );
    }
    grid = grid.child(line);
    let r = root.to_path_buf();
    let custom = text_input(&s.settings.emoji, t.ui())
        .key("icon-custom")
        .label("Custom emoji")
        .w(110.0)
        .single_line()
        .px(8.0)
        .py(5.0)
        .radius(6.0)
        .fill(t.bg)
        .border(1.0, t.border)
        .color(t.text)
        .caret(t.accent, t.selected)
        .placeholder("Other emoji", t.faint)
        .on_edit(|s: &mut App| &mut s.settings.emoji)
        .on_input_change(move |s: &mut App, _| {
            // A badge fits an emoji or two letters, not a word.
            let v: String = s.settings.emoji.text.trim().chars().take(4).collect();
            if !v.is_empty() {
                s.update_space_settings(&r, |w| w.icon = Some(SpaceIcon::Emoji(v)));
            }
        });
    let r = root.to_path_buf();
    let mut actions = row().gap(8.0).items_center().child(custom).child(button(
        t,
        "icon-image",
        "Image…",
        false,
        move |s: &mut App, tx| s.pick_space_icon(&r, tx),
    ));
    if sp.settings.icon.is_some() {
        let r = root.to_path_buf();
        actions = actions.child(button(
            t,
            "icon-reset",
            "Use initials",
            false,
            move |s: &mut App, _| {
                s.settings.emoji = TextEdit::new("");
                s.update_space_settings(&r, |w| w.icon = None);
            },
        ));
    }
    row()
        .w_full()
        .py(8.0)
        .gap(16.0)
        .child(crate::ui::space_badge(sp, t, 56.0, 14.0, true).key("icon-preview"))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(10.0)
                .child(grid)
                .child(actions)
                .child(tile_color(s, t, sp, root)),
        )
}

/// The badge colour picker: the automatic colour, swatches, or any `#rrggbb`.
fn tile_color(s: &App, t: &Theme, sp: &crate::app::Space, root: &std::path::Path) -> El {
    let auto_on = sp.settings.color.is_none();
    let auto = crate::theme::badge_color(&sp.ws.root.to_string_lossy(), t.dark);
    let r = root.to_path_buf();
    let mut swatches = row().key("tile-colors").gap(6.0).items_center().child(
        // The automatic colour (from the folder path), ringed in the text colour to set it apart.
        row()
            .key("tile-color-auto")
            .role("radio")
            .label("Automatic")
            .help("Automatic")
            .checked(auto_on)
            .size(20.0, 20.0)
            .radius(10.0)
            .fill(auto)
            .border(1.5, t.text.alpha(0.55))
            .outline(2.0, 2.0, if auto_on { auto } else { auto.alpha(0.0) })
            .focusable(true)
            .on_press(move |s: &mut App| {
                s.settings.tile_color = TextEdit::new("");
                s.update_space_settings(&r, |w| w.color = None);
            }),
    );
    for (name, hex) in ACCENTS {
        let color = rune::color::hex(hex).expect("valid");
        let on = sp
            .settings
            .color
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case(hex));
        let r = root.to_path_buf();
        swatches = swatches.child(
            el().key(format!("tile-color-{name}"))
                .role("radio")
                .label(name)
                .help(name)
                .checked(on)
                .size(20.0, 20.0)
                .radius(10.0)
                .fill(color)
                .outline(2.0, 2.0, if on { color } else { color.alpha(0.0) })
                .focusable(true)
                .on_press(move |s: &mut App| {
                    s.settings.tile_color = TextEdit::new(hex);
                    s.update_space_settings(&r, |w| w.color = Some(hex.to_owned()));
                }),
        );
    }
    let r = root.to_path_buf();
    let custom = text_input(&s.settings.tile_color, t.code())
        .key("tile-color-hex")
        .label("Custom tile colour")
        .w(86.0)
        .single_line()
        .px(8.0)
        .py(4.0)
        .radius(6.0)
        .fill(t.bg)
        .border(1.0, t.border)
        .color(t.text)
        .caret(t.accent, t.selected)
        .placeholder("#rrggbb", t.faint)
        .on_edit(|s: &mut App| &mut s.settings.tile_color)
        .on_input_change(move |s: &mut App, _| {
            let v = s.settings.tile_color.text.trim().to_owned();
            let v = if v.starts_with('#') { v } else { format!("#{v}") };
            if crate::config::parse_hex(&v).is_some() {
                s.update_space_settings(&r, |w| w.color = Some(v.to_ascii_lowercase()));
            }
        });
    row()
        .gap(10.0)
        .items_center()
        .child(text("Tile colour").font(t.small()).color(t.muted))
        .child(swatches)
        .child(custom)
}

/// One workspace's settings on their own, from its context menu.
pub fn space_settings(s: &App, t: &Theme, root: &std::path::Path) -> Option<El> {
    let sp = &s.spaces[s.space_index(root)?];
    let body = col()
        .key("space-settings-body")
        .w_full()
        .px(22.0)
        .pt(18.0)
        .pb(22.0)
        .child(header(t, &format!("{} settings", sp.name())))
        .child(space_where(t, root))
        .children(space_fields(s, t, root));
    Some(card(t, "space-settings", 560.0).child(body))
}

pub fn add_workspace(s: &App, t: &Theme, mode: AddMode) -> El {
    let k = &t.kit;
    const MODES: [AddMode; 3] = [AddMode::Create, AddMode::Clone, AddMode::Open];
    let tabs = SegmentedControl::new(
        &["Create new", "Clone remote", "Open folder"],
        MODES.iter().position(|m| *m == mode),
    )
    .key("add-mode")
    .segment_key(0, "add-mode-create")
    .segment_key(1, "add-mode-clone")
    .segment_key(2, "add-mode-open")
    .label("How to add")
    .on_pick(|s: &mut App, i: usize, tx: &mut Tx| s.open_add(MODES[i], tx))
    .width(None)
    .build(k);
    let parent = s.cfg.workspace_parent();
    let mut body = col()
        .key("add-body")
        .w_full()
        .padding(22.0)
        .gap(12.0)
        .child(header(t, "Add a workspace"))
        .child(tabs);
    match mode {
        AddMode::Create => {
            let name = s.add.name.text.trim();
            let where_ = if name.is_empty() {
                path_label(&parent)
            } else {
                path_label(&parent.join(name))
            };
            body = body
                .child(
                    field(
                        t,
                        "add-name",
                        "Workspace name",
                        &s.add.name,
                        "Name, like Personal or Work",
                        |s| &mut s.add.name,
                    )
                    .on_submit(|s: &mut App, tx: &mut Tx| s.create_space(tx)),
                )
                .child(
                    text(format!("Created in {where_}"))
                        .font(t.small())
                        .color(t.faint),
                );
        }
        AddMode::Clone => {
            let folder = if s.add.name.text.trim().is_empty() {
                crate::git::repo_name(&s.add.url.text)
            } else {
                s.add.name.text.trim().to_owned()
            };
            body = body
                .child(
                    field(
                        t,
                        "add-url",
                        "Repository URL",
                        &s.add.url,
                        "https://github.com/you/notes.git",
                        |s| &mut s.add.url,
                    )
                    .on_submit(|s: &mut App, _: &mut Tx| s.clone_space()),
                )
                .child(field(
                    t,
                    "add-name",
                    "Folder name (optional)",
                    &s.add.name,
                    "Folder name (optional)",
                    |s| &mut s.add.name,
                ))
                .child(
                    text(format!(
                        "Cloned into {}. Uses your git credentials.",
                        path_label(&parent.join(folder))
                    ))
                    .font(t.small())
                    .color(t.faint)
                    .wrap(),
                );
            if let Some(origin) = &s.login.origin {
                let lead = format!("{} needs a login. ", crate::login::host(origin));
                body = body.children(login_fields(s, t, &lead, |s, _| s.clone_space()));
            }
        }
        AddMode::Open => {
            body = body.child(
                text(
                    "Use a folder of markdown notes you already have. Hako sets up git in it \
                     if it isn't a repository yet.",
                )
                .font(t.small())
                .color(t.muted)
                .wrap(),
            );
        }
    }
    let auto_commit = Switch::new(s.add.auto_commit)
        .key("add-auto-commit")
        .label("Commit automatically")
        .hide_label()
        .on_toggle(|s: &mut App| s.add.auto_commit = !s.add.auto_commit)
        .build(k);
    body = body.child(setting(
        t,
        "Commit automatically",
        "Commit changes to git after you stop editing. You can change this later in the \
         workspace's settings.",
        auto_commit,
    ));
    if let Some(err) = &s.add.error {
        body = body.child(text(err.clone()).font(t.small()).color(t.danger).wrap());
    }
    let action = match (mode, s.add.busy) {
        (_, true) => button(t, "add-go", "Cloning…", true, |_: &mut App, _| {}),
        (AddMode::Create, false) => button(t, "add-go", "Create", true, |s: &mut App, tx| {
            s.create_space(tx)
        }),
        (AddMode::Clone, false) => {
            button(t, "add-go", "Clone", true, |s: &mut App, _| s.clone_space())
        }
        (AddMode::Open, false) => button(
            t,
            "add-open",
            "Choose folder…",
            true,
            |s: &mut App, tx| s.pick_folder(tx),
        ),
    };
    body = body.child(
        row()
            .w_full()
            .mt(6.0)
            .gap(8.0)
            .items_center()
            .child(spacer())
            .child(action),
    );
    card(t, "add", 500.0).child(body)
}

/// How long the active workspace keeps deleted notes, for confirmations.
fn kept_for(s: &App) -> String {
    match s.space().map_or(30, |sp| sp.settings.trash_days) {
        0 => "where it's kept until you delete it".to_owned(),
        1 => "where it's kept for a day".to_owned(),
        d => format!("where it's kept for {d} days"),
    }
}

/// The active workspace's deleted notes, newest first, each with Restore and Delete.
pub fn trash(s: &App, t: &Theme) -> Option<El> {
    let sp = s.space()?;
    let days = sp.settings.trash_days;
    let now = crate::note::now_secs();
    let mut body = col()
        .key("trash-body")
        .w_full()
        .px(22.0)
        .pt(18.0)
        .pb(22.0)
        .gap(4.0)
        .child(header(t, "Recently deleted"))
        .child(
            text(match days {
                0 => "Deleted notes stay here until you delete them. Change this in the \
                      workspace's settings."
                    .to_owned(),
                d => format!(
                    "Deleted notes are removed for good after {}. Change this in the \
                     workspace's settings.",
                    super::plural(d as usize, "day")
                ),
            })
            .font(t.small())
            .color(t.faint)
            .wrap()
            .mb(10.0),
        );
    if s.trash.is_empty() {
        body = body.child(
            text("The trash is empty.")
                .font(t.ui())
                .color(t.muted)
                .py(18.0),
        );
        return Some(card(t, "trash-dialog", 520.0).child(body));
    }
    let mut list = col().key("trash-list").w_full().gap(2.0);
    for item in &s.trash {
        let folder = crate::workspace::parent_of(&item.rel);
        let mut detail = format!("Deleted {}", crate::history::ago(item.deleted, now));
        if !folder.is_empty() {
            detail = format!("{folder} · {detail}");
        }
        if days > 0 {
            let left = (item.deleted + days as u64 * 86_400)
                .saturating_sub(now)
                .div_ceil(86_400);
            detail.push_str(&match left {
                0 | 1 => " · removed within a day".to_owned(),
                n => format!(" · removed in {n} days"),
            });
        }
        let (restore, delete) = (item.id.clone(), item.id.clone());
        list = list.child(
            row()
                .key(format!("trash-{}", item.id))
                .w_full()
                .px(10.0)
                .py(8.0)
                .gap(8.0)
                .items_center()
                .radius(8.0)
                .hover_fill(t.hover)
                .child(icon(&crate::ui::icons::NOTE, 16.0).color(t.faint))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(item.title.clone())
                                .font(t.ui_medium())
                                .color(t.text)
                                .truncate(),
                        )
                        .child(text(detail).font(t.small()).color(t.faint).truncate()),
                )
                .child(button(
                    t,
                    &format!("trash-restore-{}", item.id),
                    "Restore",
                    false,
                    move |s: &mut App, tx| s.restore_trashed(&restore, tx),
                ))
                .child(crate::ui::icon_btn(
                    t,
                    &format!("trash-delete-{}", item.id),
                    &crate::ui::icons::TRASH,
                    "Delete for good",
                    false,
                    move |s: &mut App, _| s.delete_trashed(&delete),
                )),
        );
    }
    body = body
        .child(
            col()
                .w_full()
                .max_h(420.0)
                .child(list)
                .scroll(rune::ScrollSpec::default()),
        )
        .child(row().w_full().mt(12.0).child(spacer()).child(button(
            t,
            "trash-empty",
            "Empty trash…",
            false,
            |s: &mut App, _| s.overlay = Overlay::Confirm(Confirm::EmptyTrash),
        )));
    Some(card(t, "trash-dialog", 520.0).child(body))
}

pub fn confirm(s: &App, t: &Theme, c: &Confirm) -> El {
    let (title, detail, action) = match c {
        Confirm::DeleteNote(rel) => {
            let name = s
                .space()
                .and_then(|sp| sp.ws.index_of(rel).map(|i| sp.ws.notes[i].title.clone()))
                .unwrap_or_else(|| rel.clone());
            (
                format!("Delete “{name}”?"),
                format!("It moves to the trash, {}.", kept_for(s)),
                "Delete",
            )
        }
        Confirm::DeleteFolder(rel) => (
            format!("Delete the folder “{rel}”?"),
            format!(
                "The notes inside move to the trash, {}. Other files in it are removed \
                 (they stay in the git history).",
                kept_for(s)
            ),
            "Delete folder",
        ),
        Confirm::EmptyTrash => (
            "Empty the trash?".to_owned(),
            "Every note in it is deleted for good. They stay in the git history.".to_owned(),
            "Empty trash",
        ),
        Confirm::DeleteModel(id) => (
            "Delete this model?".to_owned(),
            format!(
                "The chat can't use {} then until it's downloaded again.",
                crate::chat::models::Model::find(id).map_or("it", |m| m.name)
            ),
            "Delete",
        ),
        Confirm::ForgetProvider(p) => (
            format!("Stop using {}?", p.product()),
            format!(
                "Nothing more is sent to {}, and your API key is removed from this computer. The \
                 key still works until you delete it at {0}, which may also still have what \
                 it was sent.",
                p.company()
            ),
            "Remove key",
        ),
        Confirm::CloseWorkspace(p) => (
            "Close this workspace?".to_owned(),
            format!(
                "Its files stay in {}. Pending changes are committed first.",
                path_label(p)
            ),
            "Close",
        ),
    };
    card(t, "confirm", 420.0).child(
        col()
            .padding(22.0)
            .gap(10.0)
            .child(
                text(title)
                    .font(rune::TextStyle::new(16.0, 650.0))
                    .color(t.text)
                    .wrap(),
            )
            .child(text(detail).font(t.ui()).color(t.muted).wrap())
            .child(
                row()
                    .mt(10.0)
                    .gap(8.0)
                    .child(spacer())
                    .child(button(
                        t,
                        "confirm-cancel",
                        "Cancel",
                        false,
                        |s: &mut App, _| s.cancel_overlay(),
                    ))
                    .child(
                        button(t, "confirm-ok", action, true, |s: &mut App, tx| {
                            s.confirm(tx)
                        })
                        .autofocus(),
                    ),
            ),
    )
}

pub fn prompt(t: &Theme, kind: &PromptKind, edit: &TextEdit) -> El {
    let (title, placeholder, action) = match kind {
        PromptKind::NewFolder { parent } => (
            if parent.is_empty() {
                "New folder".to_owned()
            } else {
                format!("New folder in {parent}")
            },
            "Folder name",
            "Create",
        ),
        PromptKind::RenameFolder { from } => (format!("Rename “{from}”"), "Folder name", "Rename"),
        PromptKind::Commit => (
            "Commit changes".to_owned(),
            "Describe the change (optional)",
            "Commit",
        ),
    };
    let input = text_input(edit, t.ui())
        .key("prompt-input")
        .label(placeholder)
        .w_full()
        .single_line()
        .px(10.0)
        .py(7.0)
        .radius(8.0)
        .fill(t.code_bg)
        .border(1.0, t.border)
        .color(t.text)
        .caret(t.accent, t.selected)
        .placeholder(placeholder, t.faint)
        .on_edit_opt(|s: &mut App| match &mut s.overlay {
            Overlay::Prompt { edit, .. } => Some(&mut **edit),
            _ => None,
        })
        .on_submit(|s: &mut App, tx: &mut Tx| s.submit_prompt(tx));
    card(t, "prompt", 420.0).child(
        col()
            .padding(22.0)
            .gap(12.0)
            .child(
                text(title)
                    .font(rune::TextStyle::new(16.0, 650.0))
                    .color(t.text),
            )
            .child(input)
            .child(
                row()
                    .gap(8.0)
                    .child(spacer())
                    .child(button(
                        t,
                        "prompt-cancel",
                        "Cancel",
                        false,
                        |s: &mut App, _| s.overlay = Overlay::None,
                    ))
                    .child(button(t, "prompt-ok", action, true, |s: &mut App, tx| {
                        s.submit_prompt(tx)
                    })),
            ),
    )
}

/// The username and password fields for the server in `s.login`, with what they're for.
fn login_fields(s: &App, t: &Theme, lead: &str, submit: fn(&mut App, &mut Tx)) -> [El; 3] {
    [
        field(
            t,
            "login-user",
            "Username",
            &s.login.user,
            "Username",
            |s| &mut s.login.user,
        )
        .on_submit(move |s: &mut App, tx: &mut Tx| submit(s, tx)),
        field(
            t,
            "login-password",
            "Password or access token",
            &s.login.password,
            "Password or access token",
            |s| &mut s.login.password,
        )
        .on_submit(move |s: &mut App, tx: &mut Tx| submit(s, tx)),
        text(format!(
            "{lead}Use an access token where the server has them. Once it works, Hako keeps \
             the login in this computer's keychain."
        ))
        .font(t.small())
        .color(t.faint)
        .wrap(),
    ]
}

/// The login a git server asked for while syncing the workspace at `root`.
pub fn login(s: &App, t: &Theme, root: &std::path::Path) -> El {
    let host = s
        .login
        .origin
        .as_deref()
        .map_or("the server", crate::login::host);
    let name = s
        .space_index(root)
        .map_or_else(|| path_label(root), |i| s.spaces[i].name().to_owned());
    let mut body = col()
        .w_full()
        .padding(22.0)
        .gap(12.0)
        .child(header(t, &format!("Log in to {host}")))
        .child(
            text(format!("Syncing {name} needs a login for {host}."))
                .font(t.ui())
                .color(t.muted)
                .wrap(),
        )
        .children(login_fields(s, t, "", |s, _| log_in(s)));
    if let Some(m) = &s.login.message {
        body = body.child(
            text(m.clone())
                .key("login-error")
                .font(t.small())
                .color(t.danger)
                .wrap(),
        );
    }
    body = body.child(
        row()
            .w_full()
            .mt(6.0)
            .gap(8.0)
            .child(spacer())
            .child(button(
                t,
                "login-cancel",
                "Cancel",
                false,
                |s: &mut App, _| s.overlay = Overlay::None,
            ))
            .child(button(t, "login-go", "Log in", true, |s: &mut App, _| {
                log_in(s)
            })),
    );
    card(t, "login-dialog", 440.0).child(body)
}

fn log_in(s: &mut App) {
    if let Overlay::Login(root) = &s.overlay {
        let root = root.clone();
        s.log_in(&root);
    }
}
