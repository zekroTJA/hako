//! Syntax highlighting of code blocks: which kind of token is where. `theme::Palette` has the
//! colours.

use std::cell::RefCell;
use std::ops::Range;

use rune_highlights::{Highlighter, Lang};

pub use crate::theme::Syntax;

/// More code than this in one block is highlighted only at its start, so typing stays smooth.
const MAX_CODE: usize = 128 * 1024;

thread_local! {
    static LEXERS: RefCell<Highlighter> = RefCell::new(Highlighter::new());
}

/// The tokens of `code` in the language a code block names, in order.
pub fn highlight(lang: Option<&str>, code: &str) -> Vec<(Range<usize>, Syntax)> {
    let lang = Lang::from_name_or_auto(lang.unwrap_or_default());
    if lang == Lang::PLAIN {
        return Vec::new();
    }
    let code = match code.as_bytes().get(..MAX_CODE) {
        Some(start) => &code[..start.iter().rposition(|&b| b == b'\n').unwrap_or(0)],
        None => code,
    };
    LEXERS
        .with_borrow_mut(|l| l.highlight(lang, code))
        .into_iter()
        .filter_map(|(r, token)| Some((r, kind(token.name())?)))
        .collect()
}

/// The kind of a token by its capture name (`string.escape`), else by the name's parent.
fn kind(mut name: &str) -> Option<Syntax> {
    use Syntax::*;
    loop {
        return Some(match name {
            "keyword" | "link_uri" | "preproc" | "punctuation.special" | "selector" | "tag" => {
                Keyword
            }
            "string" | "text.literal" => String,
            "boolean" | "constant" | "label" | "namespace" | "number" | "string.escape"
            | "string.special" | "variable.special" | "variant" => Number,
            "comment" | "hint" | "predictive" => Comment,
            "constructor" | "enum" | "tag.component.jsx" | "type" => Type,
            "function" | "selector.id" => Function,
            "property" => Property,
            "punctuation" => Punctuation,
            "diff.plus" => Inserted,
            "diff.minus" => Deleted,
            "variable.parameter" => Parameter,
            "title" => Heading,
            "link_text" | "primary" => Link,
            "keyword.operator" | "operator" | "selector.pseudo" => Operator,
            "string.regex" => Regex,
            "attribute" | "selector.class" => Attribute,
            "variable" => Variable,
            _ => {
                name = &name[..name.rfind('.')?];
                continue;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_known_languages_only() {
        let code = "fn main() {}";
        let kinds = |lang| highlight(lang, code);
        assert_eq!(kinds(Some("rust"))[0], (0..3, Syntax::Keyword));
        assert!(kinds(Some("rust")).contains(&(3..7, Syntax::Function)));
        assert!(kinds(None).is_empty() && kinds(Some("text")).is_empty());
    }

    #[test]
    fn names_fall_back_to_their_parents() {
        assert_eq!(kind("keyword.control"), Some(Syntax::Keyword));
        assert_eq!(kind("keyword.operator"), Some(Syntax::Operator));
        assert_eq!(kind("text"), None);
        assert_eq!(kind("text.literal"), Some(Syntax::String));
    }
}
