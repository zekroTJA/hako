//! The search palette (Ctrl+K): fuzzy search over titles, tags, paths and text, or over
//! folders when the query starts with `/`.

use rune::{El, Key, KeyEvent, ScrollSpec, Span, Tx, col, icon, row, spacer, text, text_input};

use crate::app::{App, Overlay};
use crate::theme::Theme;
use crate::ui::{card, icons, scrim};

/// Byte-range spans for char indices `idx` of `s`.
fn char_spans(s: &str, idx: &[u32], t: &Theme) -> Vec<Span> {
    let mut out = Vec::new();
    let offsets: Vec<(usize, char)> = s.char_indices().collect();
    for &i in idx {
        if let Some(&(b, c)) = offsets.get(i as usize) {
            out.push(Span::new(b, b + c.len_utf8()).color(t.accent).weight(650.0));
        }
    }
    out
}

pub fn palette(s: &App, t: &Theme) -> El {
    let input = text_input(&s.search.query, rune::TextStyle::new(17.0, 420.0).lh(24.0))
        .key("search-input")
        .label("Search notes")
        .w_full()
        .single_line()
        .color(t.text)
        .caret(t.accent, t.selected)
        .placeholder(
            "Search notes…   #tag filters by tag, / finds folders",
            t.faint,
        )
        .on_edit(|s: &mut App| &mut s.search.query)
        .on_input_change(|s: &mut App, _| {
            s.search.sel = 0;
            s.run_search();
        })
        .on_submit(|s: &mut App, tx: &mut Tx| {
            let sel = s.search.sel;
            if s.search_len() > 0 {
                s.open_hit(sel, tx);
            } else if !s.search.folders_mode() {
                // Nothing found: make a note with this title.
                let title = s.search.query.text.trim().to_owned();
                if !title.is_empty() {
                    s.overlay = Overlay::None;
                    s.follow_wiki(&title, tx);
                }
            }
        })
        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            let n = s.search_len();
            match ev.key {
                Key::Down if n > 0 => {
                    s.search.sel = (s.search.sel + 1) % n;
                    tx.scroll_into_view(format!("hit-{}", s.search.sel));
                    true
                }
                Key::Up if n > 0 => {
                    s.search.sel = (s.search.sel + n - 1) % n;
                    tx.scroll_into_view(format!("hit-{}", s.search.sel));
                    true
                }
                _ => false,
            }
        });
    let head = row()
        .key("search-head")
        .h(54.0)
        .px(16.0)
        .gap(10.0)
        .items_center()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .child(icon(&icons::SEARCH, 17.0).color(t.faint))
        .child(input);
    let mut results = col().key("hits").w_full().padding(6.0).gap(1.0);
    let Some(sp) = s.space() else {
        return scrim(t, card(t, "search", 640.0).child(head), false);
    };
    let folders = s.search.folders_mode();
    if folders {
        if s.search.folders.is_empty() {
            let msg = if sp.ws.folders.is_empty() { "No folders yet" } else { "No folders match" };
            results = results.child(text(msg).font(t.ui()).color(t.faint).px(12.0).py(14.0));
        }
        for (i, h) in s.search.folders.iter().enumerate() {
            results = results.child(folder_hit(sp, h, i, i == s.search.sel, t));
        }
    } else if s.search.hits.is_empty() {
        let q = s.search.query.text.trim();
        let msg = if q.is_empty() {
            "No notes yet".to_owned()
        } else {
            format!("Nothing found. Press Enter to create “{q}”.")
        };
        results = results.child(text(msg).font(t.ui()).color(t.faint).px(12.0).py(14.0));
    }
    for (i, h) in s.search.hits.iter().enumerate() {
        let n = &sp.ws.notes[h.note];
        let sel = i == s.search.sel;
        let mut title_row = row()
            .gap(8.0)
            .items_center()
            .child(icon(&icons::NOTE, 14.0).color(if sel { t.accent } else { t.faint }))
            .child(
                text(n.title.clone())
                    .font(t.ui_medium())
                    .color(t.text)
                    .spans(char_spans(&n.title, &h.title_hits, t))
                    .truncate(),
            )
            .child(spacer());
        let folder = n.folder();
        if !folder.is_empty() {
            title_row = title_row.child(
                text(folder.to_owned())
                    .font(t.small())
                    .color(t.faint)
                    .truncate(),
            );
        }
        if !n.tags.is_empty() {
            let tags: Vec<String> = n.tags.iter().take(3).map(|t| format!("#{t}")).collect();
            title_row = title_row.child(
                text(tags.join(" "))
                    .font(t.small())
                    .color(t.accent.alpha(0.8)),
            );
        }
        let mut item = col()
            .key(format!("hit-{i}"))
            .role("option")
            .a11y_selected(sel)
            .w_full()
            .px(12.0)
            .py(8.0)
            .gap(3.0)
            .radius(8.0)
            .fill(if sel { t.selected } else { t.bg.alpha(0.0) })
            .hover_fill(if sel { t.selected } else { t.hover })
            .child(title_row)
            .on_press(move |s: &mut App, tx: &mut Tx| s.open_hit(i, tx));
        if let Some((snip, idx)) = &h.snippet {
            item = item.child(
                text(snip.clone())
                    .font(t.small())
                    .color(t.muted)
                    .spans(char_spans(snip, idx, t))
                    .truncate()
                    .ml(22.0),
            );
        }
        results = results.child(item);
    }
    let foot = row()
        .key("search-foot")
        .h(34.0)
        .px(16.0)
        .gap(14.0)
        .items_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
        .child(
            text("↑↓ to move  ·  Enter to open  ·  Esc to close")
                .font(t.small())
                .color(t.faint),
        )
        .child(spacer())
        .child(
            text(if folders {
                format!("{} folders", sp.ws.folders.len())
            } else {
                format!("{} notes", sp.ws.notes.len())
            })
            .font(t.small())
            .color(t.faint),
        );
    let body = col()
        .key("hits-scroll")
        .w_full()
        .max_h(440.0)
        .child(results)
        .scroll(ScrollSpec::default());
    scrim(
        t,
        card(t, "search", 640.0).child(head).child(body).child(foot),
        false,
    )
}

/// A folder found by a `/` search: its path, with the matched letters marked, and how many
/// notes it holds (subfolders included).
fn folder_hit(
    sp: &crate::app::Space,
    h: &crate::search::FolderHit,
    i: usize,
    sel: bool,
    t: &Theme,
) -> El {
    let prefix = format!("{}/", h.path);
    let count = sp
        .ws
        .notes
        .iter()
        .filter(|n| n.rel.starts_with(&prefix))
        .count();
    row()
        .key(format!("hit-{i}"))
        .role("option")
        .a11y_selected(sel)
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .fill(if sel { t.selected } else { t.bg.alpha(0.0) })
        .hover_fill(if sel { t.selected } else { t.hover })
        .child(icon(&icons::FOLDER, 14.0).color(if sel { t.accent } else { t.faint }))
        .child(
            text(h.path.clone())
                .font(t.ui_medium())
                .color(t.text)
                .spans(char_spans(&h.path, &h.hits, t))
                .truncate(),
        )
        .child(spacer())
        .child(
            text(if count == 1 { "1 note".to_owned() } else { format!("{count} notes") })
                .font(t.small())
                .color(t.faint),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| s.open_hit(i, tx))
}
