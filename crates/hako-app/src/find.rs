//! Find in the open note, like a browser's find in page: every match is highlighted, and Enter
//! steps through them. Only what the editor shows is searched, so in the live preview hidden
//! markdown (`**`, link targets) neither matches nor gets in the way of a match. While the graph is
//! open, the same bar finds notes in it by their title.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use rune::{TextEdit, Tx};

use crate::app::{App, Editor, Main};
use crate::live::Decor;

/// The matches last found, and what they were found for.
type Cached = (Rc<Decor>, String, Rc<[Range<usize>]>);

/// An open find bar.
pub struct Find {
    pub query: TextEdit,
    /// The current match is the first one starting here or later (else the first of all), so it
    /// stays put while the query or the note changes.
    pub at: usize,
    /// The note had the focus when the bar opened, and gets it back.
    from_body: bool,
    cache: RefCell<Option<Cached>>,
}

impl Find {
    /// Where the query occurs in `text`, which shows as `decor` says.
    pub fn matches(&self, text: &str, decor: &Rc<Decor>) -> Rc<[Range<usize>]> {
        let query = &self.query.text;
        if let Some((d, q, m)) = self.cache.borrow().as_ref()
            && Rc::ptr_eq(d, decor)
            && q == query
        {
            return m.clone();
        }
        let hidden = decor
            .concealed
            .iter()
            .chain(decor.replaced.iter().map(|(r, _)| r))
            // A match would tell what a spoiler says.
            .chain(decor.covered.iter().map(|c| &c.inner));
        let m: Rc<[Range<usize>]> = find(text, query, hidden.cloned().collect()).into();
        *self.cache.borrow_mut() = Some((decor.clone(), query.clone(), m.clone()));
        m
    }

    /// The index of the current match among `matches`.
    pub fn current(&self, matches: &[Range<usize>]) -> Option<usize> {
        let next = matches.iter().position(|m| m.start >= self.at);
        next.or((!matches.is_empty()).then_some(0))
    }
}

/// An open find bar in the graph.
#[derive(Clone, Debug)]
pub struct GraphFind {
    pub query: TextEdit,
    /// The note of the current match. The first match is the current one when it isn't any more.
    at: Option<String>,
}

/// A node of the graph found by its title, and where in the title.
pub struct NodeMatch {
    pub node: usize,
    pub ranges: Vec<Range<usize>>,
}

/// Every place `query` occurs in `text`, ignoring case, skipping over the `hidden` ranges.
/// Matches don't overlap.
fn find(text: &str, query: &str, mut hidden: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let query: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if query.is_empty() {
        return Vec::new();
    }
    hidden.sort_by_key(|r| r.start);
    let mut hidden = hidden.into_iter().peekable();
    // The characters shown, lowercased, each with the bytes it comes from.
    let mut chars: Vec<(char, Range<usize>)> = Vec::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        while hidden.next_if(|r| r.end <= i).is_some() {}
        if hidden.peek().is_some_and(|r| r.start <= i) {
            continue;
        }
        let bytes = i..i + c.len_utf8();
        chars.extend(c.to_lowercase().map(|l| (l, bytes.clone())));
    }
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(part) = chars.get(i..i + query.len()) {
        if part.iter().map(|(c, _)| c).eq(&query) {
            out.push(part[0].1.start..part[part.len() - 1].1.end);
            i += query.len();
        } else {
            i += 1;
        }
    }
    out
}

/// Space kept between a match and the top (where the find bar floats) and bottom of the view.
const MARGIN: [f32; 2] = [64.0, 32.0];

impl App {
    /// The find bar and the text it searches, when the note's text is showing: not in the graph,
    /// nor in an old version's list of changes.
    pub fn find_target(&self) -> Option<(&Editor, Option<&Find>)> {
        let e = self.editor.as_ref()?;
        let preview = self.preview();
        if self.main != Main::Editor || (preview.is_some() && self.cfg.history_diff) {
            return None;
        }
        Some((preview.unwrap_or(e), e.find.as_ref()))
    }

    pub fn find_open(&self) -> bool {
        matches!(self.find_target(), Some((_, Some(_))))
    }

    /// The matches in the text as last drawn, and the current one's index.
    fn find_state(&self) -> Option<(Rc<[Range<usize>]>, usize)> {
        let (shown, find) = self.find_target()?;
        let find = find?;
        let decor = shown.decor.borrow().as_ref().map(|(_, d)| d.clone())?;
        let matches = find.matches(&shown.body.text, &decor);
        let i = find.current(&matches)?;
        Some((matches, i))
    }

    /// The nodes of the graph whose titles match its find bar, by title, and the current one's
    /// index.
    pub fn graph_matches(&self) -> (Vec<NodeMatch>, Option<usize>) {
        let (Some(f), Some(sp)) = (&self.graph.find, self.space()) else {
            return (Vec::new(), None);
        };
        let notes = &sp.ws.notes;
        let nodes = &self.graph.layout.nodes;
        let found = |(node, n): (usize, &hako_lib::graph::Node)| {
            let ranges = find(&notes.get(n.note)?.title, &f.query.text, Vec::new());
            (!ranges.is_empty()).then_some(NodeMatch { node, ranges })
        };
        let mut matches: Vec<NodeMatch> = nodes.iter().enumerate().filter_map(found).collect();
        let note = |m: &NodeMatch| &notes[nodes[m.node].note];
        matches.sort_by_cached_key(|m| note(m).title.to_lowercase());
        let at = matches
            .iter()
            .position(|m| Some(&note(m).rel) == f.at.as_ref());
        let current = at.or((!matches.is_empty()).then_some(0));
        (matches, current)
    }

    fn open_graph_find(&mut self, tx: &mut Tx) {
        let last = &self.find_last;
        let f = self.graph.find.get_or_insert_with(|| GraphFind {
            query: TextEdit::new(last),
            at: None,
        });
        let end = f.query.text.len();
        f.query.set_selection(0, end);
        tx.focus("find-input", false);
        self.go_to_node(|i, _| i, tx);
    }

    /// `go_to_match` for the graph: moves it when the node isn't in view.
    fn go_to_node(&mut self, pick: impl Fn(usize, usize) -> usize, tx: &mut Tx) {
        let (matches, Some(i)) = self.graph_matches() else {
            return;
        };
        let node = &self.graph.layout.nodes[matches[pick(i, matches.len())].node];
        let (x, y) = (node.x, node.y);
        let rel = self.space().map(|sp| sp.ws.notes[node.note].rel.clone());
        if let Some(f) = &mut self.graph.find {
            f.at = rel;
        }
        tx.read_layout("graph-canvas", move |s: &mut App, view, _| {
            let Some([_, _, w, h]) = view else { return };
            let g = &mut s.graph;
            let at = [(x + g.pan[0]) * g.zoom, (y + g.pan[1]) * g.zoom];
            let seen = at[0].abs() < w * 0.5 - MARGIN[0]
                && at[1] > MARGIN[0] - h * 0.5
                && at[1] < h * 0.5 - MARGIN[1];
            if !seen {
                g.pan = [-x, -y];
            }
        });
    }

    /// Opens the find bar, or focuses it when it's open. It starts with the text selected in the
    /// note, else with what was last searched for. False when there's no text to search.
    pub fn open_find(&mut self, tx: &mut Tx) -> bool {
        if self.main == Main::Graph {
            self.open_graph_find(tx);
            return true;
        }
        let Some((shown, find)) = self.find_target() else {
            return false;
        };
        let was_open = find.is_some();
        let (a, b) = shown.body.range();
        let from_body = shown.body.focused;
        let selected = Some(&shown.body.text[a..b])
            .filter(|s| from_body && !s.trim().is_empty() && !s.contains('\n'))
            .map(str::to_owned);
        if !was_open || selected.is_some() {
            let query = selected.unwrap_or_else(|| self.find_last.clone());
            let Some(e) = &mut self.editor else {
                return false;
            };
            e.complete = None;
            e.find = Some(Find {
                query: TextEdit::new(&query),
                at: if from_body { a } else { 0 },
                from_body,
                cache: RefCell::new(None),
            });
            self.find_last = query;
        }
        if let Some(f) = self.editor.as_mut().and_then(|e| e.find.as_mut()) {
            let end = f.query.text.len();
            f.query.set_selection(0, end);
        }
        tx.focus("find-input", false);
        if !was_open && !from_body {
            // Start from what's in view, as a browser does.
            tx.read_layout("note-scroll", |_: &mut App, view, tx| {
                let Some([x, y, ..]) = view else { return };
                tx.text_offset_at("note-body", x, y, |s: &mut App, at, tx| {
                    if let Some(f) = s.editor.as_mut().and_then(|e| e.find.as_mut()) {
                        f.at = at.unwrap_or(0);
                    }
                    s.reveal_match(tx);
                });
            });
        } else {
            self.reveal_match(tx);
        }
        true
    }

    /// Closes the find bar, leaving the current match selected in the note.
    pub fn close_find(&mut self, tx: &mut Tx) {
        if self.main == Main::Graph {
            self.graph.find = None;
            tx.blur();
            return;
        }
        let current = self.find_state().map(|(m, i)| m[i].clone());
        let editable = self.preview().is_none();
        let Some(e) = &mut self.editor else { return };
        let Some(f) = e.find.take() else { return };
        if editable && let Some(m) = &current {
            let (at, end) = (m.start, m.end);
            if self.select_cell_at(at, tx) {
                return;
            }
            if let Some(e) = &mut self.editor {
                e.body.set_selection(at, end);
            }
        }
        if editable && (current.is_some() || f.from_body) {
            tx.focus("note-body", false);
            self.remember_selection();
        } else {
            tx.blur();
        }
    }

    pub fn find_changed(&mut self, tx: &mut Tx) {
        if self.main == Main::Graph {
            if let Some(f) = &self.graph.find {
                self.find_last = f.query.text.clone();
            }
            self.go_to_node(|i, _| i, tx);
            return;
        }
        if let Some(f) = self.editor.as_ref().and_then(|e| e.find.as_ref()) {
            self.find_last = f.query.text.clone();
        }
        // Settle on the match shown, so typing on continues from it.
        self.go_to_match(|i, _| i, tx);
    }

    /// Goes to the next match, or the one before; past the last it starts over.
    pub fn find_step(&mut self, back: bool, tx: &mut Tx) {
        let step = |i, n| (if back { i + n - 1 } else { i + 1 }) % n;
        if self.main == Main::Graph {
            self.go_to_node(step, tx);
        } else {
            self.go_to_match(step, tx);
        }
    }

    /// Makes the match `pick(current, count)` the current one and scrolls to it.
    fn go_to_match(&mut self, pick: impl Fn(usize, usize) -> usize, tx: &mut Tx) {
        let Some((m, i)) = self.find_state() else {
            return;
        };
        if let Some(f) = self.editor.as_mut().and_then(|e| e.find.as_mut()) {
            f.at = m[pick(i, m.len())].start;
        }
        self.reveal_match(tx);
    }

    /// Scrolls the current match into view, unless it's there already.
    fn reveal_match(&mut self, tx: &mut Tx) {
        let Some((m, i)) = self.find_state() else {
            return;
        };
        let at = m[i].start;
        // Places are taken within the scrolled column, and compared with where the view is
        // heading, so quick steps work while it's still gliding to the last match.
        tx.read_layout("column", move |_: &mut App, column, tx| {
            let Some([_, top, ..]) = column else { return };
            tx.text_line("note-body", at, move |_: &mut App, line, tx| {
                let Some([_, y, _, h]) = line.map(|l| l.rect) else {
                    return;
                };
                let y = y - top;
                tx.read_scroll_offset("note-scroll", move |_: &mut App, pos, tx| {
                    let Some(pos) = pos else { return };
                    let (offset, height) = (pos.offset[1], pos.viewport[1]);
                    if y >= offset + MARGIN[0] && y + h <= offset + height - MARGIN[1] {
                        return;
                    }
                    // A third of the way down, with some of the text before it.
                    tx.scroll_to("note-scroll", 0.0, (y - height / 3.0).max(0.0));
                });
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, query: &str, hidden: &[Range<usize>]) -> Vec<String> {
        find(text, query, hidden.to_vec())
            .into_iter()
            .map(|r| text[r].to_owned())
            .collect()
    }

    #[test]
    fn ignores_case() {
        assert_eq!(found("Note, note, NOTE", "nOte", &[]).len(), 3);
        assert_eq!(found("Äpfel und äpfel", "ÄPFEL", &[]), ["Äpfel", "äpfel"]);
        // `İ` lowercases to two characters.
        assert_eq!(found("İstanbul", "stan", &[]), ["stan"]);
    }

    #[test]
    fn matches_do_not_overlap() {
        assert_eq!(find("aaaa", "aa", Vec::new()), [0..2, 2..4]);
        assert!(find("abc", "", Vec::new()).is_empty());
        assert!(find("ab", "abc", Vec::new()).is_empty());
    }

    #[test]
    fn hidden_markdown_is_skipped() {
        // `**` around "bold" is hidden: the text reads "a bold b".
        let text = "a **bold** b";
        let hidden = [8..10, 2..4];
        assert_eq!(found(text, "a bold b", &hidden), [text]);
        assert_eq!(found(text, "bold", &hidden), ["bold"]);
        assert!(found(text, "*", &hidden).is_empty());
        assert_eq!(found(text, "**", &[]).len(), 2);
    }

    #[test]
    fn the_current_match_is_the_next_one() {
        let mut f = Find {
            query: TextEdit::new("x"),
            at: 3,
            from_body: false,
            cache: RefCell::new(None),
        };
        assert_eq!(f.current(&[0..1, 4..5]), Some(1));
        f.at = 5;
        assert_eq!(f.current(&[0..1, 4..5]), Some(0));
        assert_eq!(f.current(&[]), None);
    }
}
