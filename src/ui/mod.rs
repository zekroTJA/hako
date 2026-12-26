//! The window: workspace rail, sidebar (file tree, tags, git status), the main pane (editor or
//! graph), and overlays (search, settings, dialogs).

pub mod dialogs;
pub mod editor;
pub mod find;
pub mod graph;
pub mod history;
pub mod icons;
pub mod search;
pub mod table;

use std::path::Path;

use rune::{Cx, El, Icon, ScrollSpec, Tx, col, el, icon, row, spacer, text};

use crate::actions::TreeDrag;
use crate::app::{AddMode, App, Main, Overlay, PromptKind};
use crate::config::Config;
use crate::hotkeys::Action;
use crate::theme::{Theme, badge_color};

pub const RAIL_W: f32 = 54.0;

pub fn view(s: &App, cx: &mut Cx<App>) -> El {
    let t = Theme::new(&s.cfg, cx.system_dark());
    cx.foreground(t.text);
    let mut root = row()
        .key("root")
        .w_full()
        .h_full()
        .fill(t.bg)
        // The mouse's back/forward buttons step through the notes visited, as in a browser.
        .on_button(|s: &mut App, b, tx| {
            if !matches!(s.overlay, Overlay::None) {
                return false;
            }
            match b {
                rune::PointerButton::Back => s.nav_back(tx),
                rune::PointerButton::Forward => s.nav_forward(tx),
                _ => return false,
            }
            true
        });
    // Zen mode shows only the note; the sidebar floats in from the left edge instead.
    let zen = s.zen && !s.spaces.is_empty();
    let window = cx.window_size().0;
    let side_w = s.cfg.sidebar_width_in(window);
    if !zen {
        root = root.child(rail(s, &t));
    }
    if s.spaces.is_empty() {
        root = root.child(welcome(s, &t));
    } else {
        if s.cfg.sidebar_open && !zen {
            root = root.child(sidebar(s, &t, side_w));
        }
        let main = match s.main {
            Main::Editor => editor::pane(s, &t, cx),
            Main::Graph => graph::pane(s, &t, cx),
        };
        root = root.child(main);
        if s.cfg.history_open && s.main == Main::Editor && s.editor.is_some() && !zen {
            root = root.child(history::panel(s, &t));
        }
        if zen {
            root = root.child(zen_sidebar(s, &t, side_w, window));
        } else if s.cfg.sidebar_open {
            // After the note, so the half of it over the note can be grabbed too.
            root = root
                .child(sidebar_edge(s, &t, side_w, window).absolute(RAIL_W + side_w - 4.0, 0.0));
        }
    }
    if let Some(o) = overlay(s, &t, cx) {
        root = root.child(o);
    }
    if let Some(l) = lightbox(s, cx) {
        root = root.child(l);
    }
    if let Some(toast) = &s.toast {
        root = root.child(
            row()
                .key("toast")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .justify_center()
                .items_end()
                .pb(22.0)
                .inert()
                .child(
                    row()
                        .px(14.0)
                        .py(9.0)
                        .gap(8.0)
                        .radius(10.0)
                        .max_w(560.0)
                        .fill(if t.dark {
                            t.panel.mix(t.text, 0.08)
                        } else {
                            t.text.mix(t.bg, 0.04)
                        })
                        .border(
                            1.0,
                            if toast.error { t.danger.alpha(0.6) } else { t.border },
                        )
                        .shadow(8.0, 24.0, rune::Color::BLACK.alpha(0.18))
                        .child(
                            text(toast.text.clone())
                                .font(t.ui())
                                .color(if t.dark || toast.error {
                                    if toast.error { t.danger.mix(t.text, 0.35) } else { t.text }
                                } else {
                                    t.bg
                                })
                                .wrap(),
                        ),
                ),
        );
    }
    root
}

/// An icon-only button in the app's quiet style.
pub fn icon_btn(
    t: &Theme,
    key: &str,
    glyph: &'static Icon,
    label: &str,
    active: bool,
    on: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .size(28.0, 28.0)
        .center()
        .radius(7.0)
        .fill(if active { t.selected } else { t.bg.alpha(0.0) })
        .hover_fill(if active { t.selected } else { t.hover })
        .focusable(true)
        .child(icon(glyph, 16.0).color(if active { t.accent } else { t.muted }))
        .on_press(on)
}

pub fn button(
    t: &Theme,
    key: &str,
    label: &str,
    primary: bool,
    on: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let fill = if primary { t.accent } else { t.hover };
    row()
        .key(key)
        .role("button")
        .label(label)
        .px(14.0)
        .h(32.0)
        .center()
        .radius(8.0)
        .fill(fill)
        .hover_fill(if primary {
            t.accent.mix(rune::Color::WHITE, 0.1)
        } else {
            t.hover.alpha(0.12)
        })
        .border(1.0, if primary { t.accent } else { t.border })
        .focusable(true)
        .child(
            text(label.to_owned())
                .font(t.ui_medium())
                .color(if primary { rune::Color::WHITE } else { t.text }),
        )
        .on_press(on)
}

fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let s: String = match words.as_slice() {
        [] => "?".into(),
        [one] => one.chars().take(2).collect(),
        [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
    };
    let mut c = s.chars();
    match c.next() {
        Some(f) => f
            .to_uppercase()
            .chain(c.flat_map(char::to_lowercase))
            .collect(),
        None => s,
    }
}

/// What a workspace's badge shows: its image, its emoji, or its initials on a coloured tile.
/// `size` is the tile's side and `radius` its corner rounding (images are clipped to it).
pub fn space_badge(sp: &crate::app::Space, t: &Theme, size: f32, radius: f32, active: bool) -> El {
    use crate::config::SpaceIcon;
    let custom = sp.settings.color();
    let dim = |c: rune::Color| if active { c } else { c.alpha(0.82) };
    let tile = row()
        .size(size, size)
        .center()
        .radius(radius)
        .clip_rounded(radius);
    let tile = match custom {
        Some([r, g, b]) => tile.fill(dim(rune::Color::srgb_u8(r, g, b))),
        None => tile,
    };
    match (&sp.settings.icon, &sp.icon) {
        (Some(SpaceIcon::Image(_)), Some(img)) => {
            tile.child(el().size(size, size).pixels(img.pixels()).role("img"))
        }
        (Some(SpaceIcon::Emoji(e)), _) if !e.trim().is_empty() => {
            let tile = if custom.is_some() {
                tile
            } else {
                tile.fill(if active { t.selected } else { t.hover })
            };
            tile.child(
                text(e.trim().to_owned())
                    .font(rune::TextStyle::new(size * 0.55, 400.0))
                    .color(t.text),
            )
        }
        _ => {
            let tile = if custom.is_some() {
                tile
            } else {
                tile.fill(dim(badge_color(&sp.ws.root.to_string_lossy(), t.dark)))
            };
            // White letters, unless a light custom colour needs dark ones.
            let light = custom.is_some_and(|[r, g, b]| {
                0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32 > 170.0
            });
            tile.child(
                text(initials(sp.name()))
                    .font(rune::TextStyle::new(size * 0.36, 650.0))
                    .color(if light {
                        rune::Color::srgb_u8(0x2b, 0x2a, 0x28)
                    } else {
                        rune::Color::WHITE
                    }),
            )
        }
    }
}

/// A workspace badge's drag: past a small slop it lifts and follows the pointer, and letting go
/// moves the workspace to where it was dropped. A press that doesn't move stays a click.
fn rail_drag(s: &mut App, i: usize, count: usize, d: &rune::Drag, tx: &mut Tx) {
    match d.phase {
        rune::Phase::Down => {
            s.rail_drag = Some(crate::app::RailDrag {
                from: i,
                dy: 0.0,
                lifted: false,
            });
            tx.live_only();
        }
        rune::Phase::Move => {
            let Some(r) = s.rail_drag.as_mut().filter(|r| r.from == i) else {
                return;
            };
            r.dy = d.dy;
            r.lifted |= d.dy.abs() > 4.0;
            if r.lifted {
                tx.animated();
            } else {
                tx.live_only();
            }
        }
        rune::Phase::Up => {
            let Some(r) = s.rail_drag.take().filter(|r| r.from == i) else {
                return;
            };
            let to = r.target(count.min(s.spaces.len()));
            if r.lifted && !d.cancelled() && to != r.from {
                // The rows already sit where they land; don't spring them back from their shifts.
                tx.instant();
                s.move_space(r.from, to);
            } else {
                tx.animated();
            }
        }
    }
}

/// Makes a sidebar row draggable as `drag`, with a small pill beside the pointer that keeps the
/// target row readable.
fn tree_draggable(e: El, drag: TreeDrag, label: String) -> El {
    e.draggable(move |_: &App| Some(rune::DragPayload::new(drag.clone())))
        .drag_preview_label(label)
        .drag_ghost_offset(16.0, 12.0)
        .on_payload_drag_end(|s: &mut App, _, _: &mut Tx| {
            s.tree_drop = None;
            s.rail_drop = None;
        })
}

fn rail(s: &App, t: &Theme) -> El {
    let mut badges = col().key("workspaces").gap(8.0).items_center().w_full();
    let count = s.spaces.len();
    for (i, sp) in s.spaces.iter().enumerate() {
        let active = s.active == Some(i);
        let held = s.rail_drag.filter(|d| d.lifted);
        let lifted = held.is_some_and(|d| d.from == i);
        // A note or folder dragged here: switches to this workspace after a moment, or lands at its top level.
        let drop_here = s.rail_drop.is_some_and(|(j, _)| j == i);
        let radius = if active { 11.0 } else { 18.0 };
        let badge = space_badge(sp, t, 36.0, radius, active)
            .accepts_payload(|s: &App, p: &rune::DragPayload| {
                p.downcast_ref::<TreeDrag>()
                    .is_some_and(|d| s.drag_valid(d))
            })
            .on_payload_hover(move |s: &mut App, h: &rune::PayloadHover, tx: &mut Tx| {
                s.hover_space_drop(i, h.over(), tx.clock())
            })
            .on_payload_drop_as(move |s: &mut App, d: &TreeDrag, _, tx: &mut Tx| {
                s.drop_on_space(d, i, tx)
            })
            .key(format!("ws-{i}"))
            .role("tab")
            .label(sp.name().to_owned())
            .help(if i < 9 {
                let mod_key = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
                format!("{} ({mod_key}{})", sp.name(), i + 1)
            } else {
                sp.name().to_owned()
            })
            .a11y_selected(active)
            .motion(rune::tok::motion::SNAPPY)
            .focusable(true)
            .on_press(move |s: &mut App, tx: &mut Tx| s.switch_space(i, tx))
            .on_secondary_press(move |s: &mut App, p, tx: &mut Tx| s.space_menu(i, p, tx))
            // Drag a badge up or down to reorder the rail.
            .on_drag(move |s: &mut App, d: &mut rune::Drag, tx: &mut Tx| {
                rail_drag(s, i, count, d, tx)
            });
        let marker = el()
            .w(3.0)
            .h(if active { 20.0 } else { 0.0 })
            .radius(2.0)
            .fill(t.text.alpha(0.75))
            .motion(rune::tok::motion::SNAPPY);
        let mut slot = row()
            .w_full()
            .items_center()
            .motion(rune::tok::motion::SNAPPY)
            .offset(0.0, held.map_or(0.0, |d| d.shift(i, count)))
            .child(marker)
            .child(spacer())
            // The ring sits on a wrapper: the badge clips to its rounded shape, outline included.
            .child(
                el().size(36.0, 36.0)
                    .radius(radius)
                    .motion(rune::tok::motion::SNAPPY)
                    .outline(
                        2.0,
                        2.0,
                        if drop_here { t.accent.alpha(0.8) } else { t.accent.alpha(0.0) },
                    )
                    .child(badge),
            )
            .child(spacer())
            .child(el().w(3.0));
        if lifted {
            // Follows the pointer exactly, above the badges it passes.
            slot = slot.raise().offset_motion(rune::Anim::INSTANT);
        }
        badges = badges.child(slot);
    }
    let add = row()
        .key("ws-add")
        .role("button")
        .label("Add workspace")
        .help("Add workspace")
        .size(36.0, 36.0)
        .center()
        .radius(18.0)
        .border(1.0, t.border)
        .hover_fill(t.hover)
        .focusable(true)
        .child(icon(&icons::PLUS, 16.0).color(t.muted))
        // The dialog's tabs pick between creating, cloning and opening; creating comes first.
        .on_press(|s: &mut App, tx: &mut Tx| s.open_add(AddMode::Create, tx));
    col()
        .key("rail")
        .w(RAIL_W)
        .h_full()
        .fill(t.rail)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.border)
        .pt(14.0)
        .pb(12.0)
        .gap(8.0)
        .items_center()
        .child(badges.child(add))
        .child(spacer())
        .child(if s.space().is_some() {
            icon_btn(
                t,
                "trash",
                &icons::TRASH,
                "Recently deleted",
                matches!(s.overlay, Overlay::Trash),
                |s: &mut App, _| s.open_trash(),
            )
        } else {
            el()
        })
        .child(icon_btn(
            t,
            "settings",
            &icons::SETTINGS,
            &s.cfg.hotkeys.hint("Settings", Action::Settings),
            matches!(s.overlay, Overlay::Settings),
            |s: &mut App, _| {
                s.open_settings();
            },
        ))
}

fn sidebar(s: &App, t: &Theme, w: f32) -> El {
    let Some(sp) = s.space() else { return el() };
    let header = row()
        .key("sb-header")
        .h(44.0)
        .px(12.0)
        .gap(2.0)
        .items_center()
        .child(
            text(sp.name().to_owned())
                .font(t.ui_medium())
                .color(t.text)
                .truncate(),
        )
        .child(spacer())
        .child(icon_btn(
            t,
            "sb-search",
            &icons::SEARCH,
            &s.cfg.hotkeys.hint("Search", Action::Search),
            false,
            |s: &mut App, tx| s.open_search("", tx),
        ))
        .child(icon_btn(
            t,
            "sb-new",
            &icons::PLUS,
            &s.cfg.hotkeys.hint("New note", Action::NewNote),
            false,
            |s: &mut App, tx| s.new_note(None, tx),
        ))
        .child(icon_btn(
            t,
            "sb-folder",
            &icons::FOLDER_PLUS,
            "New folder",
            false,
            |s: &mut App, tx| {
                let parent = s.current_folder();
                s.prompt(PromptKind::NewFolder { parent }, "", tx);
            },
        ));
    let mut tree = col().key("tree").w_full().px(6.0).pb(16.0).gap(1.0);
    tree = tree_rows(s, t, tree, "", 0);
    let tags = sp.ws.all_tags();
    if !tags.is_empty() {
        tree = tree.child(
            text("TAGS")
                .font(t.caps())
                .color(t.faint)
                .mt(18.0)
                .mb(6.0)
                .px(10.0),
        );
        let mut wrap = row().flex_wrap().gap(4.0).px(8.0);
        for (tag, n) in tags.into_iter().take(40) {
            let q = format!("#{tag} ");
            wrap = wrap.child(
                row()
                    .key(format!("tag-{tag}"))
                    .role("button")
                    .label(format!("Tag {tag}"))
                    .px(7.0)
                    .h(22.0)
                    .gap(4.0)
                    .items_center()
                    .radius(6.0)
                    .fill(t.hover)
                    .hover_fill(t.selected)
                    .child(text(format!("#{tag}")).font(t.small()).color(t.muted))
                    .child(text(n.to_string()).font(t.small()).color(t.faint))
                    .on_press(move |s: &mut App, tx: &mut Tx| s.open_search(&q, tx)),
            );
        }
        tree = tree.child(wrap);
    }
    // The empty area below the tree: double-click for a new top-level note, right-click for
    // a menu of new things, drop a note or folder here to take it out of its folder.
    let root_target = s.tree_drop.as_ref().is_some_and(|(d, _)| d.is_empty());
    let body = col()
        .key("sb-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(if root_target { t.accent.alpha(0.06) } else { t.panel.alpha(0.0) })
        .child(tree)
        .scroll(ScrollSpec::default())
        .on_double_press(|s: &mut App, tx: &mut Tx| s.new_note(Some(String::new()), tx))
        .on_secondary_press(|s: &mut App, p, tx: &mut Tx| s.tree_menu(p, tx));
    let body = tree_drop_target(body, String::new());
    col()
        .key("sidebar")
        .w(w)
        .h_full()
        .fill(t.panel)
        .border_sides([0.0, 1.0, 0.0, 0.0], t.border)
        .child(header)
        .child(body)
        .child(git_footer(s, t))
}

/// How wide the strip along the window's left edge is that brings the sidebar in, in zen mode.
const ZEN_EDGE: f32 = 40.0;

/// Zen mode's sidebar: hidden off the left edge until the pointer reaches the edge strip, then
/// floating over the note with a shadow until the pointer leaves it.
///
/// One hover area holds both: the edge strip while hidden, widening to the sidebar while shown,
/// so moving from the edge onto the sidebar never counts as leaving. While hidden (and sliding
/// out) the panel is inert, so it can't catch the pointer and bring itself back.
fn zen_sidebar(s: &App, t: &Theme, w: f32, window: f32) -> El {
    let peek = s.zen_peek;
    let panel = sidebar(s, t, w)
        .shadow(
            18.0,
            48.0,
            rune::Color::BLACK.alpha(if t.dark { 0.5 } else { 0.2 }),
        )
        .motion(rune::tok::motion::SNAPPY)
        // Far enough past the edge that the shadow is out of sight too.
        .offset(if peek { 0.0 } else { -(w + 64.0) }, 0.0);
    let panel = if peek { panel } else { panel.inert() };
    let zone = col()
        .key("zen-edge")
        .absolute(0.0, 0.0)
        .w(if peek { w } else { ZEN_EDGE })
        .h_full()
        .fill(t.bg.alpha(0.0))
        .on_hover_change(|s: &mut App, over: bool, tx: &mut Tx| {
            // Past the narrowest or widest the pointer leaves the edge it is dragging.
            if s.zen_peek != over && s.sidebar_resize.is_none() {
                s.zen_peek = over;
                tx.animated();
            }
        })
        .child(panel);
    if peek {
        zone.child(sidebar_edge(s, t, w, window).absolute(w - 7.0, 0.0))
    } else {
        zone
    }
}

/// The strip over the sidebar's right edge that changes its width (`w` now) when dragged.
fn sidebar_edge(s: &App, t: &Theme, w: f32, window: f32) -> El {
    let dragging = s.sidebar_resize.is_some();
    row()
        .key("sidebar-edge")
        .role("separator")
        .label("Resize sidebar")
        .w(7.0)
        .h_full()
        .justify_center()
        .cursor(rune::Cursor::ResizeColumn)
        .child(
            el().w(2.0)
                .h_full()
                .fill(t.accent.alpha(if dragging { 0.7 } else { 0.0 })),
        )
        .on_drag(
            move |s: &mut App, d: &mut rune::Drag, tx: &mut Tx| match d.phase {
                rune::Phase::Down => {
                    d.data = w;
                    s.sidebar_resize = Some(s.cfg.sidebar_width);
                }
                // A press that doesn't move keeps the configured width, which may not fit just now.
                rune::Phase::Move if d.dx != 0.0 => {
                    s.cfg.sidebar_width =
                        (d.data + d.dx).clamp(Config::MIN_SIDEBAR, Config::max_sidebar(window));
                }
                rune::Phase::Move => {}
                rune::Phase::Up => {
                    let Some(before) = s.sidebar_resize.take() else {
                        return;
                    };
                    if d.cancelled() {
                        s.cfg.sidebar_width = before;
                    } else if s.cfg.sidebar_width != before {
                        s.save_config();
                    }
                    // Zen mode's sidebar stayed for the drag; the pointer may have left it.
                    if s.zen_peek && d.data + d.dx > s.cfg.sidebar_width_in(window) {
                        s.zen_peek = false;
                        tx.animated();
                    }
                }
            },
        )
}

/// Makes `e` accept notes and folders dragged in the sidebar, moving them into `folder`.
/// Ones that can't go there are taken too, and stay where they are: refused, they would fall
/// through to the sidebar behind the row and land at the top level.
fn tree_drop_target(e: El, folder: String) -> El {
    let (f1, f2) = (folder.clone(), folder);
    e.accepts_payload(|s: &App, p: &rune::DragPayload| {
        p.downcast_ref::<TreeDrag>()
            .is_some_and(|d| s.drag_valid(d))
    })
    .on_payload_hover(move |s: &mut App, h: &rune::PayloadHover, tx: &mut Tx| {
        let fits = h
            .payload()
            .downcast_ref::<TreeDrag>()
            .is_some_and(|d| s.can_drop(d, &f1));
        s.hover_drop(&f1, h.over() && fits, tx.clock())
    })
    .on_payload_drop_as(move |s: &mut App, d: &TreeDrag, _, tx: &mut Tx| s.drop_in_tree(d, &f2, tx))
}

fn tree_rows(s: &App, t: &Theme, mut list: El, folder: &str, depth: usize) -> El {
    let Some(sp) = s.space() else { return list };
    let indent = 8.0 + depth as f32 * 14.0;
    let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
    let subfolders: Vec<&String> = sp
        .ws
        .folders
        .iter()
        .filter(|f| {
            f.starts_with(&prefix) && !f[prefix.len()..].contains('/') && f.len() > prefix.len()
        })
        .collect();
    for f in subfolders {
        let open = sp.expanded.contains(f);
        let name = f.rsplit('/').next().unwrap_or(f).to_owned();
        let (f1, f2, f3) = (f.clone(), f.clone(), f.clone());
        let drag = TreeDrag {
            space: sp.ws.root.clone(),
            rel: f.clone(),
            folder: true,
        };
        // A drop target, or a folder just revealed from the breadcrumb.
        let target = s.tree_drop.as_ref().is_some_and(|(d, _)| d == f)
            || s.folder_flash.as_ref().is_some_and(|(d, _)| d == f);
        let folder_row = row()
            .key(format!("folder:{f}"))
            .role("treeitem")
            .label(name.clone())
            .expanded(open)
            .h(28.0)
            .pl(indent)
            .pr(8.0)
            .gap(5.0)
            .items_center()
            .radius(6.0)
            .fill(if target { t.selected } else { t.panel.alpha(0.0) })
            .outline(
                1.5,
                0.0,
                if target { t.accent.alpha(0.7) } else { t.accent.alpha(0.0) },
            )
            .hover_fill(if target { t.selected } else { t.hover });
        list = list.child(
            tree_drop_target(tree_draggable(folder_row, drag, name.clone()), f.clone())
                .focusable(true)
                .child(
                    icon(
                        if open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT },
                        12.0,
                    )
                    .color(t.faint),
                )
                .child(icon(&icons::FOLDER, 15.0).color(t.muted))
                .child(text(name).font(t.ui()).color(t.text.alpha(0.85)).truncate())
                .on_press(move |s: &mut App| {
                    if let Some(sp) = s.space_mut()
                        && !sp.expanded.remove(&f1)
                    {
                        sp.expanded.insert(f1.clone());
                    }
                    s.save_config();
                })
                .on_secondary_press(move |s: &mut App, p, tx: &mut Tx| s.folder_menu(&f2, p, tx))
                .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
                    clipboard_key(s, ev, &f3, true, tx)
                        || delete_key(s, ev, crate::app::Confirm::DeleteFolder(f3.clone()))
                }),
        );
        if open {
            list = tree_rows(s, t, list, f, depth + 1);
        }
    }
    let current = s.editor.as_ref().map(|e| e.rel.as_str());
    let mut notes: Vec<&crate::workspace::NoteEntry> = sp
        .ws
        .notes
        .iter()
        .filter(|n| n.folder() == folder)
        .collect();
    notes.sort_by_key(|n| n.title.to_lowercase());
    for n in notes {
        let selected = current == Some(n.rel.as_str());
        let (r1, r2, r4) = (n.rel.clone(), n.rel.clone(), n.rel.clone());
        // While typing a new title, show it live in the tree.
        let title = match (&s.editor, selected) {
            (Some(e), true) if !e.title.text.trim().is_empty() => e.title.text.trim().to_owned(),
            _ => n.title.clone(),
        };
        let drag = TreeDrag {
            space: sp.ws.root.clone(),
            rel: n.rel.clone(),
            folder: false,
        };
        let note_row = tree_draggable(row().key(format!("note:{}", n.rel)), drag, title.clone());
        // Dropping onto a note lands in that note's folder.
        list = list.child(
            tree_drop_target(note_row, folder.to_owned())
                .role("treeitem")
                .label(title.clone())
                .a11y_selected(selected)
                .h(28.0)
                .pl(indent + 17.0)
                .pr(8.0)
                .items_center()
                .radius(6.0)
                .fill(if selected { t.selected } else { t.panel.alpha(0.0) })
                .hover_fill(if selected { t.selected } else { t.hover })
                .focusable(true)
                .child(
                    text(title)
                        .font(t.ui())
                        .color(if selected { t.text } else { t.text.alpha(0.78) })
                        .truncate(),
                )
                .on_press(move |s: &mut App, tx: &mut Tx| s.open_note(&r1, tx))
                .on_secondary_press(move |s: &mut App, p, tx: &mut Tx| s.note_menu(&r2, p, tx))
                .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
                    clipboard_key(s, ev, &r4, false, tx)
                        || delete_key(s, ev, crate::app::Confirm::DeleteNote(r4.clone()))
                }),
        );
    }
    if depth == 0 && sp.ws.notes.is_empty() && sp.ws.folders.is_empty() {
        list = list.child(
            text("No notes yet")
                .font(t.ui())
                .color(t.faint)
                .px(10.0)
                .py(8.0),
        );
    }
    list
}

fn git_footer(s: &App, t: &Theme) -> El {
    let Some(sp) = s.space() else { return el() };
    let g = &sp.git;
    let editing = s
        .editor
        .as_ref()
        .is_some_and(|e| e.body_dirty || e.title_dirty);
    let (status, color) = if let Some(err) = &g.error {
        (
            err.lines().next().unwrap_or("Git error").to_owned(),
            t.danger,
        )
    } else if g.busy > 0 {
        ("Saving history…".to_owned(), t.muted)
    } else if editing {
        ("Editing…".to_owned(), t.muted)
    } else if g.dirty || sp.commit_due.is_some() {
        (
            if sp.settings.auto_commit {
                "Changes will be committed".to_owned()
            } else {
                "Uncommitted changes".to_owned()
            },
            t.muted,
        )
    } else {
        ("All changes committed".to_owned(), t.faint)
    };
    let sub = match (&g.remote, &g.synced) {
        (Some(_), Some(synced)) => synced.clone(),
        (Some(_), None) => "Remote linked".to_owned(),
        (None, _) => g.last.clone().unwrap_or_else(|| "Local only".to_owned()),
    };
    let mut r = row()
        .key("git-footer")
        .h(52.0)
        .px(12.0)
        .gap(4.0)
        .items_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text(status).font(t.small()).color(color).truncate())
                .child(text(sub).font(t.small()).color(t.faint).truncate()),
        )
        .child(icon_btn(
            t,
            "git-commit",
            &icons::COMMIT,
            &s.cfg.hotkeys.hint("Commit now", Action::Commit),
            false,
            |s: &mut App, tx| {
                if tx.mods().shift {
                    s.prompt(PromptKind::Commit, "", tx);
                } else if let Some(i) = s.active {
                    s.commit_now(i, String::new());
                }
            },
        ));
    if g.remote.is_some() {
        r = r.child(icon_btn(
            t,
            "git-sync",
            &icons::SYNC,
            &s.cfg.hotkeys.hint("Sync now", Action::Sync),
            false,
            |s: &mut App, _| {
                if let Some(i) = s.active {
                    s.flush();
                    s.commit_now(i, String::new());
                    s.sync_now(i);
                }
            },
        ));
    }
    r
}

fn welcome(s: &App, t: &Theme) -> El {
    let _ = s;
    col()
        .key("welcome")
        .grow(1.0)
        .h_full()
        .center()
        .gap(10.0)
        .child(
            text("Hako")
                .font(rune::TextStyle::new(40.0, 720.0).tracking(-0.8))
                .color(t.text),
        )
        .child(
            text("A quiet place for your notes. Plain markdown, versioned with git.")
                .font(t.body)
                .color(t.muted),
        )
        .child(
            row()
                .mt(22.0)
                .gap(10.0)
                .child(button(
                    t,
                    "welcome-create",
                    "Create workspace",
                    true,
                    |s: &mut App, tx| s.open_add(AddMode::Create, tx),
                ))
                .child(button(
                    t,
                    "welcome-open",
                    "Open folder…",
                    false,
                    |s: &mut App, tx| s.open_add(AddMode::Open, tx),
                ))
                .child(button(
                    t,
                    "welcome-clone",
                    "Clone from remote…",
                    false,
                    |s: &mut App, tx| s.open_add(AddMode::Clone, tx),
                )),
        )
}

fn overlay(s: &App, t: &Theme, cx: &mut Cx<App>) -> Option<El> {
    let card = match &s.overlay {
        Overlay::None => return None,
        Overlay::Search => return Some(search::palette(s, t)),
        Overlay::Settings => dialogs::settings(s, t),
        Overlay::SpaceSettings(root) => dialogs::space_settings(s, t, root)?,
        Overlay::Trash => dialogs::trash(s, t)?,
        Overlay::Add { mode } => dialogs::add_workspace(s, t, *mode),
        Overlay::Confirm(c) => dialogs::confirm(s, t, c),
        Overlay::Prompt { kind, edit } => dialogs::prompt(t, kind, edit),
    };
    let _ = cx;
    Some(scrim(t, card, true))
}

/// A maximized image over the darkened window, fitted to it. A click or Escape closes it.
fn lightbox(s: &App, cx: &mut Cx<App>) -> Option<El> {
    let l = s.lightbox.as_ref()?;
    let Some(crate::app::Media::Image(img)) = s.media.get(&l.path) else {
        return None;
    };
    let shown = l.full.as_ref().filter(|_| l.sharp).unwrap_or(img);
    let [vw, vh] = cx
        .layout_with("root", |r| [r[2], r[3]])
        .unwrap_or([1180.0, 760.0]);
    let [iw, ih] = img
        .intrinsic_size()
        .map_or([vw, vh], |[w, h]| [w.max(1.0), h.max(1.0)]);
    let scale = ((vw - 96.0) / iw).min((vh - 96.0) / ih).max(0.01);
    let close = |s: &mut App| s.lightbox = None;
    Some(
        col()
            .key("lightbox")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(rune::Color::BLACK.alpha(0.88))
            .modal(true, close)
            .on_escape(move |s: &mut App, _| close(s))
            .on_press(close)
            .cursor(rune::Cursor::ZoomOut)
            .child(
                el().key("lightbox-img")
                    .size(iw * scale, ih * scale)
                    .radius(6.0)
                    .pixels(shown.pixels())
                    .role("img")
                    .inert(),
            ),
    )
}

/// A centred modal card over a dimmed window; Escape or a click outside closes it.
pub fn scrim(t: &Theme, card: El, centered: bool) -> El {
    let mut s = col()
        .key("scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(rune::Color::BLACK.alpha(if t.dark { 0.45 } else { 0.22 }))
        .items_center()
        .modal(true, |s: &mut App| s.overlay = Overlay::None)
        .on_escape(|s: &mut App, _| s.overlay = Overlay::None)
        // The scrim is the modal and fills the window, so a click on the dimmed background lands
        // here; the card swallows its own presses (`card`).
        .on_press(|s: &mut App| s.cancel_overlay());
    s = if centered { s.justify_center() } else { s.pt(90.0) };
    s.child(card)
}

pub fn card(t: &Theme, key: &str, width: f32) -> El {
    col()
        .key(key)
        .w(width)
        .max_w_full()
        .radius(14.0)
        .fill(if t.dark { t.panel.mix(t.text, 0.03) } else { t.bg })
        .border(1.0, t.border)
        .shadow(
            18.0,
            48.0,
            rune::Color::BLACK.alpha(if t.dark { 0.5 } else { 0.18 }),
        )
        .on_press(|_: &mut App| {})
}

pub fn path_label(p: &Path) -> String {
    let s = p.display().to_string();
    if let Some(home) = dirs::home_dir() {
        let h = home.display().to_string();
        if let Some(rest) = s.strip_prefix(&h) {
            return format!("~{rest}");
        }
    }
    s
}

/// Copy and paste on a focused sidebar row, the note or folder `rel`.
fn clipboard_key(s: &mut App, ev: &rune::KeyEvent, rel: &str, folder: bool, tx: &mut Tx) -> bool {
    if !matches!(s.overlay, Overlay::None) {
        return false;
    }
    if rune::Keybind::new("mod+c").matches_tx(ev, tx) {
        s.copy_in_tree(rel, folder);
    } else if rune::Keybind::new("mod+v").matches_tx(ev, tx) {
        s.paste_in_tree(rel, folder, tx);
    } else {
        return false;
    }
    true
}

/// Backspace or Delete on a focused sidebar row (the editor doesn't have focus then) asks to
/// delete that note or folder.
fn delete_key(s: &mut App, ev: &rune::KeyEvent, confirm: crate::app::Confirm) -> bool {
    let m = ev.mods;
    if !matches!(ev.key, rune::Key::Backspace | rune::Key::Delete)
        || m.shift
        || m.alt
        || !matches!(s.overlay, Overlay::None)
    {
        return false;
    }
    s.overlay = Overlay::Confirm(confirm);
    true
}
