//! Police du terminal : Cascadia Mono du système si présente, sinon la mono d'egui.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, FontId};

/// Taille de la police du terminal (px).
pub const TERM_FONT_SIZE: f32 = 13.0;
/// Interligne du terminal.
pub const TERM_LINE_HEIGHT: f32 = 1.2;

const CASCADIA: &str = r"C:\Windows\Fonts\CascadiaMono.ttf";
const FAMILY: &str = "term";

/// Police à utiliser pour les cellules du terminal.
pub fn term_font_id() -> FontId {
    FontId::new(TERM_FONT_SIZE, FontFamily::Name(FAMILY.into()))
}

/// Déclare la famille « term » (à appeler une fois au démarrage).
pub fn install_terminal_font(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut family = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    if let Ok(bytes) = std::fs::read(CASCADIA) {
        fonts.font_data.insert("cascadia".into(), Arc::new(FontData::from_owned(bytes)));
        family.insert(0, "cascadia".into());
    }
    fonts.families.insert(FontFamily::Name(FAMILY.into()), family);
    ctx.set_fonts(fonts);
}
