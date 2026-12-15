//! Dialogue « Historique » : rechercher une session passée et la reprendre.

use std::sync::mpsc::{Receiver, channel};
use std::time::SystemTime;

use egui::{Key, RichText, Sense, Ui};

use crate::account::Account;
use crate::history::{self, Entry};
use crate::theme::{Palette, ThemeMode};

/// Âge lisible d'une session.
pub fn format_age(modified: SystemTime, now: SystemTime) -> String {
    let s = now.duration_since(modified).map_or(0, |d| d.as_secs());
    match s {
        0..60 => "à l'instant".into(),
        60..3600 => format!("il y a {} min", s / 60),
        3600..86_400 => format!("il y a {} h", s / 3600),
        86_400..172_800 => "hier".into(),
        _ => format!("il y a {} j", s / 86_400),
    }
}

/// Nouvel index après un déplacement de `delta` dans une liste de `len` éléments.
pub fn move_selection(current: usize, len: usize, delta: i32) -> usize {
    if len == 0 {
        return 0;
    }
    (current as i64 + i64::from(delta)).clamp(0, len as i64 - 1) as usize
}

/// État du dialogue.
pub struct HistoryState {
    pub query: String,
    pub account_filter: Option<String>,
    pub selected: usize,
    pub entries: Option<Vec<Entry>>,
    pub error: Option<String>,
    loading: Option<Receiver<Vec<Entry>>>,
}

impl HistoryState {
    /// Lance la lecture des transcripts dans un thread.
    pub fn start(
        accounts: Vec<Account>,
        root: std::path::PathBuf,
        cache: std::sync::Arc<std::sync::Mutex<history::Cache>>,
        waker: impl Fn() + Send + 'static,
    ) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            // Le verrou évite deux lectures simultanées si le dialogue est rouvert vite.
            let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
            let _ = tx.send(history::scan_cached(&accounts, &root, &mut cache));
            waker();
        });
        Self { query: String::new(), account_filter: None, selected: 0, entries: None, error: None, loading: Some(rx) }
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.loading
            && let Ok(entries) = rx.try_recv()
        {
            self.entries = Some(entries);
            self.loading = None;
        }
    }

    fn visible(&self) -> Vec<&Entry> {
        self.entries
            .iter()
            .flatten()
            .filter(|e| self.account_filter.as_ref().is_none_or(|a| &e.account_id == a))
            .filter(|e| history::matches(e, &self.query))
            .collect()
    }
}

/// Résultat du dialogue.
pub enum HistoryAction {
    None,
    Cancel,
    Resume(Entry),
}

/// Dessine le dialogue.
pub fn show(ctx: &egui::Context, st: &mut HistoryState, accounts: &[Account], mode: ThemeMode, palette: &Palette) -> HistoryAction {
    st.poll();
    let mut action = HistoryAction::None;
    let response = egui::Modal::new(egui::Id::unique("history")).show(ctx, |ui: &mut Ui| {
        ui.set_width(640.0);
        ui.heading("Historique des sessions");
        ui.horizontal(|ui| {
            let search = ui.add(egui::TextEdit::singleline(&mut st.query).hint_text("Rechercher (titre, dossier)").desired_width(380.0));
            if ui.memory(|m| m.focused().is_none()) {
                search.request_focus();
            }
            if search.changed() {
                st.selected = 0;
            }
            let label = st
                .account_filter
                .as_ref()
                .and_then(|id| accounts.iter().find(|a| &a.id == id))
                .map_or_else(|| "Tous les comptes".to_owned(), |a| a.name.clone());
            egui::ComboBox::from_id_salt("hist_account").selected_text(label).show_ui(ui, |ui| {
                ui.selectable_value(&mut st.account_filter, None, "Tous les comptes");
                for a in accounts {
                    ui.selectable_value(&mut st.account_filter, Some(a.id.clone()), &a.name);
                }
            });
        });
        ui.separator();
        let visible: Vec<Entry> = st.visible().into_iter().cloned().collect();
        let (up, down, enter) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter)));
        if up {
            st.selected = move_selection(st.selected, visible.len(), -1);
        }
        if down {
            st.selected = move_selection(st.selected, visible.len(), 1);
        }
        st.selected = st.selected.min(visible.len().saturating_sub(1));
        egui::ScrollArea::vertical().max_height(380.0).auto_shrink([false, false]).show(ui, |ui| {
            if st.entries.is_none() {
                ui.label(RichText::new("Lecture des sessions…").color(palette.text_muted));
            } else if visible.is_empty() {
                ui.label(RichText::new("Aucune session").color(palette.text_muted));
            }
            let now = SystemTime::now();
            for (i, e) in visible.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), Sense::click());
                let painter = ui.painter_at(rect);
                if i == st.selected {
                    painter.rect_filled(rect, 4.0, palette.panel_hover);
                    if up || down {
                        ui.scroll_to_rect(rect, None);
                    }
                }
                if let Some(a) = accounts.iter().find(|a| a.id == e.account_id) {
                    painter.rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())), 0.0, a.color.color(mode));
                }
                painter.text(rect.min + egui::vec2(10.0, 10.0), egui::Align2::LEFT_CENTER, &e.title, egui::FontId::proportional(13.5), palette.text);
                let sub = format!(
                    "{} · {}",
                    format_age(e.modified, now),
                    e.cwd.as_ref().map_or_else(|| "dossier inconnu".to_owned(), |p| p.display().to_string())
                );
                painter.text(rect.min + egui::vec2(10.0, 28.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(11.5), palette.text_muted);
                if resp.clicked() {
                    st.selected = i;
                }
                if resp.double_clicked() {
                    action = HistoryAction::Resume(e.clone());
                }
            }
        });
        if let Some(err) = &st.error {
            ui.label(RichText::new(err).color(palette.danger));
        }
        ui.horizontal(|ui| {
            if ui.button("Annuler").clicked() {
                action = HistoryAction::Cancel;
            }
            let can = visible.get(st.selected).cloned();
            let clicked = ui.add_enabled(can.is_some(), egui::Button::new("Reprendre ⏎")).clicked();
            if (clicked || enter)
                && let Some(e) = can
            {
                action = HistoryAction::Resume(e);
            }
        });
    });
    if response.should_close() && matches!(action, HistoryAction::None) {
        action = HistoryAction::Cancel;
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn ages_are_relative_and_french() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000_000);
        let ago = |s: u64| now - Duration::from_secs(s);
        assert_eq!(format_age(ago(30), now), "à l'instant");
        assert_eq!(format_age(ago(5 * 60), now), "il y a 5 min");
        assert_eq!(format_age(ago(3 * 3600), now), "il y a 3 h");
        assert_eq!(format_age(ago(30 * 3600), now), "hier");
        assert_eq!(format_age(ago(5 * 86400), now), "il y a 5 j");
    }

    #[test]
    fn selection_moves_within_bounds() {
        assert_eq!(move_selection(0, 3, -1), 0);
        assert_eq!(move_selection(1, 3, 1), 2);
        assert_eq!(move_selection(2, 3, 1), 2);
        assert_eq!(move_selection(5, 0, 1), 0);
    }
}
