//! Semantic colours and text styles for the launcher's interface.

use rune::Color;
use rune::tok::TextStyle;

fn color(value: &str) -> Color {
    rune::hex(value).unwrap_or(Color::WHITE)
}

pub const HERO: TextStyle = TextStyle::new(26.0, 700.0).tracking(-0.3);
pub const H1: TextStyle = TextStyle::new(20.0, 680.0).tracking(-0.2);
pub const H2: TextStyle = TextStyle::new(15.0, 650.0);
pub const BODY: TextStyle = TextStyle::new(13.0, 450.0);
pub const SMALL: TextStyle = TextStyle::new(12.0, 450.0);
pub const TINY: TextStyle = TextStyle::new(11.0, 500.0);
pub const MONO: TextStyle = TextStyle::new(12.0, 450.0).mono();
pub const MONO_SMALL: TextStyle = TextStyle::new(11.0, 450.0).mono();
pub const SPEED: TextStyle = TextStyle::new(46.0, 700.0).tracking(-0.8);

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color,
    pub bg_deep: Color,
    pub card: Color,
    pub card_border: Color,
    pub card_border_strong: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub separator: Color,
    pub control_track: Color,
    pub control_off: Color,
    pub knob: Color,
    pub hover: Color,
    pub press: Color,
    pub accent: Color,
    pub accent_alt: Color,
    pub accent_hover: Color,
    pub accent_press: Color,
    pub accent_text: Color,
    pub on_accent: Color,
    pub good: Color,
    pub warn: Color,
    pub danger: Color,
}

impl Theme {
    pub fn current(dark: bool) -> Self {
        if dark {
            Self::dark_theme()
        } else {
            Self::light_theme()
        }
    }

    fn dark_theme() -> Self {
        let accent = color("#6C8CFF");
        Self {
            dark: true,
            bg: color("#0B0F17"),
            bg_deep: color("#070A10"),
            card: color("#121822"),
            card_border: color("#222C3C"),
            card_border_strong: color("#32405A"),
            text: color("#E8EDF7"),
            text_secondary: color("#93A0B8"),
            text_muted: color("#64718A"),
            separator: color("#1D2635"),
            control_track: color("#182130"),
            control_off: color("#2E3A4F"),
            knob: color("#FFFFFF"),
            hover: color("#1B2433"),
            press: color("#222D40"),
            accent,
            accent_alt: color("#9A7BFF"),
            accent_hover: color("#809CFF"),
            accent_press: color("#5878F0"),
            accent_text: color("#A3B5FF"),
            on_accent: color("#FFFFFF"),
            good: color("#4ADE80"),
            warn: color("#FBBF24"),
            danger: color("#F87171"),
        }
    }

    fn light_theme() -> Self {
        let accent = color("#4F6EF7");
        Self {
            dark: false,
            bg: color("#F4F6FB"),
            bg_deep: color("#E9EDF5"),
            card: color("#FFFFFF"),
            card_border: color("#DCE3EF"),
            card_border_strong: color("#C4CFE0"),
            text: color("#131A26"),
            text_secondary: color("#5C6A80"),
            text_muted: color("#8794A8"),
            separator: color("#E4E9F2"),
            control_track: color("#EEF2F8"),
            control_off: color("#CBD5E4"),
            knob: color("#FFFFFF"),
            hover: color("#EEF2F9"),
            press: color("#E2E8F2"),
            accent,
            accent_alt: color("#7C5CFC"),
            accent_hover: color("#3F5EEC"),
            accent_press: color("#3450D6"),
            accent_text: color("#3B57E0"),
            on_accent: color("#FFFFFF"),
            good: color("#16A34A"),
            warn: color("#D97706"),
            danger: color("#DC2626"),
        }
    }
}
