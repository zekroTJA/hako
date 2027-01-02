# Hako

A markdown notes app in Rust on the Rune UI framework (`github.com/anomalyco/rune`, pinned by
`rev` in `Cargo.toml`). A local copy of Rune's source is at `F:\dev\_vendor\rune`. Grep it for
APIs: the `rune-el` crate holds the element builders and handlers.

## Crates

- `crates/hako-app` is the app (its binary is `hako`).
- `crates/hako-static` is a CLI that renders a workspace as a static, read-only website.
- `crates/hako-lib` is what both share: workspaces, links, search, the graph's layout, the live preview's styling (`live.rs`), tables,
  highlighting, colours and icons. It must not depend on Rune's UI crates, and has to compile to WebAssembly without its
  default features.
- `crates/hako-wasm` is the library's search and graph for the website. `hako-static`'s `build.rs` compiles it, which needs the
  `wasm32-unknown-unknown` target (in `rust-toolchain.toml`).

The chat is in `crates/hako-app/src/chat` and `ui/chat.rs`:

- `models.rs` is the list of models (pinned Hugging Face files), `download.rs` gets them.
- `engine.rs` runs a model with llama.cpp in a child process, which is this same binary started with `--chat-engine`. Building
  it needs CMake and libclang. It's left out on ARM64 Windows; the `vulkan` feature turns on GPUs on Windows and Linux.
- `online.rs` asks Claude, OpenAI and Gemini instead (**not private**). Nothing may be sent to a provider before the user agreed to
  that (`Config::chat_online`), the warnings in `ui/chat.rs` must stay, and `seen_by` in `mod.rs` keeps turns from other models out.
  Keys are in the system's keychain, never in the config. Its tests use a local server; debug builds ask one instead of the
  providers with `HAKO_ONLINE=http://127.0.0.1:<port>`. `HAKO_MODEL=claude-opus-5-6 HAKO_KEY=<key>` runs the `real_model` tests on
  an online model, which costs money. Look model names and request formats up in the providers' docs when changing them.
- `prompt.rs` writes conversations in each local model family's own format. Text from notes must stay a `Piece::Text`, so it can't
  become a control token.
- `agent.rs` finds note sections for a question (`hako-lib/src/passages.rs`) and lets the model look further with plain
  `SEARCH:`, `READ:` and `LIST:` lines, and in write mode write notes with `CREATE:`, `ADD:` and `EDIT:` up to a line `END`. Its tests use a scripted model. After changing the
  prompt, also ask a real one: `HAKO_ENGINE=$PWD/target/debug/hako HAKO_MODELS=<dir> cargo test -p hako-app real_model -- --ignored --nocapture`
  (`HAKO_ASK=<n>` runs only one of `real_model_writes`' requests).
- `write.rs` has the changes to notes. The agent only collects them; `App::save_changes` saves them when the answer is complete,
  and only if write mode (`Chat::writing`, never kept in the config) is still on and the note hasn't changed since the question.
- `page.rs` opens links from the user's question. Never open one from a note, a page or an answer: it could carry notes away.

Git runs as the `git` command line (`src/git.rs`), with the user's own credential helpers first. After them it asks `login.rs`: this same
binary started with `--git-credential`, which only hands over the HTTPS login the app passed in its environment, for the server it's
for. Logins are asked for in the clone tab and in `Overlay::Login` (after a sync), and kept in the keychain once a server took
one. The helper itself never uses the keychain.

A markdown feature goes into `hako-lib` first, then into both `hako-app/src/live.rs` or `ui/editor.rs` and
`hako-static/src/render.rs` with `style.css`. Paths like `src/demo.rs` below are in `crates/hako-app`, unless said otherwise.

Platform: Windows. There is no Python; use the Bash tool (Git Bash) or PowerShell, and the
Edit tool for code changes.

## Checking work

After each change:

1. `cargo build -q`.
2. `cargo clippy --all-targets`, and fix every issue it reports.
3. `cargo fmt` (its warnings about nightly-only options are expected).
4. `cargo test -q` runs the unit tests of all crates.
5. Check UI changes headlessly: render a PNG and look at it with the Read tool.

## Headless snapshots

The app binary is also Rune's tooling CLI (`./target/debug/hako --help` lists every flag):

```sh
./target/debug/hako --snap shots/x.png --scene demo --size 1180x760 --settle \
    [--script shots/x.json] [--at 1.5]
```

- `--snap OUT.png` renders offscreen with no window, then exits.
- `--scene NAME` starts from a named scene, listed below.
- `--size WxH` sets the viewport in **points**. The PNG is rendered at scale 2, so a 1180x760
  viewport gives a 2360x1520 image. To turn a pixel position in the PNG into script
  coordinates, divide by 2. If the Read tool says it shows the image downscaled, first multiply
  by the factor it gives to get original-image pixels.
- `--at SECONDS` is the virtual capture time. Use it after a script, e.g. 0.5 s past the last
  event.
- `--settle` settles layout before capturing.
- `--realtime` paces frames to the wall clock and runs `on_ready`. Use it when background work
  (git) must actually finish.
- `--tree OUT.json` (same options, replacing `--snap`) writes the element tree instead of a
  PNG. Use it for things a screenshot can't show. For example, the mouse cursor appears as
  `"cursor": "pointer"` / `"text"` on elements and as the window's current cursor.
- Use a tall viewport (e.g. `1180x1600`) to see content further down a note, such as the
  "linked mentions" cards. Scripts can't scroll reliably.
- `shots/` is gitignored. Keep test PNGs and scripts there.

### Scenes (`src/demo.rs`)

Every scene except `welcome` rebuilds a sample workspace at `%TEMP%/hako-demo/Personal`. It
holds notes with wiki links, tasks, an SVG embed, a code block and a bare URL, and opens
"Welcome to Hako". Scenes set `persist = false`, so the user's real config
(`%APPDATA%/hako/config.json`) is never touched.

| scene | state |
|---|---|
| `demo` | sample workspace, light theme |
| `dark` | same in dark theme |
| `editing` | caret placed in the body |
| `raw` | raw markdown editor |
| `search` | search overlay with a fuzzy query |
| `graph` | graph view |
| `settings` | settings dialog |
| `hotkeys` | settings dialog on its hotkeys page |
| `space-settings` | the active workspace's own settings dialog (its context menu) |
| `add` | add-workspace dialog (clone tab) |
| `welcome` | no workspaces (welcome screen) |
| `two` | three workspaces in the rail |
| `complete` | `[[` link autocomplete popup open |
| `related` | notes linked in the front matter (`related`), one of them missing |
| `code` | code blocks with and without a language, in the dark theme |
| `tasks` | checkboxes among other list items |
| `table` | tables: aligned, wrapping, and one in a quote (which stays markdown) |
| `images` | images side by side: sharing a row, with a set width, wrapping, inside text |
| `spoilers` | spoilers (text in double pipes): plain, styled, wrapping, in other blocks, and around images |
| `login` | the dialog asking for a git server's login after a sync |
| `update` | the "new version" notification (scenes never check for updates themselves) |
| `chat` | the chat before a model was picked |
| `chat-answers` | a chat with two answers, using two of three workspaces |
| `chat-dark` | the same in the dark theme |
| `chat-write` | the chat in write mode, with a created note, an undone change and a failed one |
| `chat-models` | the dialog to pick a model |
| `chat-online` | the chat with an online model picked, which shows the privacy warning |
| `chat-online-key` | the dialog that asks before an online provider is first used |
| `history` | "Garden Budget" with three backdated commits, history panel open (needs `--realtime`) |
| `commits` | the workspace's history: pushed and unpushed commits, and uncommitted changes (needs `--realtime`) |

Add a scene to `SCENES` in `src/demo.rs` when a state is hard to reach by script.

### Input scripts (`--script FILE.json`)

A script is a JSON array of timestamped events (`t` in seconds). Coordinates are in points.
Elements can be targeted by their `.key("...")`:

```json
[
  {"t": 0.3, "type": "move", "x": 730, "y": 312},
  {"t": 0.4, "modifier": "ControlLeft", "down": true, "mods": "ctrl"},
  {"t": 0.5, "type": "tap", "x": 730, "y": 312},
  {"t": 0.6, "type": "tap", "key": "bl-notes/ideas.md"},
  {"t": 0.7, "type": "double-click", "x": 150, "y": 640},
  {"t": 0.8, "type": "drag", "key": "some-key", "dx": 0, "dy": 480, "dur": 0.6},
  {"t": 0.9, "modifier": "ControlLeft", "down": false, "mods": ""},
  {"t": 1.0, "type": "file-dialog", "paths": ["C:/Users/.../AppData/Local/Temp/some-folder"]}
]
```

Each event type:

- `tap`, `double-click`, `move`, `down`, `up` and `drag` take either `"key"` or `"x"`/`"y"`.
  A `drag` also takes `"to": "key"` or `"dx"`/`"dy"`, plus `"dur"`.
- `modifier` holds or releases Ctrl, Shift or Alt (`ControlLeft`, `ShiftLeft`, `AltLeft`, …).
  `"mods"` gives the flags held *after* the change. Use it for Ctrl+click and Ctrl+hover
  tests; `"ctrl"` also sets the `cmd` flag on Windows.
- Typing: `{"t": 1, "type": "type", "text": "hello"}` types the text, and
  `{"t": 1, "type": "key", "name": "Enter"}` presses a key. For a shortcut, add `"cmd": true`
  (Ctrl on Windows), e.g. `{"type": "key", "name": "k", "cmd": true}`.
  - Keys go to the element that has focus, so focus it with a `tap` first.
  - A `type` event types one character per frame, so it takes a while. Leave about a second
    after typing a phrase before the next event, or later keys land in the middle of the text.
  - The full parser is `F:\dev\_vendor\rune\crates\rune-devtools\src\tooling\script.rs`.
- `file-dialog` answers the next native open-file or open-folder dialog with `paths`. The
  "Open folder…" buttons are tested this way, since the real dialog can't appear headlessly.

Useful element keys:

- `note-body` is the editor.
- `bl-<rel path>` is a linked-mention card.
- `tag-input` adds tags, and related notes after an `@` or `[[` (its popup's rows are `complete-<n>`, as for `[[` in the
  body). While a note has neither, it shows only while the pointer is on the header (`move` to `note-title` before a `tap`).
  `related-open-<target>` opens a related note and `related-x-<target>` removes it.
- `sb-scroll` is the sidebar body; `sidebar-edge` is the strip to `drag` (`dx`) to change its width.
- `login-user`, `login-password`, `login-go` and `login-cancel` are the fields and buttons for a git server's login (in the clone tab
  once a clone failed for want of one, and in the `login` scene).
- `welcome-open` opens the add-workspace dialog on its "Open folder" tab; `add-open` ("Choose folder…") then
  asks for the folder (answer it with `file-dialog`). The dialog's tabs are `add-mode-create`, `add-mode-clone`
  and `add-mode-open`, and `add-auto-commit` is its "Commit automatically" switch.
- `find-input` is the find bar (open it with Ctrl+F, i.e. `{"type": "key", "name": "f", "cmd": true}`);
  `find-count`, `find-prev`, `find-next` and `find-close` are in it. In the graph it finds notes by title.
- `gn-<rel path>` is a note's node in the graph.
- `folder:<rel path>` and `note:<rel path>` are the sidebar rows, and `ws-<n>` the workspace badges. `drag` a row
  `to` any of them to move it.
- `trash` opens "Recently deleted" (`trash-restore-<id>`, `trash-delete-<id>`, `trash-empty`); ids are
  `<unix secs>-<slug>`, so tap by coordinates when the id isn't known. Trashed notes live in
  `.hako/trash` as `<id>.md` + `<id>.json`.
- `toggle-history` opens the history panel; `rev-current` and `rev-<first 10 hash chars>` are its
  entries; `history-restore`, `history-back` and `history-diff` (shows what the version changed) are the preview banner's buttons.
- `git-status` (the status at the bottom of the sidebar) opens the workspace's history (`src/commits.rs`, `ui/commits.rs`), and `commits-close`
  closes it. `commit-<first 10 hash chars>` shows the files a commit changed, `file-<those chars>-<n>` is one of them (`file-now-<n>` an
  uncommitted one) and `commits-more` lists older commits.
- `task-<byte>` is the checkbox of the task whose `[ ]` starts at that byte of the note's body.
- `table-<byte>` is the table starting at that byte of the note's body, and `cell-<byte>-<row>-<col>` its cells
  (row 0 is the header). `tap` selects a cell and a second `tap` edits it (`table-input`); wait half a second between
  the two unless a double click is meant. `table-add-row` and `table-add-col` show while the pointer is on the table
  (`move` there first), at the nearest gap.
- `embed-<n>` is the note's n-th embed (images and `---` rules count; images on one line are side by side in the first one's `embed-<n>`). An image's buttons show
  while the pointer is on it (`move` there first): `embed-<n>-markup` toggles its markdown line,
  `embed-<n>-max` opens the `lightbox` (so does a `double-click` on the image), and `embed-<n>-resize` is the corner to `drag`.
  In the lightbox, `lightbox-img` is the image: `tap` it to zoom in or back out, `drag` it to pan. Zoom with
  `{"type": "magnify", "x": …, "y": …, "delta": 0.5}` or a `wheel` event with `"precise": false`.
- `embed-<n>-spoiler` is an image in a covered spoiler (blurred by `src/blur.rs`); `tap` it to uncover it, and
  `embed-<n>-hide` (`move` onto the image first) to cover it again. Covered text has no
  key: tap it by coordinates.
- `hotkey-<id>` (ids in `src/hotkeys.rs`, e.g. `hotkey-graph`) records a hotkey in the settings: `tap` it,
  then send a `key` event. `hotkey-reset-<id>` and `hotkeys-reset` show only once something is changed.
  Start from the `hotkeys` scene.
- `update-notification` is the "new version" card, with `update-download`, `update-hide` and `update-disable` (start from
  the `update` scene). On the General settings page, `update-check` asks GitHub (needs `--realtime`), `update-auto` is the
  "Check on startup" switch, and `settings-download` shows once a newer version was found.
- `chat` opens the chat. `chat-input` is its field, `chat-send` sends or stops, `chat-space-<n>` turns the n-th workspace on or
  off, `chat-new` starts over, `chat-unload` (shown while a model is in memory) unloads it, `chat-write` switches between read-only and write mode,
  `chat-change-<turn>-<n>` is a note it wrote and `chat-undo-<turn>-<n>` takes it back, `chat-model` opens the model dialog with its `model-<id>` rows (`model-delete-<id>`), and
  `chat-source-<turn>-<n>` is a cited note. To test real answers, start from the `chat` scene with `--realtime` and
  `HAKO_MODELS=<dir>`, which is where models are looked for and downloaded to.
- `model-<id>` of an online model opens the dialog for its provider's key, unless there is one: `online-key` is the field,
  `online-agree` saves it and `online-remove` removes it. `provider-key-<anthropic|openai|google>` opens it again. Headless runs
  keep keys in memory, never in the real keychain.
- `font-size` is the General page's field for the size of the notes' text (`Config::font_size`), which the `larger-text`, `smaller-text`
  and `reset-text` hotkeys change too.
- `chat-unload-after` is the General page's field for the minutes until an unused model is unloaded.
- `settings-general`, `settings-hotkeys` and `settings-workspace-<n>` (the n-th open workspace, from 0) are the
  pages in the settings dialog's sidebar.
  Scroll a page with e.g. `{"t": 0.3, "type": "wheel", "x": 680, "y": 500, "dy": -400}`.

Find others by searching `src/ui` for `.key(`.

To find coordinates for a click, take a plain snapshot first, read where the target is drawn,
and divide by 2.

### The website

`./target/debug/hako-static <workspace> -o shots/site` writes one (`--help` lists the options). It works from the disk, so
open its `index.html` in a headless browser to check it. The demo scenes leave their workspace in `%TEMP%/hako-demo/Personal`,
which can be used for it. Compare the page with a snapshot of the app, in both themes.

The graph and its find bar (Ctrl+F while it shows) are drawn again in `site.js`, after `ui/graph.rs` and `find.rs`: change both.

### Gotchas

- A `--snap` run ends the process at `--at`, which kills git worker threads that are still
  running. Don't conclude that commits fail from a short snapshot; use `--realtime` and a
  later `--at`, or check the repo with `git -C %TEMP%/hako-demo/Personal log`.
- Tables (`hako-lib/src/table.rs`, `src/ui/table.rs`) are drawn over their hidden markdown, which stays the only copy: every edit
  of a cell is written to the body right away. Keep the body's caret outside of a table that's being used
  (`park`), or its markdown shows.
- Links are in a note's body and in `Meta::related`. What rewrites `[[links]]` in `hako-lib/src/workspace.rs` (renaming, moving,
  copying) has to do the same for `related`.
- The live-preview styling is cached on `Editor::decor`. Anything that changes it must be part
  of the hash in `ui/editor.rs::decor`, or be applied afterwards, as `follow_cue` does.
- `Theme::body`, `mono` and `title()` grow with the notes' font size, and what's drawn to match the text multiplies by `Theme::scale`. Text
  outside of notes uses `prose`, `code()` or the `ui()` styles, which don't.
- Covered spoilers (`Decor::covered`) are drawn by `ui/editor.rs::cover`, which has to stay the last styling added to the
  text, or what's added after it shows through. Which ones are open is on `Editor::opened`, so loading a note covers them again.
- Some things can't be verified headlessly: native dialogs, the real window, and the OS's
  drag and drop of files. Say so when reporting.
- Test workspaces made outside the demo scenes (e.g. a folder in `%TEMP%`) should be deleted
  afterwards.

## Conventions

- Commit only when asked. Commits end with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Hotkeys are `Action`s in `src/hotkeys.rs`, and users can change them. Show one in the UI with
  `cfg.hotkeys.hint(…)` or `.label(…)`, never as fixed text.
- Keep the UI minimal; avoid toasts for routine success (errors still toast).
- Links in notes open on **Ctrl+click** only; plain clicks edit. Linked-mention cards and related notes aren't
  editable, so they open on a plain click. Checkboxes toggle on a plain click.
