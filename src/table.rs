//! Markdown tables as grids: where a table's cells are in the text, and edits to its rows, columns
//! and cells, which give back the table's markdown. Pure functions over the text; `ui::table`
//! draws tables and takes their input.

use std::ops::{Range, RangeInclusive};

use pulldown_cmark::{Event, Options, Parser, Tag};

/// A cell's row (0 is the header) and column.
pub type Cell = (usize, usize);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    None,
    Left,
    Center,
    Right,
}

/// A table in a note's text.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Its lines, without the last one's line ending.
    pub range: Range<usize>,
    /// One per column.
    pub aligns: Vec<Align>,
    /// Each row's cells, without the blanks around them. The header is first; the `|---|` line is
    /// left out. A cell missing at the end of a row is an empty range at the row's end.
    pub rows: Vec<Vec<Range<usize>>>,
}

/// The cells of a line starting at byte `at`: between unescaped pipes, blanks trimmed.
fn split_cells(line: &str, at: usize) -> Vec<Range<usize>> {
    let trimmed = line.trim_end();
    let mut start = trimmed.len() - trimmed.trim_start().len();
    let b = trimmed.as_bytes();
    if b.get(start) == Some(&b'|') {
        start += 1;
    }
    let mut out = Vec::new();
    let mut push = |from: usize, to: usize| {
        let s = &trimmed[from..to];
        let lead = s.len() - s.trim_start().len();
        // A blank cell is empty, just past the space after its pipe.
        let lead = if lead == s.len() { lead.min(1) } else { lead };
        let len = s.trim().len();
        out.push(at + from + lead..at + from + lead + len);
    };
    let first = start;
    for i in first..b.len() {
        // A pipe after a backslash is part of the text, even inside code.
        if b[i] == b'|' && (i == 0 || b[i - 1] != b'\\') {
            push(start, i);
            start = i + 1;
        }
    }
    if start < b.len() {
        push(start, b.len());
    }
    out
}

fn align_of(cell: &str) -> Align {
    match (cell.starts_with(':'), cell.len() > 1 && cell.ends_with(':')) {
        (true, true) => Align::Center,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        _ => Align::None,
    }
}

impl Table {
    /// The table the markdown parser found at `r`. `None` when something else is on its lines (a
    /// quote's `>`, a list marker).
    pub fn parse(text: &str, r: Range<usize>) -> Option<Table> {
        let start = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
        let end = r.start + text[r.clone()].trim_end().len();
        if !text[start..r.start].trim().is_empty() {
            return None;
        }
        let mut at = start;
        let mut lines = Vec::new();
        for line in text[start..end].split('\n') {
            lines.push((at, line));
            at += line.len() + 1;
        }
        let (delim_at, delim) = *lines.get(1)?;
        let aligns: Vec<Align> = split_cells(delim, delim_at)
            .into_iter()
            .map(|r| align_of(&text[r]))
            .collect();
        let row = |&(at, line): &(usize, &str)| {
            let mut cells = split_cells(line, at);
            let end = at + line.trim_end().len();
            cells.resize(aligns.len(), end..end);
            cells
        };
        let rows = lines
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 1)
            .map(|(_, l)| row(l))
            .collect();
        Some(Table {
            range: start..end,
            rows,
            aligns,
        })
    }

    pub fn cols(&self) -> usize {
        self.aligns.len()
    }

    pub fn last(&self) -> Cell {
        (self.rows.len() - 1, self.cols() - 1)
    }

    pub fn clamp(&self, (r, c): Cell) -> Cell {
        let last = self.last();
        (r.min(last.0), c.min(last.1))
    }

    /// The cell byte `at` is in, or the one after it.
    pub fn cell_at(&self, at: usize) -> Cell {
        for (r, row) in self.rows.iter().enumerate() {
            if let Some(c) = row.iter().position(|cell| at <= cell.end) {
                return (r, c);
            }
        }
        self.last()
    }

    /// A cell's text as it is edited: see `unescape`.
    pub fn cell_text(&self, text: &str, (r, c): Cell) -> String {
        unescape(&text[self.rows[r][c].clone()])
    }

    /// The table for editing.
    pub fn grid(&self, text: &str) -> Grid {
        let src = &text[self.range.clone()];
        let mut lines: Vec<&str> = src.split('\n').map(|l| l.trim_end_matches('\r')).collect();
        let delim = lines.remove(1).to_owned();
        let lead = lines[0][..lines[0].len() - lines[0].trim_start().len()].to_owned();
        let rows = lines
            .into_iter()
            .map(|line| {
                let mut cells: Vec<String> = split_cells(line, 0)
                    .into_iter()
                    .map(|r| line[r].to_owned())
                    .collect();
                if cells.len() < self.cols() {
                    cells.resize(self.cols(), String::new());
                }
                Row {
                    cells,
                    src: Some(line.to_owned()),
                }
            })
            .collect();
        Grid {
            lead,
            aligns: self.aligns.clone(),
            delim: Some(delim),
            rows,
        }
    }
}

/// Every table in `text` that can be shown as a grid.
pub fn tables(text: &str) -> Vec<Table> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    Parser::new_ext(text, opts)
        .into_offset_iter()
        .filter(|(ev, _)| matches!(ev, Event::Start(Tag::Table(_))))
        .filter_map(|(_, r)| Table::parse(text, r))
        .collect()
}

/// A cell's markdown as it's edited: `\|` is a pipe and `<br>` a new line, which a cell can't hold
/// otherwise.
pub fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut at = 0;
    while at < raw.len() {
        let rest = &raw[at..];
        if rest.starts_with("\\|") {
            out.push('|');
            at += 2;
        } else if let Some(n) = line_break(rest) {
            out.push('\n');
            at += n;
        } else {
            let c = rest.chars().next().unwrap_or(' ');
            out.push(c);
            at += c.len_utf8();
        }
    }
    out
}

/// The length of the `<br>` that `s` starts with.
pub fn line_break(s: &str) -> Option<usize> {
    ["<br>", "<br/>", "<br />"]
        .into_iter()
        .find(|t| s.get(..t.len()).is_some_and(|p| p.eq_ignore_ascii_case(t)))
        .map(str::len)
}

/// The other way round.
pub fn escape(shown: &str) -> String {
    let text = shown.replace("\r\n", "\n");
    text.trim()
        .replace('|', "\\|")
        .replace(['\n', '\r'], "<br>")
}

struct Row {
    cells: Vec<String>,
    /// The line as written, until the row changes.
    src: Option<String>,
}

/// A table being changed. Lines that don't change keep their spacing.
pub struct Grid {
    lead: String,
    aligns: Vec<Align>,
    delim: Option<String>,
    rows: Vec<Row>,
}

impl Grid {
    /// An empty table with a header and `rows` rows below it.
    pub fn new(cols: usize, rows: usize) -> Grid {
        let mut g = Grid {
            lead: String::new(),
            aligns: vec![Align::None; cols],
            delim: None,
            rows: Vec::new(),
        };
        for i in 0..=rows {
            g.insert_row(i);
        }
        g
    }

    pub fn size(&self) -> (usize, usize) {
        (self.rows.len(), self.aligns.len())
    }

    /// Puts `shown` (see `unescape`) in a cell.
    pub fn set(&mut self, (r, c): Cell, shown: &str) {
        let row = &mut self.rows[r];
        let raw = escape(shown);
        if row.cells[c] != raw {
            row.cells[c] = raw;
            row.src = None;
        }
    }

    pub fn is_empty(&self, (r, c): Cell) -> bool {
        self.rows[r].cells[c].is_empty()
    }

    /// Adds an empty row before row `i`.
    pub fn insert_row(&mut self, i: usize) {
        let row = Row {
            cells: vec![String::new(); self.aligns.len()],
            src: None,
        };
        self.rows.insert(i, row);
    }

    /// Adds an empty column before column `i`.
    pub fn insert_col(&mut self, i: usize) {
        self.aligns.insert(i, Align::None);
        self.delim = None;
        for row in &mut self.rows {
            row.cells.insert(i, String::new());
            row.src = None;
        }
    }

    /// Takes rows out. Without the header the first row left becomes it.
    pub fn remove_rows(&mut self, r: RangeInclusive<usize>) {
        self.rows.drain(r);
    }

    pub fn remove_cols(&mut self, c: RangeInclusive<usize>) {
        self.aligns.drain(c.clone());
        self.delim = None;
        for row in &mut self.rows {
            row.cells.drain(c.clone());
            row.src = None;
        }
    }

    /// The table's markdown, without a line ending at the end.
    pub fn render(&self) -> String {
        let line = |cells: &mut dyn Iterator<Item = &str>| {
            let mut out = format!("{}|", self.lead);
            for c in cells {
                out.push(' ');
                out.push_str(c);
                out.push_str(if c.is_empty() { "|" } else { " |" });
            }
            out
        };
        let delim = self.delim.clone().unwrap_or_else(|| {
            line(&mut self.aligns.iter().map(|a| match a {
                Align::None => "---",
                Align::Left => ":--",
                Align::Center => ":-:",
                Align::Right => "--:",
            }))
        });
        let mut lines: Vec<String> = self
            .rows
            .iter()
            .map(|r| {
                r.src
                    .clone()
                    .unwrap_or_else(|| line(&mut r.cells.iter().map(String::as_str)))
            })
            .collect();
        lines.insert(1.min(lines.len()), delim);
        lines.join("\n")
    }
}

/// Text on the line right below a table counts as one of its rows. When the caret (`at`) is on or
/// next to such a line and it has no pipe, it wasn't meant as one: this is where a line ending
/// goes to keep it out.
pub fn unglue(text: &str, at: usize) -> Option<usize> {
    let t = tables(text)
        .into_iter()
        .find(|t| t.range.start <= at && at <= t.range.end + 1)?;
    let mut line = t.range.start;
    let lines: Vec<(usize, &str)> = text[t.range]
        .split('\n')
        .map(|l| {
            let start = line;
            line += l.len() + 1;
            (start, l)
        })
        .collect();
    let first = lines.iter().rposition(|(_, l)| l.contains('|'))? + 1;
    lines.get(first.max(2)).map(|(start, _)| *start)
}

/// Where `new_table` puts an empty table for a caret at `at`: the range it replaces, the text, and
/// where in it the table starts. It goes in place of an empty line, else below the caret's line,
/// with blank lines around it. `None` in a code block or a table.
pub fn new_table(text: &str, at: usize) -> Option<(Range<usize>, String, usize)> {
    let line = |at: usize| {
        let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
        start..text[at..].find('\n').map_or(text.len(), |i| at + i)
    };
    let blank = |r: Range<usize>| text[r].trim().is_empty();
    let fenced = |r: &Range<usize>| r.start <= at && at < r.end && text[r.clone()].contains('\n');
    if crate::links::code_ranges(text).iter().any(fenced)
        || tables(text)
            .iter()
            .any(|t| t.range.start <= at && at <= t.range.end)
    {
        return None;
    }
    let here = line(at);
    let (range, mut out) = if !blank(here.clone()) {
        (here.end..here.end, "\n\n".to_owned())
    } else if here.start > 0 && !blank(line(here.start - 1)) {
        (here.clone(), "\n".to_owned())
    } else {
        (here.clone(), String::new())
    };
    let start = out.len();
    out.push_str(&Grid::new(2, 1).render());
    // A line to go on writing in, and never text right below.
    if here.end == text.len() || !blank(line(here.end + 1)) {
        out.push('\n');
    }
    Some((range, out, start))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str =
        "text\n\n| Item | Cost |\n|------|-----:|\n| a \\| b | `x\\|y` |\n| only |\n\nend";

    fn cells(text: &str, t: &Table) -> Vec<Vec<String>> {
        let row = |r: &Vec<Range<usize>>| r.iter().map(|c| text[c.clone()].to_owned()).collect();
        t.rows.iter().map(row).collect()
    }

    #[test]
    fn finds_cells() {
        let all = tables(T);
        assert_eq!(all.len(), 1);
        let t = &all[0];
        assert_eq!(t.aligns, [Align::None, Align::Right]);
        assert_eq!(
            cells(T, t),
            [
                vec!["Item", "Cost"],
                vec!["a \\| b", "`x\\|y`"],
                vec!["only", ""]
            ]
        );
        assert_eq!(t.cell_text(T, (1, 0)), "a | b");
        assert!(T[t.range.end..].starts_with("\n\nend"));
        assert_eq!(t.cell_at(T.find("only").unwrap()), (2, 0));
        // Without outer pipes, with blank cells, and with umlauts.
        let text = "ä | b\n--|--\n| | ü\nx||\n";
        assert_eq!(
            cells(text, &tables(text)[0]),
            [vec!["ä", "b"], vec!["", "ü"], vec!["x", ""]]
        );
        // Not in quotes.
        assert!(tables("> | a |\n> |---|\n").is_empty());
    }

    #[test]
    fn edits_keep_other_lines() {
        let mut g = tables(T)[0].grid(T);
        g.set((1, 1), "one\ntwo | three");
        assert_eq!(
            g.render(),
            "| Item | Cost |\n|------|-----:|\n| a \\| b | one<br>two \\| three |\n| only |"
        );
        g.insert_row(1);
        g.remove_rows(2..=2);
        assert_eq!(
            g.render(),
            "| Item | Cost |\n|------|-----:|\n| | |\n| only |"
        );
        g.insert_col(1);
        assert_eq!(
            g.render(),
            "| Item | | Cost |\n| --- | --- | --: |\n| | | |\n| only | | |"
        );
        g.remove_cols(0..=1);
        g.remove_rows(0..=0);
        assert_eq!(g.render(), "| |\n| --: |\n| |");
        // What was written reads back the same.
        assert_eq!(unescape(&escape("a | b\nc")), "a | b\nc");
    }

    #[test]
    fn empty_tables_parse() {
        let text = Grid::new(3, 2).render();
        let t = &tables(&text)[0];
        assert_eq!((t.rows.len(), t.cols()), (3, 3));
        let text = Grid::new(1, 1).render();
        assert_eq!(tables(&text)[0].last(), (1, 0));
    }

    #[test]
    fn text_below_stays_out() {
        let text = "| a |\n|---|\n| b |\nfoo\n";
        let at = text.find("foo").unwrap();
        assert_eq!(unglue(text, at + 1), Some(at));
        assert_eq!(unglue("| a |\n|---|\n| b |\n\nfoo", 20), None);
        assert_eq!(unglue("| a |\n|---|\n| b |\n| c", 21), None);
        assert_eq!(unglue("foo\nbar", 2), None);
    }

    #[test]
    fn inserts_new_tables() {
        let run = |src: &str| {
            let at = src.find('^').unwrap();
            let mut text = src.replace('^', "");
            let (r, s, start) = new_table(&text, at)?;
            let from = r.start + start;
            text.replace_range(r, &s);
            assert!(tables(&text).iter().any(|t| t.range.start == from));
            Some(text)
        };
        const E: &str = "| | |\n| --- | --- |\n| | |";
        assert_eq!(run("^"), Some(format!("{E}\n")));
        assert_eq!(run("a\n\n^\n\nb"), Some(format!("a\n\n{E}\n\nb")));
        assert_eq!(run("a\n^\nb"), Some(format!("a\n\n{E}\n\nb")));
        assert_eq!(run("a^b\nc"), Some(format!("ab\n\n{E}\n\nc")));
        assert_eq!(run("ab^"), Some(format!("ab\n\n{E}\n")));
        assert_eq!(run("```\n^\n```"), None);
        assert_eq!(run("| a |\n|--^-|"), None);
    }
}
