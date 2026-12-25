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
/// second `~` makes `~~struck~~`. Closing brackets wrap too.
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
        "`" | "*" | "~" | "_" | "\"" | "'" => (typed, typed),
        _ => return None,
    };
    let n = open.len();
    Some(Change {
        insert: format!("{open}{}{close}", &text[a..b]),
        range: a..b,
        sel: (sel.0 + n, sel.1 + n),
    })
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
    c.range = a..end;
    Some(c)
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
        // Only with a selection, and only for pair characters.
        assert!(surround("a big dog", (2, 2), "(").is_none());
        assert!(surround("a big dog", (2, 5), "x").is_none());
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
}
