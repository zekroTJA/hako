//! The find bar floating over the top right of the note or the graph, and the highlights it puts in
//! the text.

use std::ops::Range;
use std::rc::Rc;

use rune::{El, Key, KeyEvent, Span, TextEdit, Tx, row, text, text_input};

use crate::app::{App, Main};
use crate::hotkeys::Action;
use crate::live::Decor;
use crate::theme::Theme;
use crate::ui::{icon_btn, icons};

/// The note's find bar, while it's open.
pub fn bar(s: &App, t: &Theme, decor: &Rc<Decor>) -> Option<El> {
    let (shown, find) = s.find_target()?;
    let find = find?;
    let matches = find.matches(&shown.body.text, decor);
    let current = find.current(&matches);
    Some(floating(
        t,
        &find.query,
        "Find in note",
        current,
        matches.len(),
    ))
}

/// The bar, in a row of no height so it floats over what follows.
pub fn floating(
    t: &Theme,
    query: &TextEdit,
    label: &str,
    current: Option<usize>,
    matches: usize,
) -> El {
    let count = match current {
        Some(i) => format!("{}/{matches}", i + 1),
        None if query.text.is_empty() => String::new(),
        None => "No results".to_owned(),
    };
    let input = text_input(query, t.ui())
        .key("find-input")
        .label(label)
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        .color(t.text)
        .caret(t.accent, t.selected)
        .placeholder(label, t.faint)
        .on_edit_opt(|s: &mut App| {
            if s.main == Main::Graph {
                return s.graph.find.as_mut().map(|f| &mut f.query);
            }
            let e = s.editor.as_mut()?;
            e.find.as_mut().map(|f| &mut f.query)
        })
        .on_input_change(|s: &mut App, tx: &mut Tx| s.find_changed(tx))
        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            let back = match ev.key {
                Key::Enter => ev.mods.shift,
                Key::Down => false,
                Key::Up => true,
                _ => return false,
            };
            s.find_step(back, tx);
            true
        });
    let bar = row()
        .key("find-bar")
        .w(320.0)
        .h(40.0)
        .pl(12.0)
        .pr(6.0)
        .gap(2.0)
        .items_center()
        .radius(10.0)
        .fill(if t.dark { t.panel.mix(t.text, 0.05) } else { t.bg })
        .border(1.0, t.border)
        .shadow(6.0, 20.0, rune::Color::BLACK.alpha(0.16))
        .on_press(|_: &mut App| {})
        .child(input)
        .child(
            text(count)
                .key("find-count")
                .font(t.small())
                .color(t.muted)
                .px(6.0),
        )
        .child(icon_btn(
            t,
            "find-prev",
            &icons::CHEVRON_UP,
            "Previous match (Shift+Enter)",
            false,
            |s: &mut App, tx| s.find_step(true, tx),
        ))
        .child(icon_btn(
            t,
            "find-next",
            &icons::CHEVRON_DOWN,
            "Next match (Enter)",
            false,
            |s: &mut App, tx| s.find_step(false, tx),
        ))
        .child(icon_btn(
            t,
            "find-close",
            &icons::CLOSE,
            "Close (Esc)",
            false,
            |s: &mut App, tx| s.close_find(tx),
        ));
    row()
        .key("find")
        .label(Action::Find.title())
        .w_full()
        .h(0.0)
        .pr(20.0)
        .justify_end()
        .items_start()
        .raise()
        .child(bar.mt(10.0))
}

/// White, or near-black on a light accent colour, so text on it stays readable.
fn ink_on([r, g, b]: [u8; 3]) -> rune::Color {
    let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    if luma > 150.0 {
        rune::color::hex("#1c1c1f").expect("valid")
    } else {
        rune::Color::WHITE
    }
}

/// Marks every match in the note's text, in the accent colour, the current one solid.
pub fn highlight(s: &App, t: &Theme, decor: &Rc<Decor>, spans: &mut Vec<Span>) {
    let Some((shown, Some(find))) = s.find_target() else {
        return;
    };
    let matches = find.matches(&shown.body.text, decor);
    let current = find.current(&matches);
    for (i, m) in matches.iter().enumerate() {
        spans.push(mark(s, t, m, current == Some(i)));
    }
}

/// The highlight of a match.
pub fn mark(s: &App, t: &Theme, m: &Range<usize>, current: bool) -> Span {
    let span = Span::new(m.start, m.end);
    if current {
        let ink = ink_on(crate::config::parse_hex(&s.cfg.accent).unwrap_or_default());
        span.bg(t.accent, 2.0).color(ink)
    } else {
        span.bg(t.accent.alpha(if t.dark { 0.4 } else { 0.28 }), 2.0)
            .color(t.text)
    }
}
