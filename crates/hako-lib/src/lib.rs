//! What the Hako app and `hako-static` have in common: workspaces and their notes, search, the
//! markdown styling, and the look (colours, icons). Nothing here depends on a UI framework.
//!
//! Without the `markdown` feature only what search and the graph need is left, which also builds for the web
//! (`hako-wasm`).

pub mod graph;
#[cfg(feature = "markdown")]
pub mod highlight;
pub mod icons;
pub mod links;
#[cfg(feature = "markdown")]
pub mod live;
pub mod media;
pub mod note;
pub mod passages;
pub mod search;
pub mod settings;
#[cfg(feature = "markdown")]
pub mod table;
pub mod theme;
pub mod workspace;
