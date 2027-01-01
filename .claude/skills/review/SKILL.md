---
name: review
description: Review the whole codebase for bugs and inconsistencies, dead code and duplicated code, and fix what's found. Use when asked to review, clean up or check the codebase.
disable-model-invocation: true
---

Review the Hako codebase, fix what's wrong, and report. Don't commit unless asked. $ARGUMENTS narrows the
review to certain crates, files or topics when given.

## What to look for

1. **Bugs and inconsistencies.** Check for crashes, wrong results, and places where two similar features
   behave differently. Common ones here:
   - Byte slicing of strings (`&s[..n]`, `&s[i..]`) that can split a multi-byte character. Use `s.get(..n)`
     or char-boundary-safe APIs. Test with text like `éé`.
   - User input that becomes a file or folder name. Every path that names something (create, rename,
     clone, import) should clean names the same way, e.g. with `workspace::folder_name`. Look for leading
     dots that hide items, `..`, and `/` or `\`.
   - Lenient parsing, e.g. `from_str_radix` accepts a leading `+` or `-`.
   - `dedup()` on a list that isn't sorted.
   - Hand-written plurals ("1 notes"). Use `ui::plural`.
   - Rules from CLAUDE.md: the chat's privacy rules, hotkeys shown with `cfg.hotkeys.hint(…)`, no toasts
     for routine success, links opening only on Ctrl+click, `[[links]]` rewritten in `Meta::related` too.
2. **Dead code.** Look for unused functions, consts and dependencies, and `pub` items used only in their own
   module (make those private). `cargo build` catches only some of this, so grep each `pub` item's name
   across the crates.
3. **Duplicated code.** Look for loops, lookups, UI rows or settings fields that are written more than once.
   Abstract them **only if that makes the code easier to read**. Reuse existing helpers before writing new
   ones: `space_index`, `workspace::moved_path`, `workspace::in_folder`, `App::toast`,
   `Space::expand`, `Space::commit_pending`, `ui::bar_start`, `ui::plural`, `live::is_media`.

## How to work

- Read the core files in full: `hako-lib/src/workspace.rs`, `links.rs`, `note.rs`, and the app's
  `actions.rs`, `app.rs`, `config.rs`, `trash.rs`, `nav.rs`, `chat/write.rs`. For the rest, grep for the
  patterns above. If time runs short, prefer the files the last review didn't read in full:
  `chat/agent.rs`, `chat/online.rs`, `git.rs`, `ui/editor.rs`, `ui/table.rs` and `hako-lib/src/live.rs`.
- Add a unit test for each bug you fix when it can be tested.
- Some files use CRLF line endings, so `sed` line patterns silently don't match. Use the Edit tool.
- Don't change behaviour that's a product decision, such as what happens to a corrupt config, or the
  JavaScript in `site.js` that repeats the graph and find logic on purpose. List these in the report instead.
- After the changes, run the checks from CLAUDE.md: `cargo build -q`, `cargo clippy --all-targets` (fix every
  issue it reports), `cargo fmt`, `cargo test -q`. Render headless snapshots of the screens you changed
  (e.g. `demo`, `settings`, `space-settings`, `chat`, `commits` with `--realtime`) and look at them. Use
  `--tree` to check that a button still works.

## Report

Keep it short, in these sections:

- **Bugs fixed**: for each, what went wrong for the user, and where (`file:line`).
- **Dead code**: what was removed or made private.
- **Duplicates merged**: each new or reused helper and what it replaced.
- **Left alone**: issues found but not changed, and why.

Say which files you read in full and which you only searched, what couldn't be checked headlessly (native
dialogs, the real window, dropping files from the OS), and that nothing was committed.
