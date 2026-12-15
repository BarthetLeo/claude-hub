//! Jetons de couleur (maquette §4) et application au style egui.

use egui::{Color32, CornerRadius, Stroke, Visuals};
use serde::{Deserialize, Serialize};

/// Thème de l'application.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

/// Jetons de couleur d'un thème.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub panel_hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub danger: Color32,
    /// 16 couleurs ANSI (0-7 normales, 8-15 vives) adaptées au fond.
    pub ansi: [Color32; 16],
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl Palette {
    pub const fn dark() -> Self {
        Self {
            bg: hex(0x1A1A1A),
            panel: hex(0x222222),
            panel_hover: hex(0x2C2C2C),
            border: hex(0x3A3A3A),
            text: hex(0xE6E6E6),
            text_muted: hex(0x8C8C8C),
            accent: hex(0xD97757),
            danger: hex(0xEF4444),
            ansi: [
                hex(0x1A1A1A), hex(0xE06C75), hex(0x98C379), hex(0xE5C07B),
                hex(0x61AFEF), hex(0xC678DD), hex(0x56B6C2), hex(0xD4D4D4),
                hex(0x6B6B6B), hex(0xF07882), hex(0xA8D88A), hex(0xF0CF8A),
                hex(0x7BBEF5), hex(0xD291E8), hex(0x6CCAD6), hex(0xFFFFFF),
            ],
        }
    }

    pub const fn light() -> Self {
        Self {
            bg: hex(0xFAFAF7),
            panel: hex(0xF0EFEA),
            panel_hover: hex(0xE6E4DD),
            border: hex(0xD9D7CF),
            text: hex(0x1F1F1F),
            text_muted: hex(0x6B6B6B),
            accent: hex(0xA9502F),
            danger: hex(0xC62828),
            ansi: [
                hex(0x1F1F1F), hex(0xB3261E), hex(0x2E7D32), hex(0x8A6100),
                hex(0x1F5FA8), hex(0x8E3BA8), hex(0x0F7380), hex(0xD9D7CF),
                hex(0x6B6B6B), hex(0xC62828), hex(0x388E3C), hex(0x9A7414),
                hex(0x2F6FA8), hex(0x7A4FB0), hex(0x00838F), hex(0xFAFAF7),
            ],
        }
    }

    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }
}

fn channel_lin(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(c: Color32) -> f32 {
    0.2126 * channel_lin(c.r()) + 0.7152 * channel_lin(c.g()) + 0.0722 * channel_lin(c.b())
}

/// Rapport de contraste WCAG 2.x entre deux couleurs opaques.
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Applique le thème au contexte egui.
pub fn apply(ctx: &egui::Context, mode: ThemeMode) {
    let p = Palette::for_mode(mode);
    let mut v = match mode {
        ThemeMode::Dark => Visuals::dark(),
        ThemeMode::Light => Visuals::light(),
    };
    v.panel_fill = p.panel;
    v.window_fill = p.panel;
    v.extreme_bg_color = p.bg;
    v.faint_bg_color = p.panel_hover;
    v.override_text_color = Some(p.text);
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.hyperlink_color = p.accent;
    v.error_fg_color = p.danger;
    v.window_stroke = Stroke::new(1.0, p.border);
    let radius = CornerRadius::same(4);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = radius;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.hovered.bg_fill = p.panel_hover;
    v.widgets.hovered.weak_bg_fill = p.panel_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.bg_stroke = Stroke::new(2.0, p.accent);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| s.spacing.item_spacing = egui::vec2(8.0, 4.0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;

    #[test]
    fn text_tokens_meet_wcag_aa() {
        for p in [Palette::dark(), Palette::light()] {
            assert!(contrast_ratio(p.text, p.bg) >= 4.5);
            assert!(contrast_ratio(p.text_muted, p.panel) >= 4.5);
            assert!(contrast_ratio(p.accent, p.bg) >= 4.5);
        }
    }

    #[test]
    fn palette_values_match_mockup() {
        assert_eq!(Palette::dark().bg, Color32::from_rgb(0x1A, 0x1A, 0x1A));
        assert_eq!(Palette::light().accent, Color32::from_rgb(0xA9, 0x50, 0x2F));
    }
}
