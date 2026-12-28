//! The graph: every note as a node, every link as an edge, laid out by
//! `hako_lib::graph`. Drag the background to pan, scroll to zoom, drag nodes to arrange them, click one
//! to open it. Find (Ctrl+F) looks for notes by their title.

use std::collections::HashMap;

use hako_lib::graph::Layout;
use rune::{
    Cx, Drag, El, LineCap, Phase, Shape, Tx, WheelEvent, canvas, col, el, row, spacer, text,
};
use rune_kit::SegmentedControl;

use crate::app::{App, Main};
use crate::find::{GraphFind, NodeMatch};
use crate::theme::Theme;
use crate::ui::{find, icon_btn, icons};

#[derive(Clone, Debug)]
pub struct Graph {
    pub layout: Layout,
    pub rev: u64,
    pub built_for: Option<(std::path::PathBuf, Option<String>, bool)>,
    pub pan: [f32; 2],
    pub pan_start: [f32; 2],
    pub zoom: f32,
    pub hover: Option<usize>,
    pub drag_start: [f32; 2],
    /// The find bar, while it's open.
    pub find: Option<GraphFind>,
    /// Show only notes within two links of the open note.
    pub local: bool,
}

impl Default for Graph {
    fn default() -> Self {
        Graph {
            layout: Layout::default(),
            rev: 0,
            built_for: None,
            pan: [0.0, 0.0],
            pan_start: [0.0, 0.0],
            zoom: 1.0,
            hover: None,
            drag_start: [0.0, 0.0],
            find: None,
            local: false,
        }
    }
}

impl Graph {
    pub fn reset(&mut self) {
        self.built_for = None;
        self.pan = [0.0, 0.0];
        self.zoom = 1.0;
        self.hover = None;
        self.find = None;
    }
}

/// Rebuilds the node set when the workspace changed, keeping positions of notes still there.
fn rebuild(app: &mut App) {
    let Some(sp) = app.space() else { return };
    let ws = &sp.ws;
    let current = app.editor.as_ref().map(|e| e.rel.clone());
    let key = (ws.root.clone(), current.clone(), app.graph.local);
    if app.graph.built_for.as_ref() == Some(&key) && app.graph.rev == ws.revision {
        return;
    }
    let near = current.as_deref().and_then(|r| ws.index_of(r));
    if app.graph.local && near.is_none() {
        app.graph.local = false;
        return rebuild(app);
    }
    let old: HashMap<&str, (f32, f32)> = app
        .graph
        .layout
        .nodes
        .iter()
        .filter_map(|n| ws.notes.get(n.note).map(|e| (e.rel.as_str(), (n.x, n.y))))
        .collect();
    let layout = Layout::new(
        &ws.outgoing,
        &ws.incoming,
        near.filter(|_| app.graph.local),
        |i| old.get(ws.notes[i].rel.as_str()).copied(),
    );
    let rev = ws.revision;
    let g = &mut app.graph;
    g.layout = layout;
    g.rev = rev;
    g.built_for = Some(key);
}

/// Advances the layout; true while it moves.
pub fn step(app: &mut App, tx: &mut Tx) -> bool {
    rebuild(app);
    let moves = app.graph.layout.step();
    if moves {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    moves
}

pub fn pane(s: &App, t: &Theme, cx: &mut Cx<App>) -> El {
    let g = &s.graph;
    let size = cx.layout_size("graph-canvas").unwrap_or([900.0, 600.0]);
    let (w, h) = (size[0], size[1]);
    let z = g.zoom;
    let to_screen = |x: f32, y: f32| [w * 0.5 + (x + g.pan[0]) * z, h * 0.5 + (y + g.pan[1]) * z];
    let current = s.editor.as_ref().map(|e| e.rel.as_str());
    let Some(sp) = s.space() else { return el() };
    let current_node = g
        .layout
        .nodes
        .iter()
        .position(|n| sp.ws.notes.get(n.note).map(|e| e.rel.as_str()) == current);
    let (matches, current_match) = s.graph_matches();
    let found_node = current_match.map(|i| matches[i].node);
    let finding = found_node.is_some();
    let found: HashMap<usize, &NodeMatch> = matches.iter().map(|m| (m.node, m)).collect();
    let focus = g.hover.or(found_node).or(current_node);
    // Only the matches stand out while finding, unless the pointer asks for a note's neighbours.
    let neighbors: Vec<usize> = match focus.filter(|_| !finding || g.hover.is_some()) {
        Some(f) => g
            .layout
            .edges
            .iter()
            .filter_map(|&(a, b)| {
                if a == f {
                    Some(b)
                } else if b == f {
                    Some(a)
                } else {
                    None
                }
            })
            .collect(),
        None => Vec::new(),
    };
    let mut shape = Shape::new();
    for &(a, b) in &g.layout.edges {
        let (na, nb) = (&g.layout.nodes[a], &g.layout.nodes[b]);
        let lit = focus.is_some_and(|f| f == a || f == b);
        let color = if lit {
            t.accent.alpha(0.7)
        } else {
            t.text.alpha(if t.dark { 0.16 } else { 0.14 })
        };
        shape = shape.line(
            to_screen(na.x, na.y),
            to_screen(nb.x, nb.y),
            if lit { 1.6 } else { 1.0 },
            LineCap::Round,
            color,
        );
    }
    let mut stage = el()
        .key("graph-canvas")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .clip_soft(0.0)
        .cursor(rune::Cursor::Grab)
        .child(
            canvas(shape)
                .key("graph-edges")
                .absolute(0.0, 0.0)
                .size(w, h)
                .inert(),
        )
        .on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| {
            let g = &mut s.graph;
            match d.phase {
                Phase::Down => g.pan_start = g.pan,
                _ => {
                    g.pan = [
                        g.pan_start[0] + d.dx / g.zoom,
                        g.pan_start[1] + d.dy / g.zoom,
                    ];
                }
            }
            tx.instant();
        })
        .on_wheel(move |s: &mut App, ev: WheelEvent, tx: &mut Tx| {
            let g = &mut s.graph;
            let old = g.zoom;
            let new = (old * (-ev.dy * 0.0025).exp()).clamp(0.2, 4.0);
            // Keep the point under the pointer still.
            let (px, py) = (ev.x - w * 0.5, ev.y - h * 0.5);
            g.pan[0] += px / new - px / old;
            g.pan[1] += py / new - py / old;
            g.zoom = new;
            tx.instant();
            true
        });
    let show_all_labels = z >= 0.75 && g.layout.nodes.len() <= 400;
    for (k, n) in g.layout.nodes.iter().enumerate() {
        let Some(note) = sp.ws.notes.get(n.note) else {
            continue;
        };
        let [sx, sy] = to_screen(n.x, n.y);
        if sx < -100.0 || sy < -100.0 || sx > w + 100.0 || sy > h + 100.0 {
            continue;
        }
        let r = n.radius() * z.sqrt();
        let is_current = Some(k) == current_node;
        let matched = found.get(&k);
        let lit = Some(k) == focus || neighbors.contains(&k) || matched.is_some();
        let dim = focus.is_some() && !lit;
        let is_found = Some(k) == found_node;
        let fill = if is_current || is_found {
            t.accent
        } else if lit {
            t.accent.mix(t.text, 0.35)
        } else {
            t.text.alpha(if dim { 0.25 } else { 0.5 })
        };
        let rel = note.rel.clone();
        stage = stage.child(
            el().key(format!("gn-{}", note.rel))
                .role("button")
                .label(note.title.clone())
                .absolute(sx - r, sy - r)
                .size(r * 2.0, r * 2.0)
                .radius(r)
                .fill(fill)
                .border(
                    if is_current || is_found { 3.0 } else { 0.0 },
                    t.accent.alpha(0.3),
                )
                .cursor(rune::Cursor::Pointer)
                .on_hover_change(move |s: &mut App, over, _| {
                    s.graph.hover = if over {
                        Some(k)
                    } else if s.graph.hover == Some(k) {
                        None
                    } else {
                        s.graph.hover
                    };
                })
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                    let g = &mut s.graph;
                    let Some(node) = g.layout.nodes.get_mut(k) else {
                        return;
                    };
                    match d.phase {
                        Phase::Down => {
                            g.drag_start = [node.x, node.y];
                            node.fixed = true;
                        }
                        Phase::Move => {
                            let x = g.drag_start[0] + d.dx / g.zoom;
                            let y = g.drag_start[1] + d.dy / g.zoom;
                            g.layout.drag(k, x, y);
                        }
                        Phase::Up => {
                            node.fixed = false;
                            let moved = d.dx.abs() + d.dy.abs() > 4.0;
                            if !moved {
                                let rel = rel.clone();
                                s.main = Main::Editor;
                                s.open_note(&rel, tx);
                                return;
                            }
                        }
                    }
                    tx.instant();
                    tx.wake_after(std::time::Duration::from_millis(1));
                }),
        );
        if show_all_labels || lit || is_current {
            let label_w = 160.0;
            let ranges = matched.map_or(&[][..], |m| &m.ranges);
            let marks = ranges.iter().map(|r| find::mark(s, t, r, is_found));
            stage = stage.child(
                text(note.title.clone())
                    .key(format!("gl-{}", note.rel))
                    .absolute(sx - label_w * 0.5, sy + r + 3.0)
                    .w(label_w)
                    .align(rune::Align::Center)
                    .font(t.small())
                    .spans(marks.collect::<Vec<_>>())
                    .color(if is_current || Some(k) == focus || matched.is_some() {
                        t.text
                    } else {
                        t.text.alpha(if dim { 0.3 } else { 0.62 })
                    })
                    .truncate()
                    .inert(),
            );
        }
    }
    let scope = SegmentedControl::new(&["All notes", "This note"], Some(usize::from(g.local)))
        .key("graph-scope")
        .label("Graph scope")
        .on_pick(|s: &mut App, i: usize, _: &mut Tx| {
            s.graph.local = i == 1;
            s.graph.built_for = None;
            s.graph.pan = [0.0, 0.0];
        })
        .build(&t.kit);
    let top = row()
        .key("graph-top")
        .h(44.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .child(icon_btn(
            t,
            "graph-back",
            &icons::BACK,
            &s.cfg
                .hotkeys
                .hint("Back to the note", crate::hotkeys::Action::Graph),
            false,
            |s: &mut App, _| s.toggle_graph(),
        ))
        .child(text("Graph").font(t.ui_medium()).color(t.text))
        .child(
            text(format!(
                "{} notes · {} links",
                g.layout.nodes.len(),
                g.layout.edges.len()
            ))
            .font(t.small())
            .color(t.faint)
            .ml(4.0),
        )
        .child(spacer())
        .child(scope);
    let bar = g
        .find
        .as_ref()
        .map(|f| find::floating(t, &f.query, "Find in graph", current_match, matches.len()));
    col()
        .key("main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .child(top)
        .children(bar)
        .child(stage)
}
