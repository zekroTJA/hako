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
- Seamless and automatic remote sync via Git remote repositories
- Backlinks with graph overview
- Simple and clutter-free UI
- Tables with visual editing
- Spoilers for text and images with `||double pipes||`
- Customizable hotkeys
- Trash bin for deleted notes with automatic cleanup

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

## Installation

You can download installation bundles on the [Releases Page](https://github.com/zekroTJA/hako/releases).

Alternatively, you can clone this repository and run the [Task](https://taskfile.dev/) `bundle`. This will create the installation bundle for your system locally.

```
task bundle
```

The bundle will be put into the `target/bundle/` directory.

To build the bundle and install it on your system right away, run `install` instead.

```
task install
```
