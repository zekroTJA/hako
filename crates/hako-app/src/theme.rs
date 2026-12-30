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
    /// The note's text, in the size the user picked (`Config::text_size`).
    pub body: TextStyle,
    /// The same in the raw editor.
    pub mono: TextStyle,
    /// Longer text that isn't a note's, such as the chat's: always in the default size.
    pub prose: TextStyle,
    /// How much larger than by default the note's text is.
    pub scale: f32,
}

pub const BODY_SIZE: f32 = 15.5;
const MONO_SIZE: f32 = 14.0;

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
        let size = cfg.text_size();
        let scale = size / BODY_SIZE;
        let prose = |size: f32| TextStyle::new(size, 400.0).lh(size * 1.65);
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
            body: prose(size),
            mono: mono(MONO_SIZE * scale),
            prose: prose(BODY_SIZE),
            scale,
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

    /// Codes in the dialogs' fields.
    pub fn code(&self) -> TextStyle {
        mono(MONO_SIZE)
    }

    /// The note's title, which grows with its text.
    pub fn title(&self) -> TextStyle {
        TextStyle::new(30.0 * self.scale, 700.0)
            .lh(38.0 * self.scale)
            .tracking(-0.4 * self.scale)
    }
}

fn mono(size: f32) -> TextStyle {
    TextStyle {
        family: rune::Family::Mono,
        ..TextStyle::new(size, 400.0).lh(size * 1.6)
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
