//! Web pages the user links in a question, as text for the model. Only addresses typed into the
//! chat are opened, never ones from notes, pages or the model's answers: those could be made to
//! carry what's in the notes to someone else.

use std::io::Read;
use std::time::Duration;

use htmd::HtmlToMarkdown;
use htmd::element_handler::{Element, HandlerResult, Handlers};
use htmd::options::{BulletListMarker, NestingDepthLimit, Options};
use rune_update::transport::{HttpRequest, Transport, UreqTransport};

/// Pages per question.
pub const MOST: usize = 3;
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub title: String,
    /// Markdown.
    pub text: String,
}

/// The web addresses in `text`, without repeats.
pub fn urls(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("http").map(|i| from + i) {
        from = at + 4;
        let rest = &text[at..];
        if !rest.starts_with("https://") && !rest.starts_with("http://") {
            continue;
        }
        let ends = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`' | '|');
        let mut url = &rest[..rest.find(ends).unwrap_or(rest.len())];
        from = at + url.len();
        // What belongs to the sentence around it; "…/Rust_(language)" keeps its bracket.
        while let Some(last) = url.chars().last() {
            let open = |a: char, b: char| url.matches(a).count() >= url.matches(b).count();
            let part = match last {
                '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' => false,
                ')' => open('(', ')'),
                ']' => open('[', ']'),
                _ => true,
            };
            if part {
                break;
            }
            url = &url[..url.len() - last.len_utf8()];
        }
        let url = url.split('#').next().unwrap_or(url);
        if url.split_once("://").is_some_and(|(_, r)| !r.is_empty())
            && !out.iter().any(|u| u == url)
        {
            out.push(url.to_owned());
        }
    }
    out
}

/// `example.com`
pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?']).next().unwrap_or(rest)
}

/// Opens a page. The error says why it didn't work.
pub fn open(url: &str) -> Result<Page, String> {
    // The connection has to be a safe one, which nearly every site has by now. Pages on this
    // computer work in debug builds, for testing.
    let url = match url.strip_prefix("http://") {
        Some(rest) if !(cfg!(debug_assertions) && rest.starts_with("127.0.0.1")) => {
            format!("https://{rest}")
        }
        _ => url.to_owned(),
    };
    let answer = UreqTransport::new()
        .get(&HttpRequest {
            url,
            headers: vec![
                (
                    "User-Agent".to_owned(),
                    "Mozilla/5.0 (compatible; page-reader)".to_owned(),
                ),
                (
                    "Accept".to_owned(),
                    "text/html, text/markdown, text/plain;q=0.9, */*;q=0.1".to_owned(),
                ),
            ],
            timeout: Some(TIMEOUT),
        })
        .map_err(|e| e.to_string())?;
    if answer.status != 200 {
        return Err(format!("the server answered with status {}", answer.status));
    }
    let kind = answer.header("content-type").unwrap_or("").to_lowercase();
    let mut bytes = Vec::new();
    answer
        .body
        .take(MAX_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    read(&kind, &bytes)
}

/// The text of an answer with content type `kind`.
fn read(kind: &str, bytes: &[u8]) -> Result<Page, String> {
    let text = if kind.contains("iso-8859-1") || kind.contains("windows-1252") {
        bytes.iter().map(|b| *b as char).collect()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    let mime = kind.split(';').next().unwrap_or("").trim();
    let page = match mime {
        "" | "text/html" | "application/xhtml+xml" => html(&text)?,
        m if m.starts_with("text/") || m == "application/json" => Page {
            title: String::new(),
            text: text.trim().to_owned(),
        },
        m => return Err(format!("it's not a text page but {m}")),
    };
    if page.text.is_empty() {
        return Err("there's no text on it, or only once its scripts run".to_owned());
    }
    Ok(page)
}

/// The part of `html` from the first `<tag` to the last `</tag>`.
fn inside<'a>(html: &'a str, lower: &str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let start = lower.match_indices(&open).map(|(i, _)| i).find(|i| {
        let after = lower.as_bytes().get(i + open.len());
        after.is_some_and(|b| *b == b'>' || b.is_ascii_whitespace())
    })?;
    let end = lower.rfind(&format!("</{tag}>"))?;
    html.get(start..end)
}

/// How deep elements are in each other at most, roughly.
fn depth(lower: &str) -> usize {
    // Those that never are closed, or don't have to be.
    const OPEN: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr", "p", "li", "dt", "dd", "option", "tr", "td", "th", "tbody",
        "thead", "tfoot", "colgroup", "rt", "rp",
    ];
    let (mut now, mut most) = (0usize, 0);
    for (i, _) in lower.match_indices('<') {
        let rest = &lower[i + 1..];
        let (closing, rest) = rest.strip_prefix('/').map_or((false, rest), |r| (true, r));
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        if end == 0 || OPEN.contains(&&rest[..end]) {
            continue;
        }
        now = if closing { now.saturating_sub(1) } else { now + 1 };
        most = most.max(now);
    }
    most
}

fn html(source: &str) -> Result<Page, String> {
    // Same length as the original, so positions fit both.
    let lower = source.to_ascii_lowercase();
    // Reading it takes much longer the deeper it goes, up to hours.
    if depth(&lower) > 2000 {
        return Err("it's built in a way that can't be read".to_owned());
    }
    let fail = |e: std::io::Error| format!("it couldn't be read: {e}");
    let title = match inside(source, &lower, "title") {
        // The first one only: drawings on the page can have titles too.
        Some(t) => {
            let end = t.to_ascii_lowercase().find("</title>").unwrap_or(t.len());
            let t = t[..end].split_once('>').map_or("", |(_, t)| t);
            // As code, or it would be escaped for markdown.
            let t = htmd::convert(format!("<code>{t}</code>").as_str()).map_err(fail)?;
            t.trim_matches('`').to_owned()
        }
        None => String::new(),
    };
    let main = inside(source, &lower, "main").or_else(|| inside(source, &lower, "article"));
    let mut skip = vec![
        "head", "script", "style", "noscript", "template", "nav", "footer", "aside", "svg",
        "iframe", "button", "select", "img", "picture", "video", "audio", "canvas", "dialog",
    ];
    if main.is_none() {
        skip.push("header");
    }
    let text = HtmlToMarkdown::builder()
        .options(Options {
            bullet_list_marker: BulletListMarker::Dash,
            ul_bullet_spacing: 1,
            ol_number_spacing: 1,
            pad_table_cells: false,
            bare_pre_as_code_block: true,
            nesting_depth_limit: NestingDepthLimit::Omit(200),
            ..Options::default()
        })
        .skip_tags(skip)
        // Addresses take a lot of room and say little.
        .add_handler(
            vec!["a"],
            |h: &dyn Handlers, e: &Element| -> Option<HandlerResult> {
                Some(h.walk_children(e.node, e.context))
            },
        )
        .build()
        .convert(main.unwrap_or(source))
        .map_err(fail)?;
    Ok(Page {
        title: title.split_whitespace().collect::<Vec<_>>().join(" "),
        text: text.trim().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_addresses() {
        let found = urls(
            "Compare https://a.example/docs#top, (see http://b.example/x_(y)) and \
             [this](https://c.example/z). Again: https://a.example/docs! httpd https://",
        );
        assert_eq!(
            found,
            [
                "https://a.example/docs",
                "http://b.example/x_(y)",
                "https://c.example/z"
            ]
        );
        assert_eq!(host("https://a.example/docs"), "a.example");
    }

    #[test]
    fn keeps_what_a_page_says() {
        let page = read(
            "text/html; charset=utf-8",
            b"<!doctype html><html><head><title>Docs &amp;\n more</title><script>x()</script></head>\
              <body><nav>Menu</nav><MAIN class=a><header><h1>Start</h1></header>\
              <p>Get <a href=/x>the tool</a>.</p><ul><li>One<li>Two</ul>\
              <pre><code>run --now</code></pre><svg><title>pic</title></svg></MAIN>\
              <footer>Imprint</footer></body></html>",
        )
        .unwrap();
        assert_eq!(page.title, "Docs & more");
        assert_eq!(
            page.text,
            "# Start\n\nGet the tool.\n\n- One\n- Two\n\n```\nrun --now\n```"
        );
    }

    #[test]
    fn says_what_it_cant_read() {
        assert!(
            read("application/pdf", b"%PDF")
                .unwrap_err()
                .contains("pdf")
        );
        assert!(read("text/html", b"<div id=app></div><script>run()</script>").is_err());
        assert_eq!(read("text/plain", b" hi \n").unwrap().text, "hi");
        // Deep nesting must not take the app down.
        assert!(read("text/html", "<div>".repeat(100_000).as_bytes()).is_err());
    }
}
