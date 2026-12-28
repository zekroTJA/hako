//! The website's pages, and the files they share: styles, scripts, the sidebar's contents and
//! the search index.

use std::fmt::Write;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use hako_lib::icons;
use hako_lib::live::heading_size;
use hako_lib::search::Index;
use hako_lib::theme::{self, DARK, FAINT, LIGHT, MUTED, Palette, Syntax};
use hako_lib::workspace::parent_of;
use serde_json::{Value, json};

use crate::render::{self, escape, svg};
use crate::site::{From, Site, href};

/// Hako's search and graph (`hako-wasm`), built by `build.rs`.
const WASM: &[u8] = include_bytes!(env!("HAKO_WASM"));

/// Sets what the page looks like before it's drawn: the theme picked and the sidebar's state.
const EARLY: &str = "try{var d=document.documentElement,s=localStorage;\
    if(s['hako-theme'])d.dataset.theme=s['hako-theme'];\
    if(s['hako-side'])d.dataset.side=s['hako-side']}catch(e){}";

/// The page of note `i`.
pub fn note(site: &Site, i: usize) -> String {
    let ws = &site.ws;
    let n = &ws.notes[i];
    let path = &site.pages[i];
    let mut main = format!(
        r#"<h1 class="title">{}</h1><div class="tags">{}"#,
        escape(&n.title),
        svg(&icons::TAG)
    );
    for t in &n.tags {
        let _ = write!(main, r#"<span class="chip">{}</span>"#, escape(t));
    }
    for target in &n.meta.related {
        let icon = svg(&icons::LINK);
        let _ = match ws.resolve(target) {
            Some(j) => write!(
                main,
                r#"<a class="chip" href="{}">{icon}{}</a>"#,
                href(path, &site.pages[j]),
                escape(&ws.notes[j].title)
            ),
            None => write!(
                main,
                r#"<span class="chip no">{icon}{}</span>"#,
                escape(target)
            ),
        };
    }
    if n.tags.is_empty() && n.meta.related.is_empty() {
        main.push_str("<span>No tags</span>");
    }
    main.push_str("</div>");
    let from = From { site, note: i };
    let body = render::body(&n.body, &from);
    let _ = write!(main, r#"<div class="body">{body}</div>"#);
    main.push_str(&mentions(site, i));

    let mut crumbs = String::new();
    let mut at = String::new();
    for part in parent_of(&n.rel).split('/').filter(|p| !p.is_empty()) {
        if !at.is_empty() {
            crumbs.push_str("<span>›</span>");
            at.push('/');
        }
        at.push_str(part);
        let _ = write!(
            crumbs,
            r#"<button data-folder="{}">{}</button>"#,
            escape(&at),
            escape(part)
        );
    }
    page(site, path, &n.title, &crumbs, &main)
}

/// The page of a workspace without notes.
pub fn empty(site: &Site) -> String {
    page(
        site,
        "index.html",
        "",
        "",
        r#"<p class="none">No notes yet</p>"#,
    )
}

/// The notes linking to note `i`.
fn mentions(site: &Site, i: usize) -> String {
    let mentions = site.ws.mentions(i);
    let heading = match mentions.len() {
        0 => "No notes link here yet".to_owned(),
        1 => "1 linked mention".to_owned(),
        n => format!("{n} linked mentions"),
    };
    let mut out = format!(
        r#"<section class="mentions"><h2>{}{heading}</h2>"#,
        svg(&icons::LINK)
    );
    for (j, context) in mentions {
        let _ = write!(
            out,
            r#"<a href="{}"><b>{}</b>"#,
            href(&site.pages[i], &site.pages[j]),
            escape(&site.ws.notes[j].title)
        );
        if !context.is_empty() {
            let _ = write!(out, "<span>{}</span>", render::mention(&context));
        }
        out.push_str("</a>");
    }
    out + "</section>"
}

/// Undoes a blurred image fading out at its edges, for spoilers.
const SOLID: &str = r#"<svg width="0" height="0" style="position:absolute" aria-hidden="true"><filter id="solid" x="0" y="0" width="1" height="1" color-interpolation-filters="sRGB"><feComponentTransfer><feFuncA type="linear" slope="5"/></feComponentTransfer></filter></svg>"#;

fn page(site: &Site, path: &str, title: &str, crumbs: &str, main: &str) -> String {
    let name = escape(&site.ws.name);
    let title = match title {
        "" => name.clone(),
        t => format!("{} — {name}", escape(t)),
    };
    let root = "../".repeat(path.matches('/').count());
    let button = |id: &str, label: &str, icons: &str| {
        format!(
            r#"<button class="btn" id="{id}" title="{label}" aria-label="{label}">{icons}</button>"#
        )
    };
    let icon = site.icon().unwrap_or_else(|| "hako/icon.svg".into());
    let icon = href(path, &icon);
    let home = href(path, "index.html");
    let search = button("search", "Search", &svg(&icons::SEARCH));
    let side = button("toggle-side", "Toggle sidebar", &svg(&icons::SIDEBAR));
    let theme = button(
        "toggle-theme",
        "Switch between light and dark",
        &(svg(&icons::MOON) + &svg(&icons::SUN)),
    );
    let graph = button("toggle-graph", "Graph", &svg(&icons::GRAPH));
    let page = escape(path);
    format!(
        r#"<!doctype html>
<html data-root="{root}" data-page="{page}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="generator" content="hako-static">
<title>{title}</title>
<link rel="icon" href="{icon}">
<link rel="stylesheet" href="{root}hako/style.css">
<script>{EARLY}</script>
</head>
<body>
<aside id="side"><header><a href="{home}"><img src="{icon}" alt="">{name}</a>{search}</header>
<nav id="tree"></nav></aside>
<script src="{root}hako/nav.js"></script>
<script src="{root}hako/site.js"></script>
<div id="shade"></div>
<div id="pane"><div id="top">{side}<div id="crumbs">{crumbs}</div>{graph}{theme}</div>
<main>{main}</main></div>
{SOLID}
</body>
</html>
"#
    )
}

/// The files all pages use.
pub fn shared(site: &Site) -> Vec<(String, String)> {
    let icons = json!({
        "chevron": svg(&icons::CHEVRON_RIGHT),
        "folder": svg(&icons::FOLDER),
        "note": svg(&icons::NOTE),
        "search": svg(&icons::SEARCH),
        "up": svg(&icons::CHEVRON_UP),
        "down": svg(&icons::CHEVRON_DOWN),
        "close": svg(&icons::CLOSE),
    });
    let tags: Vec<_> = site.ws.all_tags().into_iter().take(40).collect();
    let nav = json!({
        "name": site.ws.name,
        "tree": folder(site, ""),
        "tags": tags,
        "icons": icons,
    });
    let pages: Vec<_> = site.pages.iter().map(|p| href("", p)).collect();
    let search = json!({
        "index": Index::from(&site.ws),
        "pages": pages,
    });
    let titles: Vec<_> = site.ws.notes.iter().map(|n| &n.title).collect();
    let graph = json!({
        "titles": titles,
        "paths": site.pages,
        "pages": pages,
        "links": site.ws.outgoing,
    });
    let wasm = json!(BASE64_STANDARD.encode(WASM));
    let mut out = vec![
        ("hako/style.css", css(site) + include_str!("style.css")),
        ("hako/site.js", include_str!("site.js").to_owned()),
        // Scripts rather than JSON, which a page opened from the disk can't fetch.
        ("hako/nav.js", format!("const HAKO = {nav};\n")),
        ("hako/search.js", format!("const HAKO_SEARCH = {search};\n")),
        ("hako/graph.js", format!("const HAKO_GRAPH = {graph};\n")),
        ("hako/wasm.js", format!("const HAKO_WASM = {wasm};\n")),
    ];
    if site.icon().is_none() {
        out.push(("hako/icon.svg", badge(site)));
    }
    out.into_iter().map(|(p, s)| (p.to_owned(), s)).collect()
}

/// What the sidebar shows of a folder: the folders in it, then the notes.
fn folder(site: &Site, path: &str) -> Value {
    let ws = &site.ws;
    let folders: Vec<_> = ws
        .subfolders(path)
        .into_iter()
        .map(|f| {
            let name = f.rsplit('/').next();
            json!({ "name": name, "path": f, "in": folder(site, f) })
        })
        .collect();
    let notes: Vec<_> = ws
        .notes_in(path)
        .into_iter()
        .filter_map(|n| Some((n, &site.pages[ws.index_of(&n.rel)?])))
        .map(|(n, page)| json!([n.title, page, href("", page)]))
        .collect();
    json!({ "folders": folders, "notes": notes })
}

/// The workspace's badge, as in the app's rail.
fn badge(site: &Site) -> String {
    let custom = site.settings.color();
    let (l, c) = theme::badge_tone(false);
    let hue = theme::badge_hue(&site.ws.root.to_string_lossy());
    let fill = match custom {
        Some(rgb) => hex(rgb),
        None => format!("oklch({l} {c} {hue})"),
    };
    let (fill, size, text) = match site.emoji() {
        // An emoji is on a tile only if that has a colour of its own.
        Some(e) if custom.is_some() => (fill, 20, e.to_owned()),
        Some(e) => ("none".to_owned(), 26, e.to_owned()),
        None => (fill, 13, theme::initials(&site.ws.name)),
    };
    let ink = if custom.is_some_and(theme::is_light) { LIGHT.text } else { "#fff" };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36"><rect width="36" height="36" rx="11" fill="{fill}"/><text x="18" y="18" fill="{ink}" font-family="Inter,system-ui,sans-serif" font-size="{size}" font-weight="650" text-anchor="middle" dominant-baseline="central">{}</text></svg>"##,
        escape(&text)
    )
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The colours of both themes. The browser's setting counts unless one was picked.
fn css(site: &Site) -> String {
    let (light, dark) = (colors(&LIGHT, false), colors(&DARK, true));
    let mut out = format!(
        ":root{{--accent:{};{light}}}\n\
         @media (prefers-color-scheme:dark){{:root:not([data-theme=light]){{{dark}}}}}\n\
         :root[data-theme=dark]{{{dark}}}\n",
        hex(site.accent)
    );
    for i in 0..Syntax::ALL.len() {
        let _ = write!(out, ".y{i}{{color:var(--y{i})}}");
    }
    for level in 1..=6 {
        let size = heading_size(level, 1.0);
        let _ = write!(out, ".s{level}{{font-size:{size}em}}");
    }
    out + "\n"
}

fn colors(p: &Palette, dark: bool) -> String {
    let mix = |color: &str, share: f32| {
        format!(
            "color-mix(in srgb,var(--{color}) {}%,transparent)",
            share * 100.0
        )
    };
    let mut out = format!(
        "color-scheme:{};--bg:{};--text:{};--panel:{};--rail:{};--spoiler:{};\
         --muted:{};--faint:{};--border:{};--hover:{};--code:{};--selected:{};",
        if dark { "dark" } else { "light" },
        p.bg,
        p.text,
        p.panel,
        p.rail,
        p.spoiler,
        mix("text", MUTED),
        mix("text", FAINT),
        mix("text", p.border),
        mix("text", p.hover),
        mix("text", p.code_bg),
        mix("accent", p.selected),
    );
    let (card, shadow, scrim, sun) = if dark {
        (
            "color-mix(in srgb,var(--panel) 97%,var(--text))",
            50,
            45,
            ("none", "block"),
        )
    } else {
        ("var(--bg)", 18, 22, ("block", "none"))
    };
    let _ = write!(
        out,
        "--card:{card};--shadow:0 18px 48px rgb(0 0 0/{shadow}%);--scrim:rgb(0 0 0/{scrim}%);\
         --moon:{};--sun:{};",
        sun.0, sun.1
    );
    for (i, kind) in Syntax::ALL.into_iter().enumerate() {
        let _ = write!(out, "--y{i}:{};", p.syntax(kind));
    }
    out
}
