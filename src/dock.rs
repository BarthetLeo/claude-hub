//! Onglets de sessions avec egui_dock (une session = un onglet).

use std::collections::HashMap;

use egui::{Color32, Id, Rect, Ui, UiBuilder, WidgetText};
use egui_dock::TabViewer;
use egui_dock::tab_viewer::OnCloseResponse;

use crate::session::{SessionId, Sessions};
use crate::terminal::view::TerminalView;
use crate::theme::Palette;
use crate::insights::Insights;
use crate::ui::shapes::SessionIcon;
use crate::ui::status;

/// Texte de droite de la barre d'une session : modèle · contexte · dossier.
fn bar_detail(ins: &Insights, cwd: &std::path::Path) -> String {
    let mut parts = Vec::new();
    if let Some(m) = &ins.status.model {
        parts.push(m.clone());
    }
    if let Some(c) = ins.status.context_pct {
        parts.push(format!("ctx {c:.0} %"));
    }
    parts.push(cwd.display().to_string());
    parts.join(" · ")
}

/// Onglet suivant / précédent dans `order` (boucle), à partir de `current`.
pub fn cycle_tab(order: &[SessionId], current: Option<SessionId>, forward: bool) -> Option<SessionId> {
    if order.is_empty() {
        return None;
    }
    let Some(pos) = current.and_then(|c| order.iter().position(|&x| x == c)) else {
        return order.first().copied();
    };
    let n = order.len();
    let next = if forward { (pos + 1) % n } else { (pos + n - 1) % n };
    Some(order[next])
}

/// Affiche chaque session dans son onglet.
pub struct HubTabViewer<'a> {
    pub sessions: &'a mut Sessions,
    pub palette: &'a Palette,
    /// Couleur de chaque compte (id → couleur), pour le liseré.
    pub account_colors: &'a HashMap<String, Color32>,
    /// Session dont la fermeture attend une confirmation.
    pub pending_close: &'a mut Option<SessionId>,
    /// Le bouton « + » a été cliqué.
    pub request_new: &'a mut bool,
    /// « Joindre » cliqué sous ce terminal.
    pub attach_request: &'a mut Option<SessionId>,
    /// « Changer de compte » cliqué sous ce terminal.
    pub transfer_request: &'a mut Option<SessionId>,
    /// Plus d'un compte configuré : le bouton « Changer de compte » a un sens.
    pub several_accounts: bool,
    /// Lecteurs de transcript des sous-agents (par session, par agent).
    pub agent_readers: &'a mut HashMap<SessionId, HashMap<String, crate::transcript::StepReader>>,
}

impl HubTabViewer<'_> {
    fn account_color(&self, tab: SessionId) -> Option<Color32> {
        let account = self.sessions.get(tab)?.account_id.as_ref()?;
        self.account_colors.get(account).copied()
    }
}

impl TabViewer for HubTabViewer<'_> {
    type Tab = SessionId;

    fn id(&mut self, tab: &mut SessionId) -> Id {
        Id::unique(("session", tab.0))
    }

    fn title(&mut self, tab: &mut SessionId) -> WidgetText {
        self.sessions.get(*tab).map_or_else(|| "?".into(), |s| s.name.clone().into())
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut SessionId) {
        let color = self.account_color(*tab);
        let palette = self.palette;
        let Some(session) = self.sessions.get_mut(*tab) else { return };
        let full = ui.available_rect_before_wrap();
        let bar_top = (full.bottom() - status::BAR_HEIGHT).max(full.top());
        let ins = session.insights();
        // Avec des sous-agents : terminal principal en haut, leurs panneaux en dessous.
        let term_bottom = if ins.subagents.is_empty() {
            bar_top
        } else {
            let h = bar_top - full.top();
            (full.top() + (h * 0.55).max(160.0)).min(bar_top)
        };
        let term_rect = Rect::from_min_max(full.min, egui::pos2(full.right(), term_bottom));
        let bar_rect = Rect::from_min_max(egui::pos2(full.left(), bar_top), full.max);
        ui.scope_builder(UiBuilder::new().max_rect(term_rect), |ui| {
            TerminalView::new(&mut session.terminal, palette, color)
                .id(Id::unique(("terminal", tab.0)))
                .show(ui);
        });
        if !ins.subagents.is_empty() {
            let agents_rect = Rect::from_min_max(egui::pos2(full.left(), term_bottom + 4.0), egui::pos2(full.right(), bar_top - 2.0));
            let readers = self.agent_readers.entry(*tab).or_default();
            crate::ui::agents_grid::show(ui, agents_rect, &ins, readers, palette);
        }
        let icon = SessionIcon::for_session(session.terminal.state(), &ins);
        let detail = bar_detail(&ins, &session.cwd);
        let button_w = 64.0;
        let text_rect = Rect::from_min_max(bar_rect.min, egui::pos2(bar_rect.right() - button_w, bar_rect.bottom()));
        ui.painter().rect_filled(bar_rect, 0.0, palette.panel);
        status::session_bar(ui, text_rect, session.terminal.state(), icon, &detail, palette);
        let button_rect = Rect::from_min_max(egui::pos2(bar_rect.right() - button_w + 4.0, bar_rect.top() + 2.0), bar_rect.max - egui::vec2(4.0, 2.0));
        let joined = ui
            .put(button_rect, egui::Button::new(egui::RichText::new("Joindre").size(11.5)))
            .on_hover_text("Insérer des fichiers (@chemin) dans le prompt")
            .clicked();
        if joined {
            *self.attach_request = Some(*tab);
        }
        // « Changer de compte » juste après l'état, en bas à gauche.
        if self.several_accounts && session.account_id.is_some() {
            let state_text = if matches!(session.terminal.state(), crate::terminal::ProcState::Exited(_)) {
                status::session_line(session.terminal.state())
            } else {
                icon.label()
            };
            let text_w = ui.fonts_mut(|f| {
                f.layout_no_wrap(state_text, egui::FontId::proportional(status::BAR_TEXT), Color32::WHITE).size().x
            });
            let left = bar_rect.left() + 24.0 + text_w + 10.0;
            let switch_rect = Rect::from_min_size(egui::pos2(left, bar_rect.top() + 2.0), egui::vec2(118.0, bar_rect.height() - 4.0));
            let switch = ui
                .put(switch_rect, egui::Button::new(egui::RichText::new("Changer de compte").size(11.5)))
                .on_hover_text("Reprendre cette conversation sur un autre de tes comptes");
            if switch.clicked() {
                *self.transfer_request = Some(*tab);
            }
        }
    }

    fn on_close(&mut self, tab: &mut SessionId) -> OnCloseResponse {
        match self.sessions.get(*tab) {
            Some(s) if s.is_running() => {
                *self.pending_close = Some(*tab);
                OnCloseResponse::Ignore
            }
            _ => {
                self.sessions.remove(*tab);
                OnCloseResponse::Close
            }
        }
    }

    fn on_add(&mut self, _path: egui_dock::NodePath) {
        *self.request_new = true;
    }

    fn scroll_bars(&self, _tab: &SessionId) -> [bool; 2] {
        [false, false]
    }

    fn allowed_in_windows(&self, _tab: &mut SessionId) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_wraps_both_ways() {
        let o = [SessionId(1), SessionId(2), SessionId(3)];
        assert_eq!(cycle_tab(&o, Some(SessionId(3)), true), Some(SessionId(1)));
        assert_eq!(cycle_tab(&o, Some(SessionId(1)), false), Some(SessionId(3)));
        assert_eq!(cycle_tab(&o, None, true), Some(SessionId(1)));
        assert_eq!(cycle_tab(&[], None, true), None);
    }
}
