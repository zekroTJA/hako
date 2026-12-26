//! Colours and type for the app: a calm paper-like light theme and a soft dark one, both
//! derived from the user's accent colour through `rune-kit`'s palette.

use rune::color::hex;
use rune::{Color, TextStyle};
use rune_kit::{Kit, PaletteSeed};

use crate::config::{Config, ThemeMode};
use crate::live;

#[derive(Clone)]
pub struct Theme {
    pub dark: bool,
    pub kit: Kit,
    pub accent: Color,
    /// Window background (the editor's paper).
    pub bg: Color,
    /// The sidebar and rail.
    pub panel: Color,
    pub rail: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub border: Color,
    pub hover: Color,
    pub selected: Color,
    pub code_bg: Color,
    /// What covers a spoiler: dark in both themes.
    pub spoiler: Color,
    pub danger: Color,
    pub body: TextStyle,
    pub mono: TextStyle,
}

pub const BODY_SIZE: f32 = 15.5;

impl Theme {
    pub fn new(cfg: &Config, system_dark: bool) -> Theme {
        let dark = match cfg.theme {
            ThemeMode::System => system_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };
        let accent = hex(&cfg.accent).unwrap_or_else(|| hex("#7c6cf0").expect("valid"));
        let (bg, fg) = if dark {
            (hex("#1c1c1f"), hex("#e6e4e0"))
        } else {
            (hex("#fdfcfa"), hex("#2b2a28"))
        };
        let (bg, fg) = (bg.expect("valid"), fg.expect("valid"));
        let mut kit = Kit::from_palette(PaletteSeed { bg, fg, accent });
        kit.c.border_focus = accent;
        let panel = if dark { hex("#19191b") } else { hex("#f6f4f1") }.expect("valid");
        let rail = if dark { hex("#151517") } else { hex("#efece8") }.expect("valid");
        let body = TextStyle::new(BODY_SIZE, 400.0).lh(BODY_SIZE * 1.65);
        let mono = TextStyle {
            family: rune::Family::Mono,
            ..TextStyle::new(14.0, 400.0).lh(14.0 * 1.6)
        };
        Theme {
            dark,
            accent,
            bg,
            panel,
            rail,
            text: fg,
            muted: fg.alpha(0.62),
            faint: fg.alpha(0.36),
            border: fg.alpha(if dark { 0.09 } else { 0.08 }),
            hover: fg.alpha(if dark { 0.06 } else { 0.05 }),
            selected: accent.alpha(if dark { 0.22 } else { 0.14 }),
            code_bg: fg.alpha(if dark { 0.07 } else { 0.05 }),
            spoiler: hex(if dark { "#45454c" } else { "#2b2a28" }).expect("valid"),
            danger: hex("#d9534f").expect("valid"),
            kit,
            body,
            mono,
        }
    }

    pub fn live_style(&self) -> live::Style {
        live::Style {
            muted: self.muted,
            faint: self.faint,
            accent: self.accent,
            code_bg: self.code_bg,
            quote_bar: self.accent.alpha(0.55),
            body_size: BODY_SIZE,
        }
    }

    pub fn ui(&self) -> TextStyle {
        TextStyle::new(13.0, 420.0).lh(18.0)
    }

    pub fn ui_medium(&self) -> TextStyle {
        TextStyle::new(13.0, 560.0).lh(18.0)
    }

    pub fn small(&self) -> TextStyle {
        TextStyle::new(11.5, 450.0).lh(15.0)
    }

    pub fn caps(&self) -> TextStyle {
        TextStyle::new(10.5, 620.0).lh(14.0).tracking(0.6)
    }

    pub fn title(&self) -> TextStyle {
        TextStyle::new(30.0, 700.0).lh(38.0).tracking(-0.4)
    }
}

/// A stable pleasant colour for a workspace badge, from its name.
pub fn badge_color(name: &str, dark: bool) -> Color {
    let h = name
        .bytes()
        .fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    let hue = (h % 360) as f32;
    rune::oklch(if dark { 0.62 } else { 0.66 }, 0.11, hue)
}
