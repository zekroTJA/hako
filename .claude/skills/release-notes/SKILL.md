---
name: release-notes
description: Write release notes for the next version from the commits since the last tag, split into New Features and Fixes. Use when asked for release notes or a changelog.
disable-model-invocation: true
allowed-tools: Bash(git describe:*), Bash(git log:*), Bash(git show:*), Bash(git diff:*), Bash(git tag:*)
---

Write release notes for the new version of Hako from the commits since the last tag.

## Steps

1. Find the last tag with `git describe --tags --abbrev=0` and list the commits after it with
   `git log <tag>..HEAD --format='--- %h %s%n%b'`.
2. Commit messages are often short one-liners, so read each commit before you describe it:
   `git show --stat <hash>` to see what it touched, and the diff itself if it's still unclear. Also read
   `git diff <tag>..HEAD -- README.md`, since the README's feature descriptions are often the best wording
   for what changed.
3. Leave out changes users won't notice: version bumps, README or CLAUDE.md edits, build or taskfile
   changes, refactors and tests.
4. If one commit only finishes another (for example, the `hako-static` website catching up with the app),
   fold it into that entry instead of listing it on its own.

## Format

Output the notes in a fenced markdown block, with these two sections (leave out a section that would be empty):

```
## New Features
- Markdown tables are now rendered and editable.
- Images can now be enlarged by double-clicking.
- Added `hako-static` to generate static web pages from your workspaces. See [the Readme section](https://github.com/zekroTJA/hako#publish-a-workspace-as-a-website) for more information.

## Fixes
- Image flickering should now be fixed.
```

- Keep each entry short: one sentence, two at most. Describe what the user can now do or what behaves
  differently, not how it was implemented.
- Name hotkeys the way the README does (e.g. Ctrl/⌘+F).
- Link the README section when a feature needs more explanation than fits in a line.

After the block, briefly say which commits you left out or merged into other entries, and anything you
weren't sure about, so the user can check it.
