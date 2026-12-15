//! Envoi groupé : un même prompt collé puis validé dans plusieurs sessions.

use std::collections::BTreeMap;

use egui::{Key, Modifiers, RichText};

use crate::session::SessionId;
use crate::terminal::input::paste_bytes;
use crate::theme::Palette;

/// Octets envoyés à chaque session : le texte collé, puis Entrée. Vide si rien à envoyer.
pub fn payload(text: &str, bracketed: bool) -> Vec<u8> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let mut out = paste_bytes(text.trim_end(), bracketed);
    out.push(b'\r');
    out
}

/// État du dialogue : texte et sessions cochées.
#[derive(Default)]
pub struct BroadcastState {
    pub text: String,
    pub targets: BTreeMap<u64, bool>,
}

pub enum BroadcastAction {
    None,
    Cancel,
    Send(Vec<SessionId>, String),
}

/// `sessions` : (id, nom) des sessions actives.
pub fn show(ctx: &egui::Context, st: &mut BroadcastState, sessions: &[(SessionId, String)], palette: &Palette) -> BroadcastAction {
    for (id, _) in sessions {
        st.targets.entry(id.0).or_insert(true);
    }
    let mut action = BroadcastAction::None;
    let response = egui::Modal::new(egui::Id::unique("broadcast")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.heading("Envoi groupé");
        ui.label(RichText::new("Le texte est collé puis validé dans chaque session cochée.").color(palette.text_muted));
        ui.add_space(6.0);
        let edit = ui.add(egui::TextEdit::multiline(&mut st.text).desired_rows(4).desired_width(f32::INFINITY));
        if ui.memory(|m| m.focused().is_none()) {
            edit.request_focus();
        }
        ui.add_space(6.0);
        if sessions.is_empty() {
            ui.label(RichText::new("Aucune session active").color(palette.text_muted));
        }
        for (id, name) in sessions {
            if let Some(v) = st.targets.get_mut(&id.0) {
                ui.checkbox(v, name.as_str());
            }
        }
        ui.add_space(8.0);
        let send_key = ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Enter));
        ui.horizontal(|ui| {
            if ui.button("Annuler").clicked() {
                action = BroadcastAction::Cancel;
            }
            if ui.button("Envoyer (Ctrl+Entrée)").clicked() || send_key {
                let ids = sessions.iter().filter(|(id, _)| st.targets.get(&id.0) == Some(&true)).map(|(id, _)| *id).collect();
                action = BroadcastAction::Send(ids, st.text.clone());
            }
        });
    });
    if response.should_close() && matches!(action, BroadcastAction::None) {
        action = BroadcastAction::Cancel;
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_pastes_then_submits() {
        assert_eq!(payload("Lance les tests", true), b"\x1b[200~Lance les tests\x1b[201~\r".to_vec());
        assert_eq!(payload("a\nb", false), b"a\rb\r".to_vec());
        assert!(payload("   ", true).is_empty());
    }
}
