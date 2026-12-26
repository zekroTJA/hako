//! Bold, italic and strikethrough toggles for the note body. Pure functions over the text,
//! returning one change for the editor to apply (one undo step).

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag};

use crate::lists::Change;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Bold,
    Italic,
    Strike,
}

impl Style {
    fn marker(self) -> &'static str {
        match self {
            Style::Bold => "**",
            Style::Italic => "*",
            Style::Strike => "~~",
        }
    }
}

/// Toggles `style` on the selection `sel` (anchor, focus). Inside a span that already has the
/// style, its markers come off. Otherwise the selection is wrapped, or with only a caret the
/// word it's in, or an empty pair goes in with the caret between (a second press removes it).
pub fn toggle(text: &str, sel: (usize, usize), style: Style) -> Change {
    let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let m = style.marker();
    if let Some(r) = enclosing(text, a, b, style) {
        // Unwrap: the markers come off both ends, the selection keeps to the same text.
        // `~struck~` works too.
        let single = style == Style::Strike && !text[r.clone()].starts_with(m);
        let n = if single { 1 } else { m.len() };
        let inner = r.start + n..r.end - n;
        let map = |p: usize| p.clamp(inner.start, inner.end) - n;
        return Change {
            insert: text[inner.clone()].to_owned(),
            range: r,
            sel: (map(sel.0), map(sel.1)),
        };
    }
    if a == b {
        // `**|**`, just inserted: take the pair out again.
        let before = &text[..a];
        let after = &text[a..];
        let empty_pair = before.ends_with(m)
            && after.starts_with(m)
            && (style != Style::Italic || !(before.ends_with("**") || after.starts_with("**")));
        if empty_pair {
            return Change {
                range: a - m.len()..a + m.len(),
                insert: String::new(),
                sel: (a - m.len(), a - m.len()),
            };
        }
        let w = word_at(text, a);
        if w.is_empty() {
            return Change {
                range: a..a,
                insert: format!("{m}{m}"),
                sel: (a + m.len(), a + m.len()),
            };
        }
        return wrap(text, w, sel, m);
    }
    // `** text**` isn't emphasis; leave the selection's outer spaces outside the markers.
    let s = &text[a..b];
    let lead = s.len() - s.trim_start().len();
    let trail = s.len() - s.trim_end().len();
    if lead + trail >= s.len() {
        return Change {
            range: a..a,
            insert: String::new(),
            sel,
        };
    }
    wrap(text, a + lead..b - trail, (a + lead, b - trail), m)
}

/// Puts `m` around `r`, moving the selection with the text it was on.
fn wrap(text: &str, r: Range<usize>, sel: (usize, usize), m: &str) -> Change {
    let n = m.len();
    let map = |p: usize| {
        if p < r.start {
            p
        } else if p <= r.end {
            p + n
        } else {
            p + 2 * n
        }
    };
    Change {
        insert: format!("{m}{}{m}", &text[r.clone()]),
        range: r.clone(),
        sel: (map(sel.0), map(sel.1)),
    }
}

/// The innermost span of `style`, markers included, holding all of `a..b`.
fn enclosing(text: &str, a: usize, b: usize, style: Style) -> Option<Range<usize>> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    Parser::new_ext(text, opts)
        .into_offset_iter()
        .filter(|(ev, _)| {
            matches!(
                (ev, style),
                (Event::Start(Tag::Strong), Style::Bold)
                    | (Event::Start(Tag::Emphasis), Style::Italic)
                    | (Event::Start(Tag::Strikethrough), Style::Strike)
            )
        })
        .map(|(_, r)| r)
        .filter(|r| r.start <= a && b <= r.end)
        .min_by_key(|r| r.len())
}

/// The word around byte `at` (letters, digits, `'` and `-` inside it), or an empty range.
fn word_at(text: &str, at: usize) -> Range<usize> {
    let is_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '-';
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_word(c))
        .last()
        .map_or(at, |(i, _)| i);
    let end = text[at..]
        .char_indices()
        .find(|&(_, c)| !is_word(c))
        .map_or(text.len(), |(i, _)| at + i);
    // A word doesn't start or end with `'` or `-`.
    let w = &text[start..end];
    let s = start + (w.len() - w.trim_start_matches(['\'', '-']).len());
    let e = end - (w.len() - w.trim_end_matches(['\'', '-']).len());
    if s < e && s <= at && at <= e { s..e } else { at..at }
}

/// Copy and cut without a selection take the whole line the caret (`at`) is on: what goes to the
/// clipboard, always ending in a newline, and the change that cuts the line out.
pub fn whole_line(text: &str, at: usize) -> (String, Change) {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map(|i| at + i);
    let line = format!("{}\n", &text[start..end.unwrap_or(text.len())]);
    // The last line has no newline of its own: the one before it goes instead.
    let (range, caret) = match end {
        Some(end) => (start..end + 1, start),
        None => {
            let from = start.saturating_sub(1);
            (from..text.len(), from)
        }
    };
    let cut = Change {
        range,
        insert: String::new(),
        sel: (caret, caret),
    };
    (line, cut)
}

/// Pastes `line`, taken by `whole_line`, above the line the caret (`at`) is on. The caret stays
/// where it was in its text.
pub fn paste_line(text: &str, at: usize, line: &str) -> Change {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let caret = at + line.len();
    Change {
        range: start..start,
        insert: line.to_owned(),
        sel: (caret, caret),
    }
}

/// Typing one of these with text selected puts the pair around the selection instead of
/// replacing it. The selection stays on the inner text, so a second `*` makes `**bold**` and a
/// second `~` makes `~~struck~~`, and a second `|` a `||spoiler||`. Closing brackets wrap too.
pub fn surround(text: &str, sel: (usize, usize), typed: &str) -> Option<Change> {
    let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
    if a == b {
        return None;
    }
    let (open, close) = match typed {
        "(" | ")" => ("(", ")"),
        "[" | "]" => ("[", "]"),
        "{" | "}" => ("{", "}"),
        "<" | ">" => ("<", ">"),
        "`" | "*" | "~" | "_" | "|" | "\"" | "'" => (typed, typed),
        _ => return None,
    };
    let n = open.len();
    let r = if typed == "|" { around_markers(text, a..b) } else { a..b };
    Some(Change {
        insert: format!("{open}{}{close}", &text[r.clone()]),
        range: r,
        sel: (sel.0 + n, sel.1 + n),
    })
}

/// `sel`, extended over the markers of what it holds. They are hidden in the live preview, so
/// selecting a word in `` `code` `` leaves them out, but a spoiler has to go around them: inside of
/// code or a link its `||` would just be text.
fn around_markers(text: &str, sel: Range<usize>) -> Range<usize> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    // Each span, what shows of it, and whether a spoiler can start or end inside.
    let mut spans: Vec<(Range<usize>, Range<usize>, bool)> = Vec::new();
    let pair = |r: &Range<usize>, n: usize| r.start + n..(r.end - n).max(r.start + n);
    for (ev, r) in Parser::new_ext(text, opts).into_offset_iter() {
        let run = |c: u8| text[r.clone()].bytes().take_while(|&b| b == c).count();
        match ev {
            Event::Start(Tag::Strong) => spans.push((r.clone(), pair(&r, 2), true)),
            Event::Start(Tag::Emphasis) => spans.push((r.clone(), pair(&r, 1), true)),
            Event::Start(Tag::Strikethrough) => {
                spans.push((r.clone(), pair(&r, run(b'~').clamp(1, 2)), true));
            }
            Event::Code(_) => spans.push((r.clone(), pair(&r, run(b'`')), false)),
            Event::Start(Tag::Link { .. }) => {
                let label = text[r.clone()]
                    .rfind("](")
                    .map_or(r.end - 1, |i| r.start + i);
                spans.push((r.clone(), r.start + 1..label, false));
            }
            _ => {}
        }
    }
    for l in crate::links::wiki_links(text) {
        let mut shown = pair(&l.range, 2);
        if let Some(pipe) = text[shown.clone()].find('|') {
            shown.start += pipe + 1;
        }
        spans.push((l.range, shown, false));
    }
    let mut sel = sel;
    loop {
        let before = sel.clone();
        for (all, shown, splits) in &spans {
            let holds = sel.start <= shown.start && shown.end <= sel.end;
            let overlaps = sel.start < all.end && all.start < sel.end;
            let inside = all.start <= sel.start && sel.end <= all.end;
            if overlaps && (holds || !splits && !inside) {
                sel = sel.start.min(all.start)..sel.end.max(all.end);
            }
        }
        if sel == before {
            return sel;
        }
    }
}

/// After an edit: if it replaced the selection in `before` with one pair character (an input
/// method's commit, as dead keys send `~` and backticks), the change that wraps the selection
/// instead, taking the edited `text` to the wrapped one.
pub fn surround_commit(before: &(String, (usize, usize)), text: &str) -> Option<Change> {
    let (old, sel) = before;
    let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let typed = text.get(a..)?.chars().next()?.to_string();
    let end = a + typed.len();
    let replaced = text.len() + (b - a) == old.len() + typed.len()
        && text.get(..a) == old.get(..a)
        && text.get(end..) == old.get(b..);
    if !replaced {
        return None;
    }
    let mut c = surround(old, *sel, &typed)?;
    // The change may reach past the selection, over text that is still there.
    c.range = c.range.start..end + (c.range.end - b);
    Some(c)
}

/// Pasting a url over selected text links the text: `here` becomes `[here](url)`. `None` when
/// the paste isn't a lone url, or the selection isn't plain text on one line.
pub fn link_paste(text: &str, sel: (usize, usize), pasted: &str) -> Option<Change> {
    let url = pasted.trim();
    let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let label = text.get(a..b)?;
    let lone_url = !url.contains(char::is_whitespace)
        && crate::links::is_external(url)
        && ["http://", "https://", "ftp://", "mailto:"]
            .iter()
            .any(|p| url.to_ascii_lowercase().starts_with(p));
    // Replacing a url with another, or wrapping text that's already markup, is a plain paste.
    if !lone_url
        || label.trim().is_empty()
        || label.contains(['\n', '[', ']'])
        || crate::links::is_external(label.trim())
    {
        return None;
    }
    // Unbalanced parentheses would end the link early; angle brackets keep the url whole.
    let depth = url.chars().try_fold(0i32, |d, c| match c {
        '(' => Some(d + 1),
        ')' if d == 0 => None,
        ')' => Some(d - 1),
        _ => Some(d),
    });
    let dest = if depth == Some(0) { url.to_owned() } else { format!("<{url}>") };
    // Spaces selected around the word stay outside the link.
    let inner = label.trim();
    let lead = &label[..label.len() - label.trim_start().len()];
    let trail = &label[label.trim_end().len()..];
    let insert = format!("{lead}[{inner}]({dest}){trail}");
    let caret = a + insert.len() - trail.len();
    Some(Change {
        range: a..b,
        insert,
        sel: (caret, caret),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sur(text: &str, sel: (usize, usize), typed: &str) -> (String, (usize, usize)) {
        let c = surround(text, sel, typed).unwrap();
        let out = format!(
            "{}{}{}",
            &text[..c.range.start],
            c.insert,
            &text[c.range.end..]
        );
        (out, c.sel)
    }

    #[test]
    fn surrounds_a_selection() {
        assert_eq!(
            sur("a big dog", (2, 5), "("),
            ("a (big) dog".into(), (3, 6))
        );
        assert_eq!(
            sur("a big dog", (5, 2), "]"),
            ("a [big] dog".into(), (6, 3))
        );
        assert_eq!(
            sur("a big dog", (2, 5), "`"),
            ("a `big` dog".into(), (3, 6))
        );
        assert_eq!(
            sur("a big dog", (2, 5), "\""),
            ("a \"big\" dog".into(), (3, 6))
        );
        // A second star or tilde doubles the markers.
        let (t, s) = sur("a big dog", (2, 5), "*");
        assert_eq!(sur(&t, s, "*"), ("a **big** dog".into(), (4, 7)));
        let (t, s) = sur("a big dog", (2, 5), "~");
        assert_eq!(sur(&t, s, "~"), ("a ~~big~~ dog".into(), (4, 7)));
        let (t, s) = sur("a big dog", (2, 5), "|");
        assert_eq!(sur(&t, s, "|"), ("a ||big|| dog".into(), (4, 7)));
        // Only with a selection, and only for pair characters.
        assert!(surround("a big dog", (2, 2), "(").is_none());
        assert!(surround("a big dog", (2, 5), "x").is_none());
    }

    #[test]
    fn spoilers_go_around_other_markers() {
        // Types `||` over the text between `<` and `>`.
        let spoiler = |src: &str| {
            let (a, b) = (src.find('<').unwrap(), src.find('>').unwrap() - 1);
            let text = src.replace(['<', '>'], "");
            let (t, s) = sur(&text, (a, b), "|");
            let (t, s) = sur(&t, s, "|");
            assert_eq!(t[s.0..s.1], text[a..b]);
            t
        };
        assert_eq!(spoiler("a `<b c>` d"), "a ||`b c`|| d");
        assert_eq!(spoiler("a *<b c>* d"), "a ||*b c*|| d");
        assert_eq!(spoiler("a***<b>***d"), "a||***b***||d");
        assert_eq!(spoiler("~~<b>~~"), "||~~b~~||");
        assert_eq!(spoiler("[[<Note>]]"), "||[[Note]]||");
        assert_eq!(spoiler("[[Note|<it>]]"), "||[[Note|it]]||");
        assert_eq!(spoiler("[<it>](x.md)"), "||[it](x.md)||");
        // With one of the markers in the selection, or part of the code.
        assert_eq!(spoiler("`<b c`>"), "||`b c`||");
        assert_eq!(spoiler("<a `b> c`"), "||a `b c`||");
        assert_eq!(spoiler("<a *b*>"), "||a *b*||");
        // Part of a span stays in it.
        assert_eq!(spoiler("**a <b>**"), "**a ||b||**");
        assert_eq!(spoiler("`a <b> c`"), "`a ||b|| c`");
        // Other characters go right around the selection.
        assert_eq!(sur("`b`", (1, 2), "(").0, "`(b)`");
    }

    #[test]
    fn turns_a_commit_over_the_selection_into_a_wrap() {
        let before = ("a big dog".to_owned(), (2, 5));
        let apply = |text: &str| {
            let c = surround_commit(&before, text).unwrap();
            (
                format!(
                    "{}{}{}",
                    &text[..c.range.start],
                    c.insert,
                    &text[c.range.end..]
                ),
                c.sel,
            )
        };
        assert_eq!(apply("a ~ dog"), ("a ~big~ dog".into(), (3, 6)));
        assert_eq!(apply("a ` dog"), ("a `big` dog".into(), (3, 6)));
        let c = surround_commit(&("a `b` c".to_owned(), (3, 4)), "a `|` c").unwrap();
        assert_eq!((c.range, c.insert.as_str()), (2..5, "|`b`|"));
        // Anything else is left alone: other text, or not the selection replaced.
        assert!(surround_commit(&before, "a x dog").is_none());
        assert!(surround_commit(&before, "a ~big dog").is_none());
        assert!(surround_commit(&before, "a ~~ dog").is_none());
        assert!(surround_commit(&before, "a ~ cat").is_none());
    }

    /// Runs the toggle on `src`, where `[` and `]` mark the selection (or `|` the caret), and
    /// returns the result marked the same way.
    fn run(src: &str, style: Style) -> String {
        let (text, sel) = if let Some(at) = src.find('|') {
            (src.replace('|', ""), (at, at))
        } else {
            let a = src.find('[').unwrap();
            let b = src.find(']').unwrap() - 1;
            (src.replace(['[', ']'], ""), (a, b))
        };
        let c = toggle(&text, sel, style);
        let mut out = format!(
            "{}{}{}",
            &text[..c.range.start],
            c.insert,
            &text[c.range.end..]
        );
        if c.sel.0 == c.sel.1 {
            out.insert(c.sel.0, '|');
        } else {
            out.insert(c.sel.1, ']');
            out.insert(c.sel.0, '[');
        }
        out
    }

    #[test]
    fn wraps_and_unwraps_a_selection() {
        assert_eq!(run("a [big] dog", Style::Bold), "a **[big]** dog");
        assert_eq!(run("a **[big]** dog", Style::Bold), "a [big] dog");
        assert_eq!(run("a [**big**] dog", Style::Bold), "a [big] dog");
        assert_eq!(run("a [big] dog", Style::Italic), "a *[big]* dog");
        assert_eq!(run("a *[big]* dog", Style::Italic), "a [big] dog");
        // Outer spaces stay outside the markers.
        assert_eq!(run("a[ big ]dog", Style::Bold), "a **[big]** dog");
        assert_eq!(run("a **[big]** dog", Style::Bold), "a [big] dog");
    }

    #[test]
    fn caret_toggles_the_word_or_span_it_is_in() {
        assert_eq!(run("a bi|g dog", Style::Bold), "a **bi|g** dog");
        assert_eq!(run("a **bi|g** dog", Style::Bold), "a bi|g dog");
        assert_eq!(run("**two wor|ds** here", Style::Bold), "two wor|ds here");
        assert_eq!(run("a *bi|g* dog", Style::Italic), "a bi|g dog");
        assert_eq!(run("don'|t", Style::Italic), "*don'|t*");
    }

    #[test]
    fn bold_and_italic_combine() {
        assert_eq!(run("a **bi|g** dog", Style::Italic), "a ***bi|g*** dog");
        assert_eq!(run("a ***bi|g*** dog", Style::Italic), "a **bi|g** dog");
        assert_eq!(run("a ***bi|g*** dog", Style::Bold), "a *bi|g* dog");
        assert_eq!(run("a *bi|g* dog", Style::Bold), "a ***bi|g*** dog");
    }

    #[test]
    fn takes_whole_lines() {
        let cut = |src: &str| {
            let at = src.find('|').unwrap();
            let mut text = src.replace('|', "");
            let (line, c) = whole_line(&text, at);
            text.replace_range(c.range, &c.insert);
            text.insert(c.sel.0, '|');
            (line, text)
        };
        let is = |line: &str, rest: &str| (line.to_owned(), rest.to_owned());
        assert_eq!(cut("a\nb|ü\nc"), is("bü\n", "a\n|c"));
        assert_eq!(cut("|a\nb"), is("a\n", "|b"));
        assert_eq!(cut("a\n|\nb"), is("\n", "a\n|b"));
        assert_eq!(cut("a\nb|"), is("b\n", "a|"));
        assert_eq!(cut("a|"), is("a\n", "|"));
    }

    #[test]
    fn pastes_lines_above() {
        let paste = |src: &str| {
            let at = src.find('|').unwrap();
            let mut text = src.replace('|', "");
            let c = paste_line(&text, at, "new\n");
            text.replace_range(c.range, &c.insert);
            text.insert(c.sel.0, '|');
            text
        };
        assert_eq!(paste("a\nb|c\nd"), "a\nnew\nb|c\nd");
        assert_eq!(paste("a|"), "new\na|");
        assert_eq!(paste("a\n|"), "a\nnew\n|");
    }

    #[test]
    fn strikes_through() {
        assert_eq!(run("a [big] dog", Style::Strike), "a ~~[big]~~ dog");
        assert_eq!(run("a ~~[big]~~ dog", Style::Strike), "a [big] dog");
        assert_eq!(run("a bi|g dog", Style::Strike), "a ~~bi|g~~ dog");
        assert_eq!(run("a ~bi|g~ dog", Style::Strike), "a bi|g dog");
        assert_eq!(run("a **bi|g** dog", Style::Strike), "a **~~bi|g~~** dog");
        assert_eq!(run("|", Style::Strike), "~~|~~");
        assert_eq!(run("~~|~~", Style::Strike), "|");
    }

    #[test]
    fn caret_between_words_inserts_a_pair() {
        assert_eq!(run("a | dog", Style::Bold), "a **|** dog");
        assert_eq!(run("a **|** dog", Style::Bold), "a | dog");
        assert_eq!(run("a *|* dog", Style::Italic), "a | dog");
        assert_eq!(run("|", Style::Italic), "*|*");
    }

    /// Pastes `url` over the selected `word` in `text`; the result with `|` at the caret.
    fn paste_over(text: &str, word: &str, url: &str) -> Option<String> {
        let a = text.find(word).unwrap();
        let c = link_paste(text, (a, a + word.len()), url)?;
        let mut out = format!(
            "{}{}{}",
            &text[..c.range.start],
            c.insert,
            &text[c.range.end..]
        );
        out.insert(c.sel.0, '|');
        Some(out)
    }

    #[test]
    fn pasting_a_url_over_text_links_it() {
        let docs = "You can find the docs here.";
        assert_eq!(
            paste_over(docs, "here", "https://foobar.com").unwrap(),
            "You can find the docs [here](https://foobar.com)|."
        );
        assert_eq!(
            paste_over(docs, "here", "  https://foobar.com\n").unwrap(),
            "You can find the docs [here](https://foobar.com)|."
        );
        assert_eq!(
            paste_over(docs, " here", "https://x.io").unwrap(),
            "You can find the docs [here](https://x.io)|."
        );
        assert_eq!(
            paste_over(docs, "the docs", "mailto:a@b.c").unwrap(),
            "You can find [the docs](mailto:a@b.c)| here."
        );
        assert_eq!(
            paste_over(
                "see Rust",
                "Rust",
                "https://en.wikipedia.org/wiki/Rust_(language)"
            )
            .unwrap(),
            "see [Rust](https://en.wikipedia.org/wiki/Rust_(language))|"
        );
        assert_eq!(
            paste_over("see Rust", "Rust", "https://x.io/a)b").unwrap(),
            "see [Rust](<https://x.io/a)b>)|"
        );
    }

    #[test]
    fn other_pastes_stay_plain() {
        let docs = "You can find the docs here.";
        // Not a url, or more than one.
        assert_eq!(paste_over(docs, "here", "there"), None);
        assert_eq!(paste_over(docs, "here", "note:2"), None);
        assert_eq!(paste_over(docs, "here", "https://a.io https://b.io"), None);
        // Nothing selected, a url replaced by a url, markup, or several lines.
        assert_eq!(link_paste(docs, (5, 5), "https://a.io"), None);
        assert_eq!(
            paste_over("go https://old.io now", "https://old.io", "https://new.io"),
            None
        );
        assert_eq!(paste_over("a [[Note]] b", "[[Note]]", "https://a.io"), None);
        assert_eq!(paste_over("one\ntwo", "one\ntwo", "https://a.io"), None);
    }
}
