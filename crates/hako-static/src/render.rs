//! A note's body as HTML. What markdown means and what of it shows is up to the styling the app
//! uses too (`hako_lib::live`): this turns the text into the lines the app draws, with elements
//! for the marks on them.

use std::fmt::Write;
use std::ops::Range;

use hako_lib::icons::{self, Glyph};
use hako_lib::live::{self, BOX_ROOM, Decor, Embed, FillKind, LinkKind, Look, Widget};
use hako_lib::media::{MediaSize, media_rows};
use hako_lib::table::{Align, Table};

/// How wide a note's text is, at most.
pub const COLUMN: f32 = 624.0;

/// An embedded file.
#[derive(Clone, Debug, PartialEq)]
pub enum Media {
    Image {
        src: String,
        size: Option<(f32, f32)>,
    },
    Video {
        src: String,
    },
    Missing,
}

/// Where a note's links and embeds lead to on the website.
pub trait Targets {
    fn wiki(&self, target: &str) -> Option<String>;
    fn url(&self, url: &str) -> Option<String>;
    fn media(&self, url: &str) -> Media;
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Browsers would take it for a line break.
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn svg(g: &Glyph) -> String {
    format!(
        r#"<svg class="ic" viewBox="0 0 16 16" fill="none" aria-hidden="true">{}</svg>"#,
        g.body
    )
}

/// An element around a piece of text.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrap {
    /// A covered spoiler, by where it starts.
    Spoiler(usize),
    /// `Decor::links` at this index.
    Link(usize),
    Strike {
        done: bool,
    },
    Look(Look),
}

struct Style {
    range: Range<usize>,
    wrap: Wrap,
}

struct Renderer<'a> {
    text: &'a str,
    d: Decor,
    targets: &'a dyn Targets,
    /// From the outermost to the innermost.
    styles: Vec<Style>,
    /// The styles on each line of the text.
    on_line: Vec<Vec<usize>>,
    /// Where the lines of the text start.
    starts: Vec<usize>,
    /// What shows in place of the text: nothing, or something else.
    edits: Vec<(Range<usize>, String)>,
    /// The hidden pieces with a line break in them, which join lines.
    joins: Vec<Range<usize>>,
}

/// The HTML of `text`, a note's body.
pub fn body(text: &str, targets: &dyn Targets) -> String {
    let known = |t: &str| targets.wiki(t).is_some();
    let d = live::decorate(text, None, None, &[], false, &known);
    Renderer::new(text, d, targets).lines()
}

impl<'a> Renderer<'a> {
    fn new(text: &'a str, d: Decor, targets: &'a dyn Targets) -> Renderer<'a> {
        let mut styles: Vec<Style> = Vec::new();
        let mut add = |range: &Range<usize>, wrap| {
            styles.push(Style {
                range: range.clone(),
                wrap,
            });
        };
        for s in &d.covered {
            add(&s.inner, Wrap::Spoiler(s.at));
        }
        for (i, l) in d.links.iter().enumerate() {
            add(&l.range, Wrap::Link(i));
        }
        for m in &d.marks {
            // These are for whole lines.
            if !matches!(m.look, Look::Heading(_) | Look::CodeBlock) {
                add(&m.range, Wrap::Look(m.look));
            }
        }
        for s in &d.strikes {
            add(&s.range, Wrap::Strike { done: s.done });
        }
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        let mut on_line = vec![Vec::new(); starts.len()];
        for (i, s) in styles.iter().enumerate() {
            if !s.range.is_empty() {
                let last = line_of(&starts, s.range.end - 1);
                for line in &mut on_line[line_of(&starts, s.range.start)..=last] {
                    line.push(i);
                }
            }
        }
        let hidden = d.concealed.iter().map(|r| (r.clone(), String::new()));
        let mut edits: Vec<_> = hidden.chain(d.replaced.iter().cloned()).collect();
        edits.sort_by_key(|(r, _)| (r.start, r.end));
        let joins = edits.iter().map(|(r, _)| r.clone());
        let joins = joins.filter(|r| text[r.clone()].contains('\n')).collect();
        Renderer {
            text,
            d,
            targets,
            styles,
            on_line,
            starts,
            edits,
            joins,
        }
    }

    /// The end of the line as drawn that starts at `from`: hidden line breaks don't count.
    fn line_end(&self, from: usize) -> usize {
        let mut at = from;
        while let Some(i) = self.text[at..].find('\n') {
            let br = at + i;
            let upto = self.joins.partition_point(|r| r.start <= br);
            let Some(r) = self.joins[..upto].last().filter(|r| br < r.end) else {
                return br;
            };
            at = r.end;
        }
        self.text.len()
    }

    fn lines(&self) -> String {
        let mut out = String::new();
        let mut fills: Vec<_> = self.d.fills.iter().collect();
        fills.sort_by_key(|f| (f.range.start, usize::MAX - f.range.end));
        // The blocks around the current line, by their index in `fills`.
        let mut open: Vec<usize> = Vec::new();
        let mut next_fill = 0;
        let mut at = 0;
        // The text's last line break doesn't start another line.
        let len = self.text.strip_suffix('\n').unwrap_or(self.text).len();
        while at <= len {
            let table = self.d.tables.iter().find(|t| t.range.start == at);
            let end = table
                .map_or_else(|| self.line_end(at), |t| t.range.end)
                .min(len);
            while open.last().is_some_and(|&i| fills[i].range.end <= at) {
                close(&mut out, fills[open.pop().expect("not empty")].kind);
            }
            while let Some(f) = fills.get(next_fill).filter(|f| f.range.start <= end) {
                match f.kind {
                    FillKind::Quote => out.push_str("<blockquote>"),
                    FillKind::Code => self.open_code(&mut out, f.range.start),
                }
                open.push(next_fill);
                next_fill += 1;
            }
            match table {
                Some(t) => self.table(&mut out, t),
                None => self.line(&mut out, at..end),
            }
            at = end + 1;
        }
        while let Some(i) = open.pop() {
            close(&mut out, fills[i].kind);
        }
        out
    }

    fn open_code(&self, out: &mut String, at: usize) {
        out.push_str(r#"<div class="code">"#);
        if let Some(b) = self.d.code_blocks.iter().find(|b| b.range.start == at) {
            let _ = write!(
                out,
                r#"<button class="copy" title="Copy code" aria-label="Copy code" data-code="{}">{}{}</button>"#,
                escape(&b.code),
                svg(&icons::COPY),
                svg(&icons::CHECK)
            );
        }
    }

    fn line(&self, out: &mut String, r: Range<usize>) {
        let n = line_of(&self.starts, r.start) + 1;
        let embeds: Vec<&Embed> = self
            .d
            .embeds
            .iter()
            .filter(|e| r.start <= e.at && e.at < r.end.max(r.start + 1))
            .collect();
        let covered = embeds.first().is_some_and(|e| e.cover);
        if !covered {
            let heading = self.d.marks.iter().find_map(|m| match m.look {
                Look::Heading(level) if m.range.start < r.end && r.start < m.range.end => {
                    Some(level)
                }
                _ => None,
            });
            let (tag, class) = match heading {
                // The note's title is the page's first heading.
                Some(l) => (format!("h{}", (l + 1).min(6)), format!("ln s{l}")),
                None => ("div".to_owned(), "ln".to_owned()),
            };
            let hang = self.d.hangs.iter().find(|h| h.line_start == r.start);
            let hang = hang.map(|h| h.prefix.iter().map(|(s, _)| s.len()).sum::<usize>());
            let text = self.inline(r.clone(), hang);
            let blank = text.is_empty();
            let class = match (blank, hang) {
                (true, _) => class + " blank",
                (_, Some(_)) => class + " li",
                _ => class,
            };
            let text = if blank { "<br>" } else { &text };
            let _ = write!(out, r#"<{tag} class="{class}" id="L{n}">{text}</{tag}>"#);
        }
        for line in embeds.chunk_by(|a, b| a.line == b.line) {
            if line[0].widget == Widget::Rule {
                out.push_str("<hr>");
                continue;
            }
            let id = if covered { format!(r#" id="L{n}""#) } else { String::new() };
            let class = if covered { "media" } else { "media below" };
            let _ = write!(out, r#"<div class="{class}"{id}>"#);
            self.indent(out, line[0].line, line[0].at);
            out.push_str(r#"<div class="rows">"#);
            self.media(out, line);
            out.push_str("</div></div>");
        }
    }

    /// The blanks a line starts with, up to byte `to`, for something else to go after.
    fn indent(&self, out: &mut String, line: usize, to: usize) {
        let lead = &self.text[line..to];
        let lead = &lead[..lead.len() - lead.trim_start_matches([' ', '\t']).len()];
        if !lead.is_empty() {
            let _ = write!(out, r#"<span class="ind">{lead}</span>"#);
        }
    }

    /// The text in `r` with its styling. The first `hang` bytes shown are a list item's marker,
    /// which the rest hangs beside.
    fn inline(&self, r: Range<usize>, hang: Option<usize>) -> String {
        let last = line_of(&self.starts, r.end);
        let mut styles: Vec<usize> = self.on_line[line_of(&self.starts, r.start)..=last].concat();
        styles.sort_unstable();
        styles.dedup();
        let from = self.edits.partition_point(|(e, _)| e.start < r.start);
        let edits: Vec<_> = self.edits[from..]
            .iter()
            .take_while(|(e, _)| e.start < r.end)
            .collect();
        let mut cuts = vec![r.start, r.end];
        for x in styles
            .iter()
            .map(|&i| &self.styles[i].range)
            .chain(edits.iter().map(|(e, _)| e))
        {
            cuts.extend([x.start, x.end].map(|c| c.clamp(r.start, r.end)));
        }
        cuts.sort_unstable();
        cuts.dedup();

        let mut o = Spans {
            r: self,
            out: String::new(),
            open: Vec::new(),
            shown: 0,
            hang,
        };
        if hang.is_some() {
            o.out.push_str(r#"<span class="mk">"#);
        }
        for w in cuts.windows(2) {
            let wraps: Vec<usize> = styles
                .iter()
                .copied()
                .filter(|&i| {
                    let s = &self.styles[i];
                    s.range.start <= w[0] && w[0] < s.range.end
                })
                .collect();
            // Hiding wins over replacing.
            let mut here = edits
                .iter()
                .filter(|(e, _)| e.start <= w[0] && w[0] < e.end);
            match here.clone().find(|(_, s)| s.is_empty()).or(here.next()) {
                None => o.push(&self.text[w[0]..w[1]], &wraps),
                Some((_, s)) if s.is_empty() => {}
                Some((e, _)) if e.start != w[0] => {}
                Some((e, s)) if s == BOX_ROOM => {
                    let task = self.d.tasks.iter().find(|t| t.at == e.start);
                    o.checkbox(task.is_some_and(|t| t.checked));
                }
                Some((_, s)) => o.push(s, &wraps),
            }
        }
        o.finish()
    }

    fn open_tag(&self, wrap: Wrap) -> Option<String> {
        let class = |c: &str| Some(format!(r#"<span class="{c}">"#));
        let look = match wrap {
            Wrap::Spoiler(at) => {
                return Some(format!(
                    r#"<span class="sp" data-s="{at}" role="button" tabindex="0" aria-label="Show spoiler"><span>"#
                ));
            }
            Wrap::Link(i) => {
                let (href, external) = match &self.d.links[i].kind {
                    LinkKind::Wiki(t) => (self.targets.wiki(t)?, false),
                    LinkKind::Url(u) => (self.targets.url(u)?, hako_lib::links::is_external(u)),
                    LinkKind::Task => return None,
                };
                let rel = if external { r#" target="_blank" rel="noopener""# } else { "" };
                return Some(format!(r#"<a href="{}"{rel}>"#, escape(&href)));
            }
            Wrap::Strike { done: false } => return Some("<del>".into()),
            Wrap::Strike { done: true } => return class("done"),
            Wrap::Look(l) => l,
        };
        match look {
            Look::Bold | Look::TableHead => Some("<strong>".into()),
            Look::Italic => Some("<em>".into()),
            Look::InlineCode => Some("<code>".into()),
            Look::Struck | Look::Muted | Look::Number => class("mu"),
            Look::Marker => class("fa"),
            Look::CodeInfo => class("info"),
            Look::Syntax(kind) => class(&format!("y{}", kind as usize)),
            Look::Bullet => class("bu"),
            Look::TaskMarker(_) | Look::TableSource => class("mono"),
            Look::Link | Look::WikiLink(true) => class("lk"),
            Look::WikiLink(false) => class("lk no"),
            Look::Heading(_) | Look::CodeBlock | Look::OpenSpoiler => None,
        }
    }

    fn close_tag(&self, wrap: Wrap) -> &'static str {
        match wrap {
            Wrap::Spoiler(_) => "</span></span>",
            Wrap::Link(_) => "</a>",
            Wrap::Strike { done: false } => "</del>",
            Wrap::Look(Look::Bold | Look::TableHead) => "</strong>",
            Wrap::Look(Look::Italic) => "</em>",
            Wrap::Look(Look::InlineCode) => "</code>",
            _ => "</span>",
        }
    }

    fn table(&self, out: &mut String, t: &Table) {
        let n = line_of(&self.starts, t.range.start) + 1;
        let _ = write!(out, r#"<div class="table" id="L{n}">"#);
        self.indent(out, t.range.start, t.rows[0][0].start);
        out.push_str("<table>");
        for (i, row) in t.rows.iter().enumerate() {
            let tag = if i == 0 { "th" } else { "td" };
            out.push_str("<tr>");
            for (cell, align) in row.iter().zip(&t.aligns) {
                let class = match align {
                    Align::Center => r#" class="center""#,
                    Align::Right => r#" class="right""#,
                    Align::None | Align::Left => "",
                };
                let mut text = self.inline(cell.clone(), None);
                // An empty cell keeps its height, and so does an empty last line.
                if text.is_empty() || text.trim_end_matches("</span>").ends_with("<br>") {
                    text.push_str("&nbsp;");
                }
                let _ = write!(out, "<{tag}{class}>{text}</{tag}>");
            }
            out.push_str("</tr>");
        }
        out.push_str("</table></div>");
    }

    /// The images and videos of one line, side by side.
    fn media(&self, out: &mut String, line: &[&Embed]) {
        let media: Vec<_> = line
            .iter()
            .filter_map(|e| match &e.widget {
                Widget::Media { url, alt, width } => {
                    Some((*e, url, alt, *width, self.targets.media(url)))
                }
                Widget::Rule => None,
            })
            .collect();
        let sizes: Vec<_> = media
            .iter()
            .map(|(.., asked, m)| media_size(m, *asked, line.len() == 1))
            .collect();
        let (rows, widths) = if let [one] = sizes[..] {
            (vec![1], vec![one.w])
        } else {
            media_rows(&sizes, COLUMN)
        };
        let mut items = media.iter().zip(widths);
        for count in rows {
            out.push_str(r#"<div class="row">"#);
            for ((e, url, alt, _, m), w) in items.by_ref().take(count) {
                let hidden = e.spoiler.as_ref().filter(|_| *m != Media::Missing);
                let spoiler = hidden.map_or(String::new(), |s| {
                    // Blurred about as much as in the app: by a share of the longer side.
                    let blur = w * 0.045;
                    let at = s.at;
                    format!(
                        r#" data-s="{at}" role="button" tabindex="0" aria-label="Show spoiler" style="--blur:{blur:.0}px;flex-basis:{w:.1}px""#
                    )
                });
                let class = if hidden.is_some() { "m sp" } else { "m" };
                let style = if hidden.is_some() {
                    spoiler
                } else {
                    format!(r#" style="flex-basis:{w:.1}px""#)
                };
                let _ = write!(out, r#"<div class="{class}"{style}>"#);
                let alt = escape(alt);
                match m {
                    Media::Image { src, size } => {
                        let ratio = size.map_or(String::new(), |(w, h)| {
                            format!(r#" style="aspect-ratio:{w}/{h}""#)
                        });
                        let _ = write!(
                            out,
                            r#"<img src="{}" alt="{alt}" loading="lazy"{ratio}><div class="tools"><button class="max" title="Maximize" aria-label="Maximize">{}</button>"#,
                            escape(src),
                            svg(&icons::MAXIMIZE)
                        );
                    }
                    Media::Video { src } => {
                        let _ = write!(
                            out,
                            r#"<video src="{}" aria-label="{alt}" controls preload="metadata"></video><div class="tools">"#,
                            escape(src)
                        );
                    }
                    Media::Missing => {
                        let _ = write!(
                            out,
                            r#"<div class="missing">{}<span>Missing file: {}</span></div><div>"#,
                            svg(&icons::IMAGE),
                            escape(url)
                        );
                    }
                }
                if hidden.is_some() {
                    let _ = write!(
                        out,
                        r#"<button class="hide" title="Hide spoiler" aria-label="Hide spoiler">{}</button>"#,
                        svg(&icons::EYE_OFF)
                    );
                }
                out.push_str("</div></div>");
            }
            out.push_str("</div>");
        }
    }
}

fn close(out: &mut String, kind: FillKind) {
    out.push_str(match kind {
        FillKind::Quote => "</blockquote>",
        FillKind::Code => "</div>",
    });
}

/// The line, from 0, that byte `at` is on.
fn line_of(starts: &[usize], at: usize) -> usize {
    starts.partition_point(|&s| s <= at) - 1
}

/// How large an embed is on its own, as in the app.
fn media_size(m: &Media, asked: Option<u32>, alone: bool) -> MediaSize {
    let (w, h, fixed) = match m {
        Media::Image { size, .. } => {
            let (iw, ih) = size.unwrap_or((COLUMN, COLUMN / 2.0));
            let w = asked.map_or(iw, |w| w as f32).clamp(1.0, COLUMN);
            (w, w * ih / iw, asked.is_some())
        }
        Media::Video { .. } => (COLUMN, COLUMN * 9.0 / 16.0, false),
        Media::Missing => (if alone { COLUMN } else { 240.0 }, 36.0, true),
    };
    MediaSize { w, h, fixed }
}

/// A line being written. Elements stay open over neighbouring pieces that are both in them.
struct Spans<'a> {
    r: &'a Renderer<'a>,
    out: String,
    open: Vec<usize>,
    /// How many bytes of text were written.
    shown: usize,
    hang: Option<usize>,
}

impl Spans<'_> {
    fn wrap(&mut self, wraps: &[usize]) {
        let r = self.r;
        // Those without an element (a link that leads nowhere) don't count.
        let tags: Vec<(usize, String)> = wraps
            .iter()
            .filter_map(|&i| Some((i, r.open_tag(r.styles[i].wrap)?)))
            .collect();
        let same = self
            .open
            .iter()
            .zip(&tags)
            .take_while(|(a, (b, _))| *a == b)
            .count();
        for i in self.open.drain(same..).rev() {
            self.out.push_str(r.close_tag(r.styles[i].wrap));
        }
        for (i, tag) in &tags[same..] {
            self.out.push_str(tag);
            self.open.push(*i);
        }
    }

    fn push(&mut self, text: &str, wraps: &[usize]) {
        if let Some(h) = self.hang
            && self.shown + text.len() > h
        {
            let (marker, rest) = text.split_at(h - self.shown);
            if !marker.is_empty() {
                self.write(marker, wraps);
            }
            self.end_marker();
            return self.write(rest, wraps);
        }
        self.write(text, wraps);
    }

    fn write(&mut self, text: &str, wraps: &[usize]) {
        self.wrap(wraps);
        self.out.push_str(&escape(text).replace('\n', "<br>"));
        self.shown += text.len();
    }

    fn checkbox(&mut self, checked: bool) {
        self.wrap(&[]);
        let _ = write!(
            self.out,
            r#"<span class="box" role="checkbox" aria-checked="{checked}" aria-disabled="true" aria-label="Done">{}</span>"#,
            if checked { svg(&icons::CHECK) } else { String::new() }
        );
        self.shown += BOX_ROOM.len();
    }

    fn end_marker(&mut self) {
        self.wrap(&[]);
        self.hang = None;
        self.out.push_str(r#"</span><span class="tx">"#);
    }

    fn finish(mut self) -> String {
        let hangs = self.hang.is_some() || self.out.starts_with(r#"<span class="mk">"#);
        self.wrap(&[]);
        if hangs {
            self.out.push_str("</span>");
        }
        self.out
    }
}

/// A line of a note that mentions another one, as written but for its links and spoilers.
pub fn mention(line: &str) -> String {
    let links = hako_lib::links::wiki_links(line);
    let links = links.into_iter().map(|l| (l.range, "lk"));
    let covered = live::spoiler_text(line).into_iter().map(|r| (r, "cover"));
    let mut marks: Vec<_> = covered.chain(links).collect();
    marks.sort_by_key(|(r, _)| (r.start, usize::MAX - r.end));
    let mut out = String::new();
    let mut at = 0;
    for (r, class) in marks {
        // One in another is part of it: a link in a spoiler is covered.
        if r.start < at {
            continue;
        }
        out.push_str(&escape(&line[at..r.start]));
        let text = if class == "cover" {
            "\u{a0}".repeat(line[r.clone()].chars().count())
        } else {
            escape(&line[r.clone()])
        };
        let _ = write!(out, r#"<span class="{class}">{text}</span>"#);
        at = r.end;
    }
    out.push_str(&escape(&line[at..]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;

    impl Targets for Fake {
        fn wiki(&self, target: &str) -> Option<String> {
            (target == "Known").then(|| "known.html".into())
        }

        fn url(&self, url: &str) -> Option<String> {
            url.starts_with("https:").then(|| url.to_owned())
        }

        fn media(&self, url: &str) -> Media {
            let src = url.to_owned();
            match url {
                "gone.png" => Media::Missing,
                "v.mp4" => Media::Video { src },
                _ => Media::Image {
                    src,
                    size: Some((1000.0, 500.0)),
                },
            }
        }
    }

    fn html(text: &str) -> String {
        body(text, &Fake)
    }

    /// What is left without the elements, a line per line.
    fn shown(text: &str) -> String {
        let html = html(text).replace("</div>", "\n").replace("<br>", "");
        let mut out = String::new();
        let mut tag = false;
        for c in html.chars() {
            match c {
                '<' => tag = true,
                '>' => tag = false,
                c if !tag => out.push(c),
                _ => {}
            }
        }
        out.trim_end().to_owned()
    }

    #[test]
    fn markers_become_elements() {
        assert_eq!(
            html("a **b *c*** `d` ~~e~~"),
            r#"<div class="ln" id="L1">a <strong>b <em>c</em></strong> <code>d</code> <span class="mu"><del>e</del></span></div>"#
        );
        assert_eq!(
            html("## T\nx"),
            r#"<h3 class="ln s2" id="L1">T</h3><div class="ln" id="L2">x</div>"#
        );
    }

    #[test]
    fn links_lead_somewhere_or_are_text() {
        let h = html("[[Known|k]] [[New]] [x](javascript:alert(1)) https://a.b/?a&b");
        assert!(h.contains(r#"<a href="known.html"><span class="lk">k</span></a>"#));
        assert!(h.contains(r#"<span class="lk no">New</span>"#));
        assert!(h.contains(r#"<a href="https://a.b/?a&amp;b" target="_blank" rel="noopener">"#));
        assert!(!h.contains("javascript"), "{h}");
    }

    #[test]
    fn html_in_notes_is_text() {
        let h = html("<script>x</script>\n\na <b>c</b> & \"d\"\n\n`<i>`");
        assert!(!h.contains("<script") && !h.contains("<b>") && !h.contains("<i>"));
        assert!(h.contains("&amp; &quot;d&quot;"));
    }

    #[test]
    fn list_items_hang_beside_their_markers() {
        let h = html("- a **b**\n  - [x] c\n1. d");
        assert!(h.contains(
            r#"<span class="mk"><span class="bu">•</span> </span><span class="tx">a <strong>b</strong></span>"#
        ));
        assert!(h.contains(
            r#"<span class="mk">  <span class="box" role="checkbox" aria-checked="true""#
        ));
        assert!(h.contains(r#"<span class="done">c</span>"#));
        assert!(h.contains(r#"<span class="mu">1.</span> </span><span class="tx">d</span>"#));
        // One with nothing after its marker.
        let empty = html("- \nx");
        assert_eq!(
            empty.matches("<span").count(),
            empty.matches("</span").count()
        );
    }

    #[test]
    fn code_keeps_its_text_and_loses_its_fences() {
        assert_eq!(shown("a\n```\n<x>\n  y\n```\nb"), "a\n&lt;x&gt;\n  y\n\nb");
        let h = html("```rust\nfn x() {}\n```");
        assert!(h.contains(r#"data-code="fn x() {}""#));
        assert!(h.contains(r#"<span class="info">rust</span>"#));
        assert!(h.contains(r#"<span class="y0">fn </span>"#), "{h}");
        assert_eq!(h.matches("<div").count(), h.matches("</div").count());
    }

    #[test]
    fn quotes_go_around_their_lines() {
        assert_eq!(
            html("> a\n> b\n\nc"),
            r#"<blockquote><div class="ln" id="L1"><span class="mu">a</span></div><div class="ln" id="L2"><span class="mu">b</span></div></blockquote><div class="ln blank" id="L3"><br></div><div class="ln" id="L4">c</div>"#
        );
        let h = html("> a\n> ```\n> b\n> ```\n> c\n\nd");
        assert!(h.contains("</div></blockquote>") && !h.contains("</blockquote></div>"));
    }

    #[test]
    fn tables_are_tables() {
        let h = html("| a | b |\n|--:|---|\n| 1<br>2 \\| 3 |\n\nx");
        assert!(h.contains(r#"<tr><th class="right">a</th><th>b</th></tr>"#));
        assert!(
            h.contains(
                r#"<td class="right">1<span class="mu"><br></span>2 | 3</td><td>&nbsp;</td>"#
            ),
            "{h}"
        );
        assert!(h.ends_with(r#"<div class="ln" id="L5">x</div>"#), "{h}");
    }

    #[test]
    fn spoilers_cover_text_and_images() {
        let h = html("a ||b **c** [[Known]]|| ||~~d~~||\n||![](x.png)||");
        assert!(h.contains(r#"data-s="2" role="button" tabindex="0" aria-label="Show spoiler"><span>b <strong>c</strong> <a "#));
        assert!(h.contains("<del>d</del>"));
        assert!(h.contains(r#"<div class="m sp" data-s="#));
        assert!(!h.contains("||"));
        assert_eq!(
            mention("a ||b [[c]]|| [[d]]").replace('\u{a0}', "_"),
            r#"a ||<span class="cover">_______</span>|| <span class="lk">[[d]]</span>"#
        );
    }

    #[test]
    fn images_share_a_row_and_say_when_they_are_missing() {
        let h = html("![](a.png) ![b](b.png)\n![](gone.png)\nin ![](c.png|100) text\n![](v.mp4)");
        assert_eq!(h.matches("flex-basis:308.0px").count(), 2);
        assert!(h.contains(r#"alt="b""#) && h.contains("Missing file: gone.png"));
        assert!(h.contains(r#"<div class="media below">"#) && h.contains("flex-basis:100.0px"));
        assert!(h.contains("<video "));
        assert!(html("a\n\n---\nb").contains("<hr>"));
    }

    #[test]
    fn odd_text_does_not_break_it() {
        let text = "- Straße\r\n- schön ||ä\n  - [ ] Größe|| ö\n1. ü\n> zitat `ä\n# Überschrift ß\n- 🌱\n\
                    | ä | ö |\n|---|---|\n| [[ü\\|x]] | `y` |\n```\nö\n> ```\n[a](<b c>) ![](x\n~~~";
        for (i, _) in text.char_indices() {
            for t in [&text[..i], &text[i..]] {
                let h = html(t);
                for tag in ["div", "span", "blockquote", "strong", "code", "table"] {
                    let open = h.matches(&format!("<{tag}>")).count()
                        + h.matches(&format!("<{tag} ")).count();
                    assert_eq!(
                        open,
                        h.matches(&format!("</{tag}>")).count(),
                        "{tag} in {t:?}"
                    );
                }
            }
        }
    }
}
