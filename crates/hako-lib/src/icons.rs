//! Line icons, 16-point grid, drawn in the current text colour.

pub struct Glyph {
    pub name: &'static str,
    /// The inside of an `<svg viewBox="0 0 16 16">`.
    pub body: &'static str,
}

macro_rules! icon {
    ($name:ident, $id:literal, $body:literal) => {
        pub const $name: Glyph = Glyph {
            name: $id,
            body: $body,
        };
    };
}

icon!(
    PLUS,
    "hako-plus",
    r#"<path d="M8 3.25V12.75M3.25 8H12.75" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#
);
icon!(
    SEARCH,
    "hako-search",
    r#"<circle cx="7.2" cy="7.2" r="4.2" stroke="currentColor" stroke-width="1.3" fill="none"/><path d="M10.4 10.4L13.25 13.25" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#
);
icon!(
    GRAPH,
    "hako-graph",
    r#"<circle cx="4" cy="4.5" r="1.9" stroke="currentColor" stroke-width="1.2" fill="none"/><circle cx="12" cy="6" r="1.9" stroke="currentColor" stroke-width="1.2" fill="none"/><circle cx="6.5" cy="12" r="1.9" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M5.8 5L10.2 5.6M10.7 7.4L7.7 10.6M4.6 6.3L5.8 10.2" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/>"#
);
icon!(
    NOTE,
    "hako-note",
    r#"<path d="M4.5 2.75H9.25L11.75 5.25V13.25H4.5Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M6.5 8H9.75M6.5 10.5H9" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/>"#
);
icon!(
    FOLDER,
    "hako-folder",
    r#"<path d="M2.75 4.5C2.75 3.95 3.2 3.5 3.75 3.5H6.4L7.65 4.9H12.25C12.8 4.9 13.25 5.35 13.25 5.9V11.75C13.25 12.3 12.8 12.75 12.25 12.75H3.75C3.2 12.75 2.75 12.3 2.75 11.75Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    FOLDER_PLUS,
    "hako-folder-plus",
    r#"<path d="M2.75 4.5C2.75 3.95 3.2 3.5 3.75 3.5H6.4L7.65 4.9H12.25C12.8 4.9 13.25 5.35 13.25 5.9V11.75C13.25 12.3 12.8 12.75 12.25 12.75H3.75C3.2 12.75 2.75 12.3 2.75 11.75Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M8 7.25V10.75M6.25 9H9.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/>"#
);
icon!(
    CHEVRON_RIGHT,
    "hako-chev-r",
    r#"<path d="M6.25 4.5L9.75 8L6.25 11.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    CHEVRON_DOWN,
    "hako-chev-d",
    r#"<path d="M4.5 6.25L8 9.75L11.5 6.25" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    TRASH,
    "hako-trash",
    r#"<path d="M2.75 4.5H13.25M6.25 4.5V3.25C6.25 2.97 6.47 2.75 6.75 2.75H9.25C9.53 2.75 9.75 2.97 9.75 3.25V4.5M4.4 4.5L5.05 12.55C5.09 12.95 5.42 13.25 5.82 13.25H10.18C10.58 13.25 10.91 12.95 10.95 12.55L11.6 4.5M6.75 7V10.75M9.25 7V10.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    SETTINGS,
    "hako-settings",
    r#"<path d="M12.57 6.90L14.14 7.17L14.14 8.83L12.57 9.10L12.01 10.46L12.93 11.76L11.76 12.93L10.46 12.01L9.10 12.57L8.83 14.14L7.17 14.14L6.90 12.57L5.54 12.01L4.24 12.93L3.07 11.76L3.99 10.46L3.43 9.10L1.86 8.83L1.86 7.17L3.43 6.90L3.99 5.54L3.07 4.24L4.24 3.07L5.54 3.99L6.90 3.43L7.17 1.86L8.83 1.86L9.10 3.43L10.46 3.99L11.76 3.07L12.93 4.24L12.01 5.54Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><circle cx="8" cy="8" r="2" stroke="currentColor" stroke-width="1.2" fill="none"/>"#
);
icon!(
    SIDEBAR,
    "hako-sidebar",
    r#"<rect x="2.5" y="3" width="11" height="10" rx="2" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M6.25 3.25V12.75" stroke="currentColor" stroke-width="1.2"/>"#
);
icon!(
    SYNC,
    "hako-sync",
    r#"<path d="M12.6 6.4A4.75 4.75 0 0 0 3.9 5.2M3.4 9.6A4.75 4.75 0 0 0 12.1 10.8" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" fill="none"/><path d="M3.5 2.9V5.6H6.2M12.5 13.1V10.4H9.8" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    COMMIT,
    "hako-commit",
    r#"<circle cx="8" cy="8" r="2.4" stroke="currentColor" stroke-width="1.25" fill="none"/><path d="M1.75 8H5.6M10.4 8H14.25" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#
);
icon!(
    CODE,
    "hako-code",
    r#"<path d="M5.75 4.75L2.5 8L5.75 11.25M10.25 4.75L13.5 8L10.25 11.25" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    EYE,
    "hako-eye",
    r#"<path d="M1.9 8C3.3 5.4 5.5 4 8 4C10.5 4 12.7 5.4 14.1 8C12.7 10.6 10.5 12 8 12C5.5 12 3.3 10.6 1.9 8Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><circle cx="8" cy="8" r="1.9" stroke="currentColor" stroke-width="1.2" fill="none"/>"#
);
icon!(
    EYE_OFF,
    "hako-eye-off",
    r#"<path d="M1.9 8C3.3 5.4 5.5 4 8 4C10.5 4 12.7 5.4 14.1 8C12.7 10.6 10.5 12 8 12C5.5 12 3.3 10.6 1.9 8Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><circle cx="8" cy="8" r="1.9" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M3 13L13 3" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#
);
icon!(
    TAG,
    "hako-tag",
    r#"<path d="M2.75 3.75V7.5L8.6 13.35L13.35 8.6L7.5 2.75H3.75C3.2 2.75 2.75 3.2 2.75 3.75Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><circle cx="5.5" cy="5.5" r="1" fill="currentColor"/>"#
);
icon!(
    LINK,
    "hako-link",
    r#"<path d="M6.9 9.1L9.1 6.9M5.6 7.6L4.4 8.8A2.3 2.3 0 0 0 7.2 11.6L8.4 10.4M7.6 5.6L8.8 4.4A2.3 2.3 0 0 1 11.6 7.2L10.4 8.4" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" fill="none"/>"#
);
icon!(
    CLOSE,
    "hako-close",
    r#"<path d="M4.5 4.5L11.5 11.5M11.5 4.5L4.5 11.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#
);
icon!(
    BACK,
    "hako-back",
    r#"<path d="M9.75 4.5L6.25 8L9.75 11.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    PLAY,
    "hako-play",
    r#"<path d="M5.5 3.8L12 8L5.5 12.2Z" fill="currentColor"/>"#
);
icon!(
    PAUSE,
    "hako-pause",
    r#"<rect x="4.4" y="3.75" width="2.4" height="8.5" rx="0.6" fill="currentColor"/><rect x="9.2" y="3.75" width="2.4" height="8.5" rx="0.6" fill="currentColor"/>"#
);
icon!(
    IMAGE,
    "hako-image",
    r#"<rect x="2.5" y="3" width="11" height="10" rx="1.6" stroke="currentColor" stroke-width="1.2" fill="none"/><circle cx="6" cy="6.5" r="1.1" fill="currentColor"/><path d="M2.9 11.6L6.6 8.6L9 10.5L10.9 8.9L13.2 10.9" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    HISTORY,
    "hako-history",
    r#"<path d="M2.9 8A5.1 5.1 0 1 0 4.4 4.4" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" fill="none"/><path d="M2.7 2.6V5.1H5.2" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round" fill="none"/><path d="M8 5.25V8L9.9 9.25" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    MAXIMIZE,
    "hako-maximize",
    r#"<path d="M9.5 2.75H13.25V6.5M6.5 13.25H2.75V9.5M13.25 2.75L9.25 6.75M2.75 13.25L6.75 9.25" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    RESIZE,
    "hako-resize",
    r#"<path d="M13 6.5L6.5 13M13 10.25L10.25 13" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
icon!(
    DIFF,
    "hako-diff",
    r#"<path d="M8 2.75V7.75M5.5 5.25H10.5M5.5 11.5H10.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/><rect x="2.75" y="1.25" width="10.5" height="13.5" rx="2" stroke="currentColor" stroke-width="1.2" fill="none"/>"#
);
icon!(
    ZEN,
    "hako-zen",
    r#"<path d="M2.75 6V2.75H6M10 2.75H13.25V6M13.25 10V13.25H10M6 13.25H2.75V10" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    COPY,
    "hako-copy",
    r#"<rect x="5.25" y="5.25" width="8" height="8" rx="1.6" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M10.75 5.25V4.1C10.75 3.35 10.15 2.75 9.4 2.75H4.1C3.35 2.75 2.75 3.35 2.75 4.1V9.4C2.75 10.15 3.35 10.75 4.1 10.75H5.25" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#
);
icon!(
    PENCIL,
    "hako-pencil",
    r#"<path d="M3.25 12.75L3.9 10.1L10.6 3.4C11.1 2.9 11.9 2.9 12.4 3.4L12.6 3.6C13.1 4.1 13.1 4.9 12.6 5.4L5.9 12.1ZM9.5 4.5L11.5 6.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    CHECK,
    "hako-check",
    r#"<path d="M3.25 8.5L6.5 11.5L12.75 4.75" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    RESET,
    "hako-reset",
    r#"<path d="M3.5 6.25H9.75A3.25 3.25 0 0 1 9.75 12.75H6M6 3.5L3.25 6.25L6 9" stroke="currentColor" stroke-width="1.3" fill="none" stroke-linecap="round" stroke-linejoin="round"/>"#
);
icon!(
    CHEVRON_UP,
    "hako-chevron-up",
    r#"<path d="M4.5 9.75L8 6.25L11.5 9.75" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    CHAT,
    "hako-chat",
    r#"<path d="M4.25 3H11.75C12.6 3 13.25 3.65 13.25 4.5V9.25C13.25 10.1 12.6 10.75 11.75 10.75H7.75L4.9 13.1V10.75H4.25C3.4 10.75 2.75 10.1 2.75 9.25V4.5C2.75 3.65 3.4 3 4.25 3Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M5.5 5.75H10.5M5.5 8H8.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/>"#
);
icon!(
    SEND,
    "hako-send",
    r#"<path d="M8 12.75V3.5M4.25 7.25L8 3.5L11.75 7.25" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    EJECT,
    "hako-eject",
    r#"<path d="M8 3.75L12.5 9.25H3.5ZM3.75 12.25H12.25" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#
);
icon!(
    WARNING,
    "hako-warning",
    r#"<path d="M8 2.9L13.6 12.6H2.4Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M8 6.4V9.1" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/><circle cx="8" cy="10.9" r="0.75" fill="currentColor"/>"#
);
icon!(
    KEY,
    "hako-key",
    r#"<circle cx="5.4" cy="10.6" r="2.4" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M7.1 8.9L12.6 3.4M10.4 5.6L12.3 7.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#
);
icon!(
    STOP,
    "hako-stop",
    r#"<rect x="4.5" y="4.5" width="7" height="7" rx="1.4" fill="currentColor"/>"#
);
icon!(
    SUN,
    "hako-sun",
    r#"<circle cx="8" cy="8" r="2.6" stroke="currentColor" stroke-width="1.25" fill="none"/><path d="M8 1.9V3.3M8 12.7V14.1M1.9 8H3.3M12.7 8H14.1M3.7 3.7L4.7 4.7M11.3 11.3L12.3 12.3M12.3 3.7L11.3 4.7M4.7 11.3L3.7 12.3" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#
);
icon!(
    MOON,
    "hako-moon",
    r#"<path d="M13 9.6A5.4 5.4 0 0 1 6.4 3A5.4 5.4 0 1 0 13 9.6Z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" fill="none"/>"#
);
