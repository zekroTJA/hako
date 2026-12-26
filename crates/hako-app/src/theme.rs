//! Colours and type for the app: a calm paper-like light theme and a soft dark one, both
//! derived from the user's accent colour through `rune-kit`'s palette.

use rune::color::hex;
use rune::{Color, TextStyle};
use rune_kit::{Kit, PaletteSeed};

use crate::config::{Config, ThemeMode};
use hako_lib::theme::{self as palette, Syntax};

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
        let accent = hex(&cfg.accent).unwrap_or_else(|| color(palette::DEFAULT_ACCENT));
        let p = if dark { &palette::DARK } else { &palette::LIGHT };
        let (bg, fg) = (color(p.bg), color(p.text));
        let mut kit = Kit::from_palette(PaletteSeed { bg, fg, accent });
        kit.c.border_focus = accent;
        let body = TextStyle::new(BODY_SIZE, 400.0).lh(BODY_SIZE * 1.65);
        let mono = TextStyle {
            family: rune::Family::Mono,
            ..TextStyle::new(14.0, 400.0).lh(14.0 * 1.6)
        };
        Theme {
            dark,
            accent,
            bg,
            panel: color(p.panel),
            rail: color(p.rail),
            text: fg,
            muted: fg.alpha(palette::MUTED),
            faint: fg.alpha(palette::FAINT),
            border: fg.alpha(p.border),
            hover: fg.alpha(p.hover),
            selected: accent.alpha(p.selected),
            code_bg: fg.alpha(p.code_bg),
            spoiler: color(p.spoiler),
            danger: color("#d9534f"),
            kit,
            body,
            mono,
        }
    }

    /// The colour of a token in highlighted code.
    pub fn syntax(&self, kind: Syntax) -> Color {
        let p = if self.dark { &palette::DARK } else { &palette::LIGHT };
        color(p.syntax(kind))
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
    let (l, c) = palette::badge_tone(dark);
    rune::oklch(l, c, palette::badge_hue(name) as f32)
}

fn color(s: &str) -> Color {
    hex(s).expect("a valid colour")
}
