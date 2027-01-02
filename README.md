![](assets/banner.webp)

Hako is a personal knowledge base and note-taking application which is purely based on local markdown files and Git repositories.

![Hako showing a note with an embedded image, a numbered list and tasks](docs/screenshot-hero.png)

## Features

- WYSIWYG markdown and raw editor
- Manage multiple workspaces in one window
- Workspace-wide fuzzy search
- Find in the open note or the graph with Ctrl/⌘+F
- Organize notes with folders and tags
- Per-document version history
- Chat about your notes with an AI model that runs on your computer, or with Claude, ChatGPT or Gemini
- Seamless and automatic remote sync via Git remote repositories
- Backlinks with graph overview
- Link related notes without mentioning them in the text
- Simple and clutter-free UI
- Tables with visual editing
- Spoilers for text and images with `||double pipes||`
- Adjustable text size with Ctrl/⌘+Plus and Minus, or in the settings
- Customizable hotkeys
- Trash bin for deleted notes with automatic cleanup
- Publish a workspace as a static website with [`hako-static`](#publish-a-workspace-as-a-website)

## Screenshots

### Backlinks

Every note lists the notes that link to it. Notes can also be linked in the line of tags below the title, by typing `@Another note` or
`[[Another note]]` there; these links are kept as `related: [Another note]` in the note's front matter.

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

Click the status at the bottom of the sidebar for the history of the whole workspace: every commit with the files it changed, whether it was pushed to the remote repository, and what isn't committed yet.

### Chat

Ask questions about the notes of one or more workspaces (Ctrl/⌘+Shift+A, or the button above the trash). You choose a model, which is downloaded from Hugging Face once, and then runs on your computer: your notes are not sent anywhere (unless you choose an [online model](#online-models)). Answers name the notes they're from.

![Chat with a local model answering questions about notes, with links to the notes it used](docs/screenshot-chat.png)

The chat only reads your notes until you switch it to "Write" at the top right. Then you can also have it create and change notes, and undo each change below the answer. It's read-only again whenever Hako starts.

Links in your question are opened, so you can ask for things like "Summarize this documentation in a new note: https://example.com/docs". Only the links you type yourself are opened, up to three at once, and only the text that's on the page without running scripts is read. Of long pages, the model reads as much as it has room for, and the chat says how much that was.

| Model | Download | Memory |
|---|---|---|
| Qwen 3.5 4B | 2.7 GB | 8 GB |
| Qwen 3.5 9B | 5.7 GB | 16 GB |
| Gemma 4 12B | 7.1 GB | 16 GB |
| gpt-oss 20B | 11.6 GB | 24 GB |

A model stays in memory until the chat hasn't been used for 10 minutes, which can be changed in the settings. The ⏏ button in the chat unloads it right away. The next question loads it again.

Models use the GPU on macOS. On Windows and Linux they run on the processor, unless Hako is built with `--features vulkan` (which needs the [Vulkan SDK](https://vulkan.lunarg.com)). They can't run on ARM64 Windows, where the chat only has online models.

#### Online models

The chat can also use Claude, ChatGPT (OpenAI's GPT models) and Gemini, with your own API key from [Anthropic](https://platform.claude.com/settings/keys), [OpenAI](https://platform.openai.com/api-keys) or [Google](https://aistudio.google.com/apikey). They may bill its use, separately from a subscription to their apps.

> [!WARNING]
> **Only models on your computer keep your notes private.** With an online model, your questions, titles and contents of notes in the selected workspaces, and the text of pages you link are sent to its provider, who decides how long they're kept and who may see them. On Google's free tier, people may read them and Google may use them to improve its products.

Hako asks before it first uses a provider, and shows a warning as long as an online model is chosen. What was said to a model on your computer, or to another provider, is not sent along when you switch models in a chat. API keys are kept in the system's keychain (on Linux, that needs a keyring such as GNOME Keyring or KWallet), and can be removed again with the key button in the list of models.

## Installation

You can download installation bundles on the [Releases Page](https://github.com/zekroTJA/hako/releases).

## Building from source

Hako needs:

- [Rust](https://rustup.rs), installed with `rustup`. The version Hako is built with is pinned in `rust-toolchain.toml`, and `rustup` installs it on its own the first time you build.
- [Git](https://git-scm.com), to clone the repository, and when Hako runs, for the history and sync.
- [CMake](https://cmake.org), a C and C++ compiler and libclang, as Hako includes [llama.cpp](https://github.com/ggml-org/llama.cpp) for the chat.
- Optional: [Task](https://taskfile.dev), to build installation bundles.

### macOS

```sh
xcode-select --install          # Apple's compiler and libclang
brew install cmake go-task      # go-task is optional
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### Windows

1. Install the [Build Tools for Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the "Desktop development with C++" workload. It includes the MSVC compiler and CMake.
2. Install Rust, Git and LLVM (for libclang), e.g. with `winget`:

   ```powershell
   winget install Rustlang.Rustup Git.Git LLVM.LLVM Task.Task
   ```

   If the build can't find libclang, set `LIBCLANG_PATH` to LLVM's `bin` folder (usually `C:\Program Files\LLVM\bin`).

On ARM64 Windows, llama.cpp can't be built, so Hako is built without it, and its chat only has online models.

### Linux

On **Debian and Ubuntu**:

```sh
sudo apt install build-essential cmake clang libclang-dev git curl \
    libxkbcommon0 libxkbcommon-x11-0 libwayland-client0
```

On **Fedora**:

```sh
sudo dnf install gcc gcc-c++ cmake clang clang-devel git curl \
    libxkbcommon libxkbcommon-x11 libwayland-client
```

Then install Rust:

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

The `libxkbcommon` and `libwayland-client` libraries are only loaded when Hako opens its window, and desktops usually have them already. To keep API keys for online models, Hako needs a keyring such as GNOME Keyring or KWallet.

### Build and run

```sh
git clone https://github.com/zekroTJA/hako
cd hako
cargo run --release -p hako-app
```

The program is then at `target/release/hako` (`hako.exe` on Windows). The first build takes a while, mostly for llama.cpp.

Models in the chat use the GPU on macOS. To use it on Windows and Linux too, build with `--features vulkan`, which needs the [Vulkan SDK](https://vulkan.lunarg.com) (on Linux, the packages `libvulkan-dev` and `glslc` on Debian and Ubuntu, or `vulkan-loader-devel`, `vulkan-headers` and `glslc` on Fedora, work too):

```sh
cargo run --release -p hako-app --features vulkan
```

### Installation bundles

With [Task](https://taskfile.dev), `task bundle` builds the installation bundle for your system: a `.dmg` on macOS, a `setup.exe` and a `.zip` on Windows, and a Flatpak on Linux (which needs `flatpak` and `flatpak-builder`). It's put into the `target/bundle/` directory.

```
task bundle
```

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
