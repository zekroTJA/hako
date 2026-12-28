//! The workspace's history, in the note's place: what isn't committed yet, and every commit. A
//! click on a commit shows the files it changed, and one on a note there opens it.

use rune::{Cursor, El, ScrollSpec, Tx, col, icon, row, spacer, text};
use rune_kit::ScrollBar;

use crate::app::App;
use crate::git::{ChangeKind, Commit, FileChange, Log};
use crate::history::{ago, stamp};
use crate::hotkeys::Action;
use crate::theme::Theme;
use crate::ui::editor::COLUMN;
use crate::ui::{button, icon_btn, icons};

/// At most this many files are listed for one commit.
const MOST_FILES: usize = 200;

pub fn pane(s: &App, t: &Theme) -> El {
    let c = &s.commits;
    let mut page = col()
        .key("commits")
        .w_full()
        .max_w(COLUMN)
        .px(32.0)
        .pt(12.0)
        .pb(40.0)
        .gap(2.0);
    // The sidebar has room for only the start of it.
    let failed = s.space().and_then(|sp| sp.git.error.as_ref());
    for e in failed.into_iter().chain(&c.error) {
        page = page.child(
            text(e.clone())
                .font(t.ui())
                .color(t.danger)
                .wrap()
                .px(10.0)
                .pb(10.0),
        );
    }
    page = match &c.log {
        Some(log) => list(s, t, log, page),
        None if c.error.is_none() => page.child(note(t, "Loading…")),
        None => page,
    };
    col()
        .key("main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .child(top_bar(s, t))
        .child(
            col()
                .key("commits-scroll")
                .grow(1.0)
                .min_h(0.0)
                .w_full()
                .items_center()
                .child(page)
                .scroll(ScrollSpec::default())
                .scroll_bar_styled(rune_kit::ScrollBarStyle::from_kit(&t.kit)),
        )
}

fn top_bar(s: &App, t: &Theme) -> El {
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
            &s.cfg.hotkeys.hint("Toggle sidebar", Action::Sidebar),
            false,
            |s: &mut App, _| {
                s.cfg.sidebar_open = !s.cfg.sidebar_open;
                s.save_config();
            },
        ))
        .child(
            text("Workspace history")
                .font(t.ui_medium())
                .color(t.text)
                .ml(6.0),
        )
        .child(spacer())
        .child(icon_btn(
            t,
            "commits-close",
            &icons::CLOSE,
            "Back to the note",
            false,
            |s: &mut App, tx| s.toggle_commits(tx),
        ))
}

fn note(t: &Theme, s: &str) -> El {
    text(s.to_owned())
        .font(t.ui())
        .color(t.faint)
        .wrap()
        .px(10.0)
        .py(6.0)
}

/// A section's name, and a word on it at the right.
fn heading(t: &Theme, name: &str, detail: Option<String>) -> El {
    row()
        .w_full()
        .px(10.0)
        .pb(4.0)
        .items_center()
        .child(text(name.to_owned()).font(t.caps()).color(t.faint))
        .child(spacer())
        .children(detail.map(|d| text(d).font(t.small()).color(t.faint)))
}

fn list(s: &App, t: &Theme, log: &Log, mut page: El) -> El {
    let count = log.uncommitted.len();
    page = page.child(heading(
        t,
        "UNCOMMITTED CHANGES",
        (count > 0).then(|| format!("{count} file{}", if count == 1 { "" } else { "s" })),
    ));
    page = if count == 0 {
        page.child(note(t, "Everything is committed."))
    } else {
        page.child(files(s, t, "now", &log.uncommitted))
    };
    let pushed = log.remote.then(|| match log.unpushed.len() {
        0 => "All pushed".to_owned(),
        n => format!("{n} not pushed"),
    });
    page = page.child(heading(t, "COMMITS", pushed.filter(|_| !log.commits.is_empty())).pt(24.0));
    if log.commits.is_empty() {
        page = page.child(note(t, "No commits yet."));
    }
    let now = crate::note::now_secs();
    for c in &log.commits {
        let pushed = log.remote.then(|| !log.unpushed.contains(&c.hash));
        page = page.child(commit(s, t, c, pushed, now));
    }
    if log.more {
        page = page.child(row().pt(12.0).px(10.0).child(button(
            t,
            "commits-more",
            "Show older commits",
            false,
            |s: &mut App, _| s.older_commits(),
        )));
    }
    page
}

/// A commit, with its files below while it's open. `pushed` is `None` without a remote.
fn commit(s: &App, t: &Theme, c: &Commit, pushed: Option<bool>, now: u64) -> El {
    let open = s.commits.open.contains(&c.hash);
    let short = &c.hash[..c.hash.len().min(10)];
    let state = pushed.map(|p| if p { "Pushed" } else { "Not pushed" });
    let detail = format!("{} · {}", ago(c.time, now), c.author);
    let label = match state {
        Some(state) => format!("{}, {detail}, {state}", c.subject),
        None => format!("{}, {detail}", c.subject),
    };
    let hash = c.hash.clone();
    let head = row()
        .key(format!("commit-{short}"))
        .role("button")
        .label(label)
        .help(format!(
            "{} · {}",
            stamp(c.time),
            &short[..short.len().min(7)]
        ))
        .w_full()
        .px(10.0)
        .py(7.0)
        .gap(8.0)
        .items_center()
        .radius(7.0)
        .hover_fill(t.hover)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .child(
            icon(
                if open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT },
                12.0,
            )
            .color(t.faint),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(c.subject.clone())
                        .font(t.ui())
                        .color(t.text)
                        .truncate(),
                )
                .child(text(detail).font(t.small()).color(t.faint).truncate()),
        )
        .children(state.map(|state| {
            let pushed = pushed == Some(true);
            let color = if pushed { t.faint } else { t.accent };
            let mut tag = row()
                .h(20.0)
                .gap(4.0)
                .items_center()
                .children(pushed.then(|| icon(&icons::CHECK, 12.0).color(color)))
                .child(text(state).font(t.small()).color(color));
            if !pushed {
                tag = tag.px(7.0).radius(6.0).fill(t.selected);
            }
            tag
        }))
        .on_press(move |s: &mut App, _: &mut Tx| s.toggle_commit(&hash));
    let mut item = col()
        .key(format!("commit-item-{short}"))
        .w_full()
        .child(head);
    if open {
        let body = match s.commits.files.get(&c.hash) {
            None => note(t, "Loading…"),
            Some(Err(e)) => note(t, e).color(t.danger),
            Some(Ok(f)) if f.is_empty() => note(t, "It changed no files."),
            Some(Ok(f)) => files(s, t, short, f),
        };
        item = item.child(col().w_full().pl(20.0).pr(10.0).pb(8.0).child(body));
    }
    item
}

/// The files a commit changed; `of` keeps their keys apart from other commits'.
fn files(s: &App, t: &Theme, of: &str, changes: &[FileChange]) -> El {
    let mut list = col().w_full();
    for (i, f) in changes.iter().take(MOST_FILES).enumerate() {
        list = list.child(file(s, t, format!("file-{of}-{i}"), f));
    }
    if changes.len() > MOST_FILES {
        list = list.child(note(t, &format!("and {} more", changes.len() - MOST_FILES)));
    }
    list
}

/// A changed file. If it's a note that's still there, it shows by its title and opens on a click.
fn file(s: &App, t: &Theme, key: String, f: &FileChange) -> El {
    let (kind, color) = match f.kind {
        ChangeKind::Added => ("Added", rune::color::hex("#3fa66b").expect("valid")),
        ChangeKind::Modified => ("Modified", t.muted),
        ChangeKind::Deleted => ("Deleted", t.danger),
        ChangeKind::Renamed => ("Moved", t.accent),
    };
    let entry = s
        .space()
        .and_then(|sp| sp.ws.index_of(&f.path).map(|i| &sp.ws.notes[i]));
    let name = match entry {
        Some(n) => n.title.clone(),
        None => f.path.rsplit('/').next().unwrap_or(&f.path).to_owned(),
    };
    let path = match &f.from {
        Some(from) => format!("{from} → {}", f.path),
        None => f.path.clone(),
    };
    let line = row()
        .key(key)
        .w_full()
        .h(28.0)
        .px(10.0)
        .gap(10.0)
        .items_center()
        .radius(6.0)
        .child(text(kind).font(t.small()).color(color).w(52.0))
        .child(
            text(name.clone())
                .font(t.ui())
                .color(if entry.is_some() { t.text } else { t.muted })
                .truncate(),
        )
        .child(
            text(path.clone())
                .font(t.small())
                .color(t.faint)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    if entry.is_none() {
        return line;
    }
    let rel = f.path.clone();
    line.role("button")
        .label(format!("{kind}: {name}, {path}"))
        .hover_fill(t.hover)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| s.open_note(&rel, tx))
}
