//! Semantic color palette and glyph set (dark / light / `NO_COLOR` / `--ascii`).

use std::sync::OnceLock;

use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::border;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum ThemeKind {
    #[default]
    Dark,
    Light,
}

pub struct Glyphs {
    pub ascii: bool,
    pub dot_on: &'static str,
    pub dot_off: &'static str,
    pub idle: &'static str,
    pub arrow: &'static str,
    pub bullet: &'static str,
    pub star: &'static str,
    pub gutter: &'static str,
    pub gutter_selected: &'static str,
    pub meter: [char; 4],
    pub meter_empty: char,
    pub bar_full: char,
    pub bar_empty: char,
}

const UNICODE_GLYPHS: Glyphs = Glyphs {
    ascii: false,
    dot_on: "●",
    dot_off: "○",
    idle: "■",
    arrow: "↳",
    bullet: "•",
    star: "★",
    gutter: "▏",
    gutter_selected: "▌",
    meter: ['▂', '▄', '▆', '█'],
    meter_empty: '░',
    bar_full: '█',
    bar_empty: '░',
};

const ASCII_GLYPHS: Glyphs = Glyphs {
    ascii: true,
    dot_on: "*",
    dot_off: "o",
    idle: "-",
    arrow: "->",
    bullet: "-",
    star: "*",
    gutter: " ",
    gutter_selected: ">",
    meter: ['.', ':', '|', '#'],
    meter_empty: ' ',
    bar_full: '#',
    bar_empty: '-',
};

pub struct Theme {
    pub accent: Color,
    pub muted: Color,
    pub ok: Color,
    pub warn: Color,
    pub error: Color,
    pub translation: Color,
    pub info: Color,
    pub special: Color,
    pub selection: Style,
    pub border: border::Set<'static>,
    pub glyphs: &'static Glyphs,
}

static THEME: OnceLock<Theme> = OnceLock::new();

/// Initializes the global theme once at TUI startup; later calls are ignored.
pub fn init(kind: ThemeKind, ascii: bool) {
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    let _ = THEME.set(build(kind, ascii, no_color));
}

pub fn theme() -> &'static Theme {
    THEME.get_or_init(|| build(ThemeKind::Dark, false, false))
}

fn build(kind: ThemeKind, ascii: bool, no_color: bool) -> Theme {
    let border = if ascii {
        border::PLAIN
    } else {
        border::ROUNDED
    };
    let glyphs = if ascii {
        &ASCII_GLYPHS
    } else {
        &UNICODE_GLYPHS
    };
    if no_color {
        return Theme {
            accent: Color::Reset,
            muted: Color::Reset,
            ok: Color::Reset,
            warn: Color::Reset,
            error: Color::Reset,
            translation: Color::Reset,
            info: Color::Reset,
            special: Color::Reset,
            selection: Style::new().add_modifier(Modifier::REVERSED),
            border,
            glyphs,
        };
    }
    let (accent, muted, translation, info, selection_bg) = match kind {
        ThemeKind::Dark => (
            Color::Cyan,
            Color::DarkGray,
            Color::LightYellow,
            Color::Blue,
            Color::DarkGray,
        ),
        ThemeKind::Light => (
            Color::Blue,
            Color::DarkGray,
            Color::Magenta,
            Color::Cyan,
            Color::Gray,
        ),
    };
    Theme {
        accent,
        muted,
        ok: Color::Green,
        warn: if kind == ThemeKind::Dark {
            Color::Yellow
        } else {
            Color::Indexed(130)
        },
        error: Color::Red,
        translation,
        info,
        special: Color::Magenta,
        selection: Style::new().bg(selection_bg).add_modifier(Modifier::BOLD),
        border,
        glyphs,
    }
}

impl Theme {
    pub fn fg(&self, color: Color) -> Style {
        Style::new().fg(color)
    }

    pub fn bold(&self, color: Color) -> Style {
        Style::new().fg(color).add_modifier(Modifier::BOLD)
    }

    pub fn border_style(&self, focused: bool) -> Style {
        self.fg(if focused { self.accent } else { self.muted })
    }

    /// Color for a subtitle source badge.
    pub fn source_color(&self, source: &str) -> Color {
        match source {
            "microphone" => self.ok,
            "chatbox" => self.warn,
            "vrchat_chatbox" => self.special,
            "world" => self.info,
            _ => self.accent,
        }
    }
}
