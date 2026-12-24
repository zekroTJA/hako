//! Bold and italic toggles for the note body (Ctrl+B, Ctrl+I). Pure functions over the text,
//! returning one change for the editor to apply (one undo step).

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag};

use crate::lists::Change;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Bold,
    Italic,
}

impl Style {
    fn marker(self) -> &'static str {
        match self {
            Style::Bold => "**",
            Style::Italic => "*",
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
        let n = m.len();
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
            && (style == Style::Bold || !(before.ends_with("**") || after.starts_with("**")));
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

/// The innermost bold (or italic) span, markers included, holding all of `a..b`.
fn enclosing(text: &str, a: usize, b: usize, style: Style) -> Option<Range<usize>> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let n = style.marker().len();
    Parser::new_ext(text, opts)
        .into_offset_iter()
        .filter(|(ev, _)| match (ev, style) {
            (Event::Start(Tag::Strong), Style::Bold) => true,
            (Event::Start(Tag::Emphasis), Style::Italic) => true,
            _ => false,
        })
        .map(|(_, r)| r)
        .filter(|r| r.start <= a && b <= r.end && r.len() >= 2 * n)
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn caret_between_words_inserts_a_pair() {
        assert_eq!(run("a | dog", Style::Bold), "a **|** dog");
        assert_eq!(run("a **|** dog", Style::Bold), "a | dog");
        assert_eq!(run("a *|* dog", Style::Italic), "a | dog");
        assert_eq!(run("|", Style::Italic), "*|*");
    }
}
