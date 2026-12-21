//! A note on disk: YAML-ish front matter (title, tags, timestamps) followed by a markdown body.
//!
//! ```text
//! ---
//! title: My note
//! tags: [idea, rust]
//! created: 2026-12-20T10:00:00Z
//! updated: 2026-12-20T10:05:00Z
//! ---
//!
//! Body text…
//! ```
//!
//! The parser accepts the common YAML spellings people write by hand (quoted or bare scalars,
//! flow `[a, b]` or block `- a` lists, comma separated tags) and keeps any keys it doesn't know,
//! so editing a note in Hako never drops metadata another tool put there.

use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub title: String,
    pub tags: Vec<String>,
    pub created: String,
    pub updated: String,
    /// Keys Hako doesn't use, kept verbatim (`key`, raw value lines after the colon).
    pub extra: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteFile {
    pub meta: Meta,
    pub body: String,
}

impl NoteFile {
    pub fn new(title: &str) -> Self {
        let now = now_iso();
        NoteFile {
            meta: Meta {
                title: title.to_owned(),
                tags: Vec::new(),
                created: now.clone(),
                updated: now,
                extra: Vec::new(),
            },
            body: String::new(),
        }
    }

    /// Parses a file's contents. A file without front matter is all body; its title is left
    /// empty for the caller to derive (from the first heading or the file name).
    pub fn parse(src: &str) -> NoteFile {
        let src = src.strip_prefix('\u{feff}').unwrap_or(src);
        let Some((front, body)) = split_front_matter(src) else {
            return NoteFile {
                meta: Meta::default(),
                body: src.to_owned(),
            };
        };
        let mut meta = Meta::default();
        let lines: Vec<&str> = front.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            i += 1;
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            if key.starts_with(char::is_whitespace) {
                continue;
            }
            let key = key.trim();
            let value = value.trim();
            // A block list (`tags:` then `- a` lines) or other indented continuation.
            let mut block: Vec<&str> = Vec::new();
            while i < lines.len()
                && (lines[i].starts_with(' ')
                    || lines[i].starts_with('\t')
                    || lines[i].starts_with('-'))
            {
                block.push(lines[i]);
                i += 1;
            }
            match key {
                "title" => meta.title = unquote(value),
                "tags" | "tag" => {
                    let mut tags = parse_list(value);
                    for b in &block {
                        if let Some(item) = b.trim().strip_prefix('-') {
                            tags.push(unquote(item.trim()));
                        }
                    }
                    meta.tags = normalize_tags(tags);
                }
                "created" => meta.created = unquote(value),
                "updated" | "modified" => meta.updated = unquote(value),
                _ => {
                    let mut raw = value.to_owned();
                    for b in &block {
                        raw.push('\n');
                        raw.push_str(b);
                    }
                    meta.extra.push((key.to_owned(), raw));
                }
            }
        }
        NoteFile {
            meta,
            body: body.to_owned(),
        }
    }

    pub fn serialize(&self) -> String {
        let m = &self.meta;
        let mut out = String::with_capacity(self.body.len() + 160);
        out.push_str("---\n");
        out.push_str("title: ");
        out.push_str(&quote_if_needed(&m.title));
        out.push('\n');
        out.push_str("tags: [");
        for (i, t) in m.tags.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&quote_if_needed(t));
        }
        out.push_str("]\n");
        if !m.created.is_empty() {
            out.push_str("created: ");
            out.push_str(&m.created);
            out.push('\n');
        }
        if !m.updated.is_empty() {
            out.push_str("updated: ");
            out.push_str(&m.updated);
            out.push('\n');
        }
        for (k, v) in &m.extra {
            out.push_str(k);
            out.push(':');
            if !v.is_empty() && !v.starts_with('\n') {
                out.push(' ');
            }
            out.push_str(v);
            out.push('\n');
        }
        out.push_str("---\n\n");
        out.push_str(self.body.trim_start_matches(['\n', '\r']));
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out
    }
}

/// `(front matter, body)` when `src` opens with a `---` fence that closes.
fn split_front_matter(src: &str) -> Option<(&str, &str)> {
    let rest = src
        .strip_prefix("---\n")
        .or_else(|| src.strip_prefix("---\r\n"))?;
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if trimmed == "---" || trimmed == "..." {
            let front = &rest[..at];
            let body = &rest[at + line.len()..];
            return Some((front, body.trim_start_matches(['\n', '\r'])));
        }
        at += line.len();
    }
    None
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2
        && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')))
    {
        let inner = &v[1..v.len() - 1];
        if v.starts_with('"') {
            return inner.replace("\\\"", "\"").replace("\\\\", "\\");
        }
        return inner.replace("''", "'");
    }
    v.to_owned()
}

fn parse_list(v: &str) -> Vec<String> {
    let v = v.trim();
    if v.is_empty() {
        return Vec::new();
    }
    let inner = v
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(v);
    inner
        .split(',')
        .map(unquote)
        .filter(|s| !s.is_empty())
        .collect()
}

fn quote_if_needed(s: &str) -> String {
    let needs = s.is_empty()
        || s.starts_with(|c: char| c.is_whitespace() || "-?:,[]{}#&*!|>'\"%@`".contains(c))
        || s.ends_with(char::is_whitespace)
        || s.contains(": ")
        || s.contains(" #")
        || s.contains(',')
        || s.contains('[')
        || s.contains(']');
    if needs {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        s.to_owned()
    }
}

/// A body as it reads back after a save: no leading blank lines, one trailing newline.
pub fn normalize_body(body: &str) -> String {
    let b = body.trim_start_matches(['\n', '\r']);
    if b.is_empty() {
        String::new()
    } else if b.ends_with('\n') {
        b.to_owned()
    } else {
        format!("{b}\n")
    }
}

/// Trims, strips leading `#`, drops empties and duplicates (case-insensitive), keeps order.
pub fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        let t = t
            .trim()
            .trim_start_matches('#')
            .trim()
            .replace(char::is_whitespace, "-");
        if !t.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&t)) {
            out.push(t);
        }
    }
    out
}

/// A file-safe name abbreviated from a title: lowercase ASCII words joined by `-`, at most
/// `MAX_SLUG` bytes, cut at a word boundary. Never empty.
pub fn slugify(title: &str) -> String {
    const MAX_SLUG: usize = 48;
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in title.chars() {
        match fold_char(ch) {
            Some(mapped) => cur.push_str(mapped),
            None => {
                if !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                }
            }
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    let mut slug = String::new();
    for w in words {
        let extra = if slug.is_empty() { w.len() } else { w.len() + 1 };
        if slug.len() + extra > MAX_SLUG {
            if slug.is_empty() {
                slug = w.chars().take(MAX_SLUG).collect();
            }
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&w);
    }
    if slug.is_empty() {
        return "untitled".to_owned();
    }
    // Windows reserved device names.
    const RESERVED: [&str; 22] = [
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
        "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    if RESERVED.contains(&slug.as_str()) {
        slug.push_str("-note");
    }
    slug
}

/// Lowercase ASCII for a title character: letters and digits pass, common Latin accents
/// fold to their base letter, apostrophes join (`Don't` → `dont`), everything else (`None`)
/// separates words.
fn fold_char(ch: char) -> Option<&'static str> {
    const LOWER: [&str; 36] = [
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f", "g", "h",
        "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z",
    ];
    if ch.is_ascii_digit() {
        return Some(LOWER[(ch as u8 - b'0') as usize]);
    }
    if ch.is_ascii_alphabetic() {
        return Some(LOWER[10 + (ch.to_ascii_lowercase() as u8 - b'a') as usize]);
    }
    let s = match ch {
        'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' | 'À' | 'Á' | 'Â' | 'Ã' | 'Å' | 'Ā' => {
            "a"
        }
        'ä' | 'Ä' | 'æ' | 'Æ' => "ae",
        'ç' | 'ć' | 'č' | 'Ç' | 'Ć' | 'Č' => "c",
        'ď' | 'đ' | 'Ď' | 'Đ' | 'ð' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' | 'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ę' | 'Ě' => {
            "e"
        }
        'ğ' | 'Ğ' => "g",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' | 'Ì' | 'Í' | 'Î' | 'Ï' | 'Ī' | 'İ' => "i",
        'ł' | 'Ł' | 'ľ' | 'Ľ' => "l",
        'ñ' | 'ń' | 'ň' | 'Ñ' | 'Ń' | 'Ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ø' | 'ō' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ø' | 'Ō' => "o",
        'ö' | 'Ö' | 'œ' | 'Œ' => "oe",
        'ř' | 'Ř' => "r",
        'ś' | 'š' | 'ş' | 'Ś' | 'Š' | 'Ş' => "s",
        'ß' => "ss",
        'ť' | 'Ť' | 'þ' => "t",
        'ù' | 'ú' | 'û' | 'ū' | 'ů' | 'Ù' | 'Ú' | 'Û' | 'Ū' | 'Ů' => "u",
        'ü' | 'Ü' => "ue",
        'ý' | 'ÿ' | 'Ý' => "y",
        'ź' | 'ż' | 'ž' | 'Ź' | 'Ż' | 'Ž' => "z",
        '\'' | '’' => "",
        _ => return None,
    };
    Some(s)
}

/// Seconds since the Unix epoch as an RFC 3339 UTC timestamp (`2026-12-20T10:00:00Z`).
pub fn iso_from_secs(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn now_iso() -> String {
    iso_from_secs(now_secs())
}

/// Howard Hinnant's days-to-civil algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_front_matter() {
        let mut n = NoteFile::new("Hello: world");
        n.meta.tags = vec!["a".into(), "b c".into()];
        n.meta.tags = normalize_tags(n.meta.tags.clone());
        n.body = "# Heading\n\nBody".into();
        let s = n.serialize();
        let back = NoteFile::parse(&s);
        assert_eq!(back.meta.title, "Hello: world");
        assert_eq!(back.meta.tags, vec!["a", "b-c"]);
        assert_eq!(back.body.trim_end(), "# Heading\n\nBody");
    }

    #[test]
    fn parses_block_lists_and_keeps_unknown_keys() {
        let src = "---\ntitle: 'It''s here'\ntags:\n  - one\n  - '#two'\naliases:\n  - x\nweird: 3\n---\nbody\n";
        let n = NoteFile::parse(src);
        assert_eq!(n.meta.title, "It's here");
        assert_eq!(n.meta.tags, vec!["one", "two"]);
        assert_eq!(n.meta.extra[0].0, "aliases");
        assert_eq!(n.body, "body\n");
        let again = NoteFile::parse(&n.serialize());
        assert_eq!(again.meta.extra, n.meta.extra);
    }

    #[test]
    fn no_front_matter_is_all_body() {
        let n = NoteFile::parse("# Just text\n");
        assert_eq!(n.meta.title, "");
        assert_eq!(n.body, "# Just text\n");
    }

    #[test]
    fn slugs_are_file_safe_and_short() {
        assert_eq!(slugify("Hello, World!"), "hello-world");
        assert_eq!(slugify("Über café déjà vu"), "ueber-cafe-deja-vu");
        assert_eq!(slugify("   "), "untitled");
        assert_eq!(slugify("con"), "con-note");
        assert_eq!(slugify("Don't panic"), "dont-panic");
        let long = slugify(
            "a very long title that keeps going and going well past any sane file name length",
        );
        assert!(long.len() <= 48, "{long}");
        assert!(!long.ends_with('-'));
    }

    #[test]
    fn iso_dates() {
        assert_eq!(iso_from_secs(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_from_secs(1_800_000_000), "2027-01-15T08:00:00Z");
    }
}
