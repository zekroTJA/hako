//! Markdown list editing in the note body: Enter continues a list item, Tab nests it under the
//! item above and Shift+Tab moves it back out. Pure functions over the text, so the editor
//! applies the result as one edit (one undo step).

use std::ops::Range;

/// A text change: replace `range` with `insert`, then select `sel` (in the new text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub insert: String,
    pub sel: (usize, usize),
}

/// A list item's prefix: `  - [ ] text` has indent 2, marker `-` and the task box.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Item {
    /// Width of the leading whitespace (a tab counts as 4).
    indent: usize,
    /// Bytes of leading whitespace.
    ws: usize,
    /// `-`, `*`, `+`, or the number and its `.`/`)`.
    marker: Marker,
    /// Byte offset (in the line) just after the marker and its spaces, before any task box.
    body: usize,
    /// Byte offset (in the line) where the item's text starts, after the marker, its spaces and
    /// any task box.
    content: usize,
    /// Width from the marker to the text after it (`- ` is 2, `10. ` is 4); a nested item lines
    /// up there.
    marker_w: usize,
    task: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Marker {
    Bullet(char),
    Number(u64, char),
}

const TAB: usize = 4;

fn parse_item(line: &str) -> Option<Item> {
    let ws = line.len() - line.trim_start_matches([' ', '\t']).len();
    let indent = line[..ws]
        .chars()
        .map(|c| if c == '\t' { TAB } else { 1 })
        .sum();
    let rest = &line[ws..];
    let (marker, mlen) = match rest.chars().next()? {
        c @ ('-' | '*' | '+') => (Marker::Bullet(c), 1),
        c if c.is_ascii_digit() => {
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let delim = rest[digits..]
                .chars()
                .next()
                .filter(|c| matches!(c, '.' | ')'))?;
            if digits > 9 {
                return None;
            }
            (
                Marker::Number(rest[..digits].parse().ok()?, delim),
                digits + 1,
            )
        }
        _ => return None,
    };
    let after = &rest[mlen..];
    // A marker needs a space after it, unless the item is still empty (`-` at the end of a line).
    let spaces = after.len() - after.trim_start_matches(' ').len();
    if spaces == 0 && !after.is_empty() {
        return None;
    }
    // `---` and `***` are rules, not items.
    if matches!(marker, Marker::Bullet(_)) && spaces == 0 {
        return None;
    }
    let mut content = ws + mlen + spaces;
    let tail = &line[content..];
    let task = matches!(tail.get(..3), Some("[ ]" | "[x]" | "[X]"))
        && (tail.len() == 3 || tail[3..].starts_with(' '));
    if task {
        content += 3 + usize::from(tail.len() > 3);
    }
    Some(Item {
        indent,
        ws,
        marker,
        body: ws + mlen + spaces,
        content,
        marker_w: mlen + spaces.max(1),
        task,
    })
}

/// The start of the line holding byte `at`.
fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i)
}

/// Whether the line starting at `start` is inside a fenced code block.
fn in_code(text: &str, start: usize) -> bool {
    text[..start]
        .lines()
        .filter(|l| l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~"))
        .count()
        % 2
        == 1
}

/// Enter with the caret at `at` (no selection). `None` lets the editor insert a plain newline.
pub fn enter(text: &str, at: usize) -> Option<Change> {
    let start = line_start(text, at);
    let end = line_end(text, at);
    let line = &text[start..end];
    let item = parse_item(line)?;
    if at < start + item.content || in_code(text, start) {
        return None;
    }
    if line[item.content..].trim().is_empty() && text[at..end].trim().is_empty() {
        // Enter on an empty item: move it out a level, or end the list.
        if item.indent > 0 {
            return indent(text, (at, at), true);
        }
        return Some(Change {
            range: start..end,
            insert: String::new(),
            sel: (start, start),
        });
    }
    let marker = match item.marker {
        Marker::Bullet(c) => c.to_string(),
        Marker::Number(n, d) => format!("{}{d}", n + 1),
    };
    let prefix = format!(
        "\n{}{marker} {}",
        &line[..item.ws],
        if item.task { "[ ] " } else { "" }
    );
    let caret = at + prefix.len();
    Some(Change {
        range: at..at,
        insert: prefix,
        sel: (caret, caret),
    })
}

/// Tab (`out` false) or Shift+Tab (`out` true) with the selection `sel`. `None` when the caret
/// isn't in a list item (the editor does its usual thing); a change with nothing to do when the
/// item can't move further, so Tab doesn't leave the editor.
pub fn indent(text: &str, sel: (usize, usize), out: bool) -> Option<Change> {
    let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let first = line_start(text, a);
    if in_code(text, first) {
        return None;
    }
    let item = parse_item(&text[first..line_end(text, first)])?;
    let noop = Some(Change {
        range: a..a,
        insert: String::new(),
        sel,
    });
    // Earlier lines of the same list, nearest first.
    let above = || {
        text[..first.saturating_sub(1)]
            .rsplit('\n')
            .take_while(|l| !l.trim().is_empty())
            .filter_map(parse_item)
    };
    let target = if out {
        if item.indent == 0 {
            return noop;
        }
        above()
            .find(|p| p.indent < item.indent)
            .map_or(0, |p| p.indent)
    } else {
        // Nest under the item just above at this level, lining up with its text. The first item
        // of a list has nothing to nest under.
        match above().find(|p| p.indent <= item.indent) {
            Some(p) if p.indent == item.indent => p.indent + p.marker_w,
            _ => return noop,
        }
    };
    let delta = target as isize - item.indent as isize;
    // The selected lines, plus the items nested under the last one.
    let last = line_start(
        text,
        if b > a && text[..b].ends_with('\n') { b - 1 } else { b },
    );
    let mut end = line_end(text, last);
    while end < text.len() {
        let next_end = line_end(text, end + 1);
        let l = &text[end + 1..next_end];
        let w = l.len() - l.trim_start_matches([' ', '\t']).len();
        let width: usize = l[..w]
            .chars()
            .map(|c| if c == '\t' { TAB } else { 1 })
            .sum();
        if l.trim().is_empty() || width <= item.indent {
            break;
        }
        end = next_end;
    }
    // Rewrite each line's leading whitespace, mapping the selection through the change.
    let mut out_text = String::new();
    let (mut na, mut nb) = (a, b);
    let mut pos = first;
    for (i, l) in text[first..end].split('\n').enumerate() {
        if i > 0 {
            out_text.push('\n');
        }
        let ws = l.len() - l.trim_start_matches([' ', '\t']).len();
        let width: usize = l[..ws]
            .chars()
            .map(|c| if c == '\t' { TAB } else { 1 })
            .sum();
        let new_ws =
            if l.trim().is_empty() { ws } else { (width as isize + delta).max(0) as usize };
        let line_new_start = first + out_text.len();
        out_text.push_str(&" ".repeat(new_ws));
        out_text.push_str(&l[ws..]);
        // Inside the whitespace a position snaps to the new indent's end; after it, it keeps its
        // offset into the text.
        let snap = |p: usize| {
            (pos..=pos + l.len())
                .contains(&p)
                .then(|| line_new_start + new_ws + (p - pos).saturating_sub(ws))
        };
        if let Some(v) = snap(a) {
            na = v;
        }
        if let Some(v) = snap(b) {
            nb = v;
        }
        pos += l.len() + 1;
    }
    let sel = if sel.0 <= sel.1 { (na, nb) } else { (nb, na) };
    Some(Change {
        range: first..end,
        insert: out_text,
        sel,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bullet,
    Numbered,
    Checkbox,
}

/// The list hotkeys: makes the lines the selection `sel` touches bullet (`- `), numbered (`1. `)
/// or checkbox (`- [ ] `) items, or plain lines again when they all already are. Bullet and
/// numbered items switch over to each other and keep their task box; for a checkbox they get one
/// after the marker they have. Numbering carries on from a numbered item just above. `None`
/// inside a code block.
pub fn toggle_list(text: &str, sel: (usize, usize), kind: ListKind) -> Option<Change> {
    let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let first = line_start(text, a);
    if in_code(text, first) {
        return None;
    }
    let last = line_start(
        text,
        if b > a && text[..b].ends_with('\n') { b - 1 } else { b },
    );
    let end = line_end(text, last);
    let lines: Vec<&str> = text[first..end].split('\n').collect();
    // Blank lines between the selected ones stay blank; a single blank line becomes an item.
    let skip = |l: &str| lines.len() > 1 && l.trim().is_empty();
    let numbered = kind == ListKind::Numbered;
    let is_kind = |it: &Item| match kind {
        ListKind::Checkbox => it.task,
        _ => matches!(it.marker, Marker::Number(..)) == numbered,
    };
    let remove = lines
        .iter()
        .filter(|l| !skip(l))
        .all(|l| parse_item(l).is_some_and(|it| is_kind(&it)));
    // Numbering goes on from a numbered item right above, at the same indent.
    let above = (first > 0)
        .then(|| &text[line_start(text, first - 1)..first - 1])
        .and_then(parse_item);
    let ws_of = |l: &str| l.len() - l.trim_start_matches([' ', '\t']).len();
    let (mut n, delim) = match above.map(|p| (p.marker, p.ws)) {
        Some((Marker::Number(k, d), ws)) if ws == ws_of(lines[0]) => (k + 1, d),
        _ => (1, '.'),
    };
    let mut out = String::new();
    let (mut na, mut nb) = (sel.0, sel.1);
    let mut pos = first;
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let item = parse_item(l);
        let ws = item.as_ref().map_or(ws_of(l), |it| it.ws);
        let gets_marker = !skip(l) && !remove;
        let marker = if numbered && gets_marker {
            n += 1;
            format!("{}{delim} ", n - 1)
        } else if kind == ListKind::Checkbox {
            "- [ ] ".to_owned()
        } else {
            "- ".to_owned()
        };
        // How much of the line's start is replaced, and by what.
        let (old, new) = match &item {
            _ if skip(l) => (0, String::new()),
            Some(it) if remove => (it.content, l[..ws].to_owned()),
            // A box that's there stays as it is, ticked or not.
            Some(it) if kind == ListKind::Checkbox && it.task => {
                (it.content, l[..it.content].to_owned())
            }
            Some(it) if kind == ListKind::Checkbox => {
                (it.body, format!("{} [ ] ", l[..it.body].trim_end()))
            }
            Some(it) => (it.body, format!("{}{marker}", &l[..ws])),
            None => (ws, format!("{}{marker}", &l[..ws])),
        };
        let new_start = first + out.len();
        out.push_str(&new);
        out.push_str(&l[old..]);
        // A position in the replaced start snaps to where the text begins; later ones keep
        // their offset into the text.
        let map = |p: usize| {
            (pos..=pos + l.len())
                .contains(&p)
                .then(|| new_start + new.len() + (p - pos).saturating_sub(old))
        };
        if let Some(v) = map(sel.0) {
            na = v;
        }
        if let Some(v) = map(sel.1) {
            nb = v;
        }
        pos += l.len() + 1;
    }
    Some(Change {
        range: first..end,
        insert: out,
        sel: (na, nb),
    })
}

/// Applies `c` to `text` (for tests and callers working on plain strings).
#[cfg(test)]
fn apply(text: &str, c: &Change) -> String {
    format!(
        "{}{}{}",
        &text[..c.range.start],
        c.insert,
        &text[c.range.end..]
    )
}

#[cfg(test)]
mod tests {
    use super::ListKind::*;
    use super::*;

    /// Runs Enter at the `|` in `src`; returns the text with `|` at the new caret.
    fn press_enter(src: &str) -> Option<String> {
        let at = src.find('|').unwrap();
        let text = src.replace('|', "");
        let c = enter(&text, at)?;
        let mut out = apply(&text, &c);
        out.insert(c.sel.0, '|');
        Some(out)
    }

    fn press_tab(src: &str, out: bool) -> Option<String> {
        let at = src.find('|').unwrap();
        let text = src.replace('|', "");
        let c = indent(&text, (at, at), out)?;
        let mut res = apply(&text, &c);
        res.insert(c.sel.0, '|');
        Some(res)
    }

    #[test]
    fn enter_continues_items() {
        assert_eq!(press_enter("- one|").unwrap(), "- one\n- |");
        assert_eq!(
            press_enter("  * one|\nafter").unwrap(),
            "  * one\n  * |\nafter"
        );
        assert_eq!(press_enter("9. nine|").unwrap(), "9. nine\n10. |");
        assert_eq!(press_enter("1) a|").unwrap(), "1) a\n2) |");
        assert_eq!(press_enter("- [x] done|").unwrap(), "- [x] done\n- [ ] |");
        // Splitting an item carries the rest of the line along.
        assert_eq!(press_enter("- ab|cd").unwrap(), "- ab\n- |cd");
        // Text that can't be cut after three bytes.
        assert_eq!(press_enter("- éé|").unwrap(), "- éé\n- |");
    }

    #[test]
    fn enter_on_an_empty_item_ends_or_outdents() {
        assert_eq!(press_enter("- one\n- |").unwrap(), "- one\n|");
        assert_eq!(press_enter("- one\n- [ ] |").unwrap(), "- one\n|");
        assert_eq!(press_enter("- one\n  - |").unwrap(), "- one\n- |");
    }

    #[test]
    fn enter_leaves_other_lines_alone() {
        assert_eq!(press_enter("plain|"), None);
        assert_eq!(press_enter("---|"), None);
        assert_eq!(press_enter("-not a list|"), None);
        assert_eq!(press_enter("```\n- code|\n```"), None);
        // Caret before the item's text: a plain newline.
        assert_eq!(press_enter("|- one"), None);
    }

    #[test]
    fn tab_nests_under_the_item_above() {
        assert_eq!(press_tab("- a\n- b|", false).unwrap(), "- a\n  - b|");
        assert_eq!(press_tab("1. a\n2. b|", false).unwrap(), "1. a\n   2. b|");
        assert_eq!(
            press_tab("- a\n  - b\n  - c|", false).unwrap(),
            "- a\n  - b\n    - c|"
        );
        // The first item has nothing to nest under: nothing happens, but Tab is used up.
        assert_eq!(press_tab("- a|", false).unwrap(), "- a|");
        assert_eq!(press_tab("text\n\n- a|", false).unwrap(), "text\n\n- a|");
        // Not in a list: the editor's own Tab.
        assert_eq!(press_tab("text|", false), None);
    }

    #[test]
    fn tab_moves_nested_items_along() {
        assert_eq!(
            press_tab("- a\n- b|\n  - c\n- d", false).unwrap(),
            "- a\n  - b|\n    - c\n- d"
        );
        assert_eq!(
            press_tab("- a\n  - b|\n    - c\n- d", true).unwrap(),
            "- a\n- b|\n  - c\n- d"
        );
    }

    #[test]
    fn shift_tab_moves_out_a_level() {
        assert_eq!(press_tab("- a\n  - b|", true).unwrap(), "- a\n- b|");
        assert_eq!(
            press_tab("- a\n  - b\n    - c|", true).unwrap(),
            "- a\n  - b\n  - c|"
        );
        assert_eq!(press_tab("- a|", true).unwrap(), "- a|");
        assert_eq!(press_tab("\t- a|", true).unwrap(), "- a|");
    }

    #[test]
    fn caret_in_the_indent_snaps_to_the_marker() {
        assert_eq!(press_tab("- a\n|- b", false).unwrap(), "- a\n  |- b");
        assert_eq!(press_tab("- a\n | - b", true).unwrap(), "- a\n|- b");
    }

    #[test]
    fn a_selection_moves_all_its_lines() {
        let text = "- a\n- b\n- c\n- d";
        let (s, e) = (text.find("b").unwrap(), text.find("c").unwrap() + 1);
        let c = indent(text, (s, e), false).unwrap();
        assert_eq!(apply(text, &c), "- a\n  - b\n  - c\n- d");
        assert_eq!(&apply(text, &c)[c.sel.0..c.sel.1], "b\n  - c");
    }

    fn press_list(src: &str, kind: ListKind) -> Option<String> {
        let at = src.find('|').unwrap();
        let text = src.replace('|', "");
        let c = toggle_list(&text, (at, at), kind)?;
        let mut res = apply(&text, &c);
        res.insert(c.sel.0, '|');
        Some(res)
    }

    #[test]
    fn toggles_bullets_and_numbers_on_a_line() {
        assert_eq!(press_list("buy mi|lk", Bullet).unwrap(), "- buy mi|lk");
        assert_eq!(press_list("- buy mi|lk", Bullet).unwrap(), "buy mi|lk");
        assert_eq!(press_list("  buy|", Numbered).unwrap(), "  1. buy|");
        assert_eq!(press_list("1. buy|", Numbered).unwrap(), "buy|");
        assert_eq!(press_list("|", Bullet).unwrap(), "- |");
        // The other kind switches over, keeping the task box.
        assert_eq!(press_list("- [ ] buy|", Numbered).unwrap(), "1. [ ] buy|");
        assert_eq!(press_list("3) buy|", Bullet).unwrap(), "- buy|");
        // Numbering carries on from the item above.
        assert_eq!(
            press_list("1. a\n2. b\nc|", Numbered).unwrap(),
            "1. a\n2. b\n3. c|"
        );
        assert_eq!(press_list("```\nx|\n```", Bullet), None);
    }

    #[test]
    fn toggles_lists_over_selected_lines() {
        let text = "a\n\nb\n- c";
        let c = toggle_list(text, (0, text.len()), Numbered).unwrap();
        assert_eq!(apply(text, &c), "1. a\n\n2. b\n3. c");
        let text = "- a\n- b";
        let c = toggle_list(text, (0, text.len()), Bullet).unwrap();
        assert_eq!(apply(text, &c), "a\nb");
        assert_eq!(c.sel, (0, 3));
    }

    #[test]
    fn toggles_checkboxes() {
        let press = |src| press_list(src, Checkbox).unwrap();
        assert_eq!(press("buy mi|lk"), "- [ ] buy mi|lk");
        assert_eq!(press("- [ ] buy mi|lk"), "buy mi|lk");
        assert_eq!(press("  - [x] buy|"), "  buy|");
        assert_eq!(press("|"), "- [ ] |");
        // Items keep their marker.
        assert_eq!(press("* buy|"), "* [ ] buy|");
        assert_eq!(press("2. buy|"), "2. [ ] buy|");
        assert_eq!(press("2.|"), "2. [ ] |");
        assert_eq!(press_list("```\nx|\n```", Checkbox), None);
        // In a mixed selection the boxes there stay as they are.
        let text = "a\n\n- [x] b\n- c";
        let c = toggle_list(text, (0, text.len()), Checkbox).unwrap();
        assert_eq!(apply(text, &c), "- [ ] a\n\n- [x] b\n- [ ] c");
    }
}
