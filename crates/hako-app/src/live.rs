//! How the live preview's markdown styling (`hako_lib::live`) looks in the editor: its marks as
//! spans in the theme's colours and fonts.

use std::ops::{Deref, Range};
use std::path::Path;

pub use hako_lib::live::{
    CodeBlock, Embed, Face, LinkHit, LinkKind, Spoiler, TaskBox, Widget, decorate, is_video,
    spoiler_text,
};
use hako_lib::live::{Fill, FillKind, Look, Mark, VIDEO_EXTS, heading_size};
use rune::{Color, LineFill, Span};

use crate::theme::Theme;

/// `hako_lib::live::Decor` with the styling Rune draws.
#[derive(Clone, Debug, Default)]
pub struct Decor {
    base: hako_lib::live::Decor,
    pub spans: Vec<Span>,
    pub fills: Vec<LineFill>,
    pub strikes: Vec<(usize, usize, Option<Color>)>,
}

impl Deref for Decor {
    type Target = hako_lib::live::Decor;

    fn deref(&self) -> &Self::Target {
        &self.base
    }
}

impl Decor {
    pub fn new(base: hako_lib::live::Decor, raw: bool, t: &Theme) -> Decor {
        let spans = base.marks.iter().map(|m| span(m, raw, t)).collect();
        let fills = base.fills.iter().map(|f| fill(f, t)).collect();
        let strikes = strikes(&base)
            .into_iter()
            .map(|(r, done)| (r.start, r.end, done.then_some(t.faint)))
            .collect();
        Decor {
            base,
            spans,
            fills,
            strikes,
        }
    }
}

fn span(m: &Mark, raw: bool, t: &Theme) -> Span {
    let body = t.body.size;
    let s = Span::new(m.range.start, m.range.end);
    match m.look {
        Look::Heading(level) => s
            .size(if raw { body } else { heading_size(level, body) })
            .weight(if level <= 2 { 680.0 } else { 640.0 }),
        Look::Bold | Look::TableHead => s.bold(),
        Look::Italic => s.italic(),
        Look::Struck | Look::Muted | Look::Number => s.color(t.muted),
        Look::InlineCode => s.mono().bg(t.code_bg, 3.0).size(body * 0.9),
        Look::CodeBlock | Look::TableSource => s.mono().size(body * 0.88),
        Look::CodeInfo => s.color(t.faint).size(body * 0.78),
        Look::Syntax(kind) => s.color(t.syntax(kind)),
        Look::Marker => s.color(t.faint),
        Look::Bullet => s.color(t.accent).weight(700.0),
        Look::TaskMarker(done) => s.mono().color(if done { t.accent } else { t.muted }),
        Look::Link => s.color(t.accent).underline(t.accent.alpha(0.4)),
        Look::WikiLink(known) => {
            let color = if known { t.accent } else { t.muted };
            s.color(color).underline(color.alpha(0.35))
        }
        Look::OpenSpoiler => s.bg(t.code_bg, 2.0),
    }
}

fn fill(f: &Fill, t: &Theme) -> LineFill {
    let l = LineFill::new(f.range.start, f.range.end);
    match f.kind {
        FillKind::Code => l.bg(t.code_bg).radius(6.0).outset(8.0, 3.0),
        FillKind::Quote => l.left_bar(3.0, t.accent.alpha(0.55)).outset(12.0, 1.0),
    }
}

/// The lines through struck text, without what the covered spoilers hide of them.
fn strikes(d: &hako_lib::live::Decor) -> Vec<(Range<usize>, bool)> {
    let mut out: Vec<_> = d
        .strikes
        .iter()
        .map(|s| (s.range.clone(), s.done))
        .collect();
    for c in &d.covered {
        out = out
            .into_iter()
            .flat_map(|(r, done)| {
                [
                    (r.start..r.end.min(c.inner.start), done),
                    (r.start.max(c.inner.end)..r.end, done),
                ]
            })
            .filter(|(r, _)| r.start < r.end)
            .collect();
    }
    out
}

const IMAGE_EXTS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif"];

/// Whether a file can be embedded in a note: an image or a video.
pub fn is_media(path: &Path) -> bool {
    let ext = path.extension().map(|x| x.to_string_lossy().to_lowercase());
    ext.is_some_and(|x| IMAGE_EXTS.contains(&x.as_str()) || VIDEO_EXTS.contains(&x.as_str()))
}

/// Whether an image file may be an animation: a GIF, or a PNG or WebP that says so up front.
pub fn is_animated(bytes: &[u8]) -> bool {
    let find = |what: &[u8]| bytes.windows(4).position(|w| w == what);
    if bytes.starts_with(b"\x89PNG") {
        // An animated PNG has an `acTL` chunk before its pixels.
        let pixels = find(b"IDAT").unwrap_or(bytes.len());
        return bytes[..pixels].windows(4).any(|w| w == b"acTL");
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..16) == Some(b"WEBPVP8X") {
        return bytes.get(20).is_some_and(|flags| flags & 0x02 != 0);
    }
    bytes.starts_with(b"GIF8")
}

/// The spoilers of a note that were clicked open. They stay open while the note is edited, and
/// close when it is loaded again.
#[derive(Debug, Default)]
pub struct Opened {
    /// The text `at` belongs to.
    text: String,
    /// Where the opening `||` of each one starts.
    at: Vec<usize>,
}

impl Opened {
    pub fn open(&mut self, at: usize, text: &str) {
        self.follow(text);
        self.text = text.to_owned();
        self.at.push(at);
    }

    /// Covers the spoiler at `at` again.
    pub fn close(&mut self, at: usize, text: &str) {
        self.follow(text);
        self.at.retain(|&o| o != at);
    }

    /// The opened spoilers in `text`, the note as it is now: moved along with what was typed
    /// before them, and without those whose opening marker was changed.
    pub fn follow(&mut self, text: &str) -> &[usize] {
        if self.at.is_empty() || self.text == text {
            return &self.at;
        }
        let (old, new) = (self.text.as_bytes(), text.as_bytes());
        let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let room = old.len().min(new.len()) - same;
        let ends = old.iter().rev().zip(new.iter().rev());
        let tail = old.len() - ends.take(room).take_while(|(a, b)| a == b).count();
        self.at.retain_mut(|at| {
            if *at >= tail {
                *at = *at + new.len() - old.len();
                return true;
            }
            *at + 2 <= same
        });
        self.text = text.to_owned();
        &self.at
    }
}

/// A piece of the text as drawn, without what is hidden: a table's cell.
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub text: String,
    pub spans: Vec<Span>,
    pub strikes: Vec<(usize, usize, Option<Color>)>,
    /// Where unchanged text comes from: its bytes in the note, and where they start in `text`.
    pieces: Vec<(Range<usize>, usize)>,
}

impl Drawn {
    /// `r` of `text`, styled with `spans`, which are for the whole note.
    pub fn new(text: &str, r: Range<usize>, spans: &[Span], d: &Decor) -> Drawn {
        let mut out = Drawn::default();
        let concealed = d.concealed.iter().map(|c| (c, ""));
        let replaced = d.replaced.iter().map(|(c, s)| (c, s.as_str()));
        let mut edits: Vec<_> = concealed
            .chain(replaced)
            .filter(|(c, _)| c.start < r.end && r.start < c.end)
            .collect();
        edits.sort_by_key(|(c, _)| c.start);
        let mut at = r.start;
        for (c, s) in edits {
            if c.start >= at {
                out.push(text, at..c.start);
                out.text.push_str(s);
            }
            at = at.max(c.end.min(r.end));
        }
        out.push(text, at..r.end);
        for s in spans {
            let (a, b) = (s.start as usize, s.end as usize);
            if a < r.end && r.start < b {
                let (a, b) = (out.shown_at(a), out.shown_at(b));
                if a < b {
                    let mut s = s.clone();
                    (s.start, s.end) = (a as u32, b as u32);
                    out.spans.push(s);
                }
            }
        }
        for &(a, b, color) in &d.strikes {
            if a < r.end && r.start < b {
                let (a, b) = (out.shown_at(a), out.shown_at(b));
                if a < b {
                    out.strikes.push((a, b, color));
                }
            }
        }
        out
    }

    fn push(&mut self, text: &str, r: Range<usize>) {
        if !r.is_empty() {
            let at = self.text.len();
            self.text.push_str(&text[r.clone()]);
            self.pieces.push((r, at));
        }
    }

    /// Where byte `at` of the note is in `text`, or what follows it when it's hidden.
    fn shown_at(&self, at: usize) -> usize {
        self.pieces
            .iter()
            .find(|(src, _)| at <= src.end)
            .map_or(self.text.len(), |(src, out)| {
                out + at.saturating_sub(src.start)
            })
    }

    /// The byte of the note drawn at byte `at` of `text`.
    pub fn source_at(&self, at: usize) -> Option<usize> {
        self.pieces
            .iter()
            .find(|(src, out)| *out <= at && at < out + src.len())
            .map(|(src, out)| src.start + at - out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deco(text: &str, sel: Option<(usize, usize)>) -> Decor {
        let base = decorate(text, sel, None, &[], false, &|t| t == "Known");
        let theme = Theme::new(&crate::config::Config::default(), false);
        Decor::new(base, false, &theme)
    }

    #[test]
    fn strikes_stop_at_covered_spoilers() {
        let d = deco("~~x ||y|| z~~", None);
        assert_eq!(d.strikes, [(2, 6, None), (7, 11, None)]);
    }

    #[test]
    fn tables_show_their_cells() {
        let text = "| *a* | b |\n|---|---|\n| [[Known\\|x]] | 1<br>2 \\| 3 |\n\nend";
        let d = deco(text, None);
        let t = &d.tables[0];
        let cell = |r: usize, c: usize| Drawn::new(text, t.rows[r][c].clone(), &d.spans, &d);
        assert_eq!(cell(0, 0).text, "a");
        assert!(cell(0, 0).spans.iter().any(|s| s.italic && s.end == 1));
        assert_eq!(cell(1, 0).text, "x");
        assert_eq!(cell(1, 1).text, "1\n2 | 3");
        assert_eq!(cell(1, 1).source_at(2), text.find("2 "));
        assert_eq!(d.links[0].kind, LinkKind::Wiki("Known".into()));
        // While the caret is in it, it's markdown; a selection over it doesn't change it.
        assert!(deco(text, Some((3, 3))).tables.is_empty());
        let all = deco(text, Some((0, text.len())));
        assert_eq!(all.tables.len(), 1);
        assert_eq!(all.concealed, d.concealed);
    }

    #[test]
    fn opened_spoilers_move_with_the_text() {
        let mut o = Opened::default();
        o.open(2, "a ||b|| ||c||");
        o.open(8, "a ||b|| ||c||");
        assert_eq!(o.follow("a ||bbb|| ||c||"), [2, 10]);
        assert_eq!(o.follow("xa ||bbb|| ||c||"), [3, 11]);
        o.close(11, "xa ||bbb|| ||c||");
        assert_eq!(o.follow("xa ||bbb|| ||c||"), [3]);
        o.open(11, "xa ||bbb|| ||c||");
        assert_eq!(o.follow("xa |bbb|| ||c||"), [10]);
        assert_eq!(o.follow(""), [0; 0]);
    }

    #[test]
    fn tells_animated_images() {
        let png = |chunks: &[u8]| [&b"\x89PNG\r\n\x1a\n"[..], chunks].concat();
        assert!(is_animated(&png(b"IHDR....acTL....IDAT")));
        assert!(!is_animated(&png(b"IHDR....IDAT..acTL")));
        let webp = |flags: u8| [&b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0"[..], &[flags, 0, 0, 0]].concat();
        assert!(is_animated(&webp(0x12)));
        assert!(!is_animated(&webp(0x10)));
        assert!(is_animated(b"GIF89a"));
        assert!(!is_animated(b"\xff\xd8\xff\xe0"));
    }
}
