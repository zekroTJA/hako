![](assets/banner.webp)

Hako is a personal knowledge base and note-taking application which is purely based on local markdown files and Git repositories.

![Hako showing a note with an embedded image, a numbered list and tasks](docs/screenshot-hero.png)

## Features

- WYSIWYG markdown and raw editor
- Manage multiple workspaces in one window
- Workspace-wide fuzzy search
- Find in the open note with Ctrl/⌘+F
- Organize notes with folders and tags
- Per-document version history
- Chat about your notes with an AI model that runs on your computer
- Seamless and automatic remote sync via Git remote repositories
- Backlinks with graph overview
- Simple and clutter-free UI
- Tables with visual editing
- Spoilers for text and images with `||double pipes||`
- Customizable hotkeys
- Trash bin for deleted notes with automatic cleanup
- Publish a workspace as a static website with [`hako-static`](#publish-a-workspace-as-a-website)

## Screenshots

### Backlinks

Every note lists the notes that link to it.

![A note with its linked mentions listed below it](docs/screenshot-backlinks.png)

### Graph

See how all your notes connect.

![Graph view of all notes and their links](docs/screenshot-graph.png)

### Search

Fuzzy search across titles and note contents with Ctrl/⌘+K (hotkeys can be changed in the settings).

![Quick search across titles and note contents](docs/screenshot-search.png)

### History

Browse and restore earlier versions of a note.

![Version history panel beside a note](docs/screenshot-history.png)

### Chat

Ask questions about the notes of one or more workspaces (Ctrl/⌘+Shift+A, or the button above the trash). You choose a model, which is downloaded from Hugging Face once, and then runs on your computer: your notes are not sent anywhere. Answers name the notes they're from.

The chat only reads your notes until you switch it to "Write" at the top right. Then you can also have it create and change notes, and undo each change below the answer. It's read-only again whenever Hako starts.

Links in your question are opened, so you can ask for things like "Summarize this documentation in a new note: https://example.com/docs". Only the links you type yourself are opened, up to three at once, and only the text that's on the page without running scripts is read. Of long pages, the model reads as much as it has room for, and the chat says how much that was.

| Model | Download | Memory |
|---|---|---|
| Qwen 3.5 4B | 2.7 GB | 8 GB |
| Qwen 3.5 9B | 5.7 GB | 16 GB |
| Gemma 4 12B | 7.1 GB | 16 GB |
| gpt-oss 20B | 11.6 GB | 24 GB |

A model stays in memory until the chat hasn't been used for 10 minutes, which can be changed in the settings. The ⏏ button in the chat unloads it right away. The next question loads it again.

Models use the GPU on macOS. On Windows and Linux they run on the processor, unless Hako is built with `--features vulkan` (which needs the [Vulkan SDK](https://vulkan.lunarg.com)). The chat isn't available on ARM64 Windows.

## Installation

You can download installation bundles on the [Releases Page](https://github.com/zekroTJA/hako/releases).

Alternatively, you can clone this repository and run the [Task](https://taskfile.dev/) `bundle`. This will create the installation bundle for your system locally.

```
task bundle
```

Building Hako needs [CMake](https://cmake.org), a C++ compiler and libclang (part of Xcode's command line tools on macOS, of LLVM elsewhere), as it includes [llama.cpp](https://github.com/ggml-org/llama.cpp).

The bundle will be put into the `target/bundle/` directory.

To build the bundle and install it on your system right away, run `install` instead.

```
task install
```

## Publish a workspace as a website

`hako-static` is a command line tool that renders a workspace as a static, read-only website. It looks like the app, has the same workspace-wide search and graph, and follows the browser's light or dark setting unless you switch it. The files can be put on any web host, or opened right from the disk.

```
cargo install --git https://github.com/zekroTJA/hako hako-static
hako-static ~/notes --output site --accent teal
```

Building it needs Rust's `wasm32-unknown-unknown` target, as the search and the graph run as WebAssembly in the browser (`rustup target add wasm32-unknown-unknown`).

| Option | |
|---|---|
| `-o`, `--output <DIR>` | The folder to write the website to (default: `site`) |
| `-a`, `--accent <COLOR>` | `Iris` (default), `Ocean`, `Teal`, `Moss`, `Amber`, `Coral`, `Rose`, `Graphite`, or a hex code like `"#7c6cf0"` |
| `-t`, `--title <NAME>` | The website's name (default: the name of the workspace's folder) |
| `--home <NOTE>` | The note to start on, by its title or path (default: `index` or `readme` at the top level, else the first note) |
| `-f`, `--force` | Write into a folder that has other files in it |

All notes of the workspace are published, but only those attached files that notes use. The text in spoilers is covered, not removed.
