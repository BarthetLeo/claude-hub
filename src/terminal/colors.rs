//! Conversion des couleurs ANSI d'alacritty_terminal en `Color32`.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use egui::Color32;

use crate::theme::Palette;

fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

fn dim(c: Color32) -> Color32 {
    let f = |v: u8| (f32::from(v) * 0.66) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// Couleur d'un index 0..=255 (16 ANSI, cube 6×6×6, rampe de gris).
fn indexed(i: u8, palette: &Palette) -> Color32 {
    match i {
        0..=15 => palette.ansi[usize::from(i)],
        16..=231 => {
            let i = i - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            Color32::from_rgb(level(i / 36), level((i / 6) % 6), level(i % 6))
        }
        232..=255 => {
            let g = 8 + (i - 232) * 10;
            Color32::from_rgb(g, g, g)
        }
    }
}

fn named(n: NamedColor, palette: &Palette) -> Color32 {
    use NamedColor as N;
    match n {
        N::Foreground | N::BrightForeground | N::Cursor => palette.text,
        N::Background => palette.bg,
        N::DimForeground => palette.text_muted,
        N::DimBlack => dim(palette.ansi[0]),
        N::DimRed => dim(palette.ansi[1]),
        N::DimGreen => dim(palette.ansi[2]),
        N::DimYellow => dim(palette.ansi[3]),
        N::DimBlue => dim(palette.ansi[4]),
        N::DimMagenta => dim(palette.ansi[5]),
        N::DimCyan => dim(palette.ansi[6]),
        N::DimWhite => dim(palette.ansi[7]),
        other => palette.ansi[(other as usize).min(15)],
    }
}

/// Couleur à afficher : surcharge OSC du terminal si présente, sinon palette.
pub fn to_color32(c: Color, term_colors: &Colors, palette: &Palette) -> Color32 {
    match c {
        Color::Spec(c) => rgb(c),
        Color::Indexed(i) => term_colors[usize::from(i)].map_or_else(|| indexed(i, palette), rgb),
        Color::Named(n) => term_colors[n].map_or_else(|| named(n, palette), rgb),
    }
}
/// Thème courant des terminaux (pour répondre aux requêtes de couleur OSC 10/11).
static LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// À appeler quand le thème change.
pub fn set_theme(mode: crate::theme::ThemeMode) {
    LIGHT.store(mode == crate::theme::ThemeMode::Light, std::sync::atomic::Ordering::Relaxed);
}

pub fn current_theme() -> crate::theme::ThemeMode {
    if LIGHT.load(std::sync::atomic::Ordering::Relaxed) {
        crate::theme::ThemeMode::Light
    } else {
        crate::theme::ThemeMode::Dark
    }
}

/// Couleur renvoyée quand un programme demande une couleur au terminal (OSC 4/10/11/12).
/// Claude Code s'en sert pour choisir entre ses thèmes clair et sombre.
pub fn query_reply(index: usize, mode: crate::theme::ThemeMode) -> Option<Rgb> {
    let p = Palette::for_mode(mode);
    let c = match index {
        0..=255 => indexed(index as u8, &p),
        i if i == NamedColor::Foreground as usize || i == NamedColor::Cursor as usize => p.text,
        i if i == NamedColor::Background as usize => p.bg,
        _ => return None,
    };
    Some(Rgb { r: c.r(), g: c.g(), b: c.b() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Palette;
    use alacritty_terminal::term::color::Colors;
    use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
    use egui::Color32;

    #[test]
    fn ansi_red_and_cube() {
        let p = Palette::dark();
        let c = Colors::default();
        assert_ne!(to_color32(Color::Named(NamedColor::Red), &c, &p), p.text);
        assert_eq!(to_color32(Color::Indexed(196), &c, &p), Color32::from_rgb(255, 0, 0));
        assert_eq!(to_color32(Color::Indexed(232), &c, &p), Color32::from_rgb(8, 8, 8));
        assert_eq!(to_color32(Color::Spec(Rgb { r: 1, g: 2, b: 3 }), &c, &p), Color32::from_rgb(1, 2, 3));
    }

    #[test]
    fn defaults_follow_palette() {
        let p = Palette::light();
        let c = Colors::default();
        assert_eq!(to_color32(Color::Named(NamedColor::Foreground), &c, &p), p.text);
        assert_eq!(to_color32(Color::Named(NamedColor::Background), &c, &p), p.bg);
    }

    #[test]
    fn color_queries_answer_with_the_current_theme() {
        use crate::theme::ThemeMode;
        let light = Palette::light();
        let bg = query_reply(NamedColor::Background as usize, ThemeMode::Light).unwrap();
        assert_eq!((bg.r, bg.g, bg.b), (light.bg.r(), light.bg.g(), light.bg.b()));
        let fg = query_reply(NamedColor::Foreground as usize, ThemeMode::Dark).unwrap();
        assert_eq!(fg.r, Palette::dark().text.r());
        assert_eq!(query_reply(1, ThemeMode::Light).unwrap().r, light.ansi[1].r());
        assert!(query_reply(9999, ThemeMode::Light).is_none());
    }

    #[test]
    fn osc_override_wins() {
        let p = Palette::dark();
        let mut c = Colors::default();
        c[NamedColor::Red] = Some(Rgb { r: 9, g: 9, b: 9 });
        assert_eq!(to_color32(Color::Named(NamedColor::Red), &c, &p), Color32::from_rgb(9, 9, 9));
    }
}
