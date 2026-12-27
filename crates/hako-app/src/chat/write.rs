//! Notes written from the chat. The model only proposes changes, checked against the notes as they
//! were when the question was asked; the app saves them once the answer is complete.

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Not saved yet.
    Pending,
    Saved,
    Undone,
    Failed(String),
}

/// A note made or changed for an answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// The workspace's folder.
    pub root: PathBuf,
    /// The note's path; `None` for a new one until it's saved.
    pub rel: Option<String>,
    pub new: bool,
    /// Where a new note goes.
    pub folder: String,
    pub title: String,
    pub before: String,
    pub after: String,
    pub state: State,
}

fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

/// The lines up to `END`, and whether it's there.
pub fn until_end(text: &str) -> (&str, bool) {
    let mut fenced = false;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if is_fence(line) {
            fenced = !fenced;
        } else if !fenced && line.trim().trim_matches(['*', '`']) == "END" {
            return (&text[..at], true);
        }
        at += line.len();
    }
    (text, false)
}

/// A note's text without what models like to put around it.
pub fn clean(text: &str) -> &str {
    let mut text = text.trim_matches(['\n', '\r']).trim_end();
    let wrapped = |t: &str| {
        let first = t.lines().next().unwrap_or("").trim();
        matches!(first, "```markdown" | "```md") && t.ends_with("\n```")
    };
    if wrapped(text) {
        let inner = text.split_once('\n').map_or("", |(_, r)| r);
        return inner[..inner.len() - 3].trim_matches(['\n', '\r']);
    }
    // The end of a block around the whole reply, which started before the note.
    if text.lines().filter(|l| is_fence(l)).count() % 2 == 1 && text.ends_with("```") {
        text = text[..text.len() - 3].trim_end();
    }
    text
}

/// `text` without a heading that only repeats the note's title.
pub fn without_title<'a>(text: &'a str, title: &str) -> &'a str {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    match first.strip_prefix("# ") {
        Some(h) if h.trim().eq_ignore_ascii_case(title) => rest.trim_start_matches(['\n', '\r']),
        _ => text,
    }
}

/// The `OLD:` and `NEW:` parts of an edit, in order. Empty when it's the note's whole new text.
pub fn swaps(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut new = false;
    for line in text.lines() {
        let part = |name: &str| line.trim_start().strip_prefix(name).map(str::trim);
        let line = if let Some(rest) = part("OLD:") {
            out.push(Default::default());
            new = false;
            rest
        } else if let Some(rest) = part("NEW:").filter(|_| !out.is_empty() && !new) {
            new = true;
            rest
        } else {
            let Some(last) = out.last_mut() else {
                continue;
            };
            let to = if new { &mut last.1 } else { &mut last.0 };
            to.push_str(line);
            to.push('\n');
            continue;
        };
        if let Some(last) = out.last_mut().filter(|_| !line.is_empty()) {
            let to = if new { &mut last.1 } else { &mut last.0 };
            to.push_str(line);
            to.push('\n');
        }
    }
    let trim = |s: String| s.trim_matches(['\n', '\r']).trim_end().to_owned();
    out.into_iter().map(|(a, b)| (trim(a), trim(b))).collect()
}

/// `text` with the one place that says `old` saying `new`. The error is for the model.
pub fn swap(text: &str, old: &str, new: &str) -> Result<String, String> {
    if old.is_empty() {
        return Err("OLD is empty".to_owned());
    }
    let mut found: Vec<(usize, usize)> = text
        .match_indices(old)
        .map(|(i, m)| (i, i + m.len()))
        .collect();
    if found.is_empty() {
        // Whole lines that only differ in the space around them.
        let want: Vec<&str> = old.lines().map(str::trim).collect();
        let mut lines = Vec::new();
        let mut at = 0;
        for l in text.split_inclusive('\n') {
            lines.push((at, l.trim_end_matches(['\n', '\r'])));
            at += l.len();
        }
        for w in lines.windows(want.len()) {
            if w.iter().zip(&want).all(|((_, l), o)| l.trim() == *o) {
                let (last, l) = w[w.len() - 1];
                found.push((w[0].0, last + l.len()));
            }
        }
    }
    match found[..] {
        [] => Err(format!("The note doesn't say “{old}”")),
        [(from, mut to)] => {
            let line_start = from == 0 || text[..from].ends_with('\n');
            if new.is_empty() && line_start && text[to..].starts_with('\n') {
                to += 1;
            }
            Ok(format!("{}{new}{}", &text[..from], &text[to..]))
        }
        _ => Err(format!(
            "The note says “{old}” more than once; give more of the text around it"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_ends_at_its_end() {
        assert_eq!(until_end("a\n\nEND\nDone!"), ("a\n\n", true));
        assert_eq!(until_end("a\nThe END"), ("a\nThe END", false));
        let code = "```\nIF x\nEND\n```\nb\n**END**";
        assert_eq!(until_end(code), ("```\nIF x\nEND\n```\nb\n", true));
    }

    #[test]
    fn takes_the_wrapping_off() {
        assert_eq!(clean("\n```markdown\n# A\n\ntext\n```\n"), "# A\n\ntext");
        assert_eq!(clean("text\n```"), "text");
        assert_eq!(clean("```\ncode\n```"), "```\ncode\n```");
        assert_eq!(without_title("# My Note\n\ntext", "My note"), "text");
        assert_eq!(without_title("# Other\ntext", "My note"), "# Other\ntext");
    }

    #[test]
    fn reads_edits() {
        let two = "OLD:\n| a | 1 |\nNEW:\n| a | 2 |\n\nOLD: x\nNEW:\n";
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(swaps(two), [pair("| a | 1 |", "| a | 2 |"), pair("x", "")]);
        assert!(swaps("The whole text").is_empty());
    }

    #[test]
    fn changes_exactly_one_place() {
        assert_eq!(swap("a 1\nb 1\n", "a 1", "a 2").unwrap(), "a 2\nb 1\n");
        assert_eq!(
            swap("a\n  - b\n  c\n", "- b\nc", "- d").unwrap(),
            "a\n- d\n"
        );
        assert_eq!(swap("a\nb\nc\n", "b", "").unwrap(), "a\nc\n");
        assert!(
            swap("1 1", "1", "2")
                .unwrap_err()
                .contains("more than once")
        );
        assert!(swap("a", "z", "2").unwrap_err().contains("doesn't say"));
        assert!(swap("a", "", "2").is_err());
    }
}
