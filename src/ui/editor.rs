//! The editor pane: a quiet top bar, the note's title and tags, the live-preview (or raw)
//! markdown editor with embedded media, and the notes linking here.

use std::hash::{Hash, Hasher};
use std::rc::Rc;

use rune::{Align, Cx, El, Key, KeyEvent, ScrollSpec, Side, Span, SurfaceFit, TextStyle, Tx, col, el, icon, row, spacer, text, text_input};
use rune_kit::syntax::SyntaxTheme;

use crate::app::{App, Editor, Media};
use crate::live::{self, Decor, Widget};
use crate::theme::Theme;
use crate::ui::{icon_btn, icons};

pub const COLUMN: f32 = 720.0;

pub fn pane(s: &App, t: &Theme, cx: &mut Cx<App>) -> El {
    let top = top_bar(s, t);
    let Some(e) = &s.editor else {
        let empty = col()
            .key("no-note")
            .grow(1.0)
            .center()
            .gap(12.0)
            .child(text("No note open").font(t.ui_medium()).color(t.muted))
            .child(crate::ui::button(t, "empty-new", "New note", true, |s: &mut App, tx| s.new_note(None, tx)));
        return col().key("main").grow(1.0).h_full().min_w(0.0).child(top).child(empty);
    };
    // An old version picked in the history panel shows read-only in place of the note.
    let preview = s.preview();
    let ro = preview.is_some();
    let shown = preview.unwrap_or(e);
    let mut column = col()
        .key("column")
        .w_full()
        .max_w(COLUMN)
        .px(48.0)
        .pt(28.0)
        .pb(160.0)
        .gap(0.0)
        .child(title_field(shown, t, ro))
        .child(tags_row(shown, t, ro))
        .child(body(s, shown, t, cx, ro));
    if !ro {
        column = column.child(backlinks(s, e, t));
    }
    let mut scroller = col().key("note-scroll").w_full().grow(1.0).min_h(0.0).items_center().child(column).scroll(ScrollSpec::default());
    if !ro {
        scroller = scroller
            .on_drop_files(|s: &mut App, paths, tx: &mut Tx| {
                s.drop_hover = false;
                s.drop_files(paths, tx);
            })
            .on_drop_hover(|s: &mut App, over, _| s.drop_hover = over);
    }
    let mut pane = col().key("main").grow(1.0).h_full().min_w(0.0).child(top);
    if let Some(b) = version_banner(s, t) {
        pane = pane.child(b);
    }
    pane = pane.child(scroller);
    if ro {
        return pane;
    }
    if s.drop_hover {
        pane = pane.child(
            col()
                .key("drop-hint")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .center()
                .inert()
                .fill(t.accent.alpha(0.06))
                .border(2.0, t.accent.alpha(0.5))
                .child(text("Drop images or videos to embed them").font(t.ui_medium()).color(t.accent)),
        );
    }
    if let Some(popup) = complete_popup(s, e, t, cx) {
        pane = pane.child(popup);
    }
    pane
}

/// Above an old version picked in the history panel: which one it is, and the way back or to
/// restore it.
fn version_banner(s: &App, t: &Theme) -> Option<El> {
    if !s.cfg.history_open {
        return None;
    }
    let rev = s.selected_rev()?;
    let when = crate::history::ago(rev.time, crate::note::now_secs());
    let status = if s.history.restoring {
        "Restoring…"
    } else if s.preview().is_none() {
        "Loading…"
    } else {
        "Read-only"
    };
    let mut bar = row()
        .key("version-banner")
        .h(48.0)
        .px(16.0)
        .gap(8.0)
        .items_center()
        .fill(t.accent.alpha(0.08))
        .border_sides([0.0, 0.0, 1.0, 0.0], t.accent.alpha(0.18))
        .child(icon(&icons::HISTORY, 15.0).color(t.accent))
        .child(text(format!("Version from {when}")).font(t.ui_medium()).color(t.text).help(crate::history::stamp(rev.time)))
        .child(text(status).font(t.small()).color(t.faint))
        .child(spacer())
        .child(crate::ui::button(t, "history-back", "Back to current", false, |s: &mut App, tx: &mut Tx| {
            // The button goes away with the banner; don't let focus fall to the title.
            tx.blur();
            s.close_preview();
        }));
    if s.preview().is_some() && !s.history.restoring {
        bar = bar.child(crate::ui::button(t, "history-restore", "Restore this version", true, |s: &mut App, tx: &mut Tx| {
            tx.blur();
            s.restore_version();
        }));
    }
    Some(bar)
}

/// The note's folder path; each segment reveals that folder in the sidebar.
fn crumbs(s: &App, t: &Theme) -> El {
    let mut list = row().key("crumbs").ml(6.0).gap(2.0).items_center().min_w(0.0);
    let Some(e) = &s.editor else { return list };
    let folder = crate::workspace::parent_of(&e.rel);
    let mut acc = String::new();
    for (i, part) in folder.split('/').filter(|p| !p.is_empty()).enumerate() {
        acc = crate::workspace::join_rel(&acc, part);
        if i > 0 {
            list = list.child(text("›").font(t.small()).color(t.faint).px(2.0));
        }
        let path = acc.clone();
        list = list.child(
            row()
                .key(format!("crumb:{acc}"))
                .role("button")
                .label(format!("Show {part} in the sidebar"))
                .h(24.0)
                .px(6.0)
                .items_center()
                .radius(6.0)
                .hover_fill(t.hover)
                .focusable(true)
                .cursor(rune::Cursor::Pointer)
                .child(text(part.to_owned()).font(t.small()).color(t.faint).truncate())
                .on_press(move |s: &mut App, tx: &mut Tx| s.reveal_folder(&path, tx)),
        );
    }
    list
}

fn top_bar(s: &App, t: &Theme) -> El {
    let raw = s.cfg.raw_editor;
    row()
        .key("topbar")
        .h(44.0)
        .px(10.0)
        .gap(2.0)
        .items_center()
        .child(icon_btn(t, "toggle-sidebar", &icons::SIDEBAR, "Toggle sidebar (Ctrl+\\)", false, |s: &mut App, _| {
            s.cfg.sidebar_open = !s.cfg.sidebar_open;
            s.save_config();
        }))
        .child(crumbs(s, t))
        .child(spacer())
        .child(save_dot(s, t))
        .child(icon_btn(
            t,
            "toggle-raw",
            if raw { &icons::EYE } else { &icons::CODE },
            if raw { "Live preview (Ctrl+E)" } else { "Raw markdown (Ctrl+E)" },
            raw,
            |s: &mut App, _| {
                s.cfg.raw_editor = !s.cfg.raw_editor;
                s.save_config();
            },
        ))
        .child(icon_btn(t, "open-graph", &icons::GRAPH, "Graph (Ctrl+G)", s.main == crate::app::Main::Graph, |s: &mut App, _| s.toggle_graph()))
        .child(icon_btn(t, "toggle-history", &icons::HISTORY, "Version history (Ctrl+H)", s.cfg.history_open, |s: &mut App, _| s.toggle_history()))
}

fn save_dot(s: &App, t: &Theme) -> El {
    let dirty = s.editor.as_ref().is_some_and(|e| e.body_dirty || e.title_dirty);
    el().key("save-dot")
        .size(6.0, 6.0)
        .radius(3.0)
        .mr(8.0)
        .fill(if dirty { t.accent.alpha(0.8) } else { t.bg.alpha(0.0) })
        .help(if dirty { "Saving…" } else { "Saved" })
}

fn title_field(e: &Editor, t: &Theme, ro: bool) -> El {
    if ro {
        return text(e.title.text.clone()).key("note-title").font(t.title()).color(t.text).w_full().truncate().selectable(true);
    }
    text_input(&e.title, t.title())
        .key("note-title")
        .label("Title")
        .w_full()
        .single_line()
        .color(t.text)
        .caret(t.accent, t.selected)
        .placeholder("Untitled", t.faint)
        .on_edit_opt(|s: &mut App| s.editor.as_mut().map(|e| &mut e.title))
        .on_input_change(|s: &mut App, tx: &mut Tx| s.title_changed(tx))
        .on_submit(|s: &mut App, tx: &mut Tx| {
            s.flush();
            s.update_title(tx);
            tx.focus("note-body", false);
        })
}

fn tags_row(e: &Editor, t: &Theme, ro: bool) -> El {
    let mut r = row().key("tags").flex_wrap().gap(6.0).items_center().mt(6.0).mb(18.0).min_h(26.0);
    r = r.child(icon(&icons::TAG, 13.0).color(t.faint).mr(2.0));
    for (i, tag) in e.tags.iter().enumerate() {
        let chip = row()
            .key(format!("chip-{tag}"))
            .h(22.0)
            .pl(8.0)
            .pr(if ro { 8.0 } else { 3.0 })
            .gap(2.0)
            .items_center()
            .radius(11.0)
            .fill(t.accent.alpha(0.12))
            .child(text(tag.clone()).font(t.small()).color(t.accent.mix(t.text, 0.25)));
        if ro {
            r = r.child(chip);
            continue;
        }
        r = r.child(
            chip.child(
                    row()
                        .key(format!("chip-x-{tag}"))
                        .role("button")
                        .label(format!("Remove tag {tag}"))
                        .size(16.0, 16.0)
                        .center()
                        .radius(8.0)
                        .hover_fill(t.accent.alpha(0.2))
                        .child(icon(&icons::CLOSE, 10.0).color(t.muted))
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            if let Some(e) = &mut s.editor
                                && i < e.tags.len()
                            {
                                e.tags.remove(i);
                                s.tags_changed(tx);
                            }
                        }),
                ),
        );
    }
    if ro {
        return if e.tags.is_empty() { r.child(text("No tags").font(t.small()).color(t.faint)) } else { r };
    }
    r.child(
        text_input(&e.tag_input, t.small())
            .key("tag-input")
            .label("Add tag")
            .w(110.0)
            .single_line()
            .color(t.text)
            .caret(t.accent, t.selected)
            .placeholder(if e.tags.is_empty() { "Add tags…" } else { "Add…" }, t.faint)
            .on_edit_opt(|s: &mut App| s.editor.as_mut().map(|e| &mut e.tag_input))
            .on_submit(|s: &mut App, tx: &mut Tx| add_tags(s, tx))
            .on_input_change(|s: &mut App, tx: &mut Tx| {
                // A typed comma or space finishes the tag.
                if s.editor.as_ref().is_some_and(|e| e.tag_input.text.ends_with([',', ' '])) {
                    add_tags(s, tx);
                }
            })
            .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                if ev.key == Key::Backspace
                    && let Some(e) = &mut s.editor
                    && e.tag_input.text.is_empty()
                    && e.tags.pop().is_some()
                {
                    s.tags_changed(tx);
                    return true;
                }
                false
            }),
    )
}

fn add_tags(s: &mut App, tx: &mut Tx) {
    let Some(e) = &mut s.editor else { return };
    let new: Vec<String> = e.tag_input.text.split([',', ' ']).map(str::to_owned).collect();
    let mut tags = e.tags.clone();
    tags.extend(new);
    let tags = crate::note::normalize_tags(tags);
    e.tag_input = rune::TextEdit::new("");
    e.tag_input.focused = true;
    if tags != e.tags {
        e.tags = tags;
        s.tags_changed(tx);
    }
}

/// The live preview styling for the editor's current text and caret, cached.
fn decor(s: &App, e: &Editor, t: &Theme) -> Rc<Decor> {
    let raw = s.cfg.raw_editor;
    let sel = if e.body.focused { Some(e.body.range()) } else { None };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    e.body.text.hash(&mut h);
    sel.hash(&mut h);
    raw.hash(&mut h);
    t.dark.hash(&mut h);
    s.cfg.accent.hash(&mut h);
    // Link colours depend on which notes exist.
    s.space().map(|sp| sp.ws.revision).hash(&mut h);
    let key = h.finish();
    if let Some((k, d)) = e.decor.borrow().as_ref()
        && *k == key
    {
        return d.clone();
    }
    let syntax = SyntaxTheme::from_kit(&t.kit);
    let resolves = |target: &str| s.space().is_some_and(|sp| sp.ws.resolve(target).is_some());
    let d = Rc::new(live::decorate(&e.body.text, sel, raw, &t.live_style(), &syntax, &resolves));
    *e.decor.borrow_mut() = Some((key, d.clone()));
    d
}

/// The note's text with live preview styling. `ro` shows it read-only (an old version from the
/// history panel): selectable, but nothing to type into or click through.
fn body(s: &App, e: &Editor, t: &Theme, cx: &mut Cx<App>, ro: bool) -> El {
    let raw = s.cfg.raw_editor;
    let d = decor(s, e, t);
    let style = if raw { t.mono } else { t.body };
    let width = cx.layout_with("column", |r| (r[2] / 8.0).round() * 8.0).unwrap_or(COLUMN) - 96.0;
    let mut input = text_input(&e.body, style)
        .key("note-body")
        .label("Note")
        .w_full()
        .min_h(320.0)
        .return_inserts_newline(true)
        .color(t.text)
        .caret(t.accent, t.selected)
        .placeholder(if ro { "This version was empty." } else { "Start writing…  Type [[ to link a note, or drop an image here." }, t.faint)
        .strikes(d.strikes.clone())
        .line_fills(d.fills.clone());
    if ro {
        input = input.selectable(true).decorations(d.spans.clone()).replace_ranges(if raw { Vec::new() } else { d.replaced.clone() });
        if !raw {
            input = input.conceal(d.concealed.clone());
            for (n, emb) in d.embeds.iter().enumerate() {
                input = input.line_widget_auto(emb.at, embed_widget(s, e, t, &emb.widget, n, width.max(200.0)));
            }
        }
        return input;
    }
    input = input
        .on_edit_opt(|s: &mut App| s.editor.as_mut().map(|e| &mut e.body))
        .on_input_paste(|s: &mut App, content: &rune::ClipboardContent, tx: &mut Tx| {
            // A url pasted over selected text links the text.
            let Some(e) = &mut s.editor else { return false };
            let Some(c) = crate::links::link_paste(&e.body.text, (e.body.anchor, e.body.focus), content.text()) else { return false };
            e.body.set_selection(c.range.start, c.range.end);
            e.body.insert(&c.insert);
            e.body.set_selection(c.sel.0, c.sel.1);
            s.body_changed(tx);
            true
        })
        .on_input_change(|s: &mut App, tx: &mut Tx| s.body_changed(tx))
        .on_input_selection(|s: &mut App, _: &mut Tx| s.update_complete())
        .on_input_key(body_key)
        .on_hover_offset(|s: &mut App, at: Option<usize>, _: &mut Tx| {
            if let Some(e) = &mut s.editor {
                e.hover = at;
            }
        })
        .on_input_press(|s: &mut App, p: &rune::InputPress, tx: &mut Tx| {
            // Ctrl+click follows a link; a plain click on a checkbox ticks it. Anything else
            // places the caret as usual.
            let m = p.mods();
            if p.clicks() != 1 || m.shift || m.alt {
                return false;
            }
            let Some(at) = p.glyph_offset() else { return false };
            if m.cmd { s.activate_at(at, tx) } else { s.click_task(at, tx) }
        });
    let (mut spans, mut concealed) = (d.spans.clone(), d.concealed.clone());
    let mut replaced = if raw { Vec::new() } else { d.replaced.clone() };
    if s.ctrl_held && follow_cue(e, &d, raw, t, &mut spans, &mut concealed, &mut replaced) {
        // Ctrl+click will follow it: show the hand, like a link anywhere else.
        input = input.cursor(rune::Cursor::Pointer);
    }
    input = input.decorations(spans);
    if raw {
        input = input.replace_ranges(replaced);
    } else {
        input = input.conceal(concealed).replace_ranges(replaced);
        for (n, emb) in d.embeds.iter().enumerate() {
            let w = embed_widget(s, e, t, &emb.widget, n, width.max(200.0));
            input = input.line_widget_auto(emb.at, w);
        }
    }
    input
}

/// While Ctrl is held over a link: tint its label with the accent and show an open-link arrow
/// just left of it, so it's clear that clicking now follows it. True when a link is under the
/// pointer.
fn follow_cue(
    e: &Editor,
    d: &live::Decor,
    raw: bool,
    t: &Theme,
    spans: &mut Vec<Span>,
    concealed: &mut Vec<std::ops::Range<usize>>,
    replaced: &mut Vec<(std::ops::Range<usize>, String)>,
) -> bool {
    let Some(at) = e.hover else { return false };
    let Some(link) = d.links.iter().find(|l| l.kind != live::LinkKind::Task && l.range.start <= at && at < l.range.end) else { return false };
    let r = link.range.clone();
    const ARROW: &str = "↗\u{2009}";
    // The hidden opening `[[` / `[` becomes the arrow, outside the tinted label.
    let opening = (!raw).then(|| concealed.iter().position(|c| c.start == r.start)).flatten();
    let label_start = match opening {
        Some(i) => {
            let c = concealed.remove(i);
            spans.push(Span::new(c.start, c.end).color(t.accent));
            replaced.push((c.clone(), ARROW.into()));
            c.end
        }
        // Bare URLs and raw mode have no hidden opening: draw the arrow before the first character.
        None => {
            let Some(ch) = e.body.text[r.start..].chars().next() else { return false };
            let end = r.start + ch.len_utf8();
            replaced.retain(|(x, _)| x.end <= r.start || x.start >= end);
            replaced.push((r.start..end, format!("{ARROW}{ch}")));
            r.start
        }
    };
    spans.push(Span::new(label_start, r.end).bg(t.accent.alpha(0.18), 2.0));
    true
}

fn embed_widget(s: &App, e: &Editor, t: &Theme, w: &Widget, n: usize, width: f32) -> El {
    let key = format!("embed-{n}");
    match w {
        Widget::Rule => row().key(key).w_full().h(22.0).items_center().child(el().w_full().h(1.0).fill(t.border.alpha(0.9))),
        Widget::Media { url, alt } => {
            let path = e.embeds.get(url).cloned().flatten();
            let media = path.as_ref().and_then(|p| s.media.get(p));
            let frame = col().key(key.clone()).w_full().py(8.0);
            match media {
                Some(Media::Image(img)) => {
                    let (iw, ih) = img.intrinsic_size().map_or((width, width * 0.5), |[w, h]| (w.max(1.0), h.max(1.0)));
                    let w = iw.min(width);
                    let h = w * ih / iw;
                    frame.child(el().key(format!("{key}-img")).size(w, h).radius(6.0).pixels(img.pixels()).label(alt.clone()).role("img"))
                }
                Some(Media::Video(player)) => {
                    let w = width.min(640.0);
                    let playing = player.is_playing();
                    let p = path.clone();
                    let video = el()
                        .key(format!("{key}-video"))
                        .size(w, w * 9.0 / 16.0)
                        .radius(8.0)
                        .fill(rune::Color::BLACK)
                        .clip_rounded(8.0)
                        .video(player, SurfaceFit::Fit)
                        .center()
                        .label(alt.clone())
                        .child(
                            row()
                                .key(format!("{key}-play"))
                                .role("button")
                                .label(if playing { "Pause" } else { "Play" })
                                .size(44.0, 44.0)
                                .center()
                                .radius(22.0)
                                .fill(rune::Color::BLACK.alpha(if playing { 0.0 } else { 0.45 }))
                                .hover_fill(rune::Color::BLACK.alpha(0.55))
                                .child(icon(if playing { &icons::PAUSE } else { &icons::PLAY }, 18.0).color(rune::Color::WHITE.alpha(if playing { 0.0 } else { 1.0 })))
                                .on_press(move |s: &mut App| {
                                    if let Some(Media::Video(pl)) = p.as_ref().and_then(|p| s.media.get(p)) {
                                        if pl.is_playing() { pl.pause() } else { pl.play() }
                                    }
                                }),
                        );
                    frame.child(video)
                }
                Some(Media::Missing) | None if path.as_ref().is_none_or(|p| !p.exists()) => frame.child(
                    row()
                        .h(36.0)
                        .px(12.0)
                        .gap(8.0)
                        .items_center()
                        .radius(8.0)
                        .border(1.0, t.border)
                        .child(icon(&icons::IMAGE, 15.0).color(t.faint))
                        .child(text(format!("Missing file: {url}")).font(t.small()).color(t.faint).truncate()),
                ),
                _ => frame.child(el().w(width.min(320.0)).h(120.0).radius(6.0).fill(t.code_bg)),
            }
        }
    }
}

fn body_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let has_popup = s.editor.as_ref().is_some_and(|e| e.complete.as_ref().is_some_and(|c| !c.hits.is_empty() || !c.query.is_empty()));
    if has_popup && !ev.mods.cmd {
        let Some(e) = &mut s.editor else { return false };
        let Some(c) = &mut e.complete else { return false };
        match ev.key {
            Key::Down => {
                c.sel = (c.sel + 1).min(c.hits.len().saturating_sub(1));
                return true;
            }
            Key::Up => {
                c.sel = c.sel.saturating_sub(1);
                return true;
            }
            Key::Enter | Key::Tab => {
                let pick = c.hits.get(c.sel).copied();
                s.accept_complete(pick, tx);
                return true;
            }
            Key::Escape => {
                e.complete = None;
                return true;
            }
            _ => {}
        }
    }
    if ev.key == Key::Enter && ev.mods.cmd {
        return s.activate_at_caret(tx);
    }
    if list_key(s, ev, tx) {
        return true;
    }
    // Typing `[[` closes the brackets for you.
    if let Key::Text(t) = &ev.key
        && t == "["
        && !ev.mods.cmd
        && let Some(e) = &mut s.editor
    {
        let (a, b) = e.body.range();
        if a == b && a > 0 && e.body.text.as_bytes()[a - 1] == b'[' && !e.body.text[a..].starts_with("]]") {
            e.body.insert("[]]");
            e.body.set_caret(a + 1);
            s.body_changed(tx);
            return true;
        }
    }
    false
}

/// Lists in the focused note body: Enter starts the next item, Tab nests an item and Shift+Tab
/// moves it back out (Shift+Enter still breaks the line inside an item). Also called from the
/// window's key capture, because a real Tab would otherwise be taken for focus navigation
/// before the editor sees it.
pub fn list_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || !matches!(ev.key, Key::Enter | Key::Tab) {
        return false;
    }
    let Some(e) = &mut s.editor else { return false };
    // Enter and Tab pick from the `[[` popup while it's open.
    if !e.body.focused || e.complete.as_ref().is_some_and(|c| !c.hits.is_empty() || !c.query.is_empty()) {
        return false;
    }
    let (a, b) = e.body.range();
    let change = match ev.key {
        Key::Enter if !ev.mods.shift && a == b => crate::lists::enter(&e.body.text, a),
        Key::Tab => crate::lists::indent(&e.body.text, (e.body.anchor, e.body.focus), ev.mods.shift),
        _ => None,
    };
    let Some(c) = change else { return false };
    if !c.range.is_empty() || !c.insert.is_empty() {
        e.body.set_selection(c.range.start, c.range.end);
        e.body.insert(&c.insert);
        e.body.set_selection(c.sel.0, c.sel.1);
        s.body_changed(tx);
    }
    true
}

fn complete_popup(s: &App, e: &Editor, t: &Theme, cx: &mut Cx<App>) -> Option<El> {
    let c = e.complete.as_ref()?;
    let caret = cx.caret("note-body")?;
    let sp = s.space()?;
    let mut list = col().key("complete").w(320.0).py(4.0).radius(10.0).fill(if t.dark { t.panel.mix(t.text, 0.05) } else { t.bg }).border(1.0, t.border);
    list = list.shadow(10.0, 28.0, rune::Color::BLACK.alpha(0.2));
    if c.hits.is_empty() {
        let label = if c.query.trim().is_empty() { "Type to find a note".to_owned() } else { format!("Enter creates a link to “{}”", c.query.trim()) };
        list = list.child(text(label).font(t.small()).color(t.faint).px(12.0).py(8.0));
    }
    for (i, &n) in c.hits.iter().enumerate() {
        let note = &sp.ws.notes[n];
        let sel = i == c.sel;
        let folder = note.folder().to_owned();
        list = list.child(
            row()
                .key(format!("complete-{i}"))
                .role("option")
                .a11y_selected(sel)
                .h(32.0)
                .mx(4.0)
                .px(10.0)
                .gap(8.0)
                .items_center()
                .radius(6.0)
                .fill(if sel { t.selected } else { t.bg.alpha(0.0) })
                .hover_fill(t.hover)
                .child(icon(&icons::NOTE, 14.0).color(t.faint))
                .child(text(note.title.clone()).font(t.ui()).color(t.text).truncate())
                .child(spacer())
                .child(text(folder).font(t.small()).color(t.faint).truncate())
                .on_press(move |s: &mut App, tx: &mut Tx| s.accept_complete(Some(n), tx)),
        );
    }
    Some(list.anchored_rect(caret, Side::Bottom, Align::Start, 6.0).keeps_text_selection())
}

fn backlinks(s: &App, e: &Editor, t: &Theme) -> El {
    let Some(sp) = s.space() else { return el() };
    let Some(i) = sp.ws.index_of(&e.rel) else { return el() };
    let incoming = &sp.ws.incoming[i];
    let mut section = col().key("backlinks").w_full().mt(56.0).gap(6.0);
    let heading = if incoming.is_empty() {
        "No notes link here yet".to_owned()
    } else {
        format!("{} linked mention{}", incoming.len(), if incoming.len() == 1 { "" } else { "s" })
    };
    section = section.child(
        row()
            .gap(6.0)
            .items_center()
            .pb(6.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
            .child(icon(&icons::LINK, 13.0).color(t.faint))
            .child(text(heading).font(t.small()).color(t.faint)),
    );
    let mut sources: Vec<usize> = incoming.clone();
    sources.sort_by_key(|&j| sp.ws.notes[j].title.to_lowercase());
    for j in sources {
        let n = &sp.ws.notes[j];
        let context = n
            .body
            .lines()
            .find(|l| crate::links::wiki_links(l).iter().any(|w| sp.ws.resolve(&w.target) == Some(i)))
            .map(|l| l.trim().trim_start_matches(['-', '*', '>', '#', ' ']).to_owned())
            .unwrap_or_default();
        let rel = n.rel.clone();
        let mut card = col()
            .key(format!("bl-{}", n.rel))
            .role("link")
            .label(n.title.clone())
            .w_full()
            .px(12.0)
            .py(9.0)
            .gap(3.0)
            .radius(8.0)
            .hover_fill(t.hover)
            .focusable(true)
            .cursor(rune::Cursor::Pointer)
            .child(text(n.title.clone()).font(t.ui_medium()).color(t.text))
            // The card is not editable, so a plain click (or Enter when focused) opens the note.
            .on_press(move |s: &mut App, tx: &mut Tx| s.open_note(&rel, tx));
        if !context.is_empty() {
            let spans = link_spans(&context, t);
            card = card.child(text(context).font(TextStyle::new(12.5, 420.0).lh(18.0)).color(t.muted).spans(spans).max_lines(2).wrap());
        }
        section = section.child(card);
    }
    section
}

/// Accent spans over `[[links]]` in a plain context line.
fn link_spans(line: &str, t: &Theme) -> Vec<Span> {
    crate::links::wiki_links(line).into_iter().map(|l| Span::new(l.range.start, l.range.end).color(t.accent)).collect()
}
