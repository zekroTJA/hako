//! Hako's search and graph (`hako_lib::search` and `graph`) for the web pages `hako-static` writes, as a WebAssembly
//! module with a plain interface, so the pages need no generated glue code: a string goes in by
//! `alloc`ating its bytes, writing them, and passing their place to `load`, `search`
//! or `graph`.
//! `hako-static`'s `site.js` is the other side.

use std::cell::RefCell;

use hako_lib::graph::Layout;
use hako_lib::search::{Index, Results, Searcher};
use hako_lib::workspace::Workspace;
use serde::{Deserialize, Serialize};

#[derive(Default)]
struct State {
    ws: Option<Workspace>,
    searcher: Searcher,
    layout: Layout,
    /// Where the graph's nodes are: x and y of each.
    places: Vec<f32>,
    /// The last results, kept until the next call for the page to read.
    out: Vec<u8>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

#[derive(Serialize)]
struct Answer {
    #[serde(flatten)]
    results: Results,
    /// The line each note's snippet is on, from 0.
    lines: Vec<Option<usize>>,
}

#[derive(Deserialize)]
struct GraphOf {
    /// The notes each note links to.
    links: Vec<Vec<usize>>,
    /// Show only the notes around this one.
    near: Option<usize>,
}

#[derive(Serialize)]
struct GraphShown<'a> {
    /// The note and radius of each node.
    nodes: Vec<(usize, f32)>,
    edges: &'a [(usize, usize)],
}

/// Room for `len` bytes, which the function they're for takes back.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// # Safety
/// `ptr` is from `alloc(len)` and hasn't been passed on before.
unsafe fn take(ptr: *mut u8, len: usize) -> Box<[u8]> {
    // SAFETY: `alloc` made it as a boxed slice of `len` bytes.
    unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) }
}

/// Takes the workspace to search, a `search::Index` as JSON. False if it isn't one.
///
/// # Safety
/// `ptr` is from `alloc(len)` and hasn't been passed on before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn load(ptr: *mut u8, len: usize) -> bool {
    // SAFETY: as the caller promises.
    let json = unsafe { take(ptr, len) };
    let ws = serde_json::from_slice::<Index>(&json)
        .ok()
        .map(Workspace::from);
    STATE.with_borrow_mut(|s| {
        s.ws = ws;
        s.ws.is_some()
    })
}

/// Searches for a query. Returns how many bytes of JSON the results are, at `results`.
///
/// # Safety
/// `ptr` is from `alloc(len)` and hasn't been passed on before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn search(ptr: *mut u8, len: usize) -> usize {
    // SAFETY: as the caller promises.
    let query = unsafe { take(ptr, len) };
    let query = String::from_utf8_lossy(&query);
    STATE.with_borrow_mut(|s| {
        s.out =
            s.ws.as_ref()
                .and_then(|ws| serde_json::to_vec(&answer(ws, &mut s.searcher, &query)).ok())
                .unwrap_or_default();
        s.out.len()
    })
}

/// Where the results of the last `search` or `graph` are.
#[unsafe(no_mangle)]
pub extern "C" fn results() -> *const u8 {
    STATE.with_borrow(|s| s.out.as_ptr())
}

/// Lays out the graph of a `GraphOf`. Notes that were in the last one start where they were.
/// Returns how many bytes of JSON (a `GraphShown`) are at `results`.
///
/// # Safety
/// `ptr` is from `alloc(len)` and hasn't been passed on before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn graph(ptr: *mut u8, len: usize) -> usize {
    // SAFETY: as the caller promises.
    let json = unsafe { take(ptr, len) };
    STATE.with_borrow_mut(|s| {
        s.out.clear();
        let Ok(GraphOf { links, near }) = serde_json::from_slice(&json) else {
            return 0;
        };
        let mut incoming = vec![Vec::new(); links.len()];
        for (i, to) in links.iter().enumerate() {
            for &j in to {
                incoming[j].push(i);
            }
        }
        let mut old = vec![None; links.len()];
        for n in &s.layout.nodes {
            old[n.note] = Some((n.x, n.y));
        }
        s.layout = Layout::new(&links, &incoming, near, |i| old[i]);
        let shown = GraphShown {
            nodes: (s.layout.nodes.iter())
                .map(|n| (n.note, n.radius()))
                .collect(),
            edges: &s.layout.edges,
        };
        s.out = serde_json::to_vec(&shown).unwrap_or_default();
        s.out.len()
    })
}

/// Advances the graph by a frame; true while it moves.
#[unsafe(no_mangle)]
pub extern "C" fn graph_step() -> bool {
    STATE.with_borrow_mut(|s| s.layout.step())
}

/// Where the graph's nodes are now, as an x and y for each.
#[unsafe(no_mangle)]
pub extern "C" fn graph_places() -> *const f32 {
    STATE.with_borrow_mut(|s| {
        s.places.clear();
        s.places
            .extend(s.layout.nodes.iter().flat_map(|n| [n.x, n.y]));
        s.places.as_ptr()
    })
}

/// Moves node `k`, and holds it there until `graph_release`.
#[unsafe(no_mangle)]
pub extern "C" fn graph_drag(k: usize, x: f32, y: f32) {
    STATE.with_borrow_mut(|s| {
        if let Some(n) = s.layout.nodes.get_mut(k) {
            n.fixed = true;
        }
        s.layout.drag(k, x, y);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn graph_release(k: usize) {
    STATE.with_borrow_mut(|s| {
        if let Some(n) = s.layout.nodes.get_mut(k) {
            n.fixed = false;
        }
    });
}

fn answer(ws: &Workspace, searcher: &mut Searcher, query: &str) -> Answer {
    let results = searcher.run(ws, query);
    let lines = match &results {
        Results::Notes(hits) => hits
            .iter()
            .map(|h| {
                let before = &ws.notes[h.note].body.as_bytes()[..h.line_offset?];
                Some(before.iter().filter(|&&b| b == b'\n').count())
            })
            .collect(),
        Results::Folders(_) => Vec::new(),
    };
    Answer { results, lines }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(s: &str) -> (*mut u8, usize) {
        let ptr = alloc(s.len());
        // SAFETY: `alloc` gave room for these bytes.
        unsafe { ptr.copy_from(s.as_ptr(), s.len()) };
        (ptr, s.len())
    }

    #[test]
    fn answers_with_json() {
        let index = r#"{"notes":[{"rel":"a.md","title":"Übung","tags":[],"updated":"","body":"one\ntwo\nbasil"}],"folders":["f"]}"#;
        let ask = |q: &str| {
            let (ptr, len) = pass(q);
            // SAFETY: from `alloc`, and passed on once.
            let n = unsafe { search(ptr, len) };
            // SAFETY: the results stay until the next search.
            let json = unsafe { std::slice::from_raw_parts(results(), n) };
            serde_json::from_slice::<serde_json::Value>(json).unwrap()
        };
        let (ptr, len) = pass(index);
        // SAFETY: from `alloc`, and passed on once.
        assert!(unsafe { load(ptr, len) });
        let hits = ask("basil");
        assert_eq!(hits["notes"][0]["snippet"][0], "basil");
        assert_eq!(hits["lines"][0], 2);
        assert_eq!(ask("/")["folders"][0]["path"], "f");
        assert_eq!(ask("ubung")["notes"][0]["note"], 0);
    }

    #[test]
    fn lays_out_the_graph() {
        let show = |json: &str| {
            let (ptr, len) = pass(json);
            // SAFETY: from `alloc`, and passed on once.
            let n = unsafe { graph(ptr, len) };
            // SAFETY: the results stay until the next call.
            let json = unsafe { std::slice::from_raw_parts(results(), n) };
            serde_json::from_slice::<serde_json::Value>(json).unwrap()
        };
        let all = show(r#"{"links":[[1],[],[]],"near":null}"#);
        assert_eq!(all["nodes"].as_array().unwrap().len(), 3);
        assert_eq!(all["edges"], serde_json::json!([[0, 1]]));
        graph_drag(2, 500.0, 40.0);
        assert!(graph_step());
        // SAFETY: there are three nodes, and nothing changes them before this is read.
        let places = unsafe { std::slice::from_raw_parts(graph_places(), 6) };
        assert_eq!(places[4..], [500.0, 40.0]);
        graph_release(2);
        let near = show(r#"{"links":[[1],[],[]],"near":1}"#);
        assert_eq!(near["nodes"].as_array().unwrap().len(), 2);
    }
}
