//! Fenêtre de la palette de commandes (Ctrl+K).

use egui::{Key, RichText, Sense};

use super::history_dialog::move_selection;
use crate::palette::{self, Command, Item};
use crate::theme::Palette;

#[derive(Default)]
pub struct PaletteState {
    pub query: String,
    pub selected: usize,
}

pub enum PaletteAction {
    None,
    Cancel,
    Run(Command),
}

pub fn show(ctx: &egui::Context, st: &mut PaletteState, items: &[Item], palette: &Palette) -> PaletteAction {
    let mut action = PaletteAction::None;
    let response = egui::Modal::new(egui::Id::unique("palette")).show(ctx, |ui| {
        ui.set_width(520.0);
        let edit = ui.add(egui::TextEdit::singleline(&mut st.query).hint_text("Rechercher une action ou une session…").desired_width(f32::INFINITY));
        if ui.memory(|m| m.focused().is_none()) {
            edit.request_focus();
        }
        if edit.changed() {
            st.selected = 0;
        }
        let found = palette::filter(items, &st.query, |i| i.label.as_str());
        let (up, down, enter) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter)));
        if up {
            st.selected = move_selection(st.selected, found.len(), -1);
        }
        if down {
            st.selected = move_selection(st.selected, found.len(), 1);
        }
        st.selected = st.selected.min(found.len().saturating_sub(1));
        ui.separator();
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            if found.is_empty() {
                ui.label(RichText::new("Aucun résultat").color(palette.text_muted));
            }
            for (i, item) in found.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), Sense::click());
                let painter = ui.painter_at(rect);
                if i == st.selected || resp.hovered() {
                    painter.rect_filled(rect, 4.0, palette.panel_hover);
                }
                painter.text(rect.left_center() + egui::vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, &item.label, egui::FontId::proportional(13.5), palette.text);
                painter.text(rect.right_center() - egui::vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER, item.shortcut, egui::FontId::proportional(11.5), palette.text_muted);
                if resp.clicked() {
                    action = PaletteAction::Run(item.command.clone());
                }
            }
        });
        if enter && let Some(item) = found.get(st.selected) {
            action = PaletteAction::Run(item.command.clone());
        }
    });
    if response.should_close() && matches!(action, PaletteAction::None) {
        action = PaletteAction::Cancel;
    }
    action
}
