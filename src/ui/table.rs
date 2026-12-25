//! Tables in the note, drawn as grids over their markdown. A click selects a cell and a drag
//! several; a second click, Enter or typing edits one. Every change goes straight into the note's
//! text, which stays the only copy of the table.

use rune::{
    Align as TextAlign, Cx, El, GridTrack, Key, KeyEvent, Phase, Span, TextEdit, TextStyle, Tx,
    col, el, icon, rich, row, text, text_input,
};

use crate::app::{App, Editor};
use crate::hotkeys::Action;
use crate::live::{Decor, Drawn};
use crate::table::{self, Align, Cell, Grid, Table};
use crate::theme::Theme;
use crate::ui::icons;

/// The selected cells of a table, from `anchor` to `focus`.
pub struct TableSel {
    /// The byte the table starts at.
    pub at: usize,
    pub anchor: Cell,
    pub focus: Cell,
    /// The cell at `focus` is being edited.
    pub edit: Option<CellEdit>,
}

pub struct CellEdit {
    pub text: TextEdit,
    /// The note before the edit. All of an edit is one undo step.
    before: String,
}

impl TableSel {
    fn cell(at: usize, c: Cell) -> TableSel {
        TableSel {
            at,
            anchor: c,
            focus: c,
            edit: None,
        }
    }

    /// The selection's first and last cell.
    fn corners(&self) -> (Cell, Cell) {
        let (a, b) = (self.anchor, self.focus);
        ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)))
    }

    fn has(&self, (r, c): Cell) -> bool {
        let (a, b) = self.corners();
        (a.0..=b.0).contains(&r) && (a.1..=b.1).contains(&c)
    }
}

/// A place between two rows or columns: before the one with this index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    Row(usize),
    Col(usize),
}

/// The pointer on a table: the gaps nearest to it, which show their buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableHover {
    pub at: usize,
    row: usize,
    col: usize,
    /// The button the pointer is on.
    button: Option<Gap>,
}

const INPUT: &str = "table-input";
const PAD: [f32; 2] = [10.0, 5.0];
const BUTTON: f32 = 16.0;

fn grid_key(at: usize) -> String {
    format!("table-{at}")
}

fn cell_key(at: usize, (r, c): Cell) -> String {
    format!("cell-{at}-{r}-{c}")
}

/// The table at `at` in the note as it is now.
fn table_at(e: &Editor, at: usize) -> Option<Table> {
    table::tables(&e.body.text)
        .into_iter()
        .find(|t| t.range.start == at)
}

/// Puts the changed table in the note. The caret waits outside of it, where it doesn't bring up
/// the table's markdown. `amend` makes it part of the last undo step.
fn write(e: &mut Editor, t: &Table, new: &str, amend: bool) {
    let r = t.range.clone();
    if amend {
        let mut all = e.body.text.clone();
        all.replace_range(r.clone(), new);
        e.body.amend_text(all);
    } else if e.body.text[r.clone()] != *new {
        e.body.set_selection(r.start, r.end);
        e.body.insert(new);
    }
    park(e, r.start, r.start + new.len());
}

fn park(e: &mut Editor, start: usize, end: usize) {
    let at = if start > 0 { start - 1 } else { (end + 1).min(e.body.text.len()) };
    e.body.set_caret(at);
}

impl App {
    /// Selects cells of the table at `at`.
    fn select_cells(&mut self, sel: TableSel, tx: &mut Tx) {
        let Some(e) = &mut self.editor else { return };
        let Some(t) = table_at(e, sel.at) else { return };
        park(e, t.range.start, t.range.end);
        e.complete = None;
        tx.focus_when_shown(grid_key(sel.at), false);
        e.table = Some(TableSel {
            anchor: t.clamp(sel.anchor),
            focus: t.clamp(sel.focus),
            ..sel
        });
    }

    /// The caret moved to `at`: into a drawn table, it selects a cell of it instead.
    pub fn enter_table(&mut self, at: usize, from: usize, tx: &mut Tx) -> bool {
        let Some(e) = &self.editor else { return false };
        let drawn = e.decor.borrow().as_ref().and_then(|(_, d)| {
            let hit = |t: &&Table| t.range.start <= at && at <= t.range.end;
            d.tables.iter().find(hit).cloned()
        });
        // The styling may be of the text before an edit.
        let Some(t) = drawn.filter(|t| table_at(e, t.range.start).as_ref() == Some(t)) else {
            return false;
        };
        let c = if from > t.range.end {
            (t.last().0, 0)
        } else if from < t.range.start {
            (0, 0)
        } else {
            t.cell_at(at)
        };
        self.select_cells(TableSel::cell(t.range.start, c), tx);
        true
    }

    /// Selects the cell with byte `at` of the note, if it's in a table drawn as a grid.
    pub fn select_cell_at(&mut self, at: usize, tx: &mut Tx) -> bool {
        self.enter_table(at, at, tx)
    }

    /// Selects a whole table when it's next to the caret in the direction of `ev`, Backspace or
    /// Delete, rather than joining a line to it.
    pub fn delete_into_table(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(e) = &self.editor else { return false };
        let (a, b) = e.body.range();
        let back = match ev.key {
            Key::Backspace => true,
            Key::Delete => false,
            _ => return false,
        };
        if a != b || self.cfg.raw_editor {
            return false;
        }
        let near = |t: &Table| {
            if back { a == t.range.end + 1 } else { a + 1 == t.range.start }
        };
        let Some(t) = table::tables(&e.body.text).into_iter().find(near) else {
            return false;
        };
        let sel = TableSel {
            at: t.range.start,
            anchor: (0, 0),
            focus: t.last(),
            edit: None,
        };
        self.select_cells(sel, tx);
        true
    }

    /// Switches between the live preview and the raw markdown.
    pub fn toggle_raw(&mut self, tx: &mut Tx) {
        self.cfg.raw_editor = !self.cfg.raw_editor;
        self.save_config();
        // The raw view has no cells to be in.
        if self
            .editor
            .as_mut()
            .is_some_and(|e| e.table.take().is_some())
        {
            tx.focus("note-body", false);
        }
    }

    /// Puts a new table at the caret and starts editing its first cell.
    pub fn insert_table(&mut self, tx: &mut Tx) {
        let raw = self.cfg.raw_editor;
        let Some(e) = &mut self.editor else { return };
        let Some((r, new, start)) = table::new_table(&e.body.text, e.body.range().1) else {
            return;
        };
        let at = r.start + start;
        e.body.set_selection(r.start, r.end);
        e.body.insert(&new);
        if raw {
            e.body.set_caret(at + 2);
        }
        self.body_changed(tx);
        if !raw {
            self.edit_cell(at, (0, 0), None, tx);
        }
    }

    /// Starts editing a cell, with `with` in place of its text.
    fn edit_cell(&mut self, at: usize, c: Cell, with: Option<&str>, tx: &mut Tx) {
        let Some(e) = &mut self.editor else { return };
        let Some(t) = table_at(e, at) else { return };
        let c = t.clamp(c);
        let mut edit = TextEdit::new(t.cell_text(&e.body.text, c));
        edit.set_caret(edit.text.len());
        if let Some(with) = with {
            // Undo brings the old text back.
            edit.set_selection(0, edit.text.len());
            edit.insert(with);
        }
        edit.focused = true;
        park(e, t.range.start, t.range.end);
        e.complete = None;
        e.table = Some(TableSel {
            edit: Some(CellEdit {
                text: edit,
                before: e.body.text.clone(),
            }),
            ..TableSel::cell(at, c)
        });
        tx.focus_when_shown(INPUT, false);
        if with.is_some() {
            self.cell_edited(tx);
        }
    }

    /// Puts the cell being edited in the note.
    fn cell_edited(&mut self, tx: &mut Tx) {
        let Some(e) = &mut self.editor else { return };
        let Some((at, c, edit)) = e
            .table
            .as_ref()
            .and_then(|s| Some((s.at, s.focus, s.edit.as_ref()?)))
        else {
            return;
        };
        let (shown, amend) = (edit.text.text.clone(), edit.before != e.body.text);
        let Some(t) = table_at(e, at) else { return };
        let mut g = t.grid(&e.body.text);
        g.set(c, &shown);
        write(e, &t, &g.render(), amend);
        self.body_changed(tx);
    }

    /// Changes the selected table with `f`, which says what to select after.
    fn change_table(
        &mut self,
        at: usize,
        f: impl FnOnce(&mut Grid) -> Option<TableSel>,
        tx: &mut Tx,
    ) {
        let Some(e) = &mut self.editor else { return };
        let Some(t) = table_at(e, at) else { return };
        let mut g = t.grid(&e.body.text);
        let Some(sel) = f(&mut g) else { return };
        write(e, &t, &g.render(), false);
        self.body_changed(tx);
        self.select_cells(sel, tx);
    }

    fn insert_gap(&mut self, at: usize, gap: Gap, tx: &mut Tx) {
        let first = match gap {
            Gap::Row(i) => (i, 0),
            Gap::Col(i) => (0, i),
        };
        let add = |g: &mut Grid| {
            match gap {
                Gap::Row(i) => g.insert_row(i),
                Gap::Col(i) => g.insert_col(i),
            }
            Some(TableSel::cell(at, first))
        };
        self.change_table(at, add, tx);
        self.edit_cell(at, first, None, tx);
        if let Some(e) = &mut self.editor {
            e.table_hover = None;
        }
    }

    /// Empties the selected cells. If they are empty already, takes out the rows or columns they
    /// make up, or the whole table.
    fn delete_cells(&mut self, tx: &mut Tx) {
        let Some(s) = self.editor.as_ref().and_then(|e| e.table.as_ref()) else {
            return;
        };
        let (at, anchor, focus, (a, b)) = (s.at, s.anchor, s.focus, s.corners());
        let mut all = false;
        let delete = |g: &mut Grid| {
            let cells = || (a.0..=b.0).flat_map(|r| (a.1..=b.1).map(move |c| (r, c)));
            if cells().any(|c| !g.is_empty(c)) {
                cells().for_each(|c| g.set(c, ""));
                return Some(TableSel {
                    at,
                    anchor,
                    focus,
                    edit: None,
                });
            }
            let (rows, cols) = g.size();
            let (rows, cols) = (b.0 - a.0 + 1 == rows, b.1 - a.1 + 1 == cols);
            match (rows, cols) {
                (true, true) => {
                    all = true;
                    return None;
                }
                (false, true) => g.remove_rows(a.0..=b.0),
                (true, false) => g.remove_cols(a.1..=b.1),
                (false, false) => return None,
            }
            Some(TableSel::cell(at, a))
        };
        self.change_table(at, delete, tx);
        if all && let Some(e) = &mut self.editor {
            if let Some(t) = table_at(e, at) {
                e.body.set_selection(t.range.start, t.range.end);
                e.body.insert("");
            }
            e.table = None;
            tx.focus("note-body", false);
            self.body_changed(tx);
        }
    }

    /// Goes back to the text, on the line above or below the table.
    fn leave_table(&mut self, up: bool, tx: &mut Tx) {
        let Some(e) = &mut self.editor else { return };
        let Some(t) = e.table.as_ref().and_then(|s| table_at(e, s.at)) else {
            return;
        };
        let mut added = false;
        let to = if up {
            // Nothing is above the first line.
            let Some(to) = t.range.start.checked_sub(1) else {
                return;
            };
            to
        } else {
            if t.range.end == e.body.text.len() {
                e.body.set_caret(t.range.end);
                e.body.insert("\n");
                added = true;
            }
            t.range.end + 1
        };
        e.table = None;
        e.body.set_caret(to);
        tx.focus("note-body", false);
        if added {
            self.body_changed(tx);
        }
    }

    /// Tab goes to the next cell and edits it, Shift+Tab to the one before. After the last cell a
    /// new row starts. Called from the window's key capture, before focus navigation takes Tab.
    pub fn table_tab(&mut self, back: bool, tx: &mut Tx) -> bool {
        let Some(e) = &self.editor else { return false };
        let Some(s) = &e.table else { return false };
        let Some(t) = table_at(e, s.at) else {
            return false;
        };
        let (at, (r, c), cols) = (s.at, s.focus, t.cols());
        let i = r * cols + c;
        let next = if back { i.saturating_sub(1) } else { i + 1 };
        let next = (next / cols, next % cols);
        if next.0 > t.last().0 {
            self.insert_gap(at, Gap::Row(next.0), tx);
        } else {
            self.edit_cell(at, next, None, tx);
        }
        true
    }

    /// Escape ends editing a cell and leaves it selected.
    pub fn table_escape(&mut self, tx: &mut Tx) -> bool {
        let Some(s) = self.editor.as_ref().and_then(|e| e.table.as_ref()) else {
            return false;
        };
        if s.edit.is_none() {
            return false;
        }
        self.select_cells(TableSel::cell(s.at, s.focus), tx);
        true
    }

    /// Undoes or redoes a change of the note from within a table.
    fn table_undo(&mut self, redo: bool, tx: &mut Tx) {
        let Some(e) = &mut self.editor else { return };
        let Some(s) = e.table.take() else { return };
        if redo {
            e.body.redo();
        } else {
            e.body.undo();
        }
        // The step may have been elsewhere in the note, or have taken the table away.
        let caret = e.body.focus;
        let near = |t: &Table| t.range.start <= caret && caret <= t.range.end;
        let t = table::tables(&e.body.text).into_iter().find(near);
        self.body_changed(tx);
        match t {
            Some(t) => self.select_cells(
                TableSel {
                    at: t.range.start,
                    ..s
                },
                tx,
            ),
            None => tx.focus("note-body", false),
        }
    }

    /// The selected cells as text: tabs between columns, as spreadsheets take it.
    fn cells_text(&self) -> Option<String> {
        let e = self.editor.as_ref()?;
        let s = e.table.as_ref()?;
        let t = table_at(e, s.at)?;
        let (a, b) = s.corners();
        if a == b {
            return Some(t.cell_text(&e.body.text, a));
        }
        let row = |r: usize| {
            let cell = |c| t.cell_text(&e.body.text, (r, c)).replace(['\n', '\t'], " ");
            (a.1..=b.1).map(cell).collect::<Vec<_>>().join("\t")
        };
        Some((a.0..=b.0).map(row).collect::<Vec<_>>().join("\n"))
    }

    /// Pastes over the selected cells: rows of tab-separated text go into cells of their own,
    /// adding rows and columns where the table is too small.
    fn paste_cells(&mut self, pasted: &str, tx: &mut Tx) {
        let Some(s) = self.editor.as_ref().and_then(|e| e.table.as_ref()) else {
            return;
        };
        let (at, (a, _)) = (s.at, s.corners());
        let pasted = pasted.replace("\r\n", "\n");
        let pasted = pasted.trim_end_matches('\n');
        if pasted.is_empty() {
            return;
        }
        let rows: Vec<Vec<&str>> = if pasted.contains('\t') {
            pasted
                .split('\n')
                .map(|l| l.split('\t').collect())
                .collect()
        } else {
            vec![vec![pasted]]
        };
        let paste = |g: &mut Grid| {
            let mut end = a;
            for (r, cells) in rows.iter().enumerate() {
                for (c, cell) in cells.iter().enumerate() {
                    let to = (a.0 + r, a.1 + c);
                    while g.size().0 <= to.0 {
                        g.insert_row(g.size().0);
                    }
                    while g.size().1 <= to.1 {
                        g.insert_col(g.size().1);
                    }
                    g.set(to, cell);
                    end = (end.0.max(to.0), end.1.max(to.1));
                }
            }
            Some(TableSel {
                at,
                anchor: a,
                focus: end,
                edit: None,
            })
        };
        self.change_table(at, paste, tx);
    }
}

/// Keys while cells are selected and none is being edited.
fn grid_keys(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(e) = &s.editor else { return false };
    let Some(sel) = e.table.as_ref().filter(|s| s.edit.is_none()) else {
        return false;
    };
    let Some(t) = table_at(e, sel.at) else {
        return false;
    };
    let (at, anchor, focus, last) = (sel.at, sel.anchor, sel.focus, t.last());
    let is = |keys: &str| rune::Keybind::new(keys).matches_tx(ev, tx);
    if is("mod+c") || is("mod+x") {
        let cut = is("mod+x");
        if let Some(text) = s.cells_text() {
            s.line_clip = None;
            tx.copy(text.clone());
            if cut && !text.trim().is_empty() {
                s.delete_cells(tx);
            }
        }
        return true;
    }
    if is("mod+v") {
        tx.read_clipboard(|s: &mut App, content, tx| s.paste_cells(content.text(), tx));
        return true;
    }
    if is("mod+shift+z") || is("mod+y") {
        s.table_undo(true, tx);
        return true;
    }
    if is("mod+z") {
        s.table_undo(false, tx);
        return true;
    }
    if is("mod+a") {
        let all = TableSel {
            at,
            anchor: (0, 0),
            focus: last,
            edit: None,
        };
        s.select_cells(all, tx);
        return true;
    }
    let m = ev.mods;
    if m.cmd || m.ctrl || m.alt {
        // Except for characters some layouts type with Alt, or Ctrl and Alt.
        if !(m.alt && matches!(ev.key, Key::Text(_))) {
            return false;
        }
    }
    let (r, c) = focus;
    let to = match &ev.key {
        Key::Backspace | Key::Delete => {
            s.delete_cells(tx);
            return true;
        }
        Key::Enter | Key::Function(2) => {
            s.edit_cell(at, focus, None, tx);
            return true;
        }
        Key::Text(text) => {
            s.edit_cell(at, focus, Some(text), tx);
            return true;
        }
        Key::Up if r == 0 && !m.shift => {
            s.leave_table(true, tx);
            return true;
        }
        Key::Down if r == last.0 && !m.shift => {
            s.leave_table(false, tx);
            return true;
        }
        Key::Up => (r.saturating_sub(1), c),
        Key::Down => (r + 1, c),
        Key::Left => (r, c.saturating_sub(1)),
        Key::Right => (r, c + 1),
        Key::Home => (r, 0),
        Key::End => (r, last.1),
        _ => return false,
    };
    let to = t.clamp(to);
    let sel = TableSel {
        at,
        anchor: if m.shift { anchor } else { to },
        focus: to,
        edit: None,
    };
    s.select_cells(sel, tx);
    true
}

/// Keys while a cell is being edited, before the text field gets them.
fn cell_keys(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    use crate::format::{Style, surround, toggle};
    let action = s.cfg.hotkeys.action(ev, tx);
    let Some(e) = &mut s.editor else { return false };
    let Some(sel) = &mut e.table else {
        return false;
    };
    let (at, (r, c)) = (sel.at, sel.focus);
    let Some(edit) = sel.edit.as_mut().map(|x| &mut x.text) else {
        return false;
    };
    let caret = (edit.anchor, edit.focus);
    let style = match action {
        Some(Action::Bold) => Some(Style::Bold),
        Some(Action::Italic) => Some(Style::Italic),
        Some(Action::Strikethrough) => Some(Style::Strike),
        _ => None,
    };
    let change = match (&ev.key, style) {
        (_, Some(style)) => Some(toggle(&edit.text, caret, style)),
        (Key::Text(t), _) if !ev.mods.cmd || ev.mods.alt => surround(&edit.text, caret, t),
        _ => None,
    };
    if let Some(ch) = change {
        edit.set_selection(ch.range.start, ch.range.end);
        edit.insert(&ch.insert);
        edit.set_selection(ch.sel.0, ch.sel.1);
        s.cell_edited(tx);
        return true;
    }
    if ev.key == Key::Enter && !ev.mods.shift && !ev.mods.alt {
        // On to the cell below; Shift+Enter breaks the line.
        s.select_cells(TableSel::cell(at, (r + 1, c)), tx);
        return true;
    }
    false
}

/// Everything the view of a table needs.
pub struct View<'a> {
    pub e: &'a Editor,
    pub t: &'a Theme,
    pub table: &'a Table,
    pub decor: &'a Decor,
    /// The note's styling, with what was found in it highlighted.
    pub spans: &'a [Span],
    /// The room the table has.
    pub width: f32,
    pub ctrl: bool,
    /// Off for an old version, which can't be edited.
    pub interactive: bool,
}

impl View<'_> {
    /// The table, hanging from the (empty) line its markdown is hidden on and drawn over it.
    pub fn el(&self, cx: &Cx<App>) -> El {
        let (t, at) = (self.t, self.table.range.start);
        let sel = self.e.table.as_ref().filter(|s| s.at == at);
        // A selection of the note's text going over the table.
        let (a, b) = self.e.body.range();
        let covered =
            sel.is_none() && self.e.body.focused && a != b && a <= at && self.table.range.end <= b;
        let edges = self.edges(cx);
        let tracks =
            vec![GridTrack::minmax(GridTrack::fixed(64.0), GridTrack::auto()); self.table.cols()];
        let mut grid = col()
            .key(grid_key(at))
            .role("table")
            .label("Table")
            .grid_columns(&tracks)
            .min_w(0.0)
            .max_w(self.width)
            .radius(6.0)
            .border(1.0, t.border.mix(t.text, 0.08));
        for r in 0..self.table.rows.len() {
            for c in 0..self.table.cols() {
                grid = grid.child(self.cell((r, c), sel, &edges));
            }
        }
        if self.interactive {
            grid = grid
                .focusable(true)
                .no_focus_ring()
                .on_key(grid_keys)
                .on_focus_within_change(move |s: &mut App, within: bool, _: &mut Tx| {
                    if !within
                        && let Some(e) = &mut s.editor
                        && e.table.as_ref().is_some_and(|s| s.at == at)
                    {
                        e.table = None;
                    }
                });
        }
        let mut frame = row()
            .key(format!("table-{at}-frame"))
            .items_start()
            .child(grid);
        if covered {
            let tint = el()
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radius(6.0)
                .inert();
            frame = frame.child(tint.fill(t.selected));
        }
        if self.interactive {
            frame = self.gaps(frame, &edges);
        }
        // Over its own line, with a little room to the text around it.
        let line = t.body.line_height;
        col()
            .key(format!("table-{at}-line"))
            .w_full()
            .items_start()
            .pb(8.0)
            .child(frame.mt(6.0 - line))
    }

    /// Where the columns and rows start, and the last ones end, from the table's corner. Empty
    /// until it has been laid out.
    fn edges(&self, cx: &Cx<App>) -> [Vec<f32>; 2] {
        let at = self.table.range.start;
        let rect = |c: Cell| cx.layout_with(&cell_key(at, c), |r| r);
        let (rows, cols) = (self.table.rows.len(), self.table.cols());
        let along = |cells: Vec<Cell>, axis: usize| {
            let rects: Option<Vec<[f32; 4]>> = cells.into_iter().map(rect).collect();
            let rects = rects.unwrap_or_default();
            let Some((first, last)) = rects.first().zip(rects.last()) else {
                return Vec::new();
            };
            let mut out: Vec<f32> = rects.iter().map(|r| r[axis] - first[axis]).collect();
            out.push(last[axis] + last[axis + 2] - first[axis]);
            out
        };
        [
            along((0..cols).map(|c| (0, c)).collect(), 0),
            along((0..rows).map(|r| (r, 0)).collect(), 1),
        ]
    }

    fn cell(&self, (r, c): Cell, sel: Option<&TableSel>, edges: &[Vec<f32>; 2]) -> El {
        let (t, at) = (self.t, self.table.range.start);
        let key = cell_key(at, (r, c));
        let style = if r == 0 {
            TextStyle {
                weight: 620.0,
                ..t.body
            }
        } else {
            t.body
        };
        let line = t.border.mix(t.text, 0.08);
        let mut cell = col()
            .key(key.clone())
            .role(if r == 0 { "columnheader" } else { "cell" })
            .px(PAD[0])
            .py(PAD[1])
            .min_w(0.0)
            .border_sides(
                [
                    if r > 0 { 1.0 } else { 0.0 },
                    0.0,
                    0.0,
                    if c > 0 { 1.0 } else { 0.0 },
                ],
                line,
            );
        if r == 0 {
            cell = cell.fill(t.code_bg);
        }
        let align = match self.table.aligns[c] {
            Align::Center => TextAlign::Center,
            Align::Right => TextAlign::End,
            _ => TextAlign::Start,
        };
        let selected = sel.filter(|s| s.has((r, c)));
        let edit = selected.and_then(|s| s.edit.as_ref());
        if let Some(edit) = edit {
            // The text itself, unseen, sizes the cell; the field fills it.
            cell = cell
                .child(
                    text(format!("{}\u{a0}", edit.text.text))
                        .font(style)
                        .wrap_anywhere()
                        .opacity(0.0)
                        .inert(),
                )
                .child(
                    text_input(&edit.text, style)
                        .key(INPUT)
                        .label("Cell")
                        .absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .px(PAD[0])
                        .py(PAD[1])
                        .wrap_anywhere()
                        .align(align)
                        .color(t.text)
                        .caret(t.accent, t.selected)
                        .return_inserts_newline(true)
                        .on_edit_opt(|s: &mut App| {
                            let sel = s.editor.as_mut()?.table.as_mut()?;
                            Some(&mut sel.edit.as_mut()?.text)
                        })
                        .on_input_change(|s: &mut App, tx: &mut Tx| s.cell_edited(tx))
                        .on_input_key(cell_keys),
                )
                .child(outline(t, [1.5; 4]));
            return cell;
        }
        let src = self.table.rows[r][c].clone();
        let drawn = Drawn::new(&self.e.body.text, src.clone(), self.spans, self.decor);
        // An empty cell keeps its height, and so does an empty last line.
        let mut shown = drawn.text.clone();
        if shown.is_empty() || shown.ends_with('\n') {
            shown.push('\u{a0}');
        }
        let text_key = format!("{key}-text");
        cell = cell.child(
            rich(shown, drawn.spans.clone())
                .key(text_key.clone())
                .strikes(drawn.strikes.clone())
                .font(style)
                .color(t.text)
                .w_full()
                .wrap_anywhere()
                .align(align),
        );
        if let Some(s) = selected {
            let (a, b) = s.corners();
            let side = |on: bool| if on { 1.5 } else { 0.0 };
            let sides = [
                side(r == a.0),
                side(c == b.1),
                side(r == b.0),
                side(c == a.1),
            ];
            cell = cell.child(outline(t, sides).fill(t.selected));
        }
        if !self.interactive {
            return cell;
        }
        let linked =
            |l: &&crate::live::LinkHit| src.start <= l.range.start && l.range.end <= src.end;
        if self.ctrl && self.decor.links.iter().any(|l| linked(&l)) {
            cell = cell.cursor(rune::Cursor::Pointer);
        }
        let alone = selected.is_some_and(|s| s.anchor == s.focus);
        let [xs, ys] = edges.clone();
        cell.on_drag(move |s: &mut App, d: &mut rune::Drag, tx: &mut Tx| {
            let pick = |anchor: Cell, focus: Cell| TableSel {
                at,
                anchor,
                focus,
                edit: None,
            };
            match d.phase {
                Phase::Down => {
                    let m = d.press_mods;
                    if m.cmd || s.ctrl_held {
                        // A link under the pointer is followed.
                        let [x, y] = d.window;
                        let drawn = drawn.clone();
                        tx.text_offset_at(text_key.clone(), x, y, move |s: &mut App, to, tx| {
                            if let Some(at) = to.and_then(|to| drawn.source_at(to)) {
                                s.activate_at(at, tx);
                            }
                        });
                        d.data = -1.0;
                        return;
                    }
                    let from = s
                        .editor
                        .as_ref()
                        .and_then(|e| e.table.as_ref())
                        .filter(|s| m.shift && s.at == at)
                        .map_or((r, c), |s| s.anchor);
                    // A click on the selected cell edits it, once let go without a drag.
                    d.data = if (alone && !m.shift) || d.clicks > 1 { 1.0 } else { 0.0 };
                    s.select_cells(pick(from, (r, c)), tx);
                }
                Phase::Move if d.data >= 0.0 => {
                    let find = |edges: &[f32], own: usize, p: f32| {
                        let start = edges.get(own).copied()?;
                        let i = edges.iter().rposition(|e| *e <= start + p).unwrap_or(0);
                        Some(i.min(edges.len() - 2))
                    };
                    let to = find(&ys, r, d.y).zip(find(&xs, c, d.x));
                    let Some(sel) = s.editor.as_ref().and_then(|e| e.table.as_ref()) else {
                        return;
                    };
                    if let Some(to) = to.filter(|to| sel.at == at && *to != sel.focus) {
                        d.data = 0.0;
                        s.select_cells(pick(sel.anchor, to), tx);
                    }
                }
                Phase::Up if d.data > 0.0 && !d.cancelled() => s.edit_cell(at, (r, c), None, tx),
                _ => {}
            }
        })
    }

    /// The buttons between rows and columns near the pointer, which add one there.
    fn gaps(&self, frame: El, [xs, ys]: &[Vec<f32>; 2]) -> El {
        let (t, at) = (self.t, self.table.range.start);
        let (cols, rows) = (xs.clone(), ys.clone());
        let mut frame = frame
            .on_pointer_move_local(move |s: &mut App, p: rune::PointerEvent, tx: &mut Tx| {
                let nearest = |edges: &[f32], from: usize, p: f32| {
                    let far = |i: &usize| (edges[*i] - p).abs();
                    (from..edges.len()).min_by(|a, b| far(a).total_cmp(&far(b)))
                };
                let Some(e) = &mut s.editor else { return };
                // Above the header would be a new header, so rows only go below it.
                let near = nearest(&rows, 1, p.y).zip(nearest(&cols, 0, p.x));
                let over = e.table_hover.filter(|h| h.at == at);
                let next = near.map(|(row, col)| TableHover {
                    at,
                    row,
                    col,
                    button: over.and_then(|h| h.button),
                });
                // On a button nothing moves.
                if p.pressing || next == over || over.is_some_and(|h| h.button.is_some()) {
                    return tx.live_only();
                }
                e.table_hover = next;
            })
            .on_hover_change(move |s: &mut App, over: bool, _: &mut Tx| {
                if !over
                    && let Some(e) = &mut s.editor
                    && e.table_hover.is_some_and(|h| h.at == at)
                {
                    e.table_hover = None;
                }
            });
        let Some(h) = self.e.table_hover.filter(|h| h.at == at) else {
            return frame;
        };
        let (Some(w), Some(tall)) = (xs.last(), ys.last()) else {
            return frame;
        };
        for gap in [Gap::Row(h.row), Gap::Col(h.col)] {
            let (key, label, x, y) = match gap {
                Gap::Row(i) => ("table-add-row", "Insert row", Some(0.0), ys.get(i).copied()),
                Gap::Col(i) => (
                    "table-add-col",
                    "Insert column",
                    xs.get(i).copied(),
                    Some(0.0),
                ),
            };
            let Some((x, y)) = x.zip(y) else { continue };
            let on = h.button == Some(gap);
            if on {
                // Where the new row or column goes.
                let bar = el().inert().fill(t.accent);
                frame = frame.child(match gap {
                    Gap::Row(_) => bar.absolute(0.0, y - 0.5).size(*w, 2.0),
                    Gap::Col(_) => bar.absolute(x - 0.5, 0.0).size(2.0, *tall),
                });
            }
            let glyph = icon(&icons::PLUS, 10.0);
            let button = row()
                .key(key)
                .role("button")
                .label(label)
                .size(BUTTON, BUTTON)
                .center()
                .radius(BUTTON / 2.0)
                .fill(if on { t.accent } else { t.bg })
                .border(1.0, if on { t.accent } else { t.faint })
                .cursor(rune::Cursor::Pointer)
                .child(glyph.color(if on { t.bg } else { t.muted }))
                .on_hover_change(move |s: &mut App, over: bool, _: &mut Tx| {
                    if let Some(e) = &mut s.editor
                        && let Some(h) = &mut e.table_hover
                    {
                        h.button = over.then_some(gap);
                    }
                })
                .on_press(move |s: &mut App, tx: &mut Tx| s.insert_gap(at, gap, tx));
            let half = BUTTON / 2.0 - 0.5;
            frame = frame.child(button.absolute(x - half, y - half));
        }
        frame
    }
}

/// Lines in the accent colour around a cell, over its content.
fn outline(t: &Theme, sides: [f32; 4]) -> El {
    el().absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .border_sides(sides, t.accent)
}
