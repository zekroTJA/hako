//! The chat, in the note's place: the conversation, the field for the next question with the
//! workspaces it's about, and the dialog to pick a model.

use rune::{El, ScrollSpec, TextStyle, Tx, col, el, icon, row, spacer, text, text_input};
use rune_kit::{Markdown, ScrollBar};

use crate::app::{App, Confirm, Overlay};
use crate::chat::agent::{Step, Turn, link_citations};
use crate::chat::download::Progress;
use crate::chat::engine;
use crate::chat::models::{MODELS, Model, size_label};
use crate::chat::online::{ONLINE, Online, Provider};
use crate::chat::write::{Change, State};
use crate::chat::{Pick, Run, Stage};
use crate::hotkeys::Action;
use crate::theme::Theme;
use crate::ui::editor::COLUMN;
use crate::ui::{button, card, dialogs, icon_btn, icons, space_badge};

pub fn pane(s: &App, t: &Theme) -> El {
    let pane = col()
        .key("main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .child(top_bar(s, t));
    let c = &s.chat;
    let body = if c.turns.is_empty() && c.run.is_none() {
        start(s, t)
    } else {
        conversation(s, t)
    };
    pane.child(body).child(composer(s, t))
}

fn hint(t: &Theme, s: &str) -> El {
    text(s.to_owned()).font(t.ui()).color(t.muted).wrap()
}

fn empty(t: &Theme) -> El {
    col()
        .key("chat-start")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .center()
        .px(24.0)
        .gap(10.0)
        .child(
            text("Ask your notes")
                .font(TextStyle::new(24.0, 680.0).lh(32.0).tracking(-0.3))
                .color(t.text),
        )
}

/// Before the first question: a short word on what this is, and the models until there's one.
fn start(s: &App, t: &Theme) -> El {
    if let Some(Pick::Online(_)) = s.chat_model().filter(|_| s.chat_ready()) {
        // The field for the question has the warning above it.
        return empty(t);
    }
    if !engine::AVAILABLE {
        return empty(t).child(hint(t, NO_LOCAL)).child(online_button(t));
    }
    let page = empty(t).child(hint(
        t,
        "The model runs on this computer. Your notes never leave it.",
    ));
    if s.chat_ready() {
        return page;
    }
    if let Some(d) = download(s, t) {
        return page.child(d);
    }
    page.child(
        col()
            .key("chat-models")
            .mt(14.0)
            .w_full()
            .max_w(480.0)
            .padding(6.0)
            .gap(2.0)
            .radius(12.0)
            .border(1.0, t.border)
            .children(MODELS.iter().map(|m| model_row(s, t, m))),
    )
    .child(online_button(t))
}

const NO_LOCAL: &str =
    "Models can't run on ARM64 Windows yet, so only online ones can be used here.";

fn online_button(t: &Theme) -> El {
    row()
        .key("chat-online")
        .role("button")
        .label("Use an online model")
        .h(28.0)
        .px(10.0)
        .items_center()
        .radius(7.0)
        .hover_fill(t.hover)
        .focusable(true)
        .child(
            text("Use an online model instead (not private)")
                .font(t.small())
                .color(t.muted),
        )
        .on_press(|s: &mut App, _: &mut Tx| s.overlay = Overlay::Models)
}

fn top_bar(s: &App, t: &Theme) -> El {
    let keys = &s.cfg.hotkeys;
    let mut bar = row()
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
        .child(text("Chat").font(t.ui_medium()).color(t.text).ml(6.0))
        .child(spacer());
    // First, so that no other button moves under the pointer when it goes.
    if s.chat.loaded {
        bar = bar.child(icon_btn(
            t,
            "chat-unload",
            &icons::EJECT,
            "Unload the model to free its memory",
            false,
            |s: &mut App, _| s.unload_model(),
        ));
    }
    if !s.chat.turns.is_empty() || s.chat.run.is_some() {
        bar = bar.child(icon_btn(
            t,
            "chat-new",
            &icons::PLUS,
            "New chat",
            false,
            |s: &mut App, tx| s.new_chat(tx),
        ));
    }
    let model = s.chat_model();
    let name = model.map_or("Choose a model", Pick::name);
    let online = model.and_then(Pick::provider).is_some();
    let bar = bar.child(
        row()
            .key("chat-model")
            .role("button")
            .label("Choose a model")
            .h(28.0)
            .px(10.0)
            .gap(5.0)
            .items_center()
            .radius(7.0)
            .hover_fill(t.hover)
            .focusable(true)
            .children(online.then(|| icon(&icons::WARNING, 14.0).color(t.danger)))
            .child(text(name).font(t.ui()).color(t.muted))
            .child(icon(&icons::CHEVRON_DOWN, 12.0).color(t.faint))
            .on_press(|s: &mut App, _: &mut Tx| s.overlay = Overlay::Models),
    );
    bar.child(write_switch(s, t))
}

/// Whether the model may write notes.
fn write_switch(s: &App, t: &Theme) -> El {
    let on = s.chat.writing;
    let side = |write: bool| {
        let (glyph, name) =
            if write { (&icons::PENCIL, "Write") } else { (&icons::EYE, "Read-only") };
        let mut side = row().h(24.0).px(8.0).gap(5.0).items_center().radius(6.0);
        let mut color = t.faint;
        if write == on {
            side = side.fill(if write { t.accent } else { t.bg });
            color = if write { rune::Color::WHITE } else { t.text };
        }
        side.child(icon(glyph, 14.0).color(color))
            .child(text(name).font(t.small()).color(color))
    };
    let help = if on {
        "The chat can create and change notes. Click to only let it read them."
    } else {
        "The chat can't change your notes. Click to let it write."
    };
    row()
        .key("chat-write")
        .role("switch")
        .label("Let the chat write notes")
        .help(help)
        .a11y_selected(on)
        .ml(4.0)
        .padding(2.0)
        .items_center()
        .radius(8.0)
        .fill(t.hover)
        .focusable(true)
        .child(side(false))
        .child(side(true))
        .on_press(|s: &mut App, _: &mut Tx| s.chat.writing = !s.chat.writing)
}

fn conversation(s: &App, t: &Theme) -> El {
    let mut list = col()
        .key("chat-turns")
        .w_full()
        .max_w(COLUMN)
        .px(48.0)
        .pt(20.0)
        .pb(32.0)
        .gap(22.0);
    for (i, turn) in s.chat.turns.iter().enumerate() {
        list = list.child(question(t, i, &turn.question));
        list = list.child(answer(s, t, i, turn));
    }
    if let Some(run) = &s.chat.run {
        let i = s.chat.turns.len();
        list = list.child(question(t, i, &run.question));
        list = list.child(progress(s, t, i, run));
    }
    col()
        .key("chat-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .child(list)
        .scroll(ScrollSpec::stick_bottom())
        .scroll_bar_styled(rune_kit::ScrollBarStyle::from_kit(&t.kit).always_visible())
}

fn question(t: &Theme, i: usize, q: &str) -> El {
    row()
        .key(format!("chat-q-{i}"))
        .w_full()
        .child(spacer())
        .child(
            col()
                .max_w(460.0)
                .px(14.0)
                .py(9.0)
                .radius(14.0)
                .fill(t.hover)
                .child(
                    text(q.to_owned())
                        .font(t.prose)
                        .color(t.text)
                        .wrap()
                        .selectable(true),
                ),
        )
}

fn markdown(t: &Theme, key: String, source: String, streaming: bool) -> El {
    Markdown::new(source)
        .key(key)
        .streaming(streaming)
        .streaming_motion(false)
        .selectable(true)
        .on_link_tx(
            |s: &mut App, url: &str, tx: &mut Tx| match url.strip_prefix("hako:") {
                Some(n) => s.open_source(n.parse().unwrap_or(0), tx),
                None => {
                    if let Err(e) = tx.open_url(url) {
                        s.toast(format!("Couldn't open the link: {e}"), true);
                    }
                }
            },
        )
        .style(rune_kit::MarkdownStyle::from_kit(&t.kit).body_font(t.prose))
        .build(&t.kit)
}

fn answer(s: &App, t: &Theme, i: usize, turn: &Turn) -> El {
    let (linked, cited) = link_citations(&turn.answer, s.chat.sources.len());
    let mut out = col()
        .key(format!("chat-a-{i}"))
        .w_full()
        .gap(10.0)
        .child(markdown(t, format!("chat-md-{i}"), linked, false));
    if !cited.is_empty() {
        let mut list = row().key(format!("chat-src-{i}")).flex_wrap().gap(6.0);
        for n in cited {
            let source = &s.chat.sources[n - 1];
            list = list.child(
                row()
                    .key(format!("chat-source-{i}-{n}"))
                    .role("button")
                    .label(format!("Open {}", source.title))
                    .help(format!("{} · {}", source.space, source.rel))
                    .h(26.0)
                    .px(9.0)
                    .gap(5.0)
                    .items_center()
                    .radius(8.0)
                    .border(1.0, t.border)
                    .hover_fill(t.hover)
                    .focusable(true)
                    .child(text(n.to_string()).font(t.small()).color(t.accent))
                    .child(
                        text(source.title.clone())
                            .font(t.small())
                            .color(t.muted)
                            .truncate(),
                    )
                    .on_press(move |s: &mut App, tx: &mut Tx| s.open_source(n, tx)),
            );
        }
        out = out.child(list);
    }
    for (n, c) in turn.changes.iter().enumerate() {
        out = out.child(change(t, i, n, c));
    }
    for r in &turn.remarks {
        out = out.child(text(r.clone()).font(t.small()).color(t.faint).wrap());
    }
    out
}

/// A note written for answer `i`, with the button to take it back.
fn change(t: &Theme, i: usize, n: usize, c: &Change) -> El {
    let doing = match (&c.state, c.new) {
        (State::Failed(e), _) => {
            return text(format!("“{}” wasn't saved: {e}.", c.title))
                .key(format!("chat-change-{i}-{n}"))
                .font(t.ui())
                .color(t.danger)
                .wrap();
        }
        (State::Undone, _) => "Undone",
        (_, true) => "Created",
        (_, false) => "Changed",
    };
    let undone = c.state == State::Undone;
    let mut card = row()
        .key(format!("chat-change-{i}-{n}"))
        .min_w(0.0)
        .h(32.0)
        .px(10.0)
        .gap(7.0)
        .items_center()
        .radius(8.0)
        .border(1.0, t.border)
        .child(icon(&icons::NOTE, 15.0).color(if undone { t.faint } else { t.accent }))
        .child(text(doing).font(t.ui()).color(t.muted))
        .child(
            text(c.title.clone())
                .font(t.ui_medium())
                .color(if undone { t.faint } else { t.text })
                .truncate(),
        );
    // There's nothing to open once a new note is gone again.
    if !(undone && c.new) {
        card = card
            .role("button")
            .label(format!("Open {}", c.title))
            .hover_fill(t.hover)
            .focusable(true)
            .on_press(move |s: &mut App, tx: &mut Tx| s.open_change(i, n, tx));
    }
    let mut line = row().w_full().gap(6.0).items_center().child(card);
    if c.state == State::Saved {
        line = line.child(
            row()
                .key(format!("chat-undo-{i}-{n}"))
                .role("button")
                .label(format!("Undo writing {}", c.title))
                .h(32.0)
                .px(10.0)
                .items_center()
                .radius(8.0)
                .hover_fill(t.hover)
                .focusable(true)
                .child(text("Undo").font(t.ui()).color(t.muted))
                .on_press(move |s: &mut App, tx: &mut Tx| s.undo_change(i, n, tx)),
        );
    }
    line
}

/// The answer as it's written, or what the model is doing until then.
fn progress(s: &App, t: &Theme, i: usize, run: &Run) -> El {
    let out = col().key(format!("chat-a-{i}")).w_full();
    let percent = |f: f32| (f * 100.0).round();
    let doing = match &run.stage {
        // Its notes aren't numbered here yet, so citations get their links at the end.
        Stage::Step(Step::Answer(a)) => {
            return out.child(markdown(t, format!("chat-md-{i}"), a.clone(), true));
        }
        _ if run.stopping => "Stopping…".to_owned(),
        Stage::Loading(f) => {
            let name = s.chat_model().map_or("the model", Pick::name);
            format!("Loading {name}… {}%", percent(*f))
        }
        Stage::Step(Step::Reading(f)) => format!("Reading… {}%", percent(*f)),
        Stage::Step(Step::Lookup(what)) => format!("{what}…"),
        Stage::Step(Step::Thinking) => "Thinking…".to_owned(),
    };
    out.child(text(doing).key("chat-doing").font(t.ui()).color(t.faint))
}

fn composer(s: &App, t: &Theme) -> El {
    let ready = s.chat_ready();
    let placeholder = if ready {
        if s.chat.writing {
            "Ask about your notes, or have one written…"
        } else {
            "Ask about your notes…"
        }
    } else if s.chat.download.is_some() {
        "You can ask as soon as the model is here"
    } else {
        "Choose a model to start"
    };
    let Some(input) = &s.chat.input else {
        return el();
    };
    let mut column = col()
        .key("composer")
        .w_full()
        .max_w(COLUMN)
        .px(48.0)
        .pb(20.0)
        .gap(8.0);
    if let Some(e) = &s.chat.error {
        column = column.child(
            text(e.clone())
                .key("chat-error")
                .font(t.ui())
                .color(t.danger)
                .wrap(),
        );
    }
    // Before the first question the start page shows the download.
    if !s.chat.turns.is_empty() || s.chat.run.is_some() {
        column = column.children(download(s, t));
    }
    if let Some(p) = s.chat_model().and_then(Pick::provider) {
        column = column.child(
            row()
                .key("chat-not-private")
                .w_full()
                .gap(6.0)
                .items_center()
                .child(icon(&icons::WARNING, 14.0).color(t.danger))
                .child(
                    text(format!(
                        "Not private: your questions and parts of your notes are sent to {}.",
                        p.company()
                    ))
                    .font(t.small())
                    .color(t.muted)
                    .wrap()
                    .min_w(0.0),
                ),
        );
    }
    let field = text_input(input, t.prose)
        .key("chat-input")
        .label("Ask about your notes")
        .w_full()
        .color(t.text)
        .caret(t.accent, t.selected)
        .placeholder(placeholder, t.faint)
        .on_edit(|s: &mut App| s.chat.input_mut())
        .on_submit(|s: &mut App, tx: &mut Tx| s.ask_chat(tx));
    let mut below = row().w_full().gap(6.0).items_end();
    let mut spaces = row()
        .key("chat-spaces")
        .grow(1.0)
        .min_w(0.0)
        .flex_wrap()
        .gap(6.0);
    for i in 0..s.spaces.len() {
        spaces = spaces.child(space_chip(s, t, i));
    }
    below = below.child(spaces);
    let running = s.chat.run.is_some();
    let can = running || (ready && !s.chat.text().is_empty());
    let label = if running { "Stop" } else { "Send (Enter)" };
    below = below.child(
        row()
            .key("chat-send")
            .role("button")
            .label(label)
            .help(label)
            .size(28.0, 28.0)
            .center()
            .radius(14.0)
            .fill(if can { t.accent } else { t.hover })
            .focusable(true)
            .child(
                icon(if running { &icons::STOP } else { &icons::SEND }, 15.0).color(if can {
                    rune::Color::WHITE
                } else {
                    t.faint
                }),
            )
            .on_press(|s: &mut App, tx: &mut Tx| {
                if s.chat.run.is_some() {
                    s.stop_chat();
                } else {
                    s.ask_chat(tx);
                }
            }),
    );
    column = column.child(
        col()
            .w_full()
            .padding(12.0)
            .gap(10.0)
            .radius(14.0)
            .border(1.0, t.border)
            .fill(if t.dark { t.panel } else { t.bg })
            .child(
                col()
                    .key("chat-field")
                    .w_full()
                    .max_h(180.0)
                    .child(field)
                    .scroll(ScrollSpec::default()),
            )
            .child(below),
    );
    col().w_full().items_center().child(column)
}

/// A workspace that can be used for the answers, or left out.
fn space_chip(s: &App, t: &Theme, i: usize) -> El {
    let sp = &s.spaces[i];
    let on = s.chat_uses(i);
    let name = sp.name().to_owned();
    row()
        .key(format!("chat-space-{i}"))
        .role("checkbox")
        .label(name.clone())
        .help(if on { "Leave these notes out" } else { "Use these notes" })
        .a11y_selected(on)
        .h(28.0)
        .pl(5.0)
        .pr(9.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .fill(if on { t.selected } else { t.bg.alpha(0.0) })
        .hover_fill(if on { t.selected } else { t.hover })
        .border(1.0, if on { t.accent.alpha(0.45) } else { t.border })
        .focusable(true)
        .child(space_badge(sp, t, 18.0, 5.0, on))
        .child(
            text(name)
                .font(t.small())
                .color(if on { t.text } else { t.faint })
                .truncate(),
        )
        .on_press(move |s: &mut App, _: &mut Tx| s.toggle_chat_space(i))
}

/// The model being downloaded, or why that didn't work.
fn download(s: &App, t: &Theme) -> Option<El> {
    let d = s.chat.download.as_ref()?;
    let m = d.model;
    let line = match &d.state {
        Progress::Loaded(n) => format!(
            "Downloading {} · {} of {}",
            m.name,
            size_label(*n),
            size_label(m.size)
        ),
        Progress::Verifying | Progress::Done => format!("Checking {}…", m.name),
        Progress::Failed(e) => e.clone(),
    };
    let failed = matches!(d.state, Progress::Failed(_));
    let mut head = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(
            text(line)
                .font(t.ui())
                .color(if failed { t.danger } else { t.text })
                .wrap()
                .min_w(0.0),
        )
        .child(spacer());
    if failed {
        head = head.child(button(
            t,
            "chat-retry",
            "Try again",
            false,
            |s: &mut App, _| {
                if let Some(m) = s.chat.download.as_ref().map(|d| d.model) {
                    s.pick_model(m);
                }
            },
        ));
    }
    head = head.child(button(
        t,
        "chat-cancel",
        "Cancel",
        false,
        |s: &mut App, _| {
            s.chat.download = None;
        },
    ));
    let mut out = col()
        .key("chat-download")
        .w_full()
        .max_w(480.0)
        .mt(14.0)
        .gap(10.0)
        .child(head);
    if !failed {
        const WIDTH: f32 = 480.0;
        out = out.child(
            row()
                .w_full()
                .h(4.0)
                .radius(2.0)
                .clip_rounded(2.0)
                .fill(t.hover)
                .child(el().h(4.0).w(WIDTH * d.fraction()).fill(t.accent)),
        );
    }
    Some(out)
}

fn model_row(s: &App, t: &Theme, m: &'static Model) -> El {
    let here = s.chat.ready.contains(&m.id);
    let picked = s.chat_model() == Some(Pick::Local(m)) && here;
    let mut detail = m.detail.to_owned();
    if let Some(memory) = s.chat.memory {
        if memory < m.memory {
            detail = format!(
                "Needs {} GB of memory, this computer has {memory}",
                m.memory
            );
        } else if m == Model::suggested(memory) {
            detail += " · Suggested for this computer";
        }
    }
    let mut r = row()
        .key(format!("model-{}", m.id))
        .role("button")
        .label(m.name)
        .a11y_selected(picked)
        .w_full()
        .min_h(50.0)
        .px(12.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .fill(if picked { t.selected } else { t.bg.alpha(0.0) })
        .hover_fill(if picked { t.selected } else { t.hover })
        .focusable(true)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(m.name).font(t.ui_medium()).color(t.text))
                .child(text(detail).font(t.small()).color(t.faint).truncate()),
        )
        .child(
            text(if here {
                "Downloaded".to_owned()
            } else {
                format!("Download {}", size_label(m.size))
            })
            .font(t.small())
            .color(if here { t.faint } else { t.accent }),
        )
        .on_press(move |s: &mut App, _: &mut Tx| s.pick_model(m));
    if here {
        r = r.child(icon_btn(
            t,
            &format!("model-delete-{}", m.id),
            &icons::TRASH,
            "Delete the downloaded model",
            false,
            move |s: &mut App, _| s.overlay = Overlay::Confirm(Confirm::DeleteModel(m.id)),
        ));
    }
    r
}

/// An online model in the dialog.
fn online_row(s: &App, t: &Theme, m: &'static Online) -> El {
    let allowed = s.chat_allows(m.provider);
    let picked = s.chat_model() == Some(Pick::Online(m)) && allowed;
    let mut r = row()
        .key(format!("model-{}", m.id))
        .role("button")
        .label(m.name)
        .a11y_selected(picked)
        .w_full()
        .min_h(34.0)
        .px(12.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .fill(if picked { t.selected } else { t.bg.alpha(0.0) })
        .hover_fill(if picked { t.selected } else { t.hover })
        .focusable(true)
        .child(text(m.name).font(t.ui_medium()).color(t.text))
        .child(
            text(m.detail)
                .font(t.small())
                .color(t.faint)
                .truncate()
                .min_w(0.0),
        )
        .child(spacer())
        .on_press(move |s: &mut App, tx: &mut Tx| s.pick_online(m, tx));
    if !allowed {
        r = r.child(text("Needs an API key").font(t.small()).color(t.accent));
    }
    r
}

/// A provider's models, with a button for its key once there is one.
fn provider(s: &App, t: &Theme, p: Provider) -> El {
    let mut models = ONLINE.iter().filter(|m| m.provider == p).peekable();
    let first = models.peek().copied();
    let mut head = row()
        .w_full()
        .h(28.0)
        .mt(4.0)
        .pl(12.0)
        .items_center()
        .child(
            text(format!("{} from {}", p.product(), p.company()))
                .font(t.small())
                .color(t.muted),
        )
        .child(spacer());
    if let Some(m) = first.filter(|_| s.chat_allows(p)) {
        head = head.child(icon_btn(
            t,
            &format!("provider-key-{}", p.id()),
            &icons::KEY,
            "Change or remove the API key",
            false,
            move |s: &mut App, tx| s.ask_for_key(m, tx),
        ));
    }
    col()
        .w_full()
        .child(head)
        .children(models.map(|m| online_row(s, t, m)))
}

/// The dialog to pick a model.
pub fn models(s: &App, t: &Theme) -> El {
    let note = |s: &'static str| text(s).font(t.small()).color(t.muted).wrap().min_w(0.0);
    let mut list = col()
        .key("models-list")
        .w_full()
        .min_h(0.0)
        .max_h(560.0)
        .px(22.0)
        .pb(18.0)
        .gap(2.0)
        .child(dialogs::section(t, "On this computer"));
    if engine::AVAILABLE {
        list = list
            .child(
                note(
                    "Private: your notes never leave it. Larger models answer better, but slower.",
                )
                .mb(6.0),
            )
            .children(MODELS.iter().map(|m| model_row(s, t, m)));
    } else {
        list = list.child(note(NO_LOCAL));
    }
    list = list
        .child(dialogs::section(t, "Online"))
        .child(
            row()
                .w_full()
                .gap(6.0)
                .child(icon(&icons::WARNING, 14.0).color(t.danger))
                .child(note(
                    "Not private: your questions and parts of your notes are sent to the provider. \
                     Only models on this computer keep them private.",
                )
                .grow(1.0)),
        )
        .children(Provider::ALL.map(|p| provider(s, t, p)));
    card(t, "models-dialog", 500.0).child(
        col()
            .w_full()
            .child(
                col()
                    .w_full()
                    .px(22.0)
                    .pt(18.0)
                    .child(dialogs::header(t, "Choose a model")),
            )
            .child(
                list.scroll(ScrollSpec::default())
                    .scroll_bar_styled(rune_kit::ScrollBarStyle::from_kit(&t.kit)),
            ),
    )
}

/// A link to one of a provider's pages.
fn link(t: &Theme, key: &str, label: String, url: &'static str) -> El {
    row()
        .key(key)
        .role("link")
        .label(label.clone())
        .focusable(true)
        .cursor(rune::Cursor::Pointer)
        .child(text(label).font(t.small()).color(t.accent))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if let Err(e) = tx.open_url(url) {
                s.toast(format!("Couldn't open the link: {e}"), true);
            }
        })
}

/// What's sent when a model of `p` is used, before anything is.
fn warning(t: &Theme, p: Provider) -> El {
    let line = |s: String| text(s).font(t.ui()).color(t.text).wrap().min_w(0.0);
    let company = p.company();
    let mut out = col()
        .key("online-warning")
        .w_full()
        .padding(14.0)
        .gap(8.0)
        .radius(10.0)
        .border(1.0, t.danger.alpha(0.5))
        .fill(t.danger.alpha(0.08))
        .child(
            row()
                .gap(7.0)
                .items_center()
                .child(icon(&icons::WARNING, 16.0).color(t.danger))
                .child(
                    text("This is not private")
                        .font(t.ui_medium())
                        .color(t.text),
                ),
        )
        .child(line(format!(
            "Only models on this computer keep your notes private. With this one, these are sent \
             over the internet to {company}:"
        )));
    for what in [
        "your questions, and its earlier answers in this chat",
        "titles and contents of notes in the workspaces selected for the chat",
        "the text of web pages you link",
    ] {
        out = out.child(
            row()
                .w_full()
                .gap(7.0)
                .child(text("•").font(t.ui()).color(t.text))
                .child(line(what.to_owned()).grow(1.0)),
        );
    }
    if p == Provider::Google {
        out = out.child(line(
            "On Google's free tier, people may read it and Google may use it to improve its \
             products. Google itself advises against sending anything personal there."
                .to_owned(),
        ));
    }
    out.child(line(format!(
        "{company} decides how long it's kept and who may see it. Hako can't take it back."
    )))
    .child(link(
        t,
        "online-privacy",
        format!("How {company} handles data"),
        p.privacy_page(),
    ))
}

/// The dialog before a provider's models are used for the first time, and to change its key.
pub fn online(s: &App, t: &Theme, m: &'static Online) -> El {
    let p = m.provider;
    let known = s.chat_allows(p);
    let title = if known {
        format!("API key for {}", p.product())
    } else {
        format!("Use {}?", m.name)
    };
    let saving = s.chat.key_saving.is_some();
    let field = dialogs::field(
        t,
        "online-key",
        "API key",
        &s.chat.key,
        if known { "New API key" } else { "API key" },
        |s: &mut App| &mut s.chat.key,
    )
    .on_submit(|s: &mut App, _: &mut Tx| s.save_key());
    let mut body = col()
        .w_full()
        .padding(22.0)
        .gap(12.0)
        .child(dialogs::header(t, &title))
        .child(warning(t, p))
        .child(field);
    if let Some(e) = &s.chat.key_error {
        body = body.child(
            text(e.clone())
                .key("online-error")
                .font(t.ui())
                .color(t.danger)
                .wrap(),
        );
    }
    let mut buttons = row().w_full().mt(4.0).gap(8.0);
    if known {
        buttons = buttons.child(button(
            t,
            "online-remove",
            "Remove key…",
            false,
            move |s: &mut App, _| s.overlay = Overlay::Confirm(Confirm::ForgetProvider(p)),
        ));
    }
    let action = match (saving, known) {
        (true, _) => "Saving…",
        (_, true) => "Save key",
        _ => "Agree and use it",
    };
    card(t, "online-dialog", 460.0).child(
        body.child(
            row()
                .w_full()
                .gap(12.0)
                .child(
                    text(format!(
                        "Kept in this computer's keychain. {} may bill its use, separately from any \
                         {} subscription.",
                        p.company(),
                        p.product()
                    ))
                    .font(t.small())
                    .color(t.faint)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
                )
                .child(link(
                    t,
                    "online-get-key",
                    "Get a key".to_owned(),
                    p.keys_page(),
                )),
        )
        .child(
            buttons
                .child(spacer())
                .child(button(
                    t,
                    "online-cancel",
                    "Cancel",
                    false,
                    |s: &mut App, _| s.cancel_overlay(),
                ))
                .child(button(t, "online-agree", action, true, |s: &mut App, _| {
                    s.save_key()
                })),
        ),
    )
}
