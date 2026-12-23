//! Back/forward navigation between notes, as in a browser. Each workspace keeps its own.

/// The notes visited before (`back`, most recent last) and after (`forward`) the open one.
#[derive(Default, Debug)]
pub struct NavHistory {
    back: Vec<String>,
    forward: Vec<String>,
}

/// How many notes each direction remembers.
const LIMIT: usize = 100;

impl NavHistory {
    /// Leaving `from` for another note: `from` goes on the back stack and forward is dropped.
    pub fn visit(&mut self, from: &str) {
        if self.back.last().map(String::as_str) != Some(from) {
            self.back.push(from.to_owned());
            if self.back.len() > LIMIT {
                self.back.remove(0);
            }
        }
        self.forward.clear();
    }

    /// The note to go back to from `current`, skipping notes `exists` rejects (deleted ones).
    pub fn back(&mut self, current: Option<&str>, exists: impl Fn(&str) -> bool) -> Option<String> {
        step(&mut self.back, &mut self.forward, current, exists)
    }

    /// The note to go forward to from `current`, as `back` the other way.
    pub fn forward(
        &mut self,
        current: Option<&str>,
        exists: impl Fn(&str) -> bool,
    ) -> Option<String> {
        step(&mut self.forward, &mut self.back, current, exists)
    }

    /// A note moved or was renamed (or a folder: then `from` and `to` are folder paths).
    pub fn rename(&mut self, from: &str, to: &str) {
        let prefix = format!("{from}/");
        for rel in self.back.iter_mut().chain(self.forward.iter_mut()) {
            if rel == from {
                *rel = to.to_owned();
            } else if let Some(rest) = rel.strip_prefix(&prefix) {
                *rel = format!("{to}/{rest}");
            }
        }
    }
}

fn step(
    from: &mut Vec<String>,
    to: &mut Vec<String>,
    current: Option<&str>,
    exists: impl Fn(&str) -> bool,
) -> Option<String> {
    while let Some(rel) = from.pop() {
        if Some(rel.as_str()) == current || !exists(&rel) {
            continue;
        }
        if let Some(c) = current
            && to.last().map(String::as_str) != Some(c)
        {
            to.push(c.to_owned());
        }
        return Some(rel);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_and_forward() {
        let mut h = NavHistory::default();
        h.visit("a.md"); // a -> b
        h.visit("b.md"); // b -> c
        let yes = |_: &str| true;
        assert_eq!(h.back(Some("c.md"), yes).as_deref(), Some("b.md"));
        assert_eq!(h.back(Some("b.md"), yes).as_deref(), Some("a.md"));
        assert_eq!(h.back(Some("a.md"), yes), None);
        assert_eq!(h.forward(Some("a.md"), yes).as_deref(), Some("b.md"));
        assert_eq!(h.forward(Some("b.md"), yes).as_deref(), Some("c.md"));
        assert_eq!(h.forward(Some("c.md"), yes), None);
    }

    #[test]
    fn visiting_drops_forward() {
        let mut h = NavHistory::default();
        h.visit("a.md");
        let yes = |_: &str| true;
        assert_eq!(h.back(Some("b.md"), yes).as_deref(), Some("a.md"));
        h.visit("a.md"); // a -> c
        assert_eq!(h.forward(Some("c.md"), yes), None);
        assert_eq!(h.back(Some("c.md"), yes).as_deref(), Some("a.md"));
    }

    #[test]
    fn skips_deleted_and_follows_renames() {
        let mut h = NavHistory::default();
        h.visit("gone.md");
        h.visit("dir/x.md");
        h.visit("b.md");
        h.rename("dir", "other");
        let exists = |r: &str| r != "gone.md";
        assert_eq!(h.back(Some("c.md"), exists).as_deref(), Some("b.md"));
        assert_eq!(h.back(Some("b.md"), exists).as_deref(), Some("other/x.md"));
        assert_eq!(h.back(Some("other/x.md"), exists), None);
    }
}
