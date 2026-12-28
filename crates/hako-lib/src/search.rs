//! Fuzzy search over a workspace's notes: titles weigh most, then tags and paths, then the best
//! matching line of the body. `#tag` words in the query filter by tag. A query starting with `/`
//! searches folder paths instead.

use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use serde::{Deserialize, Serialize};

use crate::note::Meta;
use crate::workspace::{NoteEntry, Workspace, in_folder};

/// The most results a query gives.
const LIMIT: usize = 60;

/// What a query finds.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Results {
    Notes(Vec<Hit>),
    Folders(Vec<FolderHit>),
}

/// What searching needs of a workspace, for doing it without the workspace's files.
#[derive(Serialize, Deserialize)]
pub struct Index {
    pub notes: Vec<IndexNote>,
    pub folders: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct IndexNote {
    pub rel: String,
    pub title: String,
    pub tags: Vec<String>,
    pub updated: String,
    pub body: String,
}

impl From<&Workspace> for Index {
    fn from(ws: &Workspace) -> Index {
        let note = |n: &NoteEntry| IndexNote {
            rel: n.rel.clone(),
            title: n.title.clone(),
            tags: n.tags.clone(),
            updated: n.updated.clone(),
            body: n.body.clone(),
        };
        Index {
            notes: ws.notes.iter().map(note).collect(),
            folders: ws.folders.clone(),
        }
    }
}

impl From<Index> for Workspace {
    fn from(index: Index) -> Workspace {
        let note = |n: IndexNote| NoteEntry {
            rel: n.rel,
            title: n.title,
            tags: n.tags,
            body: n.body,
            updated: n.updated,
            meta: Meta::default(),
            link_targets: Vec::new(),
        };
        Workspace::from_notes(index.notes.into_iter().map(note).collect(), index.folders)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hit {
    pub note: usize,
    pub score: u32,
    /// Char indices of the title that matched.
    pub title_hits: Vec<u32>,
    /// The best matching body line (trimmed for display), and the char indices that matched.
    pub snippet: Option<(String, Vec<u32>)>,
    /// Byte offset of the snippet's line in the body, to jump to.
    pub line_offset: Option<usize>,
}

/// A folder found by a `/` search.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FolderHit {
    pub path: String,
    pub score: u32,
    /// Char indices of the path that matched.
    pub hits: Vec<u32>,
    /// How many notes are in it, subfolders included.
    pub count: usize,
}

pub struct Searcher {
    matcher: Matcher,
    buf: Vec<char>,
}

impl Default for Searcher {
    fn default() -> Self {
        Searcher {
            matcher: Matcher::new(Config::DEFAULT),
            buf: Vec::new(),
        }
    }
}

const SNIPPET_CHARS: usize = 90;

impl Searcher {
    /// What the search palette shows for `query`.
    pub fn run(&mut self, ws: &Workspace, query: &str) -> Results {
        match query.trim_start().strip_prefix('/') {
            Some(q) => Results::Folders(self.search_folders(ws, q, LIMIT)),
            None => Results::Notes(self.search(ws, query, LIMIT)),
        }
    }

    pub fn search(&mut self, ws: &Workspace, query: &str, limit: usize) -> Vec<Hit> {
        let mut tag_filters: Vec<String> = Vec::new();
        let mut words: Vec<&str> = Vec::new();
        for w in query.split_whitespace() {
            match w.strip_prefix('#') {
                Some(t) if !t.is_empty() => tag_filters.push(t.to_lowercase()),
                _ => words.push(w),
            }
        }
        let text_query = words.join(" ");
        let fuzzy = Pattern::new(
            &text_query,
            CaseMatching::Smart,
            Normalization::Smart,
            AtomKind::Fuzzy,
        );
        let query_chars = text_query.chars().filter(|c| !c.is_whitespace()).count() as u32;
        let mut hits = Vec::new();
        for (i, n) in ws.notes.iter().enumerate() {
            if !tag_filters.iter().all(|f| {
                n.tags
                    .iter()
                    .any(|t| t.to_lowercase().starts_with(f.as_str()))
            }) {
                continue;
            }
            if text_query.is_empty() {
                hits.push(Hit {
                    note: i,
                    score: 0,
                    title_hits: Vec::new(),
                    snippet: None,
                    line_offset: None,
                });
                continue;
            }
            let mut title_hits = Vec::new();
            let title_score = self
                .score(&fuzzy, &n.title, Some(&mut title_hits))
                .map(|s| s * 3);
            let tags = n.tags.join(" ");
            let meta_score = self
                .score(&fuzzy, &tags, None)
                .max(self.score(&fuzzy, n.rel.trim_end_matches(".md"), None))
                .map(|s| s * 3 / 2);
            // Body lines must match fairly tightly: scattered letters across a long line aren't
            // what anyone searched for.
            let mut best_line: Option<(u32, usize, &str, Vec<u32>)> = None;
            let mut offset = 0;
            for line in n.body.split_inclusive('\n') {
                let text = line.trim_end();
                if !text.trim().is_empty() {
                    let mut idx = Vec::new();
                    if let Some(s) = self.score(&fuzzy, text, Some(&mut idx))
                        && s >= query_chars * 13
                        && best_line.as_ref().is_none_or(|b| s > b.0)
                    {
                        best_line = Some((s, offset, text, idx));
                    }
                }
                offset += line.len();
            }
            let body_score = best_line.as_ref().map(|b| b.0);
            let Some(score) = [title_score, meta_score, body_score]
                .into_iter()
                .flatten()
                .max()
            else {
                continue;
            };
            let (snippet, line_offset) = match best_line {
                Some((_, off, text, idx))
                    if title_score.is_none_or(|t| body_score.unwrap_or(0) * 2 > t)
                        || title_hits.is_empty() =>
                {
                    let (s, idx) = clip_snippet(text, &idx);
                    (Some((s, idx)), Some(off))
                }
                _ => (None, None),
            };
            hits.push(Hit {
                note: i,
                score,
                title_hits,
                snippet,
                line_offset,
            });
        }
        if text_query.is_empty() {
            // No words: most recently updated first.
            hits.sort_by(|a, b| ws.notes[b.note].updated.cmp(&ws.notes[a.note].updated));
        } else {
            hits.sort_by(|a, b| {
                b.score.cmp(&a.score).then_with(|| {
                    ws.notes[a.note]
                        .title
                        .len()
                        .cmp(&ws.notes[b.note].title.len())
                })
            });
        }
        hits.truncate(limit);
        hits
    }

    /// Folders whose path fuzzy-matches `query` (best first; all of them, sorted, when it's
    /// empty). Each comes with the char indices of the path that matched.
    pub fn search_folders(&mut self, ws: &Workspace, query: &str, limit: usize) -> Vec<FolderHit> {
        let query = query.trim();
        let mut hits: Vec<FolderHit> = Vec::new();
        if query.is_empty() {
            hits = ws
                .folders
                .iter()
                .map(|f| FolderHit {
                    path: f.clone(),
                    score: 0,
                    hits: Vec::new(),
                    count: 0,
                })
                .collect();
            hits.sort_by_key(|h| h.path.to_lowercase());
        } else {
            let fuzzy = Pattern::new(
                query,
                CaseMatching::Smart,
                Normalization::Smart,
                AtomKind::Fuzzy,
            );
            for f in &ws.folders {
                let mut idx = Vec::new();
                if let Some(score) = self.score(&fuzzy, f, Some(&mut idx)) {
                    // The folder's own name counts more than its parents'.
                    let name = f.rsplit('/').next().unwrap_or(f);
                    let own = self.score(&fuzzy, name, None).unwrap_or(0);
                    hits.push(FolderHit {
                        path: f.clone(),
                        score: score.max(own * 3 / 2),
                        hits: idx,
                        count: 0,
                    });
                }
            }
            hits.sort_by(|a, b| {
                b.score
                    .cmp(&a.score)
                    .then_with(|| a.path.len().cmp(&b.path.len()))
            });
        }
        hits.truncate(limit);
        for h in &mut hits {
            h.count = ws
                .notes
                .iter()
                .filter(|n| in_folder(&n.rel, &h.path))
                .count();
        }
        hits
    }

    fn score(
        &mut self,
        p: &Pattern,
        haystack: &str,
        indices: Option<&mut Vec<u32>>,
    ) -> Option<u32> {
        let hay = Utf32Str::new(haystack, &mut self.buf);
        match indices {
            Some(idx) => {
                idx.clear();
                let s = p.indices(hay, &mut self.matcher, idx);
                idx.sort_unstable();
                idx.dedup();
                s
            }
            None => p.score(hay, &mut self.matcher),
        }
    }
}

/// A line cut to about `SNIPPET_CHARS` characters around its first match, with the match
/// indices shifted to the cut.
fn clip_snippet(line: &str, idx: &[u32]) -> (String, Vec<u32>) {
    let chars: Vec<char> = line.trim_start().chars().collect();
    let lead = (line.chars().count() - chars.len()) as u32;
    let idx: Vec<u32> = idx.iter().filter_map(|&i| i.checked_sub(lead)).collect();
    if chars.len() <= SNIPPET_CHARS {
        return (chars.into_iter().collect(), idx);
    }
    let first = idx.first().copied().unwrap_or(0) as usize;
    let start = first
        .saturating_sub(24)
        .min(chars.len().saturating_sub(SNIPPET_CHARS));
    let end = (start + SNIPPET_CHARS).min(chars.len());
    let mut s: String = String::new();
    let mut shift = start as i64;
    if start > 0 {
        s.push('…');
        shift -= 1;
    }
    s.extend(&chars[start..end]);
    if end < chars.len() {
        s.push('…');
    }
    let idx = idx.iter().filter_map(|&i| {
        let j = i as i64 - shift;
        (j >= 0 && (i as usize) >= start && (i as usize) < end).then_some(j as u32)
    });
    (s, idx.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_rank_above_bodies_and_tags_filter() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::open(dir.path()).unwrap();
        let g = ws
            .create_note("", "Gardening notes", "tomatoes and basil")
            .unwrap();
        let _ = g;
        let r = ws
            .create_note("", "Recipes", "A sauce with garden tomatoes")
            .unwrap();
        let t = ws.notes[r].tags.clone();
        let _ = t;
        let i = ws.index_of("recipes.md").unwrap();
        ws.save_note(
            i,
            "Recipes",
            &["food".into()],
            &[],
            "A sauce with garden tomatoes",
        )
        .unwrap();
        let mut s = Searcher::default();
        let hits = s.search(&ws, "garden", 10);
        assert_eq!(ws.notes[hits[0].note].title, "Gardening notes");
        assert_eq!(hits.len(), 2);
        let body_hit = hits
            .iter()
            .find(|h| ws.notes[h.note].title == "Recipes")
            .unwrap();
        assert!(body_hit.snippet.as_ref().unwrap().0.contains("garden"));
        let hits = s.search(&ws, "#food tomato", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(ws.notes[hits[0].note].title, "Recipes");
        let hits = s.search(&ws, "gdnts", 10);
        assert_eq!(
            ws.notes[hits[0].note].title, "Gardening notes",
            "fuzzy title match"
        );
    }

    #[test]
    fn an_index_finds_the_same_as_its_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::open(dir.path()).unwrap();
        ws.create_note("plants", "Garden", "Tomatoes\nand *basil*")
            .unwrap();
        ws.create_note("", "Other", "See the garden").unwrap();
        let json = serde_json::to_string(&Index::from(&ws)).unwrap();
        let copy = Workspace::from(serde_json::from_str::<Index>(&json).unwrap());
        let mut s = Searcher::default();
        for q in ["", "gard", "basil", "/pl", "/", "nothing"] {
            assert_eq!(s.run(&ws, q), s.run(&copy, q), "{q:?}");
        }
    }

    #[test]
    fn snippets_clip_around_the_match() {
        let line = format!("{}needle{}", "x ".repeat(80), " y".repeat(80));
        let idx: Vec<u32> = (160..166).collect();
        let (s, idx) = clip_snippet(&line, &idx);
        assert!(s.starts_with('…') && s.ends_with('…'));
        let c: Vec<char> = s.chars().collect();
        let matched: String = idx.iter().map(|&i| c[i as usize]).collect();
        assert_eq!(matched, "needle");
    }

    #[test]
    fn finds_folders_fuzzily() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = Workspace::open(dir.path()).unwrap();
        ws.create_folder("", "projects").unwrap();
        ws.create_folder("projects", "garden").unwrap();
        ws.create_folder("", "journal").unwrap();
        let mut s = Searcher::default();
        let all: Vec<String> = s
            .search_folders(&ws, "", 10)
            .into_iter()
            .map(|h| h.path)
            .collect();
        assert_eq!(all, ["journal", "projects", "projects/garden"]);
        let hits = s.search_folders(&ws, "gdn", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "projects/garden");
        let hits = s.search_folders(&ws, "proj", 10);
        assert_eq!(hits[0].path, "projects");
        assert!(s.search_folders(&ws, "zzz", 10).is_empty());
    }
}
