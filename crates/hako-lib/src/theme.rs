//! Colours: the accents to choose from, the light and dark palettes, and workspace badges.

pub const ACCENTS: [(&str, &str); 8] = [
    ("Iris", "#7c6cf0"),
    ("Ocean", "#2f80ed"),
    ("Teal", "#1aa39a"),
    ("Moss", "#4f9d48"),
    ("Amber", "#d9932b"),
    ("Coral", "#e5604d"),
    ("Rose", "#d6487e"),
    ("Graphite", "#6b7280"),
];

pub const DEFAULT_ACCENT: &str = ACCENTS[0].1;

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// An accent colour by the name of one of `ACCENTS` (in any case) or as a hex code.
pub fn accent(s: &str) -> Option<[u8; 3]> {
    let named = ACCENTS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(s.trim()));
    parse_hex(named.map_or(s, |(_, hex)| hex))
}

/// A kind of token in highlighted code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Syntax {
    Keyword,
    String,
    Number,
    Comment,
    Type,
    Function,
    Property,
    Punctuation,
    Inserted,
    Deleted,
    Parameter,
    Heading,
    Link,
    Operator,
    Regex,
    Attribute,
    Variable,
}

impl Syntax {
    /// In the order of `Palette`'s colours.
    pub const ALL: [Syntax; 17] = [
        Syntax::Keyword,
        Syntax::String,
        Syntax::Number,
        Syntax::Comment,
        Syntax::Type,
        Syntax::Function,
        Syntax::Property,
        Syntax::Punctuation,
        Syntax::Inserted,
        Syntax::Deleted,
        Syntax::Parameter,
        Syntax::Heading,
        Syntax::Link,
        Syntax::Operator,
        Syntax::Regex,
        Syntax::Attribute,
        Syntax::Variable,
    ];
}

/// The colours of the light or the dark theme that don't depend on the accent.
pub struct Palette {
    /// The note's paper.
    pub bg: &'static str,
    pub text: &'static str,
    pub panel: &'static str,
    pub rail: &'static str,
    /// What covers a spoiler: dark in both themes.
    pub spoiler: &'static str,
    /// The text colour's opacity for borders, hovered things and code backgrounds.
    pub border: f32,
    pub hover: f32,
    pub code_bg: f32,
    /// The accent's opacity for selected things.
    pub selected: f32,
    /// By `Syntax`, in order.
    syntax: [&'static str; Syntax::ALL.len()],
}

/// The text colour's opacity for secondary text, and for hints.
pub const MUTED: f32 = 0.62;
pub const FAINT: f32 = 0.36;

pub const LIGHT: Palette = Palette {
    bg: "#fdfcfa",
    text: "#2b2a28",
    panel: "#f6f4f1",
    rail: "#efece8",
    spoiler: "#2b2a28",
    border: 0.08,
    hover: 0.05,
    code_bg: 0.05,
    selected: 0.14,
    syntax: [
        "#7955a0", "#357a3a", "#9a5505", "#71706e", "#007d7e", "#346aac", "#a24852", "#71706e",
        "#00792f", "#a83634", "#2b2a28", "#924b84", "#00769c", "#575654", "#007e5e", "#a14d2f",
        "#71706f",
    ],
};

pub const DARK: Palette = Palette {
    bg: "#1c1c1f",
    text: "#e6e4e0",
    panel: "#19191b",
    rail: "#151517",
    spoiler: "#45454c",
    border: 0.09,
    hover: 0.06,
    code_bg: 0.07,
    selected: 0.22,
    syntax: [
        "#c0a1e4", "#88c289", "#e0a26e", "#9a9895", "#57c5c4", "#85b4f0", "#e9969c", "#a8a6a2",
        "#5dc879", "#ff847d", "#e6e4e0", "#d999ca", "#63bee1", "#cac8c4", "#69c6a7", "#e89b80",
        "#cbc9c6",
    ],
};

impl Palette {
    pub fn syntax(&self, kind: Syntax) -> &'static str {
        self.syntax[kind as usize]
    }
}

/// The hue, in degrees, of a workspace badge without a colour of its own.
pub fn badge_hue(name: &str) -> u32 {
    let h = name
        .bytes()
        .fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    h % 360
}

/// The OKLCH lightness and chroma that go with `badge_hue`.
pub fn badge_tone(dark: bool) -> (f32, f32) {
    (if dark { 0.62 } else { 0.66 }, 0.11)
}

/// Whether a badge of this colour needs dark letters.
pub fn is_light([r, g, b]: [u8; 3]) -> bool {
    0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32 > 170.0
}

/// The letters on the badge of workspace `name`.
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let s: String = match words.as_slice() {
        [] => "?".into(),
        [one] => one.chars().take(2).collect(),
        [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
    };
    let mut c = s.chars();
    match c.next() {
        Some(f) => f
            .to_uppercase()
            .chain(c.flat_map(char::to_lowercase))
            .collect(),
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_by_name_or_hex() {
        assert_eq!(accent("iris"), Some([0x7c, 0x6c, 0xf0]));
        assert_eq!(accent("OCEAN"), parse_hex("#2f80ed"));
        assert_eq!(accent("#7c6cf0"), Some([0x7c, 0x6c, 0xf0]));
        assert_eq!(accent("7c6cf0"), Some([0x7c, 0x6c, 0xf0]));
        assert_eq!(accent("nope"), None);
    }
}
