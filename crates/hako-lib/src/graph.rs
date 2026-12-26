//! The graph's layout: every note is a node and every link an edge, placed by a small force
//! simulation.

/// The most a graph moves once it's laid out before it counts as still.
const STILL: f32 = 0.004;

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub note: usize,
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
    /// Held in place, while it's dragged.
    pub fixed: bool,
    /// How many links it has, both ways.
    pub deg: usize,
}

impl Node {
    pub fn radius(&self) -> f32 {
        4.5 + (self.deg as f32).sqrt() * 1.8
    }
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub nodes: Vec<Node>,
    /// Which nodes are linked, by their place in `nodes`.
    pub edges: Vec<(usize, usize)>,
    /// How much it still moves.
    alpha: f32,
}

/// The notes within two links of `note`, in order.
fn around(outgoing: &[Vec<usize>], incoming: &[Vec<usize>], note: usize) -> Vec<usize> {
    let mut set = vec![note];
    for _ in 0..2 {
        for i in set.clone() {
            for &j in outgoing[i].iter().chain(&incoming[i]) {
                if !set.contains(&j) {
                    set.push(j);
                }
            }
        }
    }
    set.sort_unstable();
    set
}

impl Layout {
    /// Lays out the notes linked as in `Workspace::outgoing` and `incoming`: all of them, or only
    /// those within two links of the note `near`. `old` is where a note was before, if it was.
    pub fn new(
        outgoing: &[Vec<usize>],
        incoming: &[Vec<usize>],
        near: Option<usize>,
        old: impl Fn(usize) -> Option<(f32, f32)>,
    ) -> Layout {
        let include = match near {
            Some(note) => around(outgoing, incoming, note),
            None => (0..outgoing.len()).collect(),
        };
        let mut place = vec![None; outgoing.len()];
        let mut fresh = 0;
        let mut nodes = Vec::with_capacity(include.len());
        for (k, &note) in include.iter().enumerate() {
            place[note] = Some(k);
            let (x, y) = old(note).unwrap_or_else(|| {
                fresh += 1;
                // A sunflower spiral spreads new nodes evenly and deterministically.
                let a = k as f32 * 2.399_963;
                let r = 18.0 * (k as f32 + 0.5).sqrt();
                (r * a.cos(), r * a.sin())
            });
            nodes.push(Node {
                note,
                x,
                y,
                deg: outgoing[note].len() + incoming[note].len(),
                ..Node::default()
            });
        }
        let mut edges = Vec::new();
        for (a, &i) in include.iter().enumerate() {
            edges.extend(outgoing[i].iter().filter_map(|&j| Some((a, place[j]?))));
        }
        let mut layout = Layout {
            nodes,
            edges,
            alpha: 1.0,
        };
        // A mostly new layout settles up front (within a small work budget), so
        // the graph opens calm instead of exploding outward on screen.
        if fresh * 2 > layout.nodes.len() {
            let n = layout.nodes.len().max(1);
            let budget = (40_000_000 / (n * n)).min(400);
            for _ in 0..budget {
                layout.tick();
                if layout.alpha < 0.03 {
                    break;
                }
            }
        }
        layout
    }

    /// Advances the layout by a frame; true while it moves.
    pub fn step(&mut self) -> bool {
        if self.alpha < STILL || self.nodes.is_empty() {
            return false;
        }
        for _ in 0..3 {
            self.tick();
        }
        true
    }

    /// Moves node `k`, which the others follow.
    pub fn drag(&mut self, k: usize, x: f32, y: f32) {
        if let Some(node) = self.nodes.get_mut(k) {
            (node.x, node.y) = (x, y);
            self.alpha = self.alpha.max(0.25);
        }
    }

    fn tick(&mut self) {
        let n = self.nodes.len();
        let alpha = self.alpha;
        let mut force = vec![[0.0f32; 2]; n];
        // Repulsion between every pair (fine for a few thousand notes).
        for i in 0..n {
            for j in i + 1..n {
                let dx = self.nodes[i].x - self.nodes[j].x;
                let dy = self.nodes[i].y - self.nodes[j].y;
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
        for &(a, b) in &self.edges {
            let dx = self.nodes[b].x - self.nodes[a].x;
            let dy = self.nodes[b].y - self.nodes[a].y;
            let d = (dx * dx + dy * dy).sqrt().max(1.0);
            let f = (d - 70.0) * 0.06 / d;
            force[a][0] += dx * f;
            force[a][1] += dy * f;
            force[b][0] -= dx * f;
            force[b][1] -= dy * f;
        }
        for (node, f) in self.nodes.iter_mut().zip(&force) {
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
        self.alpha *= 0.985;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0 → 1 → 2 → 3, and 4 on its own.
    fn links() -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
        (
            vec![vec![1], vec![2], vec![3], vec![], vec![]],
            vec![vec![], vec![0], vec![1], vec![2], vec![]],
        )
    }

    #[test]
    fn shows_all_notes_or_those_nearby() {
        let (out, inc) = links();
        let all = Layout::new(&out, &inc, None, |_| None);
        assert_eq!((all.nodes.len(), all.edges.len()), (5, 3));
        let near = Layout::new(&out, &inc, Some(3), |_| None);
        let notes: Vec<_> = near.nodes.iter().map(|n| n.note).collect();
        assert_eq!(notes, [1, 2, 3]);
        assert_eq!(near.edges, [(0, 1), (1, 2)]);
        // Links to notes that aren't shown count for the size.
        assert_eq!(near.nodes[0].deg, 2);
    }

    #[test]
    fn comes_to_rest_and_keeps_places() {
        let (out, inc) = links();
        let mut g = Layout::new(&out, &inc, None, |_| None);
        let steps = (0..1000).take_while(|_| g.step()).count();
        assert!(steps < 1000);
        let at: Vec<_> = g.nodes.iter().map(|n| (n.x, n.y)).collect();
        let same = Layout::new(&out, &inc, None, |i| Some(at[i]));
        assert!(same.nodes.iter().zip(&at).all(|(n, &p)| (n.x, n.y) == p));
        // A held node stays where it's dragged, and the rest moves again.
        g.nodes[0].fixed = true;
        g.drag(0, 300.0, 0.0);
        assert!(g.step());
        assert_eq!((g.nodes[0].x, g.nodes[0].y), (300.0, 0.0));
        assert_ne!((g.nodes[1].x, g.nodes[1].y), at[1]);
    }
}
