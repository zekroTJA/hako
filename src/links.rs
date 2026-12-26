//! Finding and rewriting the links inside a note body: `[[wiki links]]` between notes, and
//! markdown `[text](url)` / `![alt](url)` references to local files (images, videos, notes).
//! Anything inside fenced code blocks or inline code spans is left alone.

use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub struct WikiLink {
    /// The whole `[[…]]`, brackets included (and a leading `!` for an embed).
    pub range: Range<usize>,
    /// The target's bytes (`Note title` in `[[Note title#Heading|alias]]`).
    pub target_range: Range<usize>,
    pub target: String,
    pub heading: Option<String>,
    pub alias: Option<String>,
    pub embed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MdLink {
    /// `[text](url)` including a leading `!` for an image.
    pub range: Range<usize>,
    /// The url's bytes (without `<…>` brackets or a title).
    pub url_range: Range<usize>,
    pub url: String,
    pub text: String,
    pub image: bool,
    /// An image's `|412` width suffix after the url (empty at the url's end when there's none).
    pub width_range: Range<usize>,
}

/// Splits an image url's `|412` width suffix off: `("pic.png", Some(412))`.
pub fn split_width(url: &str) -> (&str, Option<u32>) {
    if let Some((u, w)) = url.rsplit_once('|')
        && !w.is_empty()
        && w.bytes().all(|b| b.is_ascii_digit())
        && let Ok(w) = w.parse()
    {
        return (u, Some(w));
    }
    (url, None)
}

/// Byte ranges of `src` that are code: fenced blocks (``` / ~~~) and inline backtick spans.
pub fn code_ranges(src: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize, usize)> = None; // (char, run length, start)
    let mut at = 0;
    let bytes = src.as_bytes();
    for line in src.split_inclusive('\n') {
        let trimmed = line.trim_start_matches([' ', '\t']);
        let indent = line.len() - trimmed.len();
        let run_char = trimmed.as_bytes().first().copied();
        let run = |c: u8| trimmed.bytes().take_while(|&b| b == c).count();
        match fence {
            Some((c, n, start)) => {
                if indent < 4
                    && run_char == Some(c)
                    && run(c) >= n
                    && trimmed[run(c)..].trim().is_empty()
                {
                    out.push(start..at + line.len());
                    fence = None;
                }
            }
            None => {
                if indent < 4
                    && matches!(run_char, Some(b'`') | Some(b'~'))
                    && run(run_char.unwrap()) >= 3
                {
                    let c = run_char.unwrap();
                    // A backtick fence's info string can't hold backticks.
                    if c == b'~' || !trimmed[run(c)..].contains('`') {
                        fence = Some((c, run(c), at));
                    }
                } else {
                    inline_code(bytes, at, at + line.len(), &mut out);
                }
            }
        }
        at += line.len();
    }
    if let Some((_, _, start)) = fence {
        out.push(start..src.len());
    }
    out
}

/// Inline code spans on one line `bytes[from..to]`: a run of N backticks up to the next run of
/// exactly N.
fn inline_code(bytes: &[u8], from: usize, to: usize, out: &mut Vec<Range<usize>>) {
    let mut i = from;
    while i < to {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] != b'`' {
            i += 1;
            continue;
        }
        let start = i;
        while i < to && bytes[i] == b'`' {
            i += 1;
        }
        let n = i - start;
        let mut j = i;
        let mut closed = None;
        while j < to {
            if bytes[j] == b'`' {
                let s = j;
                while j < to && bytes[j] == b'`' {
                    j += 1;
                }
                if j - s == n {
                    closed = Some(j);
                    break;
                }
            } else {
                j += 1;
            }
        }
        match closed {
            Some(end) => {
                out.push(start..end);
                i = end;
            }
            None => i = start + n,
        }
    }
}

fn in_ranges(ranges: &[Range<usize>], at: usize) -> bool {
    let i = ranges.partition_point(|r| r.end <= at);
    ranges.get(i).is_some_and(|r| r.start <= at)
}

pub fn wiki_links(src: &str) -> Vec<WikiLink> {
    let code = code_ranges(src);
    wiki_links_with(src, &code)
}

pub fn wiki_links_with(src: &str, code: &[Range<usize>]) -> Vec<WikiLink> {
    let mut out = Vec::new();
    let b = src.as_bytes();
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == b'[' && b[i + 1] == b'[' && !in_ranges(code, i) && (i == 0 || b[i - 1] != b'\\')
        {
            let inner_start = i + 2;
            let mut j = inner_start;
            let mut ok = false;
            while j + 1 < b.len() {
                if b[j] == b'\n' || (b[j] == b'[' && b[j + 1] == b'[') {
                    break;
                }
                if b[j] == b']' && b[j + 1] == b']' {
                    ok = true;
                    break;
                }
                j += 1;
            }
            if ok && j > inner_start {
                let inner = &src[inner_start..j];
                let (dest, alias) = match inner.split_once('|') {
                    // In a table the pipe is escaped: `[[note\|alias]]`.
                    Some((d, a)) => (
                        d.strip_suffix('\\').unwrap_or(d),
                        Some(a.trim().to_owned()).filter(|a| !a.is_empty()),
                    ),
                    None => (inner, None),
                };
                let (target, heading) = match dest.split_once('#') {
                    Some((t, h)) => (t, Some(h.trim().to_owned()).filter(|h| !h.is_empty())),
                    None => (dest, None),
                };
                let lead = target.len() - target.trim_start().len();
                let target_trim = target.trim();
                let embed = i > 0 && b[i - 1] == b'!';
                out.push(WikiLink {
                    range: if embed { i - 1..j + 2 } else { i..j + 2 },
                    target_range: inner_start + lead..inner_start + lead + target_trim.len(),
                    target: target_trim.to_owned(),
                    heading,
                    alias,
                    embed,
                });
                i = j + 2;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Markdown inline links and images whose url is a plain path or URL.
pub fn md_links(src: &str) -> Vec<MdLink> {
    let code = code_ranges(src);
    md_links_with(src, &code)
}

pub fn md_links_with(src: &str, code: &[Range<usize>]) -> Vec<MdLink> {
    let mut out = Vec::new();
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'['
            || in_ranges(code, i)
            || (i > 0 && b[i - 1] == b'\\')
            || (i + 1 < b.len() && b[i + 1] == b'[')
            || (i > 0 && b[i - 1] == b'[')
        {
            i += 1;
            continue;
        }
        // The matching `]` on balanced brackets, on this paragraph.
        let mut depth = 0;
        let mut j = i;
        let mut close = None;
        while j < b.len() {
            match b[j] {
                b'\\' => j += 1,
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(j);
                        break;
                    }
                }
                b'\n' if j + 1 < b.len() && b[j + 1] == b'\n' => break,
                _ => {}
            }
            j += 1;
        }
        let Some(close) = close else {
            i += 1;
            continue;
        };
        if close + 1 >= b.len() || b[close + 1] != b'(' {
            i = close + 1;
            continue;
        }
        let url_open = close + 2;
        let mut k = url_open;
        while k < b.len() && b[k] == b' ' {
            k += 1;
        }
        let (url_range, end) = if k < b.len() && b[k] == b'<' {
            let Some(rel) = src[k + 1..].find(['>', '\n']) else {
                i = close + 1;
                continue;
            };
            let gt = k + 1 + rel;
            if b[gt] != b'>' {
                i = close + 1;
                continue;
            }
            let Some(paren) = src[gt..].find(')') else {
                i = close + 1;
                continue;
            };
            (k + 1..gt, gt + paren + 1)
        } else {
            let mut depth = 0;
            let mut m = k;
            while m < b.len() && !b[m].is_ascii_whitespace() {
                if b[m] == b'(' {
                    depth += 1;
                } else if b[m] == b')' {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                m += 1;
            }
            let url_end = m;
            // Skip an optional title up to the closing paren.
            let Some(paren) = src[m..].find(')') else {
                i = close + 1;
                continue;
            };
            if src[m..m + paren].contains('\n') {
                i = close + 1;
                continue;
            }
            (k..url_end, m + paren + 1)
        };
        let image = i > 0 && b[i - 1] == b'!';
        let mut url_range = url_range;
        let mut width_range = url_range.end..url_range.end;
        if image && let (u, Some(_)) = split_width(&src[url_range.clone()]) {
            width_range = url_range.start + u.len()..url_range.end;
            url_range.end = width_range.start;
        }
        out.push(MdLink {
            range: if image { i - 1..end } else { i..end },
            url: src[url_range.clone()].to_owned(),
            url_range,
            text: src[i + 1..close].to_owned(),
            image,
            width_range,
        });
        i = end;
    }
    out
}

/// Applies `(range, replacement)` edits (sorted, disjoint) to `src`.
pub fn apply_edits(src: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(r, _)| r.start);
    let mut out = String::with_capacity(src.len());
    let mut at = 0;
    for (r, rep) in edits {
        if r.start < at {
            continue;
        }
        out.push_str(&src[at..r.start]);
        out.push_str(&rep);
        at = r.end;
    }
    out.push_str(&src[at..]);
    out
}

/// Rewrites each wiki link whose target `map` returns a new target for, keeping any heading and
/// alias. Returns `None` when nothing changed.
pub fn rewrite_wiki_targets(src: &str, map: impl Fn(&str) -> Option<String>) -> Option<String> {
    let edits: Vec<(Range<usize>, String)> = wiki_links(src)
        .into_iter()
        .filter_map(|l| map(&l.target).map(|t| (l.target_range, t)))
        .collect();
    if edits.is_empty() { None } else { Some(apply_edits(src, edits)) }
}

/// Points wiki links at the target `map` returns, still showing the text they had.
pub fn redirect_titles(src: &str, map: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut edits = Vec::new();
    let links = wiki_links(src);
    let ranges: Vec<_> = links.iter().map(|l| l.range.clone()).collect();
    for l in links {
        let Some(target) = map(&l.target) else {
            continue;
        };
        if l.alias.is_none() && !l.embed {
            let start = src[..l.range.start].rfind('\n').map_or(0, |i| i + 1);
            let line = src[start..].lines().next().unwrap_or("");
            // On a table's line, one with a pipe outside of links, it has to be escaped.
            let table = line
                .match_indices('|')
                .any(|(i, _)| !in_ranges(&ranges, start + i));
            let pipe = if table { "\\|" } else { "|" };
            let end = l.range.end - 2;
            let shown = &src[l.target_range.start..end];
            edits.push((l.target_range.clone(), target));
            edits.push((end..end, format!("{pipe}{shown}")));
        } else {
            edits.push((l.target_range, target));
        }
    }
    if edits.is_empty() { None } else { Some(apply_edits(src, edits)) }
}

/// Rewrites markdown link and image urls `map` returns a new url for.
pub fn rewrite_md_urls(src: &str, mut map: impl FnMut(&str) -> Option<String>) -> Option<String> {
    let edits: Vec<(Range<usize>, String)> = md_links(src)
        .into_iter()
        .filter_map(|l| {
            map(&l.url).map(|u| {
                // Urls with spaces need the `<…>` form; keep an existing one.
                let bracketed =
                    l.url_range.start > 0 && src.as_bytes()[l.url_range.start - 1] == b'<';
                let needs = u.contains(' ') && !bracketed;
                (l.url_range, if needs { format!("<{u}>") } else { u })
            })
        })
        .collect();
    if edits.is_empty() { None } else { Some(apply_edits(src, edits)) }
}

/// Whether `url` points outside the workspace (a scheme like `https:` or `mailto:`).
pub fn is_external(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    scheme.len() > 1
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
}

/// Pasting a url over selected text links the text: `here` becomes `[here](url)`. `None` when
/// the paste isn't a lone url, or the selection isn't plain text on one line.
pub fn link_paste(text: &str, sel: (usize, usize), pasted: &str) -> Option<crate::lists::Change> {
    let url = pasted.trim();
    let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let label = text.get(a..b)?;
    let lone_url = !url.contains(char::is_whitespace)
        && is_external(url)
        && ["http://", "https://", "ftp://", "mailto:"]
            .iter()
            .any(|p| url.to_ascii_lowercase().starts_with(p));
    // Replacing a url with another, or wrapping text that's already markup, is a plain paste.
    if !lone_url
        || label.trim().is_empty()
        || label.contains(['\n', '[', ']'])
        || is_external(label.trim())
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
    Some(crate::lists::Change {
        range: a..b,
        insert,
        sel: (caret, caret),
    })
}

/// Percent-decodes `%20`-style escapes in a local url.
pub fn decode_url(url: &str) -> String {
    let b = url.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Some(v) = url
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| url.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn finds_wiki_links_outside_code() {
        let src =
            "See [[Alpha]] and [[Beta#Intro|the beta]].\n`[[nope]]`\n```\n[[nope]]\n```\n![[Pic]]";
        let links = wiki_links(src);
        let targets: Vec<_> = links.iter().map(|l| l.target.as_str()).collect();
        assert_eq!(targets, vec!["Alpha", "Beta", "Pic"]);
        assert_eq!(links[1].heading.as_deref(), Some("Intro"));
        assert_eq!(links[1].alias.as_deref(), Some("the beta"));
        assert!(links[2].embed);
        assert_eq!(&src[links[0].range.clone()], "[[Alpha]]");
    }

    #[test]
    fn rewrites_targets_keeping_heading_and_alias() {
        let src = "[[Old]] [[old#h|x]] [[Other]]";
        let out = rewrite_wiki_targets(src, |t| {
            t.eq_ignore_ascii_case("old").then(|| "New".to_owned())
        })
        .unwrap();
        assert_eq!(out, "[[New]] [[New#h|x]] [[Other]]");
    }

    #[test]
    fn finds_md_links_and_images() {
        let src =
            "![a pic](.assets/x.png) and [doc](<my notes/a b.md> \"t\") and [ext](https://x.y/(z))";
        let l = md_links(src);
        assert_eq!(l.len(), 3);
        assert!(l[0].image);
        assert_eq!(l[0].url, ".assets/x.png");
        assert_eq!(l[1].url, "my notes/a b.md");
        assert_eq!(l[2].url, "https://x.y/(z)");
        assert!(is_external(&l[2].url));
        assert!(!is_external(&l[0].url));
    }

    #[test]
    fn image_width_suffix_is_kept_apart_from_the_url() {
        let src = "![](.assets/x.png|412) [a](b|1)";
        let l = md_links(src);
        assert_eq!(l[0].url, ".assets/x.png");
        assert_eq!(&src[l[0].width_range.clone()], "|412");
        assert_eq!(l[1].url, "b|1");
        assert_eq!(split_width("a|b|30"), ("a|b", Some(30)));
        assert_eq!(split_width("a|"), ("a|", None));
        // Renaming the asset keeps the width.
        let out = rewrite_md_urls(src, |u| {
            (u == ".assets/x.png").then(|| ".assets/y.png".into())
        })
        .unwrap();
        assert_eq!(out, "![](.assets/y.png|412) [a](b|1)");
    }

    #[test]
    fn rewrites_urls() {
        let src = "![p](.assets/x.png)";
        let out = rewrite_md_urls(src, |u| Some(format!("../{u}"))).unwrap();
        assert_eq!(out, "![p](../.assets/x.png)");
    }

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(decode_url("a%20b.png"), "a b.png");
        assert_eq!(decode_url("100%"), "100%");
    }
}
