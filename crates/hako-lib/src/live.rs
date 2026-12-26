//! Live preview: how the editor dresses the raw markdown it edits.
//!
//! The editor's text is always the note's markdown. This module parses it and returns styling
//! for it: headings, bold and italic, code and its syntax, quotes, links, and the syntax markers to hide (`**`, `#`, `[[`…) everywhere except around the caret,
//! as Obsidian's live preview does. Images, videos and rules are drawn as widgets under their line.

use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::highlight::{self, Syntax};
use crate::links;
use crate::table::{self, Table};

/// What a piece of the text is, for whoever draws it to pick colours and fonts by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Heading(u8),
    Bold,
    Italic,
    /// Struck through; the line itself is in `Decor::strikes`.
    Struck,
    InlineCode,
    /// A whole code block, fences included.
    CodeBlock,
    /// The language after a code block's opening fence.
    CodeInfo,
    Syntax(Syntax),
    /// Quotes, finished tasks and HTML.
    Muted,
    /// Markdown markers that show.
    Marker,
    /// A list's `-` or number.
    Bullet,
    Number,
    /// The raw `[ ]` of a task, ticked or not.
    TaskMarker(bool),
    Link,
    /// A link to a note, and whether that exists.
    WikiLink(bool),
    /// A table that shows as markdown, and its header.
    TableSource,
    TableHead,
    /// The text of a spoiler that isn't covered.
    OpenSpoiler,
}

/// A styled piece of the text. Later ones go over earlier ones.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub range: Range<usize>,
    pub look: Look,
}

/// A line through text.
#[derive(Clone, Debug, PartialEq)]
pub struct Strike {
    pub range: Range<usize>,
    /// It is a finished task's rather than `~~struck~~` text.
    pub done: bool,
}

/// A block whose lines are drawn on a background (code) or beside a bar (a quote).
#[derive(Clone, Debug, PartialEq)]
pub struct Fill {
    pub range: Range<usize>,
    pub kind: FillKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillKind {
    Code,
    Quote,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Widget {
    /// An image or video, by its url as written (without a `|412` width suffix), and the width
    /// that suffix asks for.
    Media {
        url: String,
        alt: String,
        width: Option<u32>,
    },
    /// A thematic break (`---`).
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Embed {
    /// A byte offset on the line the widget sits under.
    pub at: usize,
    pub widget: Widget,
    /// The widget covers its line (the markup is hidden and nothing but images is on the line)
    /// rather than sitting below it.
    pub cover: bool,
    /// Where its line starts: the images on one line are drawn side by side.
    pub line: usize,
    /// The spoiler it is in.
    pub spoiler: Option<Spoiler>,
    /// That spoiler is covered: it shows blurred until clicked.
    pub covered: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LinkKind {
    Wiki(String),
    Url(String),
    Task,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkHit {
    pub range: Range<usize>,
    pub kind: LinkKind,
    /// Shown as a finished link or checkbox (syntax hidden, caret elsewhere): a plain click
    /// follows it. Otherwise the user is editing it and clicks place the caret.
    pub rendered: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Decor {
    pub marks: Vec<Mark>,
    pub concealed: Vec<Range<usize>>,
    pub replaced: Vec<(Range<usize>, String)>,
    pub fills: Vec<Fill>,
    pub strikes: Vec<Strike>,
    pub embeds: Vec<Embed>,
    pub links: Vec<LinkHit>,
    /// List item lines, whose wrapped lines hang under the item's text rather than its marker.
    pub hangs: Vec<Hang>,
    /// Rendered checkboxes.
    pub tasks: Vec<TaskBox>,
    /// Code blocks, for their copy button.
    pub code_blocks: Vec<CodeBlock>,
    /// Tables drawn as grids. `concealed` holds only what's around and hidden inside their cells,
    /// so the cells' text can be searched.
    pub tables: Vec<Table>,
    /// The text of the spoilers that are covered. Nothing in there may be drawn, so this goes over
    /// everything else.
    pub covered: Vec<Spoiler>,
}

/// A `||spoiler||`.
#[derive(Clone, Debug, PartialEq)]
pub struct Spoiler {
    /// The byte its opening `||` starts at.
    pub at: usize,
    /// What is between its markers.
    pub inner: Range<usize>,
}

/// A code block: its bytes (fences included, trailing newline not) and the code it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeBlock {
    pub range: Range<usize>,
    pub code: String,
}

/// The font a piece of a list item's prefix is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    Body,
    Bold,
    Mono,
}

/// What a rendered `[ ]` is replaced with: blank room for the box the editor draws over it, and a
/// little space after it on top of the one in the text.
pub const BOX_ROOM: &str = "\u{2003}\u{2005}";

/// A rendered task marker, for the editor to draw its checkbox.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskBox {
    /// The byte its `[ ]` starts at.
    pub at: usize,
    pub checked: bool,
    /// What is drawn before it on its line, in the body font.
    pub before: String,
}

/// A list item's line and what comes before its text, as drawn: indentation, the marker (`•`,
/// `☐`, `1.`, or the raw `- ` while revealed) and the gap after it, each piece in its font.
#[derive(Clone, Debug, PartialEq)]
pub struct Hang {
    pub line_start: usize,
    pub prefix: Vec<(String, Face)>,
}

impl Decor {
    /// Whether byte `at` is on a drawn checkbox, which a plain click ticks.
    pub fn on_checkbox(&self, at: usize) -> bool {
        self.links
            .iter()
            .any(|l| l.kind == LinkKind::Task && l.rendered && l.range.contains(&at))
    }

    /// The covered spoiler whose text byte `at` is in.
    pub fn covered_at(&self, at: usize) -> Option<usize> {
        let hit = self.covered.iter().find(|c| c.inner.contains(&at));
        hit.map(|c| c.at)
    }

    /// The link or task marker at byte `at`.
    pub fn link_at(&self, at: usize) -> Option<&LinkHit> {
        self.links
            .iter()
            .find(|l| l.range.start <= at && at <= l.range.end)
    }
}

pub fn heading_size(level: u8, body: f32) -> f32 {
    match level {
        1 => body * 1.75,
        2 => body * 1.45,
        3 => body * 1.25,
        4 => body * 1.1,
        _ => body,
    }
}

pub const VIDEO_EXTS: [&str; 4] = ["mp4", "mov", "webm", "m4v"];

pub fn is_video(url: &str) -> bool {
    let ext = url.rsplit('.').next().unwrap_or("").to_lowercase();
    VIDEO_EXTS.contains(&ext.as_str())
}

struct Ctx<'a> {
    text: &'a str,
    sel: Option<(usize, usize)>,
    /// A byte on a line whose image markup shows anyway (its image's "show markdown" button).
    peek: Option<usize>,
    raw: bool,
    /// The markup of every embedded image, in order.
    images: Vec<Range<usize>>,
    d: Decor,
}

impl Ctx<'_> {
    // Byte searches: `at` may sit inside a multi-byte character (e.g. `r.end - 1` after an `ä`),
    // where slicing the `str` would panic. `\n` is one byte, so the results are char boundaries.
    fn line_start(&self, at: usize) -> usize {
        let b = self.text.as_bytes();
        b[..at.min(b.len())]
            .iter()
            .rposition(|&c| c == b'\n')
            .map_or(0, |i| i + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        let b = self.text.as_bytes();
        let at = at.min(b.len());
        b[at..]
            .iter()
            .position(|&c| c == b'\n')
            .map_or(b.len(), |i| at + i)
    }

    /// Whether the caret or selection touches the lines of `r`: their markers show.
    fn reveal_lines(&self, r: &Range<usize>) -> bool {
        let Some((a, b)) = self.sel else { return false };
        let (s, e) = (
            self.line_start(r.start),
            self.line_end(r.end.saturating_sub(1).max(r.start)),
        );
        a <= e && b >= s
    }

    /// Whether the caret or selection touches `r` itself. A drawn table's cells don't change with it.
    fn reveal(&self, r: &Range<usize>) -> bool {
        let Some((a, b)) = self.sel.filter(|_| !self.in_table(r.start)) else {
            return false;
        };
        a <= r.end && b >= r.start
    }

    /// Whether byte `at` is in a table drawn as a grid.
    fn in_table(&self, at: usize) -> bool {
        self.d.tables.iter().any(|t| t.range.contains(&at))
    }

    /// The text of `r` as drawn, given what is concealed and replaced so far.
    fn drawn(&self, r: Range<usize>) -> String {
        let concealed = self.d.concealed.iter().map(|c| (c, ""));
        let replaced = self.d.replaced.iter().map(|(c, s)| (c, s.as_str()));
        let mut edits: Vec<_> = concealed
            .chain(replaced)
            .filter(|(c, _)| c.start < r.end && r.start < c.end)
            .collect();
        edits.sort_by_key(|(c, _)| c.start);
        let mut out = String::new();
        let mut at = r.start;
        for (c, s) in edits {
            if c.start >= at {
                out.push_str(&self.text[at..c.start]);
                out.push_str(s);
            }
            at = at.max(c.end.min(r.end));
        }
        out.push_str(&self.text[at..r.end]);
        out
    }

    fn hide(&mut self, r: Range<usize>) {
        if !self.raw && r.start < r.end {
            self.d.concealed.push(r);
        }
    }

    fn mark(&mut self, range: Range<usize>, look: Look) {
        self.d.marks.push(Mark { range, look });
    }

    fn marker(&mut self, r: Range<usize>, hidden: bool) {
        if r.start >= r.end {
            return;
        }
        if hidden && !self.raw {
            self.d.concealed.push(r);
        } else {
            self.mark(r, Look::Marker);
        }
    }
}

/// Styling for `text` with the caret or selection at `sel` (`None` when the editor isn't
/// focused, which hides every marker). `raw` keeps every character visible and only colours.
/// `opened` has where the spoilers start that were clicked open.
/// `resolves` says whether a wiki link target names an existing note.
pub fn decorate(
    text: &str,
    sel: Option<(usize, usize)>,
    peek: Option<usize>,
    opened: &[usize],
    raw: bool,
    resolves: &dyn Fn(&str) -> bool,
) -> Decor {
    let mut cx = Ctx {
        text,
        sel,
        peek,
        raw,
        images: Vec::new(),
        d: Decor::default(),
    };
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut code_ranges: Vec<Range<usize>> = Vec::new();
    let mut code_block: Option<(Range<usize>, Option<String>, String)> = None;
    let mut item_stack: Vec<Range<usize>> = Vec::new();
    // Where blocks start, and where a `||` isn't a spoiler's.
    let (mut blocks, mut not_spoilers) = (Vec::new(), Vec::new());
    // An empty pair of strikethrough markers around the caret, about to be typed into, would open
    // a `~~~~` code block at the start of a line and swallow the rest of the note.
    let typing_strike =
        sel.filter(|&(a, b)| a == b && text[..a].ends_with("~~") && text[a..].starts_with("~~"));
    let parsed = match typing_strike {
        Some((at, _)) => Cow::Owned(format!("{}xxxx{}", &text[..at - 2], &text[at + 2..])),
        None => Cow::Borrowed(text),
    };
    for (ev, r) in Parser::new_ext(&parsed, opts).into_offset_iter() {
        match &ev {
            Event::Rule => blocks.push(r.start),
            Event::Start(tag) if is_block(tag) => {
                blocks.push(r.start);
                if matches!(tag, Tag::Table(_)) {
                    not_spoilers.push(r.clone());
                }
            }
            _ => {}
        }
        match ev {
            Event::Start(Tag::Heading { level, .. }) => heading(&mut cx, r, level),
            Event::Start(Tag::Emphasis) => inline_pair(&mut cx, r, 1, Look::Italic),
            Event::Start(Tag::Strong) => inline_pair(&mut cx, r, 2, Look::Bold),
            Event::Start(Tag::Strikethrough) => {
                let n = text[r.clone()]
                    .bytes()
                    .take_while(|&b| b == b'~')
                    .count()
                    .clamp(1, 2);
                if r.end >= r.start + 2 * n {
                    cx.d.strikes.push(Strike {
                        range: r.start + n..r.end - n,
                        done: false,
                    });
                }
                inline_pair(&mut cx, r, n, Look::Struck);
            }
            Event::Code(_) => {
                code_ranges.push(r.clone());
                let n = text[r.clone()].bytes().take_while(|&b| b == b'`').count();
                cx.mark(r.clone(), Look::InlineCode);
                let hidden = !cx.reveal(&r);
                if r.end >= r.start + 2 * n {
                    cx.marker(r.start..r.start + n, hidden);
                    cx.marker(r.end - n..r.end, hidden);
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                code_ranges.push(r.clone());
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        Some(info.split_whitespace().next().unwrap_or("").to_owned())
                    }
                    CodeBlockKind::Indented => None,
                };
                code_block = Some((r, lang, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((r, lang, code)) = code_block.take() {
                    let end = r.start + text[r.clone()].trim_end_matches(['\n', '\r']).len();
                    // The line ending before the closing fence isn't part of the code.
                    let trimmed = code.strip_suffix('\n').unwrap_or(&code);
                    let code = trimmed.strip_suffix('\r').unwrap_or(trimmed).to_owned();
                    cx.d.code_blocks.push(CodeBlock {
                        range: r.start..end,
                        code,
                    });
                    code_block_decor(&mut cx, r, lang);
                }
            }
            Event::Text(t) if code_block.is_some() => {
                if let Some((_, _, code)) = &mut code_block {
                    code.push_str(&t);
                }
            }
            Event::Start(Tag::BlockQuote(_)) => quote(&mut cx, r),
            Event::Start(Tag::Item) => {
                list_item(&mut cx, r.clone());
                item_stack.push(r);
            }
            Event::End(TagEnd::Item) => {
                item_stack.pop();
            }
            Event::TaskListMarker(checked) => {
                let hidden = !cx.reveal_lines(&r);
                cx.d.links.push(LinkHit {
                    range: r.clone(),
                    kind: LinkKind::Task,
                    rendered: hidden && !raw,
                });
                if hidden && !raw {
                    let before = cx.drawn(cx.line_start(r.start)..r.start);
                    cx.d.tasks.push(TaskBox {
                        at: r.start,
                        checked,
                        before,
                    });
                    cx.d.replaced.push((r.clone(), BOX_ROOM.into()));
                } else {
                    cx.mark(r.clone(), Look::TaskMarker(checked));
                }
                if checked && !item_stack.is_empty() {
                    let end = cx.line_end(r.end);
                    if r.end + 1 < end {
                        cx.d.strikes.push(Strike {
                            range: r.end + 1..end,
                            done: true,
                        });
                        cx.mark(r.end..end, Look::Muted);
                    }
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => link(&mut cx, r, dest_url.to_string()),
            Event::Start(Tag::Image { dest_url, .. }) => image(&mut cx, r, dest_url.to_string()),
            Event::Rule => {
                let hidden = !cx.reveal_lines(&r);
                let end = cx.line_end(r.start);
                cx.marker(r.start..end, hidden);
                if hidden && !raw {
                    cx.d.embeds.push(Embed {
                        at: r.start,
                        widget: Widget::Rule,
                        cover: false,
                        line: cx.line_start(r.start),
                        spoiler: None,
                        covered: false,
                    });
                }
            }
            Event::Start(Tag::Table(_)) => {
                if let Some(t) = grid(&cx, r.clone()) {
                    cx.d.tables.push(t);
                    continue;
                }
                cx.mark(r.clone(), Look::TableSource);
                for (i, b) in text[r.clone()].bytes().enumerate() {
                    if b == b'|' {
                        cx.mark(r.start + i..r.start + i + 1, Look::Marker);
                    }
                }
            }
            Event::Start(Tag::TableHead) if !cx.in_table(r.start) => cx.mark(r, Look::TableHead),
            Event::Html(_) | Event::InlineHtml(_) => cx.mark(r, Look::Muted),
            _ => {}
        }
    }
    code_ranges.sort_by_key(|r| r.start);
    wiki(&mut cx, &code_ranges, resolves);
    not_spoilers.extend(code_ranges.iter().cloned());
    not_spoilers.extend(cx.d.links.iter().map(|l| l.range.clone()));
    not_spoilers.extend(cx.images.iter().cloned());
    let markers = spoilers(&mut cx, &not_spoilers, &blocks, opened);
    cover_lines(&mut cx, &markers);
    bare_urls(&mut cx, &code_ranges);
    tables(&mut cx);
    let mut d = cx.d;
    d.concealed.sort_by_key(|r| r.start);
    d.replaced.sort_by_key(|(r, _)| r.start);
    // Never replace bytes that are concealed (concealing wins anyway; keep the list clean).
    let concealed = d.concealed.clone();
    d.replaced
        .retain(|(r, _)| !concealed.iter().any(|c| c.start < r.end && r.start < c.end));
    d
}

/// The table at `r`, when it's drawn as a grid: not in the raw view, nor while its markdown is
/// being typed.
fn grid(cx: &Ctx, r: Range<usize>) -> Option<Table> {
    let t = Table::parse(cx.text, r).filter(|_| !cx.raw)?;
    let typing = cx
        .sel
        .is_some_and(|(a, b)| a == b && t.range.start <= a && a <= t.range.end);
    (!typing).then_some(t)
}

/// Hides the markdown between and inside the cells of the tables drawn as grids.
fn tables(cx: &mut Ctx) {
    for t in std::mem::take(&mut cx.d.tables) {
        // Images don't fit in a cell: their markdown shows.
        let (inside, outside) = std::mem::take(&mut cx.d.embeds)
            .into_iter()
            .partition(|e| t.range.contains(&e.at));
        cx.d.embeds = outside;
        let images: Vec<Embed> = inside;
        cx.d.concealed
            .retain(|c| !images.iter().any(|e| e.at == c.start));
        let mut at = t.range.start;
        for cell in t.rows.iter().flatten() {
            cx.hide(at..cell.start);
            at = cell.end;
            let bytes = cx.text.as_bytes();
            for i in cell.clone() {
                if bytes[i..].starts_with(b"\\|") {
                    cx.hide(i..i + 1);
                } else if bytes[i] == b'<'
                    && let Some(n) = table::line_break(&cx.text[i..cell.end])
                {
                    cx.d.replaced.push((i..i + n, "\n".into()));
                }
            }
        }
        cx.hide(at..t.range.end);
        cx.d.tables.push(t);
    }
}

fn heading(cx: &mut Ctx, r: Range<usize>, level: HeadingLevel) {
    let level = level as u8;
    let text = &cx.text[r.clone()];
    // Only `#` headings. A line underlined with `=` or `-` (a setext heading) stays plain text:
    // a stray `-` under a line shouldn't turn it into a heading.
    if !text.trim_start_matches([' ', '\t']).starts_with('#') {
        return;
    }
    let end = r.start + text.trim_end_matches(['\n', '\r']).len();
    cx.mark(r.start..end, Look::Heading(level));
    let hashes = text.bytes().take_while(|&b| b == b'#').count();
    if hashes > 0 {
        let spaces = text[hashes..]
            .bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();
        let hidden = !cx.reveal_lines(&r);
        cx.marker(r.start..r.start + hashes + spaces, hidden);
    }
}

fn inline_pair(cx: &mut Ctx, r: Range<usize>, n: usize, look: Look) {
    if r.end < r.start + 2 * n {
        return;
    }
    cx.mark(r.clone(), look);
    let hidden = !cx.reveal(&r);
    cx.marker(r.start..r.start + n, hidden);
    cx.marker(r.end - n..r.end, hidden);
}

fn code_block_decor(cx: &mut Ctx, r: Range<usize>, lang: Option<String>) {
    let text = cx.text;
    let block = &text[r.clone()];
    let block_end = r.start + block.trim_end_matches(['\n', '\r']).len();
    cx.d.fills.push(Fill {
        range: r.start..block_end.max(r.start + 1),
        kind: FillKind::Code,
    });
    cx.mark(r.start..block_end, Look::CodeBlock);
    let fenced = lang.is_some();
    let (content_start, content_end) = if fenced {
        let first_end = cx.line_end(r.start);
        let last_start = cx.line_start(block_end);
        let fence = block.trim_start().chars().next().unwrap_or('`');
        let closed =
            last_start > first_end && text[last_start..block_end].trim_start().starts_with(fence);
        let hidden = !cx.reveal_lines(&r);
        // Opening fence: hide the backticks, keep the language name small and faint.
        let ticks = text[r.start..first_end]
            .bytes()
            .take_while(|&b| b == b'`' || b == b'~' || b == b' ')
            .count();
        let line_start = cx.line_start(r.start);
        // Without a language nothing would be left on the line, so it goes altogether, unless
        // it's all the block has or something else is on it (a list marker, a quote's `>`).
        let has_code = if closed { last_start > first_end + 1 } else { block_end > first_end + 1 };
        let skip = hidden
            && has_code
            && text[line_start..r.start].trim().is_empty()
            && text[r.start + ticks..first_end].trim().is_empty();
        if skip && !cx.raw {
            cx.hide(line_start..first_end + 1);
        } else {
            cx.marker(r.start..r.start + ticks, hidden);
        }
        cx.mark(r.start + ticks..first_end, Look::CodeInfo);
        if closed {
            // The closing fence goes with its line, so the block ends at its last line of code.
            // Not in an empty block without a language: nothing would be left to draw it on.
            let empty = text[r.start + ticks..last_start].trim().is_empty() && !has_code;
            let from = if hidden && !cx.raw && !empty { last_start - 1 } else { last_start };
            cx.marker(from..block_end, hidden);
            (
                (first_end + 1).min(block_end),
                last_start.saturating_sub(1).max(first_end),
            )
        } else {
            ((first_end + 1).min(block_end), block_end)
        }
    } else {
        (r.start, block_end)
    };
    if content_end > content_start {
        let code = &text[content_start..content_end];
        let lang = lang.filter(|l| !l.is_empty());
        for (t, kind) in highlight::highlight(lang.as_deref(), code) {
            let range = content_start + t.start..content_start + t.end;
            cx.mark(range, Look::Syntax(kind));
        }
    }
}

fn quote(cx: &mut Ctx, r: Range<usize>) {
    let end = r.start + cx.text[r.clone()].trim_end_matches(['\n', '\r']).len();
    cx.d.fills.push(Fill {
        range: r.start..end.max(r.start + 1),
        kind: FillKind::Quote,
    });
    cx.mark(r.start..end, Look::Muted);
    let mut at = r.start;
    while at < end {
        let le = cx.line_end(at);
        let line = &cx.text[at..le];
        let lead = line.len() - line.trim_start().len();
        if line.trim_start().starts_with('>') {
            let m = at + lead;
            let mut m_end = m + 1;
            if cx.text.as_bytes().get(m_end) == Some(&b' ') {
                m_end += 1;
            }
            let hidden = !cx.reveal_lines(&(at..le));
            cx.marker(m..m_end, hidden);
        }
        at = le + 1;
    }
}

fn list_item(cx: &mut Ctx, r: Range<usize>) {
    let text = &cx.text[r.clone()];
    let b = text.as_bytes();
    let Some(&first) = b.first() else { return };
    // An item that starts on its parent's line (`- 30. Geburtstag`, `- - x`) is just text:
    // only indentation and quote markers may come before a marker.
    let line_start = cx.line_start(r.start);
    if !cx.text[line_start..r.start]
        .bytes()
        .all(|c| matches!(c, b' ' | b'\t' | b'>'))
    {
        return;
    }
    let line = r.start..cx.line_end(r.start);
    let hidden = !cx.reveal_lines(&line);
    hang(cx, r.start, hidden && !cx.raw);
    if matches!(first, b'-' | b'*' | b'+') {
        cx.mark(r.start..r.start + 1, Look::Bullet);
        let rest = &text[1..];
        let is_task = rest.len() >= 4
            && rest.as_bytes()[0] == b' '
            && rest.as_bytes()[1] == b'['
            && matches!(rest.as_bytes()[2], b' ' | b'x' | b'X')
            && rest.as_bytes()[3] == b']';
        if hidden && !cx.raw {
            if is_task {
                // The checkbox stands in for the bullet.
                cx.d.concealed.push(r.start..r.start + 2);
            } else {
                cx.d.replaced.push((r.start..r.start + 1, "•".into()));
            }
        }
    } else {
        let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 && matches!(b.get(digits), Some(b'.') | Some(b')')) {
            cx.mark(r.start..r.start + digits + 1, Look::Number);
        }
    }
}

/// Records the prefix of the list item whose marker is at `at`, as `list_item` and the task
/// marker draw it (`shown`: rendered, rather than raw while the caret is on the line).
fn hang(cx: &mut Ctx, at: usize, shown: bool) {
    let line_start = cx.line_start(at);
    let lead = &cx.text[line_start..at];
    // Only items that start their line (not one after a `> ` quote marker, say).
    if !lead.bytes().all(|b| b == b' ' || b == b'\t') {
        return;
    }
    let item = &cx.text[at..cx.line_end(at)];
    let gap = |from: usize| {
        item.get(from..)
            .unwrap_or("")
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect::<String>()
    };
    let b = item.as_bytes();
    let mut prefix = vec![(lead.to_owned(), Face::Body)];
    if matches!(b.first(), Some(b'-' | b'*' | b'+')) {
        let task = b.len() >= 5
            && b[1] == b' '
            && b[2] == b'['
            && matches!(b[3], b' ' | b'x' | b'X')
            && b[4] == b']';
        if task {
            if shown {
                // `- ` is hidden and `[ ]` drawn as a box.
                prefix.push((BOX_ROOM.into(), Face::Body));
            } else {
                prefix.push((item[..1].into(), Face::Bold));
                prefix.push((gap(1), Face::Body));
                prefix.push((item[2..5].into(), Face::Mono));
            }
            prefix.push((gap(5), Face::Body));
        } else {
            prefix.push((
                if shown { "•".into() } else { item[..1].into() },
                Face::Bold,
            ));
            prefix.push((gap(1), Face::Body));
        }
    } else {
        let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 || !matches!(b.get(digits), Some(b'.' | b')')) {
            return;
        }
        prefix.push((item[..digits + 1].into(), Face::Body));
        let space = gap(digits + 1);
        let task = digits + 1 + space.len();
        prefix.push((space, Face::Body));
        if let Some(m) = item.get(task..task + 3)
            && matches!(m, "[ ]" | "[x]" | "[X]")
            && matches!(b.get(task + 3), None | Some(b' ' | b'\t'))
        {
            prefix.push(if shown { (BOX_ROOM.into(), Face::Body) } else { (m.into(), Face::Mono) });
            prefix.push((gap(task + 3), Face::Body));
        }
    }
    prefix.retain(|(s, _)| !s.is_empty());
    cx.d.hangs.push(Hang { line_start, prefix });
}

fn link(cx: &mut Ctx, r: Range<usize>, url: String) {
    let src = &cx.text[r.clone()];
    if src.starts_with('<') {
        // Autolink `<https://…>`.
        cx.mark(r.clone(), Look::Link);
        let hidden = !cx.reveal(&r);
        cx.marker(r.start..r.start + 1, hidden);
        cx.marker(r.end - 1..r.end, hidden);
    } else if src.starts_with('[') {
        let Some(close) = find_label_end(src) else {
            return;
        };
        let text_range = r.start + 1..r.start + close;
        cx.mark(text_range, Look::Link);
        let hidden = !cx.reveal(&r);
        cx.marker(r.start..r.start + 1, hidden);
        cx.marker(r.start + close..r.end, hidden);
    } else {
        return;
    }
    let rendered = !cx.raw && !cx.reveal(&r);
    cx.d.links.push(LinkHit {
        range: r,
        kind: LinkKind::Url(url),
        rendered,
    });
}

/// The index of the `]` closing a link label starting at `src[0] == '['`.
fn find_label_end(src: &str) -> Option<usize> {
    let mut depth = 0;
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn image(cx: &mut Ctx, r: Range<usize>, url: String) {
    let src = &cx.text[r.clone()];
    let alt = src
        .strip_prefix("![")
        .and_then(|s| find_label_end(&format!("[{s}")).map(|e| s[..e - 1].to_owned()))
        .unwrap_or_default();
    let line = cx.line_start(r.start)..cx.line_end(r.end);
    let peeked = cx.peek.is_some_and(|p| line.start <= p && p <= line.end);
    let hidden = !cx.reveal_lines(&line) && !peeked;
    if hidden && !cx.raw {
        cx.hide(r.clone());
    } else {
        cx.mark(r.clone(), Look::Marker);
    }
    let (url, width) = links::split_width(&url);
    let url = url.to_owned();
    if !cx.raw && !links::is_external(&url) {
        cx.images.push(r.clone());
        cx.d.embeds.push(Embed {
            at: r.start,
            widget: Widget::Media { url, alt, width },
            cover: hidden,
            line: line.start,
            spoiler: None,
            covered: false,
        });
    }
}

/// Images with nothing else on their line take the line's place until the caret or their button
/// asks for the markup; ones inside a paragraph sit below its line. `markers` are the `||` of
/// spoilers, which don't count as something else.
fn cover_lines(cx: &mut Ctx, markers: &[usize]) {
    let is_blank = |r: Range<usize>| {
        let marker = |i: usize| markers.iter().any(|&m| m <= i && i < m + 2);
        let text = &cx.text[r.clone()];
        text.char_indices()
            .all(|(i, c)| c.is_whitespace() || marker(r.start + i))
    };
    for e in cx.d.embeds.iter_mut().filter(|e| e.cover) {
        let mut at = e.line;
        let mut blank = true;
        for r in cx.images.iter().filter(|r| r.start >= e.line) {
            // The rest of the line, or what's before the next image on it.
            let gap = at..r.start.max(at);
            if cx.text[gap.clone()].contains('\n') {
                break;
            }
            blank &= is_blank(gap);
            at = at.max(r.end);
        }
        let rest = cx.text[at..].find('\n').map_or(cx.text.len(), |i| at + i);
        e.cover = blank && is_blank(at..rest);
    }
}

fn wiki(cx: &mut Ctx, code: &[Range<usize>], resolves: &dyn Fn(&str) -> bool) {
    for l in links::wiki_links_with(cx.text, code) {
        let look = Look::WikiLink(resolves(&l.target));
        let start = l.range.start + usize::from(l.embed);
        let inner = start + 2..l.range.end - 2;
        let hidden = !cx.reveal(&l.range);
        cx.marker(l.range.start..inner.start, hidden);
        cx.marker(inner.end..l.range.end, hidden);
        if let Some(pipe) = cx.text[inner.clone()].find('|') {
            // `[[target|alias]]` shows only the alias.
            cx.marker(inner.start..inner.start + pipe + 1, hidden);
            cx.mark(inner.start + pipe + 1..inner.end, look);
        } else {
            cx.mark(inner, look);
        }
        cx.d.links.push(LinkHit {
            range: l.range.clone(),
            kind: LinkKind::Wiki(l.target.clone()),
            rendered: hidden && !cx.raw,
        });
    }
}

/// Whether `tag` starts a block, which a spoiler can't go on into.
fn is_block(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::BlockQuote(_)
            | Tag::CodeBlock(_)
            | Tag::HtmlBlock
            | Tag::List(_)
            | Tag::Item
            | Tag::Table(_)
    )
}

/// The `||spoilers||` in `text`, markers included. A marker in a `skip` range or after a `\` is
/// just text, and so is one with a space on its inner side (`a || b`). `blocks` has where the
/// text's blocks start; a spoiler may run over several lines, but not into another block.
fn find_spoilers(text: &str, skip: &[Range<usize>], blocks: &[usize]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    let mut i = 0;
    while let Some(at) = text[i..].find("||").map(|n| i + n) {
        if let Some(r) = skip.iter().find(|r| r.contains(&at)) {
            i = r.end;
            continue;
        }
        if text[..at].ends_with('\\') {
            i = at + 1;
            continue;
        }
        i = at + 2;
        open = open.filter(|&o| !blocks.iter().any(|&b| o < b && b <= at));
        match open {
            Some(o) if o + 2 < at && !text[..at].ends_with(char::is_whitespace) => {
                out.push(o..i);
                open = None;
            }
            _ if text[i..].starts_with(|c: char| !c.is_whitespace()) => open = Some(at),
            _ => {}
        }
    }
    out
}

/// The text inside the spoilers of a single line of markdown.
pub fn spoiler_text(line: &str) -> Vec<Range<usize>> {
    let mut skip = links::code_ranges(line);
    skip.extend(links::wiki_links(line).into_iter().map(|l| l.range));
    let found = find_spoilers(line, &skip, &[]).into_iter();
    found.map(|r| r.start + 2..r.end - 2).collect()
}

/// Covers the spoilers, except for `opened` ones and the one the caret is in. Returns where their
/// markers are.
fn spoilers(cx: &mut Ctx, skip: &[Range<usize>], blocks: &[usize], opened: &[usize]) -> Vec<usize> {
    let mut markers = Vec::new();
    for r in find_spoilers(cx.text, skip, blocks) {
        let inner = r.start + 2..r.end - 2;
        // The markdown of an image in it may show without the caret being right there.
        let image_shown = cx
            .images
            .iter()
            .any(|i| inner.start <= i.start && i.end <= inner.end && !cx.d.concealed.contains(i));
        let hidden = !cx.reveal(&r) && !image_shown;
        cx.marker(r.start..inner.start, hidden);
        cx.marker(inner.end..r.end, hidden);
        markers.extend([r.start, inner.end]);
        // Only right inside: next to it, or with everything selected, it stays covered.
        let editing = cx
            .sel
            .is_some_and(|(a, b)| inner.start <= a && b <= inner.end);
        if cx.raw {
            continue;
        }
        let covered = !editing && !opened.contains(&r.start);
        let spoiler = Spoiler { at: r.start, inner };
        let inner = &spoiler.inner;
        for e in &mut cx.d.embeds {
            if inner.contains(&e.at) {
                e.spoiler = Some(spoiler.clone());
                e.covered = covered;
            }
        }
        if !covered {
            // Tinted, to tell it was one. Below everything else.
            let tint = Mark {
                range: inner.clone(),
                look: Look::OpenSpoiler,
            };
            cx.d.marks.insert(0, tint);
            continue;
        }
        cx.d.covered.push(spoiler);
    }
    markers
}

/// `https://…` written bare in text.
fn bare_urls(cx: &mut Ctx, code: &[Range<usize>]) {
    let text = cx.text;
    let mut from = 0;
    while let Some(rel) = text[from..].find("http") {
        let start = from + rel;
        from = start + 4;
        let rest = &text[start..];
        if !(rest.starts_with("http://") || rest.starts_with("https://")) {
            continue;
        }
        if start > 0 && matches!(text.as_bytes()[start - 1], b'(' | b'<' | b'[' | b'/') {
            continue;
        }
        if code.iter().any(|c| c.start <= start && start < c.end)
            || cx
                .d
                .links
                .iter()
                .any(|l| l.range.start <= start && start < l.range.end)
        {
            continue;
        }
        let len = rest
            .find(|c: char| c.is_whitespace() || c == '>' || c == ')')
            .unwrap_or(rest.len());
        // The end of a spoiler the URL is in.
        let len = rest[..len].find("||").unwrap_or(len);
        let url = rest[..len].trim_end_matches(['.', ',', ';', ':', '!', '?', '"', '\'']);
        let end = start + url.len();
        cx.mark(start..end, Look::Link);
        let rendered = !cx.raw && !cx.reveal(&(start..end));
        cx.d.links.push(LinkHit {
            range: start..end,
            kind: LinkKind::Url(url.to_owned()),
            rendered,
        });
        from = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn concealed_text(text: &str, d: &Decor) -> String {
        let mut out = String::new();
        let mut at = 0;
        for r in &d.concealed {
            if r.start >= at {
                out.push_str(&text[at..r.start]);
                at = r.end;
            }
        }
        out.push_str(&text[at..]);
        out
    }

    fn deco(text: &str, sel: Option<(usize, usize)>) -> Decor {
        decorate(text, sel, None, &[], false, &|t| t == "Known")
    }

    #[test]
    fn spoilers_are_covered_until_opened() {
        let covered = |text: &str, sel, opened: &[usize]| {
            let d = decorate(text, sel, None, opened, false, &|_| true);
            let inner = d.covered.iter().map(|c| text[c.inner.clone()].to_owned());
            (inner.collect::<Vec<_>>(), concealed_text(text, &d))
        };
        let text = "a ||b **c**|| d ||e||";
        assert_eq!(
            covered(text, None, &[]),
            (vec!["b **c**".into(), "e".into()], "a b c d e".into())
        );
        assert_eq!(covered(text, None, &[2]).0, ["e"]);
        // The caret in one shows it. Beside one, or all selected, it's only the markers.
        assert_eq!(covered(text, Some((5, 5)), &[]).0, ["e"]);
        let end = text.len();
        let (inner, shown) = covered(text, Some((end, end)), &[]);
        assert_eq!((inner.len(), shown.as_str()), (2, "a b c d ||e||"));
        assert_eq!(covered(text, Some((0, end)), &[]).0.len(), 2);
        for inner in [
            "`b c`", "*b c*", "*b c**", "**b**", "~~b~~", "[[b]]", "[b](c)",
        ] {
            assert_eq!(covered(&format!("||{inner}||"), None, &[]).0, [inner]);
        }
        // Over a line break, but not into another block.
        assert_eq!(covered("||a\nb||", None, &[]).0, ["a\nb"]);
        for text in [
            "||a\n\nb||",
            "- ||a\n- b||",
            "if a || b, or c || d",
            "`||a||`",
            "\\||a||",
            "||||",
            "| a || b || c |\n|---|---|---|---|---|\n| 1 || 2 || 3 |",
        ] {
            assert!(covered(text, None, &[]).0.is_empty(), "{text:?}");
        }
        // URLs end where their spoiler does.
        let d = deco("||https://a.b||", None);
        assert_eq!(d.links[0].kind, LinkKind::Url("https://a.b".into()));
    }

    #[test]
    fn images_in_spoilers_keep_their_place() {
        let text = "||![](a.png)||\n||text ![](b.png)||\n![](c.png)";
        let d = deco(text, None);
        let spoiler = |e: &Embed| e.spoiler.as_ref().map(|s| (s.at, e.covered));
        let embeds: Vec<_> = d.embeds.iter().map(|e| (e.cover, spoiler(e))).collect();
        let covered = |at| Some((at, true));
        assert_eq!(
            embeds,
            [(true, covered(0)), (false, covered(15)), (true, None)]
        );
        // With the caret on its line the markup shows, spoiler markers too, still covered.
        let d = deco(text, Some((0, 0)));
        assert!(concealed_text(text, &d).starts_with("||![](a.png)||"));
        assert_eq!(spoiler(&d.embeds[0]), covered(0));
        // Right in its markup, it's uncovered.
        let d = deco(text, Some((4, 4)));
        assert_eq!(spoiler(&d.embeds[0]), Some((0, false)));
    }

    #[test]
    fn only_hash_lines_are_headings() {
        for text in [
            "foo\n-\n",
            "foo\n- \n",
            "foo\n---\n",
            "foo\n=\n",
            "foo\n===\n",
        ] {
            let d = deco(text, None);
            assert!(
                d.marks.is_empty() && d.concealed.is_empty(),
                "{text:?} was styled: {:?}",
                d.marks
            );
        }
        let d = deco("# foo\n", None);
        assert!(!d.marks.is_empty());
        assert_eq!(concealed_text("# foo\n", &d), "foo\n");
    }

    #[test]
    fn hides_markers_away_from_the_caret() {
        let text = "# Title\n\nSome **bold** and *it* and `code` [[Known]] [[x|alias]].\n";
        let d = deco(text, None);
        assert_eq!(
            concealed_text(text, &d),
            "Title\n\nSome bold and it and code Known alias.\n"
        );
        let wiki: Vec<_> = d
            .links
            .iter()
            .filter_map(|l| if let LinkKind::Wiki(t) = &l.kind { Some(t.as_str()) } else { None })
            .collect();
        assert_eq!(wiki, vec!["Known", "x"]);
    }

    #[test]
    fn shows_markers_where_the_caret_is() {
        let text = "# Title\n\nSome **bold** text\n";
        let at = text.find("bold").unwrap();
        let d = deco(text, Some((at, at)));
        assert_eq!(concealed_text(text, &d), "Title\n\nSome **bold** text\n");
        let d = deco(text, Some((3, 3)));
        assert_eq!(concealed_text(text, &d), "# Title\n\nSome bold text\n");
    }

    #[test]
    fn images_become_embeds_and_lists_get_bullets() {
        let text = "- one\n\n- [x] done\n\n![cat](.assets/cat.png)\n\n---\n";
        let d = deco(text, None);
        assert!(d.replaced.iter().any(|(_, s)| s == "•"));
        assert!(d.tasks.iter().any(|t| t.checked));
        assert!(d.embeds.iter().any(|e| e.widget
            == Widget::Media {
                url: ".assets/cat.png".into(),
                alt: "cat".into(),
                width: None
            }));
        assert!(d.embeds.iter().any(|e| e.widget == Widget::Rule));
        assert!(d.links.iter().any(|l| l.kind == LinkKind::Task));
    }

    #[test]
    fn a_lone_image_covers_its_line_until_revealed() {
        let text = "Intro\n![cat](cat.png)\nSee ![dog](dog.png) here\n";
        let cover = |sel, peek| {
            let d = decorate(text, sel, peek, &[], false, &|_| true);
            d.embeds.iter().map(|e| e.cover).collect::<Vec<_>>()
        };
        // Alone on its line: covers it. Inside a paragraph: sits below.
        assert_eq!(cover(None, None), [true, false]);
        // The caret on the line, or the image's button, shows the markup instead.
        let cat = text.find("![cat").unwrap();
        assert_eq!(cover(Some((cat + 2, cat + 2)), None), [false, false]);
        assert_eq!(cover(None, Some(cat)), [false, false]);
        let d = decorate(text, None, Some(cat), &[], false, &|_| true);
        assert_eq!(
            concealed_text(text, &d),
            "Intro\n![cat](cat.png)\nSee  here\n"
        );
    }

    #[test]
    fn images_on_one_line_cover_it_together() {
        let text = "![a](a.png) ![b](b.png)\n![c](c.png)\n![d](d.png) and ![e](e.png)\n";
        let row = |sel| {
            let d = deco(text, sel);
            d.embeds
                .iter()
                .map(|e| (e.line, e.cover))
                .collect::<Vec<_>>()
        };
        let (c, d) = (text.find("![c").unwrap(), text.find("![d").unwrap());
        assert_eq!(
            row(None),
            [(0, true), (0, true), (c, true), (d, false), (d, false)]
        );
        // The caret in one shows the markup of both.
        assert_eq!(row(Some((2, 2)))[..3], [(0, false), (0, false), (c, true)]);
    }

    #[test]
    fn list_lines_record_their_prefix_as_drawn() {
        let text = "- a\n  - [ ] b\n12. c\n> - d\n";
        let prefixes = |sel| {
            deco(text, sel)
                .hangs
                .into_iter()
                .map(|h| (h.line_start, h.prefix))
                .collect::<Vec<_>>()
        };
        let s = |s: &str, f| (s.to_owned(), f);
        let rendered = vec![
            (0, vec![s("•", Face::Bold), s(" ", Face::Body)]),
            (
                4,
                vec![
                    s("  ", Face::Body),
                    s(BOX_ROOM, Face::Body),
                    s(" ", Face::Body),
                ],
            ),
            (14, vec![s("12.", Face::Body), s(" ", Face::Body)]),
        ];
        assert_eq!(prefixes(None), rendered);
        // The caret on the task shows its raw marker.
        let mut raw = rendered.clone();
        raw[1].1 = vec![
            s("  ", Face::Body),
            s("-", Face::Bold),
            s(" ", Face::Body),
            s("[ ]", Face::Mono),
            s(" ", Face::Body),
        ];
        assert_eq!(prefixes(Some((8, 8))), raw);
    }

    #[test]
    fn checkboxes_know_what_is_drawn_before_them() {
        let text = "- [ ] a\n  - [x] b\n1. [ ] c\n\n> - [ ] d\n";
        let d = deco(text, None);
        let tasks: Vec<_> = d
            .tasks
            .iter()
            .map(|t| (&text[t.at..t.at + 3], t.checked, t.before.as_str()))
            .collect();
        assert_eq!(
            tasks,
            [
                ("[ ]", false, ""),
                ("[x]", true, "  "),
                ("[ ]", false, "1. "),
                ("[ ]", false, ""),
            ]
        );
        // The one being edited shows its markdown instead.
        assert_eq!(deco(text, Some((7, 7))).tasks.len(), 3);
    }

    #[test]
    fn a_number_after_a_bullet_is_text() {
        let text = "- 30. Geburtstag\n- - x\n> 1. quoted\n";
        let d = deco(text, None);
        // Only the bullet is styled on its line, not `30.` or the second `-`.
        assert!(
            !d.marks
                .iter()
                .any(|m| m.range.start == 2 || m.range.start == 19)
        );
        assert_eq!(
            d.hangs.iter().map(|h| h.line_start).collect::<Vec<_>>(),
            vec![0, 17]
        );
        // A numbered item after a quote marker is still one.
        assert!(d.marks.iter().any(|m| m.range == (25..27)));
    }

    #[test]
    fn multi_byte_characters_in_lists_dont_panic() {
        let text = "- Straße\n- schön ä\n  - [ ] Größe ö\n1. ü\n> zitat ä\n# Überschrift ß\n- 🌱\n";
        for at in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
            deco(text, Some((at, at)));
            deco(text, Some((0, at)));
        }
    }

    #[test]
    fn an_image_width_suffix_sets_its_width() {
        let d = deco("![](.assets/cat.png|412)\n", None);
        assert!(d.embeds.iter().any(|e| e.widget
            == Widget::Media {
                url: ".assets/cat.png".into(),
                alt: String::new(),
                width: Some(412)
            }));
    }

    #[test]
    fn code_blocks_record_their_code_for_copying() {
        let text =
            "intro\n\n```rust\nfn main() {}\nlet x = 1;\n```\n\n    indented\n    code\n\nafter";
        let d = deco(text, None);
        let blocks: Vec<_> = d
            .code_blocks
            .iter()
            .map(|b| (&text[b.range.clone()], b.code.as_str()))
            .collect();
        assert_eq!(
            blocks,
            [
                (
                    "```rust\nfn main() {}\nlet x = 1;\n```",
                    "fn main() {}\nlet x = 1;"
                ),
                ("indented\n    code", "indented\ncode"),
            ]
        );
    }

    #[test]
    fn code_blocks_hide_fences_and_keep_content() {
        let text = "```rust\nfn main() {}\n```\nafter [[Known]]";
        let d = deco(text, None);
        let shown = concealed_text(text, &d);
        assert_eq!(shown, "rust\nfn main() {}\nafter Known");
        assert_eq!(d.fills.len(), 1);
        assert!(
            !d.links
                .iter()
                .any(|l| matches!(&l.kind, LinkKind::Wiki(t) if t != "Known"))
        );
    }

    #[test]
    fn an_empty_strikethrough_pair_is_no_code_block() {
        let text = "~~~~\nafter";
        assert!(deco(text, Some((2, 2))).code_blocks.is_empty());
        assert_eq!(deco(text, Some((7, 7))).code_blocks.len(), 1);
    }

    #[test]
    fn hidden_fences_take_no_line() {
        let shown = |text: &str, sel| concealed_text(text, &deco(text, sel));
        assert_eq!(shown("a\n```\ncode\n```\nb", None), "a\ncode\nb");
        // The caret in the block brings it back.
        assert_eq!(shown("```\ncode\n```", Some((5, 5))), "```\ncode\n```");
        // An empty block keeps a line to show, and a list item its marker's line.
        assert_eq!(shown("a\n```\n```\nb", None), "a\n\n\nb");
        assert_eq!(shown("> ```\n> code\n> ```", None).lines().count(), 3);
    }

    #[test]
    fn raw_mode_hides_nothing() {
        let text = "# T **b** [[Known]]";
        let d = decorate(text, None, None, &[], true, &|_| true);
        assert!(d.concealed.is_empty() && d.replaced.is_empty() && d.embeds.is_empty());
    }

    #[test]
    fn bare_urls_are_links() {
        let d = deco("see https://example.com/a, ok", None);
        assert!(
            d.links
                .iter()
                .any(|l| l.kind == LinkKind::Url("https://example.com/a".into()))
        );
    }
}
