//! The version history panel beside the editor: the open note's saved versions, newest first.
//! Picking one previews it read-only in the editor, where it can be restored.

use rune::{Cursor, El, ScrollSpec, Tx, col, row, spacer, text};

use crate::app::App;
use crate::history::{ago, stamp};
use crate::hotkeys::Action;
use crate::theme::Theme;
use crate::ui::{icon_btn, icons};

pub const WIDTH: f32 = 272.0;

pub fn panel(s: &App, t: &Theme) -> El {
    let h = &s.history;
    let header = row()
        .key("history-header")
        .h(44.0)
        .pl(16.0)
        .pr(10.0)
        .items_center()
        .child(text("History").font(t.ui_medium()).color(t.text))
        .child(spacer())
        .child(icon_btn(
            t,
            "history-close",
            &icons::CLOSE,
            &s.cfg.hotkeys.hint("Close history", Action::History),
            false,
            |s: &mut App, _| s.toggle_history(),
        ));
    let mut list = col().key("history-list").w_full().px(8.0).pb(16.0).gap(2.0);
    let unsaved = s
        .editor
        .as_ref()
        .is_some_and(|e| e.body_dirty || e.title_dirty);
    let uncommitted = unsaved
        || s.space()
            .is_some_and(|sp| sp.git.dirty || sp.commit_due.is_some());
    list = list.child(entry(
        t,
        "rev-current".to_owned(),
        "Current version".to_owned(),
        if uncommitted {
            "Changes not in history yet".to_owned()
        } else {
            "Saved in history".to_owned()
        },
        None,
        h.selected.is_none(),
        |s: &mut App, _| s.close_preview(),
    ));
    let now = crate::note::now_secs();
    for r in &h.revs {
        let hash = r.hash.clone();
        list = list.child(entry(
            t,
            format!("rev-{}", &r.hash[..r.hash.len().min(10)]),
            ago(r.time, now),
            r.subject.clone(),
            Some(stamp(r.time)),
            h.selected.as_ref() == Some(&r.hash),
            move |s: &mut App, _| s.pick_version(&hash),
        ));
    }
    let note = if let Some(err) = &h.error {
        Some(
            text(format!("Couldn't read the history: {err}"))
                .font(t.small())
                .color(t.danger),
        )
    } else if h.revs.is_empty() && h.loading {
        Some(text("Loading…").font(t.small()).color(t.faint))
    } else if h.revs.is_empty() {
        Some(text("No earlier versions yet. Hako saves a version a little while after you stop typing.").font(t.small()).color(t.faint))
    } else {
        None
    };
    if let Some(n) = note {
        list = list.child(n.wrap().px(10.0).py(8.0));
    }
    let body = col()
        .key("history-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(list)
        .scroll(ScrollSpec::default());
    col()
        .key("history")
        .w(WIDTH)
        .h_full()
        .fill(t.panel)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
        .child(header)
        .child(body)
}

/// One version in the list: when, and what changed.
fn entry(
    t: &Theme,
    key: String,
    title: String,
    detail: String,
    help: Option<String>,
    selected: bool,
    on: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let mut e = col()
        .key(key)
        .role("button")
        .label(format!("{title}, {detail}"))
        .a11y_selected(selected)
        .w_full()
        .px(10.0)
        .py(7.0)
        .gap(2.0)
        .radius(7.0)
        .fill(if selected { t.selected } else { t.panel.alpha(0.0) })
        .hover_fill(if selected { t.selected } else { t.hover })
        .focusable(true)
        .cursor(Cursor::Pointer)
        .child(
            text(title)
                .font(t.ui())
                .color(if selected { t.text } else { t.text.alpha(0.85) })
                .truncate(),
        )
        .child(text(detail).font(t.small()).color(t.faint).truncate())
        .on_press(on);
    if let Some(h) = help {
        e = e.help(h);
    }
    e
}
