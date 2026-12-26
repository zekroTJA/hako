//! The editor pane: a quiet top bar, the note's title and tags, the live-preview (or raw)
//! markdown editor with embedded media, and the notes linking here.

use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;

use rune::{
    Align, Cx, El, Key, KeyEvent, ScrollSpec, Side, Span, SurfaceFit, TextStyle, Tx, col, el, icon,
    rich, row, spacer, text, text_input,
};
use rune_kit::ScrollBar;
use rune_kit::syntax::SyntaxTheme;

use crate::app::{App, Editor, Media};
use crate::hotkeys::Action;
use crate::live::{self, Decor, Face, Widget};
use crate::theme::Theme;
use crate::ui::{icon_btn, icons};

pub const COLUMN: f32 = 720.0;

pub fn pane(s: &App, t: &Theme, cx: &mut Cx<App>) -> El {
    // Zen mode shows only the note: no top bar, and no linked mentions below it.
    let top = (!s.zen).then(|| top_bar(s, t));
    let Some(e) = &s.editor else {
        let empty = col()
            .key("no-note")
            .grow(1.0)
            .center()
            .gap(12.0)
            .child(text("No note open").font(t.ui_medium()).color(t.muted))
            .child(crate::ui::button(
                t,
                "empty-new",
                "New note",
                true,
                |s: &mut App, tx| s.new_note(None, tx),
            ));
        return col()
            .key("main")
            .grow(1.0)
            .h_full()
            .min_w(0.0)
            .children(top)
            .child(empty);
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
        .pt(if s.zen { 72.0 } else { 28.0 })
        .pb(160.0)
        .gap(0.0)
        .child(title_field(shown, t, ro))
        .child(tags_row(shown, t, ro))
        .child(if ro && s.cfg.history_diff {
            changes(s, shown, t)
        } else {
            body(s, shown, t, cx, ro)
        })
        .children(probes(t, &decor(s, shown, t), s.cfg.raw_editor));
    if !ro && !s.zen {
        column = column.child(backlinks(s, e, t));
    }
    let mut scroller = col()
        .key("note-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .child(column)
        .scroll(ScrollSpec::default());
    if !ro {
        scroller = scroller
            .on_drop_files(|s: &mut App, paths, tx: &mut Tx| {
                s.drop_hover = false;
                s.drop_files(paths, tx);
            })
            .on_drop_hover(|s: &mut App, over, _| s.drop_hover = over);
    }
    // Always shown while the note overflows, rather than only while scrolling.
    let scroller =
        scroller.scroll_bar_styled(rune_kit::ScrollBarStyle::from_kit(&t.kit).always_visible());
    let mut pane = col()
        .key("main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .children(top);
    if let Some(b) = version_banner(s, t) {
        pane = pane.child(b);
    }
    let pane = pane.children(crate::ui::find::bar(s, t, &decor(s, shown, t)));
    let mut pane = pane.child(scroller);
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
                .child(
                    text("Drop images or videos to embed them")
                        .font(t.ui_medium())
                        .color(t.accent),
                ),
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
        .child(
            text(format!("Version from {when}"))
                .font(t.ui_medium())
                .color(t.text)
                .help(crate::history::stamp(rev.time)),
        )
        .child(text(status).font(t.small()).color(t.faint))
        .child(spacer());
    if s.preview().is_some() && !s.history.restoring {
        bar = bar.child(icon_btn(
            t,
            "history-diff",
            &icons::DIFF,
            if s.cfg.history_diff {
                "Show the version"
            } else {
                "Show what this version changed"
            },
            s.cfg.history_diff,
            |s: &mut App, tx: &mut Tx| {
                tx.blur();
                s.cfg.history_diff = !s.cfg.history_diff;
                s.save_config();
            },
        ));
    }
    bar = bar.child(crate::ui::button(
        t,
        "history-back",
        "Back to current",
        false,
        |s: &mut App, tx: &mut Tx| {
            // The button goes away with the banner; don't let focus fall to the title.
            tx.blur();
            s.close_preview();
        },
    ));
    if s.preview().is_some() && !s.history.restoring {
        bar = bar.child(crate::ui::button(
            t,
            "history-restore",
            "Restore this version",
            true,
            |s: &mut App, tx: &mut Tx| {
                tx.blur();
                s.restore_version();
            },
        ));
    }
    Some(bar)
}

/// What the previewed version changed in the text, against the version before it: changed
/// lines tinted, the changed words within them marked, and two lines of context around each
/// change. The markdown shows as written.
fn changes(s: &App, shown: &Editor, t: &Theme) -> El {
    let note = |msg: &str| text(msg.to_owned()).font(t.body).color(t.faint).pt(4.0);
    let Some(base) = s.diff_base() else {
        return note("Loading…");
    };
    let file = rune_kit::diff::FileDiff::from_texts_with_context("note", base, &shown.body.text, 2);
    if file.hunks.is_empty() {
        return note("This version didn't change the text.");
    }
    let added = rune::color::hex("#3fa66b").expect("valid");
    let mut list = col().key("version-diff").w_full().gap(0.0).pt(4.0);
    for (i, h) in file.hunks.iter().enumerate() {
        if i > 0 {
            list = list.child(text("⋯").font(t.body).color(t.faint).px(10.0).py(2.0));
        }
        for (j, l) in h.lines.iter().enumerate() {
            use rune_kit::diff::LineKind;
            let (tint, mark, color) = match l.kind {
                LineKind::Context => (None, " ", t.muted),
                LineKind::Added => (Some(added), "+", t.text),
                LineKind::Removed => (Some(t.danger), "−", t.text),
            };
            let words = match tint {
                Some(c) => l
                    .changes
                    .iter()
                    .map(|r| Span::new(r.start, r.end).bg(c.alpha(0.3), 1.0))
                    .collect(),
                None => Vec::new(),
            };
            // An empty line keeps its height.
            let content = if l.text.is_empty() { " ".to_owned() } else { l.text.clone() };
            let mut line = row()
                .key(format!("diff-{i}-{j}"))
                .w_full()
                .px(10.0)
                .gap(10.0)
                .child(
                    text(mark)
                        .font(t.body)
                        .color(tint.unwrap_or(t.faint))
                        .w(10.0),
                )
                .child(
                    rich(content, words)
                        .font(t.body)
                        .color(color)
                        .grow(1.0)
                        .min_w(0.0),
                );
            if let Some(c) = tint {
                line = line.fill(c.alpha(if t.dark { 0.16 } else { 0.1 }));
            }
            list = list.child(line);
        }
    }
    list
}

/// The note's folder path; each segment reveals that folder in the sidebar.
fn crumbs(s: &App, t: &Theme) -> El {
    let mut list = row()
        .key("crumbs")
        .ml(6.0)
        .gap(2.0)
        .items_center()
        .min_w(0.0);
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
                .child(
                    text(part.to_owned())
                        .font(t.small())
                        .color(t.faint)
                        .truncate(),
                )
                .on_press(move |s: &mut App, tx: &mut Tx| s.reveal_folder(&path, tx)),
        );
    }
    list
}

fn top_bar(s: &App, t: &Theme) -> El {
    let raw = s.cfg.raw_editor;
    let keys = &s.cfg.hotkeys;
    row()
        .key("topbar")
        .h(44.0)
        .px(10.0)
        .gap(2.0)
        .items_center()
        .child(icon_btn(
            t,
            "toggle-sidebar",
            &icons::SIDEBAR,
            &keys.hint("Toggle sidebar", Action::Sidebar),
            false,
            |s: &mut App, _| {
                s.cfg.sidebar_open = !s.cfg.sidebar_open;
                s.save_config();
            },
        ))
        .child(crumbs(s, t))
        .child(spacer())
        .child(save_dot(s, t))
        .child(icon_btn(
            t,
            "toggle-raw",
            if raw { &icons::EYE } else { &icons::CODE },
            &keys.hint(
                if raw { "Live preview" } else { "Raw markdown" },
                Action::Raw,
            ),
            raw,
            |s: &mut App, tx| s.toggle_raw(tx),
        ))
        .child(icon_btn(
            t,
            "open-graph",
            &icons::GRAPH,
            &keys.hint("Graph", Action::Graph),
            s.main == crate::app::Main::Graph,
            |s: &mut App, _| s.toggle_graph(),
        ))
        .child(icon_btn(
            t,
            "toggle-history",
            &icons::HISTORY,
            &keys.hint("Version history", Action::History),
            s.cfg.history_open,
            |s: &mut App, _| s.toggle_history(),
        ))
        .child(icon_btn(
            t,
            "toggle-zen",
            &icons::ZEN,
            &keys.hint("Zen mode, Esc to leave", Action::Zen),
            false,
            |s: &mut App, tx| {
                s.toggle_zen();
                tx.animated();
            },
        ))
}

fn save_dot(s: &App, t: &Theme) -> El {
    let dirty = s
        .editor
        .as_ref()
        .is_some_and(|e| e.body_dirty || e.title_dirty);
    el().key("save-dot")
        .size(6.0, 6.0)
        .radius(3.0)
        .mr(8.0)
        .fill(if dirty { t.accent.alpha(0.8) } else { t.bg.alpha(0.0) })
        .help(if dirty { "Saving…" } else { "Saved" })
}

fn title_field(e: &Editor, t: &Theme, ro: bool) -> El {
    if ro {
        return text(e.title.text.clone())
            .key("note-title")
            .font(t.title())
            .color(t.text)
            .w_full()
            .truncate()
            .selectable(true);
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
    let mut r = row()
        .key("tags")
        .flex_wrap()
        .gap(6.0)
        .items_center()
        .mt(6.0)
        .mb(18.0)
        .min_h(26.0);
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
            .child(
                text(tag.clone())
                    .font(t.small())
                    .color(t.accent.mix(t.text, 0.25)),
            );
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
        return if e.tags.is_empty() {
            r.child(text("No tags").font(t.small()).color(t.faint))
        } else {
            r
        };
    }
    r.child(
        text_input(&e.tag_input, t.small())
            .key("tag-input")
            .label("Add tag")
            .w(110.0)
            .single_line()
            .color(t.text)
            .caret(t.accent, t.selected)
            .placeholder(
                if e.tags.is_empty() { "Add tags…" } else { "Add…" },
                t.faint,
            )
            .on_edit_opt(|s: &mut App| s.editor.as_mut().map(|e| &mut e.tag_input))
            .on_submit(|s: &mut App, tx: &mut Tx| add_tags(s, tx))
            .on_input_change(|s: &mut App, tx: &mut Tx| {
                // A typed comma or space finishes the tag.
                if s.editor
                    .as_ref()
                    .is_some_and(|e| e.tag_input.text.ends_with([',', ' ']))
                {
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
    let new: Vec<String> = e
        .tag_input
        .text
        .split([',', ' '])
        .map(str::to_owned)
        .collect();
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
    let peek = e.peek;
    let mut opened = e.opened.borrow_mut();
    let opened = opened.follow(&e.body.text);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    e.body.text.hash(&mut h);
    sel.hash(&mut h);
    peek.hash(&mut h);
    opened.hash(&mut h);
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
    let d = Rc::new(live::decorate(
        &e.body.text,
        sel,
        peek,
        opened,
        raw,
        &t.live_style(),
        &syntax,
        &resolves,
    ));
    *e.decor.borrow_mut() = Some((key, d.clone()));
    d
}

/// Room between a code block and text on the line right above or below it, in points.
const CODE_GAP: f32 = 8.0;

/// Where to leave `CODE_GAP`: the ends of the lines to leave it under. Next to a blank line a
/// block has room enough. Between two blocks in a row it's there twice, since the backgrounds of
/// both reach into it.
fn code_gaps(text: &str, d: &Decor) -> Vec<usize> {
    let line_end = |at: usize| text[at..].find('\n').map(|i| at + i);
    let mut gaps = Vec::new();
    for b in &d.code_blocks {
        if let Some(end) = text[..b.range.start].rfind('\n') {
            let start = text[..end].rfind('\n').map_or(0, |i| i + 1);
            if !is_blank(&text[start..end]) {
                gaps.push(end);
            }
        }
        if let Some(end) = line_end(b.range.end) {
            let next = end + 1;
            if !is_blank(&text[next..line_end(next).unwrap_or(text.len())]) {
                gaps.push(end);
            }
        }
    }
    gaps
}

/// The note's text with live preview styling. `ro` shows it read-only (an old version from the
/// history panel): selectable, but nothing to type into or click through.
fn body(s: &App, e: &Editor, t: &Theme, cx: &mut Cx<App>, ro: bool) -> El {
    let raw = s.cfg.raw_editor;
    let d = decor(s, e, t);
    let style = if raw { t.mono } else { t.body };
    let width = cx
        .layout_with("column", |r| (r[2] / 8.0).round() * 8.0)
        .unwrap_or(COLUMN)
        - 96.0;
    let mut input = text_input(&e.body, style)
        .key("note-body")
        .label("Note")
        .w_full()
        // Break a word too long for a line (a path or URL in a code block) instead of letting
        // it overflow and widen the column.
        .wrap_anywhere()
        .min_h(320.0)
        .return_inserts_newline(true)
        .color(t.text)
        .caret(t.accent, t.selected)
        .placeholder(
            if ro {
                "This version was empty."
            } else {
                "Start writing…  Type [[ to link a note, or drop an image here."
            },
            t.faint,
        )
        .strikes(d.strikes.clone())
        .line_fills(d.fills.clone())
        .line_layouts(hang_layouts(&e.body.text, &d, cx));
    if ro {
        let mut spans = d.spans.clone();
        crate::ui::find::highlight(s, t, &d, &mut spans);
        cover(&d, t, &mut spans);
        let (mut concealed, mut replaced) = (d.concealed.clone(), d.replaced.clone());
        let grids = table_widgets(s, e, t, &d, &spans, width, cx, false);
        hide_tables(&d, &mut concealed, &mut replaced);
        input = input
            .selectable(true)
            .decorations(spans)
            .replace_ranges(if raw { Vec::new() } else { replaced });
        if !d.covered.is_empty() {
            input = input.chain_on_background_press(press_old_spoiler);
        }
        if !raw {
            input = input.conceal(concealed);
            for b in &d.tasks {
                input = input.line_widget_auto(b.at, checkbox(t, b, cx, false));
            }
            for at in code_gaps(&e.body.text, &d) {
                input = input.line_widget(at, CODE_GAP, el());
            }
            for w in grids {
                input = input.line_widget_auto(w.0, w.1);
            }
            for (at, w) in embed_widgets(s, e, t, &d, width, cx, false) {
                input = input.line_widget_auto(at, w);
            }
        }
        return input;
    }
    input = input
        .on_edit_opt(|s: &mut App| s.editor.as_mut().map(|e| &mut e.body))
        .on_input_paste(
            |s: &mut App, content: &rune::ClipboardContent, tx: &mut Tx| {
                // Copied media files and images are saved to `.assets` and embedded at the caret.
                let is_media = |p: &std::path::PathBuf| {
                    p.extension().is_some_and(|x| {
                        crate::live::MEDIA_EXTS
                            .contains(&x.to_string_lossy().to_lowercase().as_str())
                    })
                };
                if content.files().iter().any(is_media) {
                    let files = content.files().to_vec();
                    s.drop_files(&files, tx);
                    return true;
                }
                // Office apps put a picture of copied text next to it; that pastes as text.
                if let Some(img) = content.image().filter(|_| content.text().trim().is_empty()) {
                    s.paste_image(img.png(), tx);
                    return true;
                }
                let Some(e) = &mut s.editor else { return false };
                // A line copied whole goes above the caret's. The system may have changed its
                // line ending on the way.
                let (a, b) = e.body.range();
                if a == b
                    && let Some(line) = &s.line_clip
                    && content.text().replace("\r\n", "\n") == *line
                {
                    let c = crate::format::paste_line(&e.body.text, a, line);
                    e.body.set_selection(c.range.start, c.range.end);
                    e.body.insert(&c.insert);
                    e.body.set_selection(c.sel.0, c.sel.1);
                    s.body_changed(tx);
                    return true;
                }
                // A url pasted over selected text links the text.
                let Some(c) = crate::links::link_paste(
                    &e.body.text,
                    (e.body.anchor, e.body.focus),
                    content.text(),
                ) else {
                    return false;
                };
                e.body.set_selection(c.range.start, c.range.end);
                e.body.insert(&c.insert);
                e.body.set_selection(c.sel.0, c.sel.1);
                s.body_changed(tx);
                true
            },
        )
        .on_input_change(|s: &mut App, tx: &mut Tx| {
            if let Some(e) = &mut s.editor {
                // Offsets move with the edit: an image's revealed markup hides again.
                e.peek = None;
                e.code_hover = None;
                e.copied = None;
                // Dead keys (`~`, backtick) come as an input method's commit, which `body_key`
                // never sees: wrap the selection they replaced after the fact.
                use rune::InputCause;
                if matches!(
                    tx.input_cause(),
                    Some(InputCause::ImeCommit | InputCause::Typed)
                ) && let Some(before) = e.sel_before.take()
                    && let Some(c) = crate::format::surround_commit(&before, &e.body.text)
                {
                    let mut wrapped = e.body.text.clone();
                    wrapped.replace_range(c.range, &c.insert);
                    e.body.amend_text(wrapped);
                    e.body.set_selection(c.sel.0, c.sel.1);
                }
                if !s.cfg.raw_editor
                    && !matches!(tx.input_cause(), Some(InputCause::Undo | InputCause::Redo))
                    && let Some(at) = crate::table::unglue(&e.body.text, e.body.focus)
                {
                    let mut apart = e.body.text.clone();
                    apart.insert(at, '\n');
                    let caret = e.body.focus;
                    e.body.amend_text(apart);
                    e.body
                        .set_caret(if caret >= at { caret + 1 } else { caret });
                }
            }
            s.body_changed(tx)
        })
        .on_input_selection(|s: &mut App, tx: &mut Tx| {
            let moved = s
                .editor
                .as_ref()
                .filter(|e| e.body.anchor == e.body.focus && !s.cfg.raw_editor)
                .map(|e| (e.body.focus, e.caret));
            if let Some((at, from)) = moved
                && s.enter_table(at, from, tx)
            {
                return;
            }
            s.remember_selection();
            s.update_complete()
        })
        .on_input_key(body_key)
        .on_pointer_move_local(|s: &mut App, p: rune::PointerEvent, tx: &mut Tx| {
            if let Some(e) = &mut s.editor {
                e.pointer = Some((p.window_x, p.window_y));
            }
            probe_link(s, tx);
            probe_code(s, tx);
        })
        .on_hover_change(|s: &mut App, over: bool, _: &mut Tx| {
            if !over && let Some(e) = &mut s.editor {
                e.pointer = None;
                e.hover = None;
                e.code_hover = None;
            }
        })
        .on_input_press(|s: &mut App, p: &rune::InputPress, tx: &mut Tx| {
            // Ctrl+click follows a link; a plain click on a checkbox ticks it. Anything else
            // places the caret as usual. Any click hides an image's revealed markup line.
            if let Some(e) = &mut s.editor {
                e.peek = None;
            }
            if press_spoiler(s, p) {
                return true;
            }
            let m = p.mods();
            if p.clicks() != 1 || m.shift || m.alt {
                return false;
            }
            let Some(at) = p.glyph_offset() else {
                return false;
            };
            if m.cmd { s.activate_at(at, tx) } else { s.click_task(at, tx) }
        });
    let (mut spans, mut concealed) = (d.spans.clone(), d.concealed.clone());
    let mut replaced = if raw { Vec::new() } else { d.replaced.clone() };
    if s.ctrl_held && follow_cue(e, &d, raw, t, &mut spans, &mut concealed, &mut replaced) {
        // Ctrl+click will follow it: show the hand, like a link anywhere else.
        input = input.cursor(rune::Cursor::Pointer);
    }
    crate::ui::find::highlight(s, t, &d, &mut spans);
    cover(&d, t, &mut spans);
    let grids = table_widgets(s, e, t, &d, &spans, width, cx, true);
    hide_tables(&d, &mut concealed, &mut replaced);
    input = input.decorations(spans);
    if raw {
        input = input.replace_ranges(replaced);
    } else {
        input = input.conceal(concealed).replace_ranges(replaced);
        // Before anything else below their lines, as they hang from the line itself.
        for b in &d.tasks {
            input = input.line_widget_auto(b.at, checkbox(t, b, cx, true));
        }
        for (at, w) in embed_widgets(s, e, t, &d, width, cx, true) {
            input = input.line_widget_auto(at, w);
        }
        for (at, w) in grids {
            input = input.line_widget_auto(at, w);
        }
        for b in &d.code_blocks {
            if let Some(w) = code_copy(e, t, b, width) {
                input = input.line_widget_auto(b.range.start, w);
            }
        }
        // After the copy buttons, which hang from the line itself.
        for at in code_gaps(&e.body.text, &d) {
            input = input.line_widget(at, CODE_GAP, el());
        }
    }
    input
}

/// Draws the covered spoilers as solid blocks. Goes after every other styling.
fn cover(d: &Decor, t: &Theme, spans: &mut Vec<Span>) {
    let inner = d.covered.iter().map(|c| c.inner.clone());
    spans.extend(inner.map(|r| cover_span(r, t)));
}

fn cover_span(r: std::ops::Range<usize>, t: &Theme) -> Span {
    Span::new(r.start, r.end)
        // Not the block's colour: emoji only go away with their alpha.
        .color(rune::Color::TRANSPARENT)
        .bg(t.spoiler, 0.0)
        .underline(rune::Color::TRANSPARENT)
}

/// A click on a covered spoiler uncovers it rather than placing the caret.
fn press_spoiler(s: &mut App, p: &rune::InputPress) -> bool {
    let Some(e) = &s.editor else { return false };
    let decor = e.decor.borrow().as_ref().map(|(_, d)| d.clone());
    let hit = p.glyph_offset().zip(decor);
    let Some(at) = hit.and_then(|(at, d)| d.covered_at(at)) else {
        return false;
    };
    s.open_spoiler(at);
    true
}

/// `press_spoiler` for an old version: `on_input_press` is only called for text that can be edited.
fn press_old_spoiler(_: &mut App, tx: &mut Tx) {
    let Some((x, y)) = tx.press_point().map(|p| (p.window_x, p.window_y)) else {
        return;
    };
    tx.text_offset_at("note-body", x, y, move |s: &mut App, at, tx| {
        let decor = s.preview().and_then(|e| e.decor.borrow().clone());
        let hit = at.zip(decor);
        let Some((at, spoiler)) = hit.and_then(|(at, (_, d))| Some((at, d.covered_at(at)?))) else {
            return;
        };
        // Offsets snap to the nearest line: the click has to be on it.
        tx.text_line("note-body", at, move |s: &mut App, line, _| {
            if line.is_some_and(|l| l.rect[1] <= y && y <= l.rect[1] + l.rect[3]) {
                s.open_spoiler(spoiler);
            }
        });
    });
}

/// The note's tables, each with the byte it hangs from.
#[allow(clippy::too_many_arguments)]
fn table_widgets(
    s: &App,
    e: &Editor,
    t: &Theme,
    d: &Decor,
    spans: &[Span],
    width: f32,
    cx: &Cx<App>,
    interactive: bool,
) -> Vec<(usize, El)> {
    d.tables
        .iter()
        .map(|table| {
            let indent = table.rows[0][0].start;
            let indent = indent_of(&e.body.text, indent, cx);
            let view = crate::ui::table::View {
                e,
                t,
                table,
                decor: d,
                spans,
                width: (width - indent).max(120.0),
                ctrl: s.ctrl_held,
                interactive,
            };
            (table.range.start, view.el(cx).pl(indent))
        })
        .collect()
}

/// Hides the tables' markdown altogether, down to one empty line each is drawn over.
fn hide_tables(
    d: &Decor,
    concealed: &mut Vec<std::ops::Range<usize>>,
    replaced: &mut Vec<(std::ops::Range<usize>, String)>,
) {
    for t in &d.tables {
        let outside = |r: &std::ops::Range<usize>| r.end <= t.range.start || t.range.end <= r.start;
        concealed.retain(outside);
        replaced.retain(|(r, _)| outside(r));
        concealed.push(t.range.clone());
    }
}

/// How far around the pointer a link still counts as under it, in points.
const LINK_PAD: f32 = 6.0;

/// While Ctrl is held, finds the link under or near the pointer (`Editor::hover`). Rune's own
/// hover offset only covers the glyphs themselves, so the gaps between lines and letters
/// dropped the link and the cue flickered. Instead this hit-tests the pointer and points
/// `LINK_PAD` to each side of it the way a click places the caret, and takes a link any of
/// them lands in.
pub fn probe_link(s: &mut App, tx: &mut Tx) {
    let ctrl = s.ctrl_held;
    let Some(e) = &mut s.editor else { return };
    let Some((x, y)) = e.pointer.filter(|_| ctrl) else {
        // Nothing to show: don't rebuild the view for every pointer move.
        if e.hover.take().is_none() {
            tx.live_only();
        }
        return;
    };
    // Further out to the left too: a point just past a link's end snaps to the caret position
    // after it, which isn't inside it, so the padding there needs a point well inside.
    let points = [
        (x, y),
        (x - LINK_PAD, y),
        (x - 2.0 * LINK_PAD, y),
        (x + LINK_PAD, y),
        (x, y - LINK_PAD),
        (x, y + LINK_PAD),
    ];
    e.probe = (e.probe.0.wrapping_add(1), Vec::new());
    let batch = e.probe.0;
    for (px, py) in points {
        tx.text_offset_at("note-body", px, py, move |s: &mut App, at, tx| {
            let Some(e) = &mut s.editor else { return };
            if e.probe.0 != batch {
                return;
            }
            e.probe.1.push(at);
            if e.probe.1.len() < points.len() {
                tx.live_only();
                return;
            }
            let decor = e.decor.borrow();
            let links = decor
                .as_ref()
                .map(|(_, d)| d.links.as_slice())
                .unwrap_or(&[]);
            // A caret position at a link's start or before its last character: on its label.
            let hit = e.probe.1.iter().flatten().find_map(|&o| {
                links
                    .iter()
                    .find(|l| {
                        l.kind != live::LinkKind::Task && l.range.start <= o && o < l.range.end
                    })
                    .map(|l| (l.range.start, o))
            });
            drop(decor);
            let Some((link, o)) = hit else {
                set_hover(e, None, tx);
                return;
            };
            // Caret positions snap to the nearest line, even far below the text: the pointer
            // has to be on (or within the padding of) the line the link was found on.
            tx.text_line("note-body", o, move |s: &mut App, line, tx| {
                let Some(e) = &mut s.editor else { return };
                if e.probe.0 != batch {
                    return;
                }
                let near = line.is_some_and(|l| {
                    let [_, top, _, h] = l.rect;
                    y >= top - LINK_PAD && y <= top + h + LINK_PAD
                });
                set_hover(e, near.then_some(link), tx);
            });
        });
    }
}

/// How far around a code block's lines the pointer still counts as on it: its background
/// reaches a little past them.
const CODE_PAD: f32 = 4.0;

/// Finds the code block under the pointer (`Editor::code_hover`), which shows its copy button.
fn probe_code(s: &mut App, tx: &mut Tx) {
    let Some(e) = &mut s.editor else { return };
    let has_blocks = e
        .decor
        .borrow()
        .as_ref()
        .is_some_and(|(_, d)| !d.code_blocks.is_empty());
    let Some((x, y)) = e.pointer.filter(|_| has_blocks) else {
        set_code_hover(e, None, tx);
        return;
    };
    e.code_probe = e.code_probe.wrapping_add(1);
    let batch = e.code_probe;
    tx.text_offset_at("note-body", x, y, move |s: &mut App, at, tx| {
        let Some(e) = &mut s.editor else { return };
        if e.code_probe != batch {
            return tx.live_only();
        }
        let block = at.and_then(|at| {
            let decor = e.decor.borrow();
            let (_, d) = decor.as_ref()?;
            d.code_blocks
                .iter()
                .find(|b| {
                    let start = e.body.text[..b.range.start]
                        .rfind('\n')
                        .map_or(0, |i| i + 1);
                    start <= at && at <= b.range.end
                })
                .map(|b| b.range.clone())
        });
        let Some(r) = block else {
            return set_code_hover(e, None, tx);
        };
        // Caret positions snap to the nearest line, even well below the text: check that the
        // pointer is between the block's first and last lines.
        tx.text_line("note-body", r.start, move |_: &mut App, first, tx| {
            tx.text_line("note-body", r.end, move |s: &mut App, last, tx| {
                let Some(e) = &mut s.editor else { return };
                if e.code_probe != batch {
                    return tx.live_only();
                }
                let on = match (first, last) {
                    (Some(f), Some(l)) => {
                        y >= f.rect[1] - CODE_PAD && y <= l.rect[1] + l.rect[3] + CODE_PAD
                    }
                    _ => false,
                };
                set_code_hover(e, on.then_some(r.start), tx);
            });
        });
    });
}

/// Sets the code block under the pointer, rebuilding the view only when it changed.
fn set_code_hover(e: &mut Editor, hover: Option<usize>, tx: &mut Tx) {
    if e.code_hover == hover {
        tx.live_only();
    }
    e.code_hover = hover;
}

/// The size of a checkbox, in points.
const BOX: f32 = 16.0;

/// The checkbox of a task, drawn over the room left for it in the text (`live::BOX_ROOM`). It
/// hangs from the task's line without taking any height. `interactive` is off for a read-only old
/// version.
fn checkbox(t: &Theme, b: &live::TaskBox, cx: &Cx<App>, interactive: bool) -> El {
    let at = b.at;
    let key = format!("task-{at}");
    let anchor = el().key(format!("{key}-anchor")).w_full().h(0.0);
    let Some(x) = text_width(&b.before, Face::Body, cx) else {
        return anchor;
    };
    let line = t.body.line_height;
    let mut mark = row()
        .size(BOX, BOX)
        .center()
        .radius(4.0)
        .border(1.5, if b.checked { t.accent } else { t.muted });
    if b.checked {
        mark = mark.child(icon(&icons::CHECK, 12.0).color(t.accent));
    }
    // The whole height of the line can be clicked.
    let mut target = row()
        .key(key)
        .role("checkbox")
        .label("Done")
        .checked(b.checked)
        .size(BOX + 4.0, line)
        .items_center()
        .child(mark);
    if interactive {
        target = target
            .cursor(rune::Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.activate_at(at, tx);
            });
    }
    anchor.child(target.absolute(x, -line))
}

/// The copy button at the top right of code block `b`, while the pointer is on the block (or
/// it was just used). It hangs from the block's first line, so it moves with the text.
fn code_copy(e: &Editor, t: &Theme, b: &live::CodeBlock, width: f32) -> Option<El> {
    let start = b.range.start;
    let copied = e.copied.is_some_and(|(at, _)| at == start);
    if e.code_hover != Some(start) && !copied {
        return None;
    }
    let size = 24.0;
    let code = b.code.clone();
    let button = row()
        .key(format!("code-copy-{start}"))
        .role("button")
        .label(if copied { "Copied" } else { "Copy code" })
        .help(if copied { "Copied" } else { "Copy code" })
        .size(size, size)
        .center()
        .radius(6.0)
        .fill(t.code_bg)
        .border(1.0, t.border)
        .hover_fill(t.hover)
        .cursor(rune::Cursor::Pointer)
        .child(
            icon(if copied { &icons::CHECK } else { &icons::COPY }, 14.0).color(if copied {
                t.accent
            } else {
                t.muted
            }),
        )
        .on_hover_change(move |s: &mut App, over: bool, _: &mut Tx| {
            if over && let Some(e) = &mut s.editor {
                e.code_hover = Some(start);
            }
        })
        .on_press(move |s: &mut App, tx: &mut Tx| {
            tx.copy(code.clone());
            let until = tx.clock() + COPIED_FOR;
            if let Some(e) = &mut s.editor {
                e.copied = Some((start, until));
            }
            tx.wake_at(until);
        });
    // Vertically centred on the first line (the fence line of a fenced block).
    let line = t.body.line_height * 0.88;
    Some(
        el().key(format!("code-copy-{start}-anchor"))
            .w_full()
            .h(0.0)
            .child(button.absolute(width - size + 2.0, -(line + size) / 2.0)),
    )
}

/// How long a code block's copy button shows a check after copying, in seconds.
const COPIED_FOR: f64 = 1.5;

/// Sets the link under the pointer, rebuilding the view only when it changed.
fn set_hover(e: &mut Editor, hover: Option<usize>, tx: &mut Tx) {
    if e.hover == hover {
        tx.live_only();
    }
    e.hover = hover;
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
    let Some(link) = d
        .links
        .iter()
        .find(|l| l.kind != live::LinkKind::Task && l.range.start <= at && at < l.range.end)
    else {
        return false;
    };
    let r = link.range.clone();
    const ARROW: &str = "↗\u{2009}";
    // The hidden opening `[[` / `[` becomes the arrow, outside the tinted label.
    let opening = (!raw)
        .then(|| concealed.iter().position(|c| c.start == r.start))
        .flatten();
    let label_start = match opening {
        Some(i) => {
            let c = concealed.remove(i);
            spans.push(Span::new(c.start, c.end).color(t.accent));
            replaced.push((c.clone(), ARROW.into()));
            c.end
        }
        // Bare URLs and raw mode have no hidden opening: draw the arrow before the first character.
        None => {
            let Some(ch) = e.body.text[r.start..].chars().next() else {
                return false;
            };
            let end = r.start + ch.len_utf8();
            replaced.retain(|(x, _)| x.end <= r.start || x.start >= end);
            replaced.push((r.start..end, format!("{ARROW}{ch}")));
            r.start
        }
    };
    spans.push(Span::new(label_start, r.end).bg(t.accent.alpha(0.18), 2.0));
    true
}

// Rune can't measure text directly, so widths of what the editor draws come from invisible
// "probe" texts laid out in the same font: `s` followed by an `x`, less the `x` alone (so
// trailing spaces count).

fn face_style(t: &Theme, face: Face, raw: bool) -> TextStyle {
    // The raw editor draws everything in the mono font.
    let base = if raw { t.mono } else { t.body };
    match face {
        Face::Body => base,
        Face::Bold => TextStyle {
            weight: 700.0,
            ..base
        },
        Face::Mono => TextStyle {
            family: rune::Family::Mono,
            ..base
        },
    }
}

fn probe_key(s: &str, face: Face) -> String {
    format!("probe-{face:?}:{s}")
}

/// The probes for indentation (a space, a tab) and for every list marker in `d`.
fn probes(t: &Theme, d: &Decor, raw: bool) -> Vec<El> {
    let mut want: Vec<(String, Face)> = vec![
        (String::new(), Face::Body),
        (" ".into(), Face::Body),
        ("\t".into(), Face::Body),
    ];
    // Blank pieces add up from the space and tab probes; others need their own, and the `x`
    // alone in their face.
    for (s, face) in d
        .hangs
        .iter()
        .flat_map(|h| &h.prefix)
        .map(|(s, face)| (s, *face))
        .chain(d.tasks.iter().map(|b| (&b.before, Face::Body)))
        .filter(|(s, _)| !is_blank(s))
    {
        for p in [(String::new(), face), (s.clone(), face)] {
            if !want.contains(&p) {
                want.push(p);
            }
        }
    }
    want.into_iter()
        .map(|(s, face)| {
            text(format!("{s}x"))
                .key(probe_key(&s, face))
                .font(face_style(t, face, raw))
                .absolute(0.0, 0.0)
                .opacity(0.0)
                .inert()
        })
        .collect()
}

fn is_blank(s: &str) -> bool {
    s.bytes().all(|b| b == b' ' || b == b'\t')
}

/// The drawn width of `s` in `face`: spaces and tabs add up, other text is measured whole.
/// `None` until its probe has been laid out.
fn text_width(s: &str, face: Face, cx: &Cx<App>) -> Option<f32> {
    let w = |s: &str, face: Face| cx.layout_with(&probe_key(s, face), |r| r[2]);
    if is_blank(s) {
        let x = w("", Face::Body)?;
        let (space, tab) = (
            (w(" ", Face::Body)? - x).max(0.0),
            (w("\t", Face::Body)? - x).max(0.0),
        );
        return Some(s.chars().map(|c| if c == '\t' { tab } else { space }).sum());
    }
    Some((w(s, face)? - w("", face)?).max(0.0))
}

/// How far right the body text starts on the line holding byte `at`: the width of the line's
/// leading spaces and tabs (up to `at`).
fn indent_of(text: &str, at: usize, cx: &Cx<App>) -> f32 {
    let start = text.as_bytes()[..at.min(text.len())]
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |i| i + 1);
    let lead = &text[start..at.min(text.len())];
    let lead = &lead[..lead.len() - lead.trim_start_matches([' ', '\t']).len()];
    if lead.is_empty() {
        0.0
    } else {
        text_width(lead, Face::Body, cx).unwrap_or(0.0)
    }
}

/// Per source line: a list item's wrapped lines start under its text, past the marker.
fn hang_layouts(text: &str, d: &Decor, cx: &Cx<App>) -> Vec<rune::LineLayout> {
    let mut out = Vec::new();
    let (mut line, mut at) = (0, 0);
    for h in &d.hangs {
        if h.line_start < at {
            continue;
        }
        line += text.as_bytes()[at..h.line_start]
            .iter()
            .filter(|&&b| b == b'\n')
            .count();
        at = h.line_start;
        let Some(w) = h
            .prefix
            .iter()
            .map(|(s, f)| text_width(s, *f, cx))
            .sum::<Option<f32>>()
        else {
            continue;
        };
        if out.len() <= line {
            out.resize(line + 1, rune::LineLayout::default());
        }
        out[line].wrap_x = w;
    }
    out
}

/// The widgets for the note's embeds, each with the byte it hangs from. `interactive` is off for
/// a read-only old version, whose images have no buttons or resize corner.
fn embed_widgets(
    s: &App,
    e: &Editor,
    t: &Theme,
    d: &Decor,
    width: f32,
    cx: &Cx<App>,
    interactive: bool,
) -> Vec<(usize, El)> {
    let mut out = Vec::new();
    let mut n = 0;
    for line in d.embeds.chunk_by(|a, b| a.line == b.line) {
        let at = line[0].at;
        let el = if line[0].widget == Widget::Rule {
            row()
                .key(format!("embed-{n}"))
                .w_full()
                .h(22.0)
                .items_center()
                .child(el().w_full().h(1.0).fill(t.border.alpha(0.9)))
        } else {
            let indent = indent_of(&e.body.text, at, cx);
            media_line(s, e, t, line, n, width.max(200.0), indent, interactive)
        };
        // Below all of its line, which may wrap, not just below the row its markup starts in.
        let end = if line[0].cover {
            at
        } else {
            let rest = &e.body.text[at..];
            at + rest.find('\n').unwrap_or(rest.len())
        };
        out.push((end, el));
        n += line.len();
    }
    out
}

/// The space between images side by side, and between their rows.
const MEDIA_GAP: f32 = 8.0;
/// Images side by side go on in another row rather than get lower than this.
const MEDIA_MIN_H: f32 = 96.0;

/// An image or video to lay out beside others.
#[derive(Clone, Copy)]
struct MediaSize {
    w: f32,
    h: f32,
    /// Its width was asked for: it isn't made smaller to make room.
    fixed: bool,
}

/// Lays out the images of a line in rows at most `width` wide: how many are in each row, and
/// every one's width. The ones in a row get the same height, but no larger than they are.
fn media_rows(items: &[MediaSize], width: f32) -> (Vec<usize>, Vec<f32>) {
    let mut best = fill_rows(items, width, MEDIA_MIN_H);
    if best.0.len() > 1 {
        // The highest rows that aren't more of them, so the last one isn't left with a single
        // huge image.
        for step in 1..64 {
            let next = fill_rows(items, width, MEDIA_MIN_H + 8.0 * step as f32);
            if next.0.len() > best.0.len() {
                break;
            }
            best = next;
        }
    }
    best
}

/// `media_rows`, with as many in each row as fit without getting lower than `min_h`.
fn fill_rows(items: &[MediaSize], width: f32, min_h: f32) -> (Vec<usize>, Vec<f32>) {
    let (mut rows, mut widths) = (Vec::new(), Vec::new());
    let mut from = 0;
    while from < items.len() {
        let mut n = 1;
        let mut fitted = fit_row(&items[from..=from], width, min_h).0;
        while from + n < items.len() {
            let (next, fits) = fit_row(&items[from..=from + n], width, min_h);
            if !fits {
                break;
            }
            fitted = next;
            n += 1;
        }
        rows.push(n);
        widths.extend(fitted);
        from += n;
    }
    (rows, widths)
}

/// The widths of `items` side by side, and whether they fit there without getting lower than `min_h`.
fn fit_row(items: &[MediaSize], width: f32, min_h: f32) -> (Vec<f32>, bool) {
    let mut widths: Vec<Option<f32>> = items
        .iter()
        .map(|m| m.fixed.then_some(m.w.min(width)))
        .collect();
    let gaps = MEDIA_GAP * (items.len() - 1) as f32;
    loop {
        let room = width - gaps - widths.iter().flatten().sum::<f32>();
        let open = || items.iter().zip(&widths).filter(|(_, w)| w.is_none());
        let ratios: f32 = open().map(|(m, _)| m.w / m.h).sum();
        if ratios <= 0.0 {
            // Half a point of slack, as widths in the markup are rounded.
            return (widths.into_iter().flatten().collect(), room >= -0.5);
        }
        let h = room / ratios;
        // Ones smaller than that keep their size, which leaves more room for the others.
        if open().any(|(m, _)| m.h <= h) {
            for (m, w) in items.iter().zip(&mut widths) {
                if w.is_none() && m.h <= h {
                    *w = Some(m.w);
                }
            }
            continue;
        }
        let widths = items.iter().zip(widths);
        let widths = widths.map(|(m, w)| w.unwrap_or((m.w / m.h * h).max(1.0)));
        return (widths.collect(), h >= min_h);
    }
}

/// The images and videos of one line, side by side. `n` is the first one's index in the note.
#[allow(clippy::too_many_arguments)]
fn media_line(
    s: &App,
    e: &Editor,
    t: &Theme,
    line: &[live::Embed],
    n: usize,
    width: f32,
    indent: f32,
    interactive: bool,
) -> El {
    // Lined up with its indented markup, and no wider than what's left of the column.
    let width = (width - indent).max(48.0);
    let media: Vec<_> = line
        .iter()
        .filter_map(|emb| {
            let Widget::Media {
                url,
                alt,
                width: asked,
            } = &emb.widget
            else {
                return None;
            };
            let path = e.embeds.get(url).cloned().flatten();
            let media = path.as_ref().and_then(|p| s.media.get(p));
            // Mid-resize, the width being dragged to; else the one the markup asks for.
            let asked = e
                .resize
                .filter(|r| r.0 == emb.at)
                .map(|r| r.1)
                .or(asked.map(|w| w as f32));
            Some((emb.at, url, alt, path, media, asked, emb))
        })
        .collect();
    let sizes: Vec<_> = media
        .iter()
        .map(|(.., path, media, asked, _)| {
            media_size(path.as_ref(), *media, width, *asked, line.len() == 1)
        })
        .collect();
    let (rows, widths) = if let [one] = sizes[..] {
        (vec![1], vec![one.w.min(width)])
    } else {
        media_rows(&sizes, width)
    };
    // Any of their buttons shows the line's markup, and hides it again.
    let peeked = line.iter().any(|emb| e.peek == Some(emb.at));

    let mut stack = col().gap(MEDIA_GAP);
    let mut total = MEDIA_GAP * (rows.len() - 1) as f32;
    let mut k = 0;
    for count in rows {
        let mut side = row().gap(MEDIA_GAP).items_start();
        let mut height = 0.0f32;
        for i in k..k + count {
            let (_, url, alt, path, media, _, emb) = &media[i];
            let key = format!("embed-{}", n + i);
            let (w, h) = (widths[i], sizes[i].h * widths[i] / sizes[i].w);
            if let Some((spoiler, m)) = emb.spoiler.as_ref().filter(|_| emb.covered).zip(*media)
                && !matches!(m, Media::Missing)
            {
                let at = spoiler.at;
                side = side.child(covered_media(s, t, &key, at, path.as_ref(), m, w, h));
                height = height.max(h);
                continue;
            }
            let mut child = media_el(t, &key, url, alt, path.as_ref(), *media, w, h);
            let image = matches!(media, Some(Media::Image(_)));
            let video = matches!(media, Some(Media::Video(_)));
            if interactive && (image || video) {
                let file = path.clone().filter(|_| image);
                child = media_frame(e, &key, emb, child, w, h, width, file, peeked);
            }
            if let Some(p) = path.clone().filter(|p| p.exists()) {
                if image {
                    let p = p.clone();
                    child = child
                        .on_double_press(move |s: &mut App, _: &mut Tx| s.open_lightbox(p.clone()));
                }
                child = child.on_secondary_press(move |_: &mut App, press, tx: &mut Tx| {
                    media_menu(&p, video, press, tx)
                });
            }
            side = side.child(child);
            height = height.max(h);
        }
        stack = stack.child(side);
        total += height;
        k += count;
    }
    let key = format!("embed-{n}");
    if line[0].cover {
        // Drawn over its (hidden, empty) markup line, so the image follows the text above
        // without a gap: one line less is reserved below it, and it's pulled up by a line.
        let above = t.body.line_height;
        col()
            .key(key)
            .w_full()
            .h((total + 8.0 - above).max(1.0))
            .child(stack.absolute(indent, -above))
    } else {
        col()
            .key(key)
            .w_full()
            .pl(indent)
            .pt(4.0)
            .pb(8.0)
            .child(stack)
    }
}

/// An image in a covered spoiler, blurred, or a video, not shown at all. A click uncovers it.
#[allow(clippy::too_many_arguments)]
fn covered_media(
    s: &App,
    t: &Theme,
    key: &str,
    at: usize,
    path: Option<&PathBuf>,
    media: &Media,
    w: f32,
    h: f32,
) -> El {
    let cover = el()
        .key(format!("{key}-spoiler"))
        .size(w, h)
        .radius(6.0)
        .role("button")
        .label("Show spoiler")
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut App, _: &mut Tx| s.open_spoiler(at));
    let (Some(path), Media::Image(img)) = (path, media) else {
        return cover.fill(t.spoiler);
    };
    let mut made = s.blurred.borrow_mut();
    if !made.contains_key(path)
        && let Some(px) = crate::blur::blurred(img)
    {
        made.insert(path.clone(), px);
    }
    match made.get(path) {
        Some(px) => cover.pixels(px),
        // Still loading.
        None => cover.fill(t.spoiler),
    }
}

/// An image or video with its controls, shown while the pointer is on it: top left, a button
/// that shows the markdown line above it, (for an image) one that maximizes it, and (in an
/// uncovered spoiler) one that covers it again; bottom right, for an image, a corner that resizes it. `image` is the image's file, and `shown` whether
/// the markdown line is.
#[allow(clippy::too_many_arguments)]
fn media_frame(
    e: &Editor,
    key: &str,
    emb: &live::Embed,
    media: El,
    w: f32,
    h: f32,
    column: f32,
    image: Option<PathBuf>,
    shown: bool,
) -> El {
    let at = emb.at;
    let resizing = e.resize.is_some_and(|r| r.0 == at);
    let controls = e.media_hover == Some(at) || shown || resizing;
    let mut frame = col()
        .key(format!("{key}-frame"))
        .size(w, h)
        .child(media)
        .on_hover_change(move |s: &mut App, over: bool, _: &mut Tx| {
            if let Some(e) = &mut s.editor {
                if over {
                    e.media_hover = Some(at);
                } else if e.media_hover == Some(at) {
                    e.media_hover = None;
                }
            }
        });
    if !controls {
        return frame;
    }
    let btn = |k: &str, glyph: &'static rune::Icon, help: &str, on: bool| {
        row()
            .key(format!("{key}-{k}"))
            .role("button")
            .label(help.to_owned())
            .help(help.to_owned())
            .size(28.0, 28.0)
            .center()
            .radius(7.0)
            .fill(if on { rune::Color::BLACK.alpha(0.78) } else { rune::Color::BLACK.alpha(0.5) })
            .hover_fill(rune::Color::BLACK.alpha(0.72))
            .cursor(rune::Cursor::Pointer)
            .child(icon(glyph, 15.0).color(rune::Color::WHITE))
    };
    let mut bar = row().gap(6.0).child(
        btn(
            "markup",
            &icons::CODE,
            if shown { "Hide markdown" } else { "Show markdown" },
            shown,
        )
        .on_press(move |s: &mut App, _: &mut Tx| {
            if let Some(e) = &mut s.editor {
                e.peek = if shown { None } else { Some(at) };
            }
        }),
    );
    if let Some(p) = image.clone() {
        bar = bar.child(
            btn("max", &icons::MAXIMIZE, "Maximize", false)
                .on_press(move |s: &mut App, _: &mut Tx| s.open_lightbox(p.clone())),
        );
    }
    if let Some(spoiler) = emb.spoiler.clone() {
        bar = bar.child(
            btn("hide", &icons::EYE_OFF, "Hide spoiler", false)
                .on_press(move |s: &mut App, tx: &mut Tx| s.close_spoiler(&spoiler, tx)),
        );
    }
    frame = frame.child(bar.absolute(8.0, 8.0));
    if image.is_some() {
        // Dragging the corner sets the width; letting go writes it into the markup (`|412`).
        let handle = row()
            .key(format!("{key}-resize"))
            .role("slider")
            .label("Resize image")
            .size(22.0, 22.0)
            .center()
            .radius(6.0)
            .fill(rune::Color::BLACK.alpha(0.5))
            .hover_fill(rune::Color::BLACK.alpha(0.72))
            .cursor(rune::Cursor::ResizeNwse)
            .child(icon(&icons::RESIZE, 13.0).color(rune::Color::WHITE))
            .on_drag(move |s: &mut App, d: &mut rune::Drag, tx: &mut Tx| {
                let Some(e) = &mut s.editor else { return };
                match d.phase {
                    rune::Phase::Down => {
                        d.data = w;
                        e.resize = Some((at, w));
                    }
                    rune::Phase::Move => e.resize = Some((at, (d.data + d.dx).clamp(48.0, column))),
                    rune::Phase::Up => {
                        let done = e.resize.take();
                        if !d.cancelled()
                            && let Some((_, nw)) = done
                        {
                            s.set_image_width(at, nw.round() as u32, tx);
                        }
                    }
                }
            });
        frame = frame.child(handle.absolute(w - 28.0, h - 28.0));
    }
    frame
}

/// Right-click on an embedded image or video.
fn media_menu(path: &std::path::Path, video: bool, press: rune::PointerPress, tx: &mut Tx) {
    let menu = rune::PopupMenu::new()
        .item(rune::PopupItem::new(
            "open",
            if video { "Open video" } else { "Open image" },
        ))
        .item(rune::PopupItem::new("folder", "Open containing folder"));
    // Rebuilt from components so it uses native separators (Explorer's /select needs them).
    let path: std::path::PathBuf = path.components().collect();
    tx.popup_menu(
        menu,
        press,
        move |_: &mut App, picked, tx: &mut Tx| match picked {
            // In the system's default viewer.
            Some("open") => {
                let _ = tx.open_path(&path);
            }
            // The assets folder in the file manager, with this file selected.
            Some("folder") => {
                let _ = tx.reveal_path(&path);
            }
            _ => {}
        },
    );
}

/// How large an embed is on its own. An image is `asked` points wide (else its own width), and
/// never wider than the column. The note about a missing file is shorter when it's not `alone`.
fn media_size(
    path: Option<&PathBuf>,
    media: Option<&Media>,
    width: f32,
    asked: Option<f32>,
    alone: bool,
) -> MediaSize {
    let (w, h, fixed) = match media {
        Some(Media::Image(img)) => {
            let (iw, ih) = img
                .intrinsic_size()
                .map_or((width, width * 0.5), |[w, h]| (w.max(1.0), h.max(1.0)));
            let w = asked.unwrap_or(iw).min(width).max(1.0);
            (w, w * ih / iw, asked.is_some())
        }
        Some(Media::Video(_)) => {
            let w = width.min(640.0);
            (w, w * 9.0 / 16.0, false)
        }
        Some(Media::Missing) | None if path.is_none_or(|p| !p.exists()) => {
            (if alone { width } else { width.min(240.0) }, 36.0, true)
        }
        _ => (width.min(320.0), 120.0, false),
    };
    MediaSize { w, h, fixed }
}

/// An embed's image or video (or a placeholder), `w` by `h` large.
#[allow(clippy::too_many_arguments)]
fn media_el(
    t: &Theme,
    key: &str,
    url: &str,
    alt: &str,
    path: Option<&PathBuf>,
    media: Option<&Media>,
    w: f32,
    h: f32,
) -> El {
    let alt = alt.to_owned();
    match media {
        Some(Media::Image(img)) => el()
            .key(format!("{key}-img"))
            .size(w, h)
            .radius(6.0)
            .pixels(img.pixels())
            .label(alt)
            .role("img"),
        Some(Media::Video(player)) => {
            let playing = player.is_playing();
            let p = path.cloned();
            el().key(format!("{key}-video"))
                .size(w, h)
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
                        .child(
                            icon(if playing { &icons::PAUSE } else { &icons::PLAY }, 18.0)
                                .color(rune::Color::WHITE.alpha(if playing { 0.0 } else { 1.0 })),
                        )
                        .on_press(move |s: &mut App| {
                            if let Some(Media::Video(pl)) = p.as_ref().and_then(|p| s.media.get(p))
                            {
                                if pl.is_playing() { pl.pause() } else { pl.play() }
                            }
                        }),
                )
        }
        Some(Media::Missing) | None if path.is_none_or(|p| !p.exists()) => row()
            .key(format!("{key}-missing"))
            .size(w, h)
            .px(12.0)
            .gap(8.0)
            .items_center()
            .radius(8.0)
            .border(1.0, t.border)
            .child(icon(&icons::IMAGE, 15.0).color(t.faint))
            .child(
                text(format!("Missing file: {url}"))
                    .font(t.small())
                    .color(t.faint)
                    .truncate(),
            ),
        _ => el()
            .key(format!("{key}-loading"))
            .size(w, h)
            .radius(6.0)
            .fill(t.code_bg),
    }
}

fn body_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let has_popup = s.editor.as_ref().is_some_and(|e| {
        e.complete
            .as_ref()
            .is_some_and(|c| !c.hits.is_empty() || !c.query.is_empty())
    });
    if has_popup && !ev.mods.cmd {
        let Some(e) = &mut s.editor else { return false };
        let Some(c) = &mut e.complete else {
            return false;
        };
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
    if s.delete_into_table(ev, tx) {
        return true;
    }
    if format_key(s, ev, tx) || line_clipboard_key(s, ev, tx) {
        return true;
    }
    if list_key(s, ev, tx) {
        return true;
    }
    // A bracket, quote or markdown marker typed over a selection wraps it. Alt stays allowed:
    // some layouts need it (or AltGr, Ctrl+Alt on Windows) to type `~`, `[` or `{`.
    if let Key::Text(t) = &ev.key
        && (!ev.mods.cmd || ev.mods.alt)
        && let Some(e) = &mut s.editor
        && let Some(c) = crate::format::surround(&e.body.text, (e.body.anchor, e.body.focus), t)
    {
        e.body.set_selection(c.range.start, c.range.end);
        e.body.insert(&c.insert);
        e.body.set_selection(c.sel.0, c.sel.1);
        s.body_changed(tx);
        return true;
    }
    // Typing `[[` closes the brackets for you.
    if let Key::Text(t) = &ev.key
        && t == "["
        && !ev.mods.cmd
        && let Some(e) = &mut s.editor
    {
        let (a, b) = e.body.range();
        if a == b
            && a > 0
            && e.body.text.as_bytes()[a - 1] == b'['
            && !e.body.text[a..].starts_with("]]")
        {
            e.body.insert("[]]");
            e.body.set_caret(a + 1);
            s.body_changed(tx);
            return true;
        }
    }
    false
}

/// Copy and cut with nothing selected take the caret's whole line. With a selection the editor
/// does its usual thing.
fn line_clipboard_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let cut = rune::Keybind::new("mod+x").matches_tx(ev, tx);
    if !cut && !rune::Keybind::new("mod+c").matches_tx(ev, tx) {
        return false;
    }
    let Some(e) = &mut s.editor else { return false };
    let (a, b) = e.body.range();
    if a != b || e.body.text.is_empty() {
        // The same text copied as a selection pastes at the caret.
        s.line_clip = None;
        return false;
    }
    let (line, c) = crate::format::whole_line(&e.body.text, a);
    s.line_clip = Some(line.clone());
    tx.copy(line);
    if cut {
        e.body.set_selection(c.range.start, c.range.end);
        e.body.insert(&c.insert);
        e.body.set_selection(c.sel.0, c.sel.1);
        s.body_changed(tx);
    }
    true
}

/// Formatting hotkeys in the note body: bold, italic, strikethrough, and bullet, numbered or
/// checkbox lists on the selected lines.
fn format_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    use crate::format::{Style, toggle};
    use crate::lists::{Change, ListKind, toggle_list};
    let Some(action) = s.cfg.hotkeys.action(ev, tx).filter(|a| a.formats()) else {
        return false;
    };
    if action == Action::Table {
        s.insert_table(tx);
        return true;
    }
    let Some(e) = &mut s.editor else { return false };
    let text = &e.body.text;
    let sel = (e.body.anchor, e.body.focus);
    let c = match action {
        Action::Bold => toggle(text, sel, Style::Bold),
        Action::Italic => toggle(text, sel, Style::Italic),
        Action::Strikethrough => toggle(text, sel, Style::Strike),
        _ => {
            let kind = match action {
                Action::NumberedList => ListKind::Numbered,
                Action::CheckboxList => ListKind::Checkbox,
                _ => ListKind::Bullet,
            };
            // Inside a code block the key does nothing.
            toggle_list(text, sel, kind).unwrap_or(Change {
                range: sel.0..sel.0,
                insert: String::new(),
                sel,
            })
        }
    };
    if !c.range.is_empty() || !c.insert.is_empty() {
        e.body.set_selection(c.range.start, c.range.end);
        e.body.insert(&c.insert);
        e.body.set_selection(c.sel.0, c.sel.1);
        s.body_changed(tx);
    } else {
        e.body.set_selection(c.sel.0, c.sel.1);
    }
    true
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
    if !e.body.focused
        || e.complete
            .as_ref()
            .is_some_and(|c| !c.hits.is_empty() || !c.query.is_empty())
    {
        return false;
    }
    let (a, b) = e.body.range();
    let change = match ev.key {
        Key::Enter if !ev.mods.shift && a == b => crate::lists::enter(&e.body.text, a),
        Key::Tab => {
            crate::lists::indent(&e.body.text, (e.body.anchor, e.body.focus), ev.mods.shift)
        }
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
    let mut list = col()
        .key("complete")
        .w(320.0)
        .py(4.0)
        .radius(10.0)
        .fill(if t.dark { t.panel.mix(t.text, 0.05) } else { t.bg })
        .border(1.0, t.border);
    list = list.shadow(10.0, 28.0, rune::Color::BLACK.alpha(0.2));
    if c.hits.is_empty() {
        let label = if c.query.trim().is_empty() {
            "Type to find a note".to_owned()
        } else {
            format!("Enter creates a link to “{}”", c.query.trim())
        };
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
                .child(
                    text(note.title.clone())
                        .font(t.ui())
                        .color(t.text)
                        .truncate(),
                )
                .child(spacer())
                .child(text(folder).font(t.small()).color(t.faint).truncate())
                .on_press(move |s: &mut App, tx: &mut Tx| s.accept_complete(Some(n), tx)),
        );
    }
    Some(
        list.anchored_rect(caret, Side::Bottom, Align::Start, 6.0)
            .keeps_text_selection(),
    )
}

fn backlinks(s: &App, e: &Editor, t: &Theme) -> El {
    let Some(sp) = s.space() else { return el() };
    let Some(i) = sp.ws.index_of(&e.rel) else {
        return el();
    };
    let incoming = &sp.ws.incoming[i];
    let mut section = col().key("backlinks").w_full().mt(56.0).gap(6.0);
    let heading = if incoming.is_empty() {
        "No notes link here yet".to_owned()
    } else {
        format!(
            "{} linked mention{}",
            incoming.len(),
            if incoming.len() == 1 { "" } else { "s" }
        )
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
            .find(|l| {
                crate::links::wiki_links(l)
                    .iter()
                    .any(|w| sp.ws.resolve(&w.target) == Some(i))
            })
            .map(|l| {
                l.trim()
                    .trim_start_matches(['-', '*', '>', '#', ' '])
                    .to_owned()
            })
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
            card = card.child(
                text(context)
                    .font(TextStyle::new(12.5, 420.0).lh(18.0))
                    .color(t.muted)
                    .spans(spans)
                    .max_lines(2)
                    .wrap(),
            );
        }
        section = section.child(card);
    }
    section
}

/// Accent spans over `[[links]]` in a plain context line, and blocks over its spoilers.
fn link_spans(line: &str, t: &Theme) -> Vec<Span> {
    crate::links::wiki_links(line)
        .into_iter()
        .map(|l| Span::new(l.range.start, l.range.end).color(t.accent))
        .chain(
            live::spoiler_text(line)
                .into_iter()
                .map(|r| cover_span(r, t)),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(w: f32, h: f32) -> MediaSize {
        MediaSize { w, h, fixed: false }
    }

    #[test]
    fn images_share_a_row_at_one_height() {
        // A square and one twice as wide: a third of the room, and two.
        let (rows, w) = media_rows(&[size(1000.0, 1000.0), size(2000.0, 1000.0)], 608.0);
        assert_eq!((rows, w), (vec![2], vec![200.0, 400.0]));
        // A small one keeps its size, and the other gets the rest.
        let (rows, w) = media_rows(&[size(100.0, 100.0), size(1000.0, 1000.0)], 608.0);
        assert_eq!((rows, w), (vec![2], vec![100.0, 500.0]));
        // Nothing is made larger to fill the row.
        let (_, w) = media_rows(&[size(100.0, 100.0), size(150.0, 100.0)], 608.0);
        assert_eq!(w, [100.0, 150.0]);
    }

    #[test]
    fn images_wrap_when_a_row_is_full() {
        let asked = |w: f32| MediaSize {
            w,
            h: w,
            fixed: true,
        };
        // Widths that were asked for are kept, so these don't fit beside each other.
        let (rows, w) = media_rows(&[asked(400.0), asked(300.0), size(900.0, 900.0)], 608.0);
        assert_eq!((rows, w), (vec![1, 2], vec![400.0, 300.0, 300.0]));
        // Eight squares would be 69 high; two rows of them are filled evenly.
        let (rows, _) = media_rows(&[size(900.0, 900.0); 8], 608.0);
        assert_eq!(rows, [4, 4]);
    }
}
