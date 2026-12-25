//! The graph: every note as a node, every link as an edge, laid out by a small force
//! simulation. Drag the background to pan, scroll to zoom, drag nodes to arrange them, click one
//! to open it.

use rune::{
    Cx, Drag, El, LineCap, Phase, Shape, Tx, WheelEvent, canvas, col, el, row, spacer, text,
};
use rune_kit::SegmentedControl;

use crate::app::{App, Main};
use crate::theme::Theme;
use crate::ui::{icon_btn, icons};

#[derive(Clone, Debug, Default)]
pub struct GNode {
    pub note: usize,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub fixed: bool,
    pub deg: usize,
}

#[derive(Clone, Debug)]
pub struct Graph {
    pub nodes: Vec<GNode>,
    pub edges: Vec<(usize, usize)>,
    pub rev: u64,
    pub built_for: Option<(std::path::PathBuf, Option<String>, bool)>,
    pub pan: [f32; 2],
    pub pan_start: [f32; 2],
    pub zoom: f32,
    pub alpha: f32,
    pub hover: Option<usize>,
    pub drag_start: [f32; 2],
    /// Show only notes within two links of the open note.
    pub local: bool,
}

impl Default for Graph {
    fn default() -> Self {
        Graph {
            nodes: Vec::new(),
            edges: Vec::new(),
            rev: 0,
            built_for: None,
            pan: [0.0, 0.0],
            pan_start: [0.0, 0.0],
            zoom: 1.0,
            alpha: 0.0,
            hover: None,
            drag_start: [0.0, 0.0],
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
    let include: Vec<usize> = if app.graph.local {
        let Some(c) = current.as_deref().and_then(|r| ws.index_of(r)) else {
            app.graph.local = false;
            return rebuild(app);
        };
        let mut set = vec![c];
        for _ in 0..2 {
            let frontier = set.clone();
            for i in frontier {
                for &j in ws.outgoing[i].iter().chain(&ws.incoming[i]) {
                    if !set.contains(&j) {
                        set.push(j);
                    }
                }
            }
        }
        set.sort_unstable();
        set
    } else {
        (0..ws.notes.len()).collect()
    };
    let old: std::collections::HashMap<String, (f32, f32)> = app
        .graph
        .nodes
        .iter()
        .filter_map(|n| ws.notes.get(n.note).map(|e| (e.rel.clone(), (n.x, n.y))))
        .collect();
    let pos_of: std::collections::HashMap<usize, usize> =
        include.iter().enumerate().map(|(k, &i)| (i, k)).collect();
    let mut nodes = Vec::with_capacity(include.len());
    for (k, &i) in include.iter().enumerate() {
        // A sunflower spiral spreads new nodes evenly and deterministically.
        let a = k as f32 * 2.399_963;
        let r = 18.0 * (k as f32 + 0.5).sqrt();
        let (x, y) = old
            .get(&ws.notes[i].rel)
            .copied()
            .unwrap_or((r * a.cos(), r * a.sin()));
        let deg = ws.outgoing[i].len() + ws.incoming[i].len();
        nodes.push(GNode {
            note: i,
            x,
            y,
            deg,
            ..GNode::default()
        });
    }
    let mut edges = Vec::new();
    for &i in &include {
        for &j in &ws.outgoing[i] {
            if let (Some(&a), Some(&b)) = (pos_of.get(&i), pos_of.get(&j)) {
                edges.push((a, b));
            }
        }
    }
    let fresh = nodes
        .iter()
        .filter(|n| !old.contains_key(&ws.notes[n.note].rel))
        .count();
    let rev = ws.revision;
    let g = &mut app.graph;
    g.nodes = nodes;
    g.edges = edges;
    g.rev = rev;
    g.built_for = Some(key);
    g.alpha = 1.0;
    // A mostly new layout settles up front (within a small work budget), so
    // the graph opens calm instead of exploding outward on screen.
    if fresh * 2 > g.nodes.len() {
        let n = g.nodes.len().max(1);
        let budget = (40_000_000 / (n * n)).min(400);
        for _ in 0..budget {
            tick(g);
            if g.alpha < 0.03 {
                break;
            }
        }
    }
}

/// Advances the layout; true while it moves.
pub fn step(app: &mut App, tx: &mut Tx) -> bool {
    rebuild(app);
    let g = &mut app.graph;
    if g.alpha < 0.004 || g.nodes.is_empty() {
        return false;
    }
    for _ in 0..3 {
        tick(g);
    }
    tx.wake_after(std::time::Duration::from_millis(16));
    true
}

fn tick(g: &mut Graph) {
    let n = g.nodes.len();
    let alpha = g.alpha;
    let mut force = vec![[0.0f32; 2]; n];
    // Repulsion between every pair (fine for a few thousand notes).
    for i in 0..n {
        for j in i + 1..n {
            let dx = g.nodes[i].x - g.nodes[j].x;
            let dy = g.nodes[i].y - g.nodes[j].y;
            let d2 = (dx * dx + dy * dy).max(25.0);
            if d2 > 250_000.0 {
                continue;
            }
            let f = 900.0 / d2;
            force[i][0] += dx * f;
            force[i][1] += dy * f;
            force[j][0] -= dx * f;
            force[j][1] -= dy * f;
        }
    }
    // Links pull toward a comfortable length.
    for &(a, b) in &g.edges {
        let dx = g.nodes[b].x - g.nodes[a].x;
        let dy = g.nodes[b].y - g.nodes[a].y;
        let d = (dx * dx + dy * dy).sqrt().max(1.0);
        let f = (d - 70.0) * 0.06 / d;
        force[a][0] += dx * f;
        force[a][1] += dy * f;
        force[b][0] -= dx * f;
        force[b][1] -= dy * f;
    }
    for (node, f) in g.nodes.iter_mut().zip(&force) {
        if node.fixed {
            node.vx = 0.0;
            node.vy = 0.0;
            continue;
        }
        // Gravity keeps loose notes in view.
        let gx = -node.x * 0.015;
        let gy = -node.y * 0.015;
        node.vx = (node.vx + (f[0] + gx) * alpha) * 0.62;
        node.vy = (node.vy + (f[1] + gy) * alpha) * 0.62;
        node.x += node.vx.clamp(-40.0, 40.0);
        node.y += node.vy.clamp(-40.0, 40.0);
    }
    g.alpha *= 0.985;
}

fn radius(deg: usize) -> f32 {
    4.5 + (deg as f32).sqrt() * 1.8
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
        .nodes
        .iter()
        .position(|n| sp.ws.notes.get(n.note).map(|e| e.rel.as_str()) == current);
    let focus = g.hover.or(current_node);
    let neighbors: Vec<usize> = match focus {
        Some(f) => g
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
    for &(a, b) in &g.edges {
        let (na, nb) = (&g.nodes[a], &g.nodes[b]);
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
    let show_all_labels = z >= 0.75 && g.nodes.len() <= 400;
    for (k, n) in g.nodes.iter().enumerate() {
        let Some(note) = sp.ws.notes.get(n.note) else {
            continue;
        };
        let [sx, sy] = to_screen(n.x, n.y);
        if sx < -100.0 || sy < -100.0 || sx > w + 100.0 || sy > h + 100.0 {
            continue;
        }
        let r = radius(n.deg) * z.sqrt();
        let is_current = Some(k) == current_node;
        let lit = Some(k) == focus || neighbors.contains(&k);
        let dim = focus.is_some() && !lit;
        let fill = if is_current {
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
                .border(if is_current { 3.0 } else { 0.0 }, t.accent.alpha(0.3))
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
                    let Some(node) = g.nodes.get_mut(k) else {
                        return;
                    };
                    match d.phase {
                        Phase::Down => {
                            g.drag_start = [node.x, node.y];
                            node.fixed = true;
                        }
                        Phase::Move => {
                            node.x = g.drag_start[0] + d.dx / g.zoom;
                            node.y = g.drag_start[1] + d.dy / g.zoom;
                            g.alpha = g.alpha.max(0.25);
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
            stage = stage.child(
                text(note.title.clone())
                    .key(format!("gl-{}", note.rel))
                    .absolute(sx - label_w * 0.5, sy + r + 3.0)
                    .w(label_w)
                    .align(rune::Align::Center)
                    .font(t.small())
                    .color(if is_current || Some(k) == focus {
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
            text(format!("{} notes · {} links", g.nodes.len(), g.edges.len()))
                .font(t.small())
                .color(t.faint)
                .ml(4.0),
        )
        .child(spacer())
        .child(scope);
    col()
        .key("main")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .child(top)
        .child(stage)
}
