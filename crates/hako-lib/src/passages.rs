//! Finds the parts of notes that fit a question, for the chat. The search palette (`search.rs`)
//! matches a few letters fuzzily against single lines; this ranks whole sections by the words
//! they share with the question (BM25), rarer words counting more.

use std::collections::HashMap;
use std::ops::Range;

use crate::links::code_ranges;

/// Sections are cut at about this many bytes.
const SECTION: usize = 1400;
/// The most sections of one note among the results, so a long note doesn't crowd out the others.
const PER_NOTE: usize = 3;

/// A note to look through.
#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    /// The workspace it's in, as the caller numbers them.
    pub space: usize,
    pub rel: String,
    pub title: String,
    pub tags: Vec<String>,
    pub body: String,
}

/// A section of a note that fits the question.
#[derive(Clone, Debug, PartialEq)]
pub struct Passage {
    pub doc: usize,
    pub range: Range<usize>,
    pub score: f32,
}

/// Words too common to tell notes apart, in English and German.
const STOP: &[&str] = &[
    "a", "about", "all", "am", "an", "and", "any", "are", "as", "at", "be", "been", "but", "by",
    "can", "could", "did", "do", "does", "for", "from", "had", "has", "have", "how", "i", "if",
    "in", "is", "it", "its", "me", "my", "not", "note", "notes", "of", "on", "or", "our", "say",
    "should", "so", "tell", "that", "the", "their", "there", "these", "they", "this", "to", "was",
    "we", "were", "what", "when", "where", "which", "who", "why", "will", "with", "would", "you",
    "your", "aber", "als", "am", "auch", "auf", "aus", "bei", "das", "dass", "dem", "den", "der",
    "des", "die", "ein", "eine", "einen", "einer", "es", "für", "habe", "hat", "ich", "im", "ist",
    "kann", "mein", "meine", "meinen", "mir", "mit", "nicht", "notizen", "oder", "sich", "sie",
    "sind", "und", "von", "war", "was", "welche", "wer", "wie", "wo", "zu", "zum", "zur",
];

/// Takes common English endings off, so "beds" finds "bed" and "planning" finds "plan".
fn stem(word: &str) -> String {
    let long = |s: &str| s.chars().count() >= 3;
    if let Some(s) = word.strip_suffix("ies").filter(|s| long(s)) {
        return format!("{s}y");
    }
    for end in ["ing", "ed"] {
        if let Some(s) = word.strip_suffix(end).filter(|s| long(s)) {
            let mut back = s.chars().rev();
            // "planning" is "plan", not "plann".
            let (last, before) = (back.next(), back.next());
            let doubled = last == before && !matches!(last, Some('l' | 's' | 'e'));
            return if doubled { s[..s.len() - 1].to_owned() } else { s.to_owned() };
        }
    }
    match word.strip_suffix('s').filter(|s| long(s)) {
        Some(s) if !s.ends_with('s') => s.to_owned(),
        _ => word.to_owned(),
    }
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| stem(&w.to_lowercase()))
}

/// The question's words worth looking for, each once.
fn terms(query: &str) -> Vec<String> {
    let all = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase);
    let mut out: Vec<String> = Vec::new();
    for w in all.filter(|w| !STOP.contains(&w.as_str())) {
        let w = stem(&w);
        if !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

/// Cuts a note into sections: at its headings, and at line ends where a part gets long.
pub fn sections(body: &str) -> Vec<Range<usize>> {
    let code = code_ranges(body);
    let mut out: Vec<Range<usize>> = Vec::new();
    let (mut start, mut at) = (0, 0);
    let mut push = |r: Range<usize>| {
        if !body[r.clone()].trim().is_empty() {
            out.push(r);
        }
    };
    for line in body.split_inclusive('\n') {
        let hashes = line.bytes().take_while(|b| *b == b'#').count();
        let heading = (1..=6).contains(&hashes)
            && line[hashes..].starts_with(' ')
            && !code.iter().any(|c| c.contains(&at));
        if at > start && (heading || at + line.len() - start > SECTION) {
            push(start..at);
            start = at;
        }
        at += line.len();
        // A single very long line (a paragraph pasted from elsewhere).
        while at - start > SECTION * 2 {
            let mut cut = start + SECTION;
            while !body.is_char_boundary(cut) {
                cut -= 1;
            }
            cut = body[start..cut]
                .rfind(' ')
                .filter(|i| *i > 0)
                .map_or(cut, |i| start + i + 1);
            push(start..cut);
            start = cut;
        }
    }
    push(start..at);
    out
}

struct Section {
    doc: usize,
    range: Range<usize>,
    /// How often each word is in it.
    counts: HashMap<String, f32>,
    len: f32,
}

/// The sections of `docs` that fit `query` best, best first.
pub fn rank(docs: &[Doc], query: &str, limit: usize) -> Vec<Passage> {
    let terms = terms(query);
    if terms.is_empty() {
        return Vec::new();
    }
    let mut all: Vec<Section> = Vec::new();
    for (i, d) in docs.iter().enumerate() {
        let name: Vec<String> = words(&d.title)
            .chain(d.tags.iter().flat_map(|t| words(t)))
            .chain(words(d.rel.trim_end_matches(".md")))
            .collect();
        let mut parts = sections(&d.body);
        if parts.is_empty() {
            // Its title may still be what's asked for.
            parts.push(0..0);
        }
        for range in parts {
            let mut counts: HashMap<String, f32> = HashMap::new();
            let mut len = 0.0;
            for w in words(&d.body[range.clone()]) {
                *counts.entry(w).or_default() += 1.0;
                len += 1.0;
            }
            // The note's name belongs to each of its sections.
            for w in &name {
                *counts.entry(w.clone()).or_default() += 1.0;
            }
            all.push(Section {
                doc: i,
                range,
                counts,
                len,
            });
        }
    }
    let n = all.len() as f32;
    let average = (all.iter().map(|s| s.len).sum::<f32>() / n.max(1.0)).max(1.0);
    let mut scores = vec![0.0_f32; all.len()];
    for term in &terms {
        // Words close to the term count for it when the term itself is nowhere, which helps with
        // inflections `stem` doesn't know and with compound words.
        let exact = all.iter().any(|s| s.counts.contains_key(term));
        let near = |w: &str| {
            let (a, b) = (term.chars().count(), w.chars().count());
            (a >= 4 && w.starts_with(term.as_str())) || (b >= 5 && term.starts_with(w))
        };
        let freq: Vec<f32> = all
            .iter()
            .map(|s| {
                if exact {
                    return s.counts.get(term).copied().unwrap_or(0.0);
                }
                let close = s.counts.iter().filter(|(w, _)| near(w));
                close.map(|(_, c)| c * 0.6).sum()
            })
            .collect();
        let with = freq.iter().filter(|f| **f > 0.0).count() as f32;
        let idf = (1.0 + (n - with + 0.5) / (with + 0.5)).ln();
        for (i, f) in freq.iter().enumerate().filter(|(_, f)| **f > 0.0) {
            let (k, b) = (1.2, 0.75);
            let norm = k * (1.0 - b + b * all[i].len / average);
            scores[i] += idf * f * (k + 1.0) / (f + norm);
        }
    }
    let mut order: Vec<usize> = (0..all.len()).filter(|i| scores[*i] > 0.0).collect();
    order.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]).then(a.cmp(b)));
    let mut taken: HashMap<usize, usize> = HashMap::new();
    let mut out = Vec::new();
    for i in order {
        let count = taken.entry(all[i].doc).or_default();
        if *count == PER_NOTE {
            continue;
        }
        *count += 1;
        out.push(Passage {
            doc: all[i].doc,
            range: all[i].range.clone(),
            score: scores[i],
        });
        if out.len() == limit {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(title: &str, body: &str) -> Doc {
        Doc {
            space: 0,
            rel: format!("{}.md", title.to_lowercase().replace(' ', "-")),
            title: title.to_owned(),
            tags: Vec::new(),
            body: body.to_owned(),
        }
    }

    fn best<'a>(docs: &'a [Doc], query: &str) -> Vec<&'a str> {
        let hits = rank(docs, query, 5);
        hits.iter().map(|p| docs[p.doc].title.as_str()).collect()
    }

    #[test]
    fn questions_find_the_note_that_answers_them() {
        let docs = [
            doc("Ideas", "What if the notes were about something else?"),
            doc(
                "Garden Planning",
                "Three raised beds along the south fence.",
            ),
            doc("Reading List", "- The Overstory"),
            doc("Garden Budget", "| Item | Cost |\n|---|---|\n| Soil | 60 |"),
        ];
        assert_eq!(
            best(&docs, "What did I plan for the bed?")[0],
            "Garden Planning"
        );
        assert_eq!(best(&docs, "How much does soil cost?"), ["Garden Budget"]);
        assert_eq!(best(&docs, "which books am I reading")[0], "Reading List");
        assert!(
            best(&docs, "what is it?").is_empty(),
            "only common words match nothing"
        );
        assert!(best(&docs, "zebra").is_empty());
        assert!(rank(&[], "soil", 5).is_empty());
    }

    #[test]
    fn inflected_and_compound_words_match() {
        let docs = [
            doc("Garten", "Die Hochbeete stehen am Zaun."),
            doc("Einkauf", "Milch und Brot"),
        ];
        assert_eq!(best(&docs, "Wo steht mein Hochbeet?"), ["Garten"]);
        assert_eq!(best(&docs, "Gartenplanung"), ["Garten"]);
        for (word, is) in [
            ("planning", "plan"),
            ("beds", "bed"),
            ("berries", "berry"),
            ("grass", "grass"),
            ("falling", "fall"),
            ("is", "is"),
        ] {
            assert_eq!(stem(word), is);
        }
    }

    #[test]
    fn notes_are_cut_at_headings_but_not_in_code() {
        let body = "intro\n# One\ntext\n```\n# not a heading\n```\n## Two\nmore\n#tag\n";
        let parts: Vec<&str> = sections(body).into_iter().map(|r| &body[r]).collect();
        assert_eq!(
            parts,
            [
                "intro\n",
                "# One\ntext\n```\n# not a heading\n```\n",
                "## Two\nmore\n#tag\n"
            ]
        );
        assert!(sections(" \n\n").is_empty());
    }

    #[test]
    fn long_notes_are_cut_without_losing_text() {
        for body in [
            "wörter und mehr ".repeat(900),
            "ä".repeat(9000),
            "line\n".repeat(2000),
        ] {
            let parts = sections(&body);
            assert!(parts.len() > 3);
            assert!(parts.iter().all(|r| r.len() <= SECTION * 2));
            let joined: String = parts.into_iter().map(|r| &body[r]).collect();
            assert_eq!(joined, body);
        }
    }

    #[test]
    fn one_note_does_not_fill_the_results() {
        let long = "# Soil\nsoil soil\n".repeat(10);
        let docs = [doc("Long", &long), doc("Other", "Some soil is here too")];
        let hits = rank(&docs, "soil", 10);
        assert_eq!(hits.iter().filter(|p| p.doc == 0).count(), PER_NOTE);
        assert!(hits.iter().any(|p| p.doc == 1));
    }
}
