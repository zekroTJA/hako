//! Named scenes for headless snapshots (`--scene demo`): a sample workspace in a temp folder.

use std::fs;
use std::path::{Path, PathBuf};

use crate::app::{AddMode, App, Main, Overlay, SettingsPage};
use crate::config::{Config, ThemeMode};

/// A scene's name and the function that sets it up.
pub type Scene = (&'static str, fn(&mut App));

pub const SCENES: &[Scene] = &[
    ("demo", |s| demo(s, false)),
    ("dark", |s| {
        demo(s, false);
        s.cfg.theme = ThemeMode::Dark;
    }),
    ("editing", |s| {
        demo(s, false);
        if let Some(e) = &mut s.editor {
            let at = e.body.text.find("plain markdown").unwrap_or(0) + 3;
            e.body.set_caret(at);
            e.body.focused = true;
        }
    }),
    ("raw", |s| {
        demo(s, false);
        s.cfg.raw_editor = true;
    }),
    ("search", |s| {
        demo(s, false);
        s.search.query = rune::TextEdit::new("gardn");
        s.search.query.focused = true;
        s.run_search();
        s.overlay = Overlay::Search;
    }),
    ("graph", |s| {
        demo(s, false);
        s.main = Main::Graph;
    }),
    ("settings", |s| {
        demo(s, false);
        s.open_settings();
    }),
    ("hotkeys", |s| {
        demo(s, false);
        s.open_settings();
        s.show_settings_page(SettingsPage::Hotkeys);
    }),
    ("space-settings", |s| {
        demo(s, false);
        if let Some(root) = s.space().map(|sp| sp.ws.root.clone()) {
            s.open_space_settings(&root);
        }
    }),
    ("add", |s| {
        demo(s, false);
        s.overlay = Overlay::Add {
            mode: AddMode::Clone,
        };
    }),
    ("welcome", |s| {
        s.persist = false;
        s.spaces.clear();
        s.active = None;
        s.editor = None;
    }),
    ("two", |s| demo(s, true)),
    ("complete", |s| {
        demo(s, false);
        if let Some(e) = &mut s.editor {
            let end = e.body.text.find('\n').unwrap_or(e.body.text.len());
            e.body.set_caret(end);
            e.body.insert("\nSee also [[gar");
            e.body.focused = true;
        }
        s.update_complete();
    }),
    ("related", |s| {
        demo(s, false);
        let ws = &mut s.spaces[0].ws;
        for (rel, to) in [
            ("welcome-to-hako.md", &["Ideas", "Not written yet"][..]),
            ("notes/ideas.md", &["Reading List"][..]),
            ("notes/reading-list.md", &["Welcome to Hako"][..]),
        ] {
            let i = ws.index_of(rel).expect("demo note");
            let n = ws.notes[i].clone();
            let to: Vec<String> = to.iter().map(|t| (*t).to_owned()).collect();
            let _ = ws.save_note(i, &n.title, &n.tags, &to, &n.body);
        }
        s.activate(0, None);
    }),
    ("code", |s| {
        demo(s, false);
        s.cfg.theme = crate::config::ThemeMode::Dark;
        if let Some(e) = &mut s.editor {
            e.body = rune::TextEdit::new(CODE);
        }
    }),
    ("tasks", |s| {
        demo(s, false);
        if let Some(e) = &mut s.editor {
            e.body = rune::TextEdit::new(TASKS);
        }
    }),
    ("table", |s| {
        demo(s, false);
        if let Some(e) = &mut s.editor {
            e.body = rune::TextEdit::new(TABLE);
        }
    }),
    ("images", |s| {
        demo(s, false);
        for (name, w, h, color) in [
            ("tall", 900, 1200, "#8f7ff5"),
            ("wide", 1600, 900, "#4fb3a9"),
            ("small", 120, 80, "#e0705a"),
        ] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><rect width="{w}" height="{h}" fill="{color}"/><circle cx="50%" cy="50%" r="30" fill="white"/></svg>"#
            );
            let _ = fs::write(dir("Personal").join(format!("{name}.svg")), svg);
        }
        if let Some(e) = &mut s.editor {
            e.body = rune::TextEdit::new(IMAGES);
        }
        s.refresh_embeds();
    }),
    ("spoilers", |s| {
        demo(s, false);
        if let Some(e) = &mut s.editor {
            e.body = rune::TextEdit::new(SPOILERS);
        }
        s.refresh_embeds();
    }),
    ("login", |s| {
        demo(s, false);
        let root = s.spaces[0].ws.root.clone();
        s.login.origin = Some("https://git.example.com".to_owned());
        s.login.user = rune::TextEdit::new("me");
        s.overlay = Overlay::Login(root);
    }),
    ("update", |s| {
        demo(s, false);
        s.updates.found(
            Ok(Some(crate::update::Release {
                version: "99.0.0".into(),
                url: "https://github.com/zekroTJA/hako/releases/latest".into(),
            })),
            true,
        );
    }),
    ("history", history),
    ("commits", commits),
    ("chat", |s| {
        demo(s, false);
        s.show_chat();
        s.chat.ready.clear();
        s.chat.memory = Some(16);
    }),
    ("chat-answers", chat_answers),
    ("chat-dark", |s| {
        chat_answers(s);
        s.cfg.theme = ThemeMode::Dark;
    }),
    ("chat-write", chat_write),
    ("chat-online", |s| {
        chat_answers(s);
        s.cfg.chat_online = vec!["anthropic".to_owned()];
        s.cfg.chat_model = Some("claude-opus-5-6".to_owned());
    }),
    ("chat-online-key", |s| {
        chat_answers(s);
        s.overlay = Overlay::Online(&crate::chat::online::ONLINE[0]);
    }),
    ("chat-models", |s| {
        chat_answers(s);
        s.overlay = Overlay::Models;
    }),
];

/// Images side by side: sharing a row, with a small one, with a set width, wrapping, in text.
const IMAGES: &str = "Two images\n![](tall.svg) ![](wide.svg)\nWith a small one\n\
![](small.svg) ![](wide.svg)\nOne with a set width\n![](wide.svg|400) ![](tall.svg)\nMany\n\
![](tall.svg)![](tall.svg)![](tall.svg)![](wide.svg)![](wide.svg)![](wide.svg)\n\
In ![](small.svg) text ![](small.svg) and ![](gone.png) more\n![](small.svg)\nThe end\n";

/// Spoilers: plain, styled, wrapping, over two lines, in other blocks, and images.
const SPOILERS: &str = "The killer is ||the butler||, not a || b || c\nStyled ||some **bold**, *italic*, \
~~struck~~ and `code` 🎉 with [[Garden Planning]] and https://example.com|| end\n\n\
A longer one ||that has enough text in it to wrap onto a second line, since a spoiler can be \
any length and is covered on each of its rows||.\n||first line\nsecond line||\n\n## A ||heading|| too\n\n\
- item ||one||\n- [x] done ||two||\n\n> quoted ||three||\n\n\
||![Garden map](.assets/garden-map.svg)||\nand ![](.assets/garden-map.svg|200) beside ||![](.assets/garden-map.svg|200)||\nThe end\n";

/// Code blocks with and without a language, below text, a blank line, a list item and a quote.
const CODE: &str = "this is some text\n```\nthis is a code block\n```\nthis is some more text\n\n\
```\nbelow a blank line\nwith two lines\n```\n\nA longer paragraph that wraps onto a second line, so that \
the space above the block has to come after its last row.\n```rust\nfn main() {}\n```\n\n\
- a list item that is long enough to wrap onto a second line, whose rows hang under the text\n\
  ```\n  in a list\n  ```\n- another list item that is long enough to wrap onto a second line, as \
the one above did\n\n> quoted\n> ```\n> in a quote\n> ```\n\nempty\n```\n```\nend\n```\none\n```\n```sh\ntwo\n```\nlast\n";

/// Checkboxes beside the other kinds of list item, nested and wrapped.
const TASKS: &str = "Some text\n- [ ] an open task\n- [x] a finished task\n- a bullet\n  \
- [ ] a nested task that is long enough to wrap onto a second line, which hangs under the text\n\
1. [ ] a numbered task\n2. a number\n\n> - [x] in a quote\n\nMore text\nand a line\n";

/// Tables: aligned columns with styled cells, a wide one that wraps, and one in a quote.
const TABLE: &str = "Text right above\n\n| Item | Amount | Where |\n|------|-----:|:---:|\n\
| **Seeds** | 24 | [[Garden Planning\\|the plan]] |\n| Soil | 60 | `a \\| b` |\n| ~~Tools~~ |  | one<br>two |\n\n\
Text between\n\n| Short | Long |\n|---|---|\n| a | A cell with enough text in it to wrap onto a \
second line, since the table can't be wider than the note |\n| b | https://example.com |\n\n\
> | in | a quote |\n> |---|---|\n\nThe end\n";

/// Two answers in the chat, about two of three workspaces, and a question being worked on.
fn chat_answers(s: &mut App) {
    use crate::chat::agent::{Source, Turn};
    demo(s, true);
    s.show_chat();
    s.toggle_chat_space(2);
    s.chat.memory = Some(16);
    s.chat.ready = vec!["qwen3.5-4b", "qwen3.5-9b"];
    s.cfg.chat_model = Some("qwen3.5-9b".to_owned());
    let source = |rel: &str, title: &str| Source {
        root: dir("Personal"),
        space: "Personal".to_owned(),
        rel: rel.to_owned(),
        title: title.to_owned(),
    };
    s.chat.sources = vec![
        source("projects/garden-planning.md", "Garden Planning"),
        source("projects/garden-budget.md", "Garden Budget"),
    ];
    let turn = |question: &str, answer: &str| Turn {
        question: question.to_owned(),
        exchanges: Vec::new(),
        answer: answer.to_owned(),
        ..Turn::default()
    };
    s.chat.turns = vec![
        turn(
            "What goes into the garden beds?",
            "There are **three raised beds** along the south fence [1]:\n\n- Bed one: tomatoes and basil\n\
             - Bed two: beans\n- Bed three: herbs\n\nBasil sits around the tomatoes [1].",
        ),
        turn(
            "And what does it cost so far?",
            "Seeds are 24 and soil is 60 [2], so **84** in total.",
        ),
    ];
    s.chat.input_mut().text = "Which seeds do I still have to order?".to_owned();
}

/// Write mode, after an answer that created a note, changed one and couldn't save a third.
fn chat_write(s: &mut App) {
    use crate::chat::agent::Turn;
    use crate::chat::write::{Change, State};
    demo(s, false);
    s.show_chat();
    s.chat.memory = Some(16);
    s.chat.ready = vec!["qwen3.5-4b"];
    s.cfg.chat_model = Some("qwen3.5-4b".to_owned());
    s.chat.writing = true;
    let change = |rel: &str, title: &str, new: bool, state: State| Change {
        root: dir("Personal"),
        rel: Some(rel.to_owned()),
        new,
        folder: String::new(),
        title: title.to_owned(),
        before: String::new(),
        after: String::new(),
        state,
    };
    s.chat.turns = vec![Turn {
        question: "Please summarize this documentation for me in a new note:\n\n\
                   https://example.com/some/docs"
            .to_owned(),
        answer: "I summarized the documentation in a new note and linked it from your ideas."
            .to_owned(),
        changes: vec![
            change(
                "notes/companion-planting.md",
                "Companion Planting",
                true,
                State::Saved,
            ),
            change("notes/ideas.md", "Ideas", false, State::Undone),
            change(
                "notes/reading-list.md",
                "Reading List",
                false,
                State::Failed("it was changed in the meantime".to_owned()),
            ),
        ],
        remarks: vec![
            "The page on example.com is too long for this model. It read the first 40%.".to_owned(),
        ],
        ..Turn::default()
    }];
}

/// Runs git in `root` as if it was the time `at`.
fn git(root: &Path, args: &[&str], at: u64) {
    let date = format!("@{at} +0000");
    let _ = std::process::Command::new("git")
        .current_dir(root)
        .args(["-c", "user.name=Hako", "-c", "user.email=hako@localhost"])
        .args(args)
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .output();
}

/// The workspace's history: the commits of `history` and one that moves a note, of which the
/// remote has the first two, and uncommitted changes.
fn commits(s: &mut App) {
    history(s);
    s.cfg.history_open = false;
    let root = dir("Personal");
    let i = s.active.unwrap_or(0);
    // What's uncommitted has to stay so, and there's no real remote to sync with.
    s.spaces[i].settings.auto_commit = false;
    s.spaces[i].settings.auto_sync = false;
    let now = crate::note::now_secs();
    let url = dir("remote.git").display().to_string();
    git(&root, &["remote", "add", "origin", &url], now);
    git(
        &root,
        &["update-ref", "refs/remotes/origin/main", "HEAD~1"],
        now,
    );
    let _ = fs::rename(root.join("notes/ideas.md"), root.join("journal/ideas.md"));
    git(&root, &["add", "-A"], now - 1500);
    git(
        &root,
        &["commit", "-q", "-m", "Move Ideas to the journal"],
        now - 1500,
    );
    write(
        &root,
        "notes/seed-shops.md",
        "Seed Shops",
        &["garden"],
        "Where to order from.\n",
    );
    write(
        &root,
        "projects/garden-planning.md",
        "Garden Planning",
        &["garden", "projects"],
        "# Beds\n\nFour raised beds along the south fence.\n",
    );
    let _ = fs::remove_file(root.join("notes/reading-list.md"));
    let _ = s.spaces[i].ws.rescan();
    s.activate(i, None);
    s.show_commits();
}

/// "Garden Budget" with three committed versions and the history panel open.
fn history(s: &mut App) {
    demo(s, false);
    let root = dir("Personal");
    let now = crate::note::now_secs();
    let budget = |rows: &str| {
        format!("| Item | Cost |\n|------|-----:|\n{rows}\nBack to [[Garden Planning]].\n")
    };
    let git = |args: &[&str], at: u64| git(&root, args, at);
    let _ = fs::remove_dir_all(root.join(".git"));
    git(&["init", "-q", "-b", "main"], now);
    let versions = [
        (
            5 * 86_400,
            &["garden"][..],
            "| Seeds | 24 |\n",
            "Start notes",
        ),
        (
            2 * 86_400,
            &["garden"][..],
            "| Seeds | 24 |\n| Soil | 60 |\n",
            "Update projects/garden-budget.md",
        ),
        (
            3 * 3600,
            &["garden", "tools"][..],
            "| Seeds | 24 |\n| Soil | 60 |\n| Tools | 35 |\n",
            "Update projects/garden-budget.md",
        ),
    ];
    for (age, tags, rows, message) in versions {
        write(
            &root,
            "projects/garden-budget.md",
            "Garden Budget",
            tags,
            &budget(rows),
        );
        git(&["add", "-A"], now - age);
        git(&["commit", "-q", "-m", message], now - age);
    }
    // Pick the files up as they are now.
    let i = s.active.unwrap_or(0);
    let _ = s.spaces[i].ws.rescan();
    s.spaces[i].current = Some("projects/garden-budget.md".to_owned());
    s.activate(i, None);
    s.cfg.history_open = true;
}

fn dir(name: &str) -> PathBuf {
    std::env::temp_dir().join("hako-demo").join(name)
}

fn write(root: &Path, rel: &str, title: &str, tags: &[&str], body: &str) {
    let mut n = crate::note::NoteFile::new(title);
    n.meta.tags = tags.iter().map(|t| (*t).to_owned()).collect();
    n.meta.created = "2026-12-01T09:00:00Z".into();
    n.meta.updated = "2026-12-18T17:30:00Z".into();
    n.body = body.to_owned();
    let p = root.join(rel);
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    let _ = fs::write(p, n.serialize());
}

const DIAGRAM: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="240" viewBox="0 0 640 240">
<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#8f7ff5"/><stop offset="1" stop-color="#4fb3a9"/></linearGradient></defs>
<rect width="640" height="240" rx="18" fill="url(#g)"/>
<g fill="none" stroke="#fff" stroke-width="3" stroke-opacity="0.85"><path d="M120 120 L320 70 L520 130 L320 180 Z"/><path d="M320 70 L320 180"/></g>
<g fill="#fff"><circle cx="120" cy="120" r="16"/><circle cx="320" cy="70" r="20"/><circle cx="520" cy="130" r="14"/><circle cx="320" cy="180" r="12"/></g>
</svg>"##;

fn populate(root: &PathBuf) {
    let _ = fs::remove_dir_all(root);
    let _ = fs::create_dir_all(root.join(".assets"));
    let _ = fs::write(root.join(".assets/garden-map.svg"), DIAGRAM);
    write(
        root,
        "welcome-to-hako.md",
        "Welcome to Hako",
        &["start", "guide"],
        "Hako keeps your notes as **plain markdown** files in a folder, with a title and tags in front \
matter, and every change *quietly committed* to git.\n\n## Linking\n\nType `[[` to link another note, like \
[[Garden Planning]] or [[Reading List|what I'm reading]]. Links follow notes when they're renamed or moved.\n\n\
> Write first, organise later. The graph shows how ideas connect.\n\n## Today\n\n- [x] Sketch the garden beds\n\
- [ ] Order seeds from the list in [[Garden Planning]]\n- [ ] Read two chapters\n\n![Garden map](.assets/garden-map.svg)\n\n\
```rust\nfn main() {\n    let notes = vec![\"ideas\", \"plans\"];\n    println!(\"{} notes\", notes.len());\n}\n```\n\n\
See https://example.com for more.\n",
    );
    write(
        root,
        "projects/garden-planning.md",
        "Garden Planning",
        &["garden", "projects"],
        "# Beds\n\nThree raised beds along the south fence. Tomatoes in the middle, basil around them.\n\n\
- Bed one: tomatoes, basil\n- Bed two: beans, [[Companion Planting]]\n- Bed three: herbs\n\nBudget lives in [[Garden Budget]].\n",
    );
    write(
        root,
        "projects/garden-budget.md",
        "Garden Budget",
        &["garden"],
        "| Item | Cost |\n|------|-----:|\n| Seeds | 24 |\n| Soil | 60 |\n\nBack to [[Garden Planning]].\n",
    );
    write(
        root,
        "notes/companion-planting.md",
        "Companion Planting",
        &["garden", "reference"],
        "Basil next to tomatoes keeps pests away. See [[Garden Planning]].\n",
    );
    write(
        root,
        "notes/reading-list.md",
        "Reading List",
        &["books"],
        "- *The Overstory*\n- *Braiding Sweetgrass* — ties into [[Companion Planting]]\n",
    );
    write(
        root,
        "notes/ideas.md",
        "Ideas",
        &[],
        "Small things worth trying. Linked from [[Welcome to Hako]].\n",
    );
    write(
        root,
        "journal/2026-12-18.md",
        "18 December",
        &["journal"],
        "Planned the beds today. [[Garden Planning]] is shaping up.\n",
    );
}

fn demo(s: &mut App, two: bool) {
    s.persist = false;
    s.cfg = Config {
        theme: ThemeMode::Light,
        ..Config::default()
    };
    s.spaces.clear();
    s.active = None;
    s.editor = None;
    let root = dir("Personal");
    populate(&root);
    let i = s.open_space(&root).expect("demo workspace");
    for f in ["projects", "notes"] {
        s.spaces[i].expanded.insert(f.to_owned());
    }
    s.spaces[i].current = Some("welcome-to-hako.md".to_owned());
    if two {
        let w = dir("Work");
        let _ = fs::remove_dir_all(&w);
        let _ = fs::create_dir_all(&w);
        write(
            &w,
            "standup.md",
            "Standup",
            &["work"],
            "Notes from the morning standup.\n",
        );
        let _ = s.open_space(&w);
        let r = dir("Research");
        let _ = fs::remove_dir_all(&r);
        let _ = fs::create_dir_all(&r);
        write(&r, "papers.md", "Papers", &[], "Reading queue.\n");
        let _ = s.open_space(&r);
    }
    s.activate(i, None);
}
