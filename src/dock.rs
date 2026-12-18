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

/// Hauteur du bandeau au-dessus du terminal d'une session Claude (px).
const DIFF_STRIP: f32 = 24.0;

/// Le panneau diff de Claude Code est ouvert : « /diff to close » dans le haut de l'écran.
fn diff_panel_open(terminal: &crate::terminal::Terminal) -> bool {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line};
    let term = terminal.term().lock();
    let grid = term.grid();
    let lines = grid.screen_lines().min(4);
    let cols = grid.columns();
    (0..lines).any(|l| {
        let row = &grid[Line(l as i32)];
        let text: String = (0..cols).map(|c| row[Column(c)].c).collect();
        text.contains("/diff to close")
    })
}

/// Nom de la session dans le bandeau du haut : texte + bouton « Renommer », ou champ de saisie
/// pendant le renommage (Entrée ou clic ailleurs : valider ; Échap : annuler).
/// Renvoie le nom saisi quand il est validé.
fn name_strip(
    ui: &mut Ui,
    rect: Rect,
    tab: SessionId,
    name: &str,
    renaming: &mut Option<(SessionId, String)>,
    palette: &Palette,
) -> Option<String> {
    let edit_id = Id::unique(("rename", tab.0));
    match renaming {
        Some((id, text)) if *id == tab => {
            let edit = egui::TextEdit::singleline(text)
                .id(edit_id)
                .char_limit(crate::session::NAME_MAX)
                .font(egui::FontId::proportional(12.5))
                .hint_text("Nom de la session");
            let resp = ui.put(rect, edit);
            if ui.memory(|m| m.focused().is_none()) && !resp.lost_focus() {
                resp.request_focus();
            }
            let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let clicked_away = ui.input(|i| i.pointer.any_click()) && !resp.hovered();
            if resp.lost_focus() || clicked_away {
                let text = std::mem::take(text);
                *renaming = None;
                if escape {
                    ui.memory_mut(|m| m.request_focus(Id::unique(("terminal", tab.0))));
                    return None;
                }
                return Some(text);
            }
            None
        }
        _ => {
            let button_w = 74.0_f32.min(rect.width());
            let font = egui::FontId::proportional(12.5);
            let text_w = ui.fonts_mut(|f| f.layout_no_wrap(name.to_owned(), font.clone(), palette.text).size().x);
            let label_w = text_w.min((rect.width() - button_w - 8.0).max(0.0)) + 2.0;
            let row = ui.scope_builder(UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let label = ui
                    .add_sized(
                        [label_w, rect.height()],
                        egui::Label::new(egui::RichText::new(name).strong().font(font).color(palette.text))
                            .truncate()
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_text("Double-clic pour renommer");
                let button = ui
                    .add_sized([button_w, rect.height()], egui::Button::new(egui::RichText::new("Renommer").size(11.5)))
                    .on_hover_text("Renommer cette session (le nom est gardé, même après redémarrage)");
                (label, button)
            });
            let (label, button) = row.inner;
            if button.clicked() || label.double_clicked() {
                *renaming = Some((tab, name.to_owned()));
                // Nom entièrement sélectionné : la saisie le remplace directement.
                let mut state = egui::text_edit::TextEditState::load(ui.ctx(), edit_id).unwrap_or_default();
                state.cursor.set_char_range(Some(egui::text::CCursorRange::select_all_str(name)));
                state.store(ui.ctx(), edit_id);
                ui.memory_mut(|m| m.request_focus(edit_id));
                ui.ctx().request_repaint();
            }
            None
        }
    }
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
    /// Renommage en cours (session, texte saisi).
    pub renaming: &'a mut Option<(SessionId, String)>,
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
        // Bandeau au-dessus du terminal : nom (renommable) à gauche ; pour une session Claude,
        // bouton du panneau diff sur la moitié droite.
        let claude = session.account_id.is_some();
        let term_top = (full.top() + DIFF_STRIP).min(term_bottom);
        let strip = Rect::from_min_max(full.min, egui::pos2(full.right(), term_top));
        ui.painter().rect_filled(strip, 0.0, palette.panel);
        let name_right = if claude { strip.center().x - 8.0 } else { strip.right() - 8.0 };
        let name_rect = Rect::from_min_max(egui::pos2(strip.left() + 8.0, strip.top() + 2.0), egui::pos2(name_right, strip.bottom() - 2.0));
        if let Some(new_name) = name_strip(ui, name_rect, *tab, &session.name, self.renaming, palette) {
            let id = *tab;
            if let Some(name) = crate::session::normalize_name(&new_name) {
                session.name = name;
                session.renamed = true;
            }
            ui.memory_mut(|m| m.request_focus(Id::unique(("terminal", id.0))));
            ui.ctx().request_repaint();
        }
        if claude {
            let open = diff_panel_open(&session.terminal);
            let label = if open { "Masquer les modifications (/diff)" } else { "Afficher les modifications (/diff)" };
            let running = session.terminal.state() == crate::terminal::ProcState::Running;
            let w = 230.0_f32.min(strip.width() / 2.0 - 8.0).max(40.0);
            let center = egui::pos2(strip.center().x + strip.width() / 4.0, strip.center().y);
            let rect = Rect::from_center_size(center, egui::vec2(w, strip.height() - 4.0));
            let clicked = ui
                .add_enabled_ui(running, |ui| {
                    ui.put(rect, egui::Button::new(egui::RichText::new(label).size(11.5)))
                        .on_hover_text("Ouvre ou ferme le panneau des fichiers modifiés de Claude Code (commande /diff).\nLargeur : Ctrl+X puis ← / →.\nÀ utiliser prompt vide : « /diff » s'ajoute au texte en cours.")
                })
                .inner
                .clicked();
            if clicked {
                session.terminal.write(&b"/diff\r"[..]);
                ui.memory_mut(|m| m.request_focus(Id::unique(("terminal", tab.0))));
            }
        }
        let term_rect = Rect::from_min_max(egui::pos2(full.left(), term_top), egui::pos2(full.right(), term_bottom));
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

    #[test]
    fn detects_open_diff_panel_at_top_of_screen() {
        use crate::terminal::{GridSize, SpawnSpec, Terminal};
        let spawn = |text: &str| {
            let spec = SpawnSpec {
                program: std::path::PathBuf::from(r"C:\Windows\System32\cmd.exe"),
                args: vec!["/k".into(), format!("cls & echo {text}")],
                cwd: std::env::temp_dir(),
                env: std::collections::HashMap::new(),
            };
            Terminal::spawn(&spec, GridSize { cols: 80, lines: 24, cell_w: 8, cell_h: 16 }, || {}).unwrap()
        };
        let wait = |t: &Terminal| {
            let start = std::time::Instant::now();
            while start.elapsed() < std::time::Duration::from_secs(5) {
                if diff_panel_open(t) {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            false
        };
        assert!(wait(&spawn("1 file changed    /diff to close")));
        let closed = spawn("rien a voir");
        std::thread::sleep(std::time::Duration::from_millis(800));
        assert!(!diff_panel_open(&closed));
    }
}
