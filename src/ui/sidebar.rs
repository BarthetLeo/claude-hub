//! Barre latérale : sessions groupées par compte, dépliée ou repliée en icônes.

use egui::{Color32, RichText, Sense, Ui};

use super::shapes::{self, SessionIcon};
use crate::session::{SessionId, Sessions};
use crate::theme::Palette;

/// Largeur dépliée (px).
pub const WIDTH: f32 = 220.0;
/// Largeur repliée (px).
pub const WIDTH_COLLAPSED: f32 = 44.0;
/// Hauteur d'une ligne cliquable (px).
const ROW_HEIGHT: f32 = 24.0;

/// Titre de section : capitales, 11,5 px, couleur atténuée.
pub fn section_title(ui: &mut Ui, text: &str, palette: &Palette) {
    ui.label(RichText::new(text.to_uppercase()).size(11.5).color(palette.text_muted));
}

/// Action sur une ligne de session.
#[derive(PartialEq, Eq)]
enum RowAction {
    None,
    Select,
    Close,
    Transfer,
}

/// Une ligne de session (clic : afficher ; ✕ au survol ou clic droit : fermer).
fn session_row(
    ui: &mut Ui,
    name: &str,
    icon: SessionIcon,
    active: bool,
    collapsed: bool,
    tooltip: &str,
    palette: &Palette,
) -> RowAction {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, ROW_HEIGHT), Sense::click());
    let mut action = RowAction::None;
    // Bouton ✕ (visible au survol ou sur la session active), dessiné par-dessus la ligne.
    let close_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 12.0, rect.center().y), egui::vec2(18.0, 18.0));
    let show_close = !collapsed && (active || ui.rect_contains_pointer(rect));
    if show_close {
        let close = ui.interact(close_rect, response.id.with("close"), Sense::click()).on_hover_text("Fermer la session");
        if close.clicked() {
            action = RowAction::Close;
        }
    }
    let painter = ui.painter_at(rect);
    if active {
        painter.rect_filled(rect, 4.0, palette.panel_hover);
    } else if response.hovered() {
        painter.rect_filled(rect, 4.0, palette.panel_hover.gamma_multiply(0.6));
    }
    if response.has_focus() {
        painter.rect_stroke(rect, 4.0, egui::Stroke::new(2.0, palette.accent), egui::StrokeKind::Inside);
    }
    let icon_x = if collapsed { rect.center().x } else { rect.left() + 14.0 };
    let icon_rect = egui::Rect::from_center_size(egui::pos2(icon_x, rect.center().y), egui::vec2(10.0, 10.0));
    shapes::paint(&painter, icon_rect, icon, palette);
    if !collapsed {
        painter.text(
            egui::pos2(rect.left() + 28.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            egui::FontId::proportional(13.5),
            palette.text,
        );
    }
    if show_close {
        let hovered = ui.rect_contains_pointer(close_rect);
        if hovered {
            painter.rect_filled(close_rect, 3.0, palette.border);
        }
        let c = close_rect.center();
        let d = 4.0;
        let stroke = egui::Stroke::new(1.5, if hovered { palette.text } else { palette.text_muted });
        painter.line_segment([c - egui::vec2(d, d), c + egui::vec2(d, d)], stroke);
        painter.line_segment([c + egui::vec2(-d, d), c + egui::vec2(d, -d)], stroke);
    }
    let response = response.on_hover_text(tooltip);
    response.context_menu(|ui| {
        if ui.button("Continuer sur un autre compte…").clicked() {
            action = RowAction::Transfer;
            ui.close();
        }
        if ui.button("Fermer la session").clicked() {
            action = RowAction::Close;
            ui.close();
        }
    });
    if action == RowAction::None && response.clicked() {
        action = RowAction::Select;
    }
    action
}

/// Groupe de sessions affiché sous un en-tête (compte ou « Sessions »).
pub struct Group<'a> {
    pub title: String,
    pub color: Option<Color32>,
    pub sessions: Vec<SessionId>,
    pub label: &'a str,
    /// Compte du groupe (menu « Configurer… »).
    pub account_id: Option<String>,
    /// Connexion du compte.
    pub auth: crate::auth::AuthState,
    /// Usage connu du compte et texte d'infobulle.
    pub usage: Option<(crate::usage::StoredUsage, String)>,
}

/// Deux mini-barres (5 h, 7 j) sous l'en-tête d'un compte.
fn usage_bars(ui: &mut Ui, usage: &crate::usage::StoredUsage, tooltip: &str, palette: &Palette) {
    let now = super::context_panel::now_unix();
    let windows = [("5h", usage.five_hour), ("7j", usage.seven_day)];
    let live: Vec<(&str, f32)> = windows
        .iter()
        .filter_map(|(l, w)| w.and_then(|w| crate::usage::live(&w, now)).map(|w| (*l, w.used_pct)))
        .collect();
    if live.is_empty() {
        return;
    }
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 12.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let w = (rect.width() - 8.0) / live.len() as f32;
    for (i, (label, pct)) in live.iter().enumerate() {
        let x = rect.left() + 4.0 + i as f32 * w;
        painter.text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, *label, egui::FontId::proportional(9.5), palette.text_muted);
        let track = egui::Rect::from_min_max(egui::pos2(x + 18.0, rect.center().y - 2.0), egui::pos2(x + w - 6.0, rect.center().y + 2.0));
        painter.rect_filled(track, 2.0, palette.border);
        let fill = egui::Rect::from_min_max(track.min, egui::pos2(track.left() + track.width() * (pct / 100.0).clamp(0.0, 1.0), track.bottom()));
        let color = if *pct >= 90.0 { palette.danger } else if *pct >= 70.0 { super::shapes::AMBER } else { palette.accent };
        painter.rect_filled(fill, 2.0, color);
    }
    response.on_hover_text(tooltip);
}

/// Ce que l'utilisateur a demandé dans la barre latérale.
#[derive(Default)]
pub struct SidebarOutput {
    pub clicked: Option<SessionId>,
    /// « ✕ » ou menu « Fermer » d'une session.
    pub close: Option<SessionId>,
    /// « + » d'un compte : nouvelle session sur ce compte.
    pub new_session: Option<String>,
    /// « Se connecter » d'un compte.
    pub login: Option<String>,
    /// « Plugins et skills… » d'un compte.
    pub plugins: Option<String>,
    /// « Continuer sur un autre compte » d'une session.
    pub transfer: Option<SessionId>,
    pub configure: Option<String>,
}

/// Dessine la barre latérale.
pub fn show(
    ui: &mut Ui,
    collapsed: bool,
    groups: &[Group<'_>],
    sessions: &Sessions,
    active: Option<SessionId>,
    palette: &Palette,
) -> SidebarOutput {
    let mut out = SidebarOutput::default();
    ui.add_space(6.0);
    for group in groups {
        if collapsed {
            if let Some(c) = group.color {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 20.0), Sense::hover());
                let sq = egui::Rect::from_center_size(rect.center(), egui::vec2(16.0, 16.0));
                ui.painter().rect_filled(sq, 3.0, c);
                let initial = group.title.chars().next().unwrap_or('?').to_uppercase().to_string();
                ui.painter().text(sq.center(), egui::Align2::CENTER_CENTER, initial, egui::FontId::proportional(11.0), Color32::BLACK);
            }
        } else {
            let header = ui.horizontal(|ui| {
                if let Some(c) = group.color {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, c);
                }
                section_title(ui, &group.title, palette);
                if let Some(id) = &group.account_id {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let plus = ui.small_button("+").on_hover_text(format!("Nouvelle session sur {}", group.title));
                        if plus.clicked() {
                            out.new_session = Some(id.clone());
                        }
                    });
                }
            });
            if let Some(id) = &group.account_id {
                header.response.interact(Sense::click()).context_menu(|ui| {
                    if ui.button("Se connecter…").clicked() {
                        out.login = Some(id.clone());
                        ui.close();
                    }
                    if ui.button("Plugins et skills…").clicked() {
                        out.plugins = Some(id.clone());
                        ui.close();
                    }
                    if ui.button("Configurer…").clicked() {
                        out.configure = Some(id.clone());
                        ui.close();
                    }
                });
                if group.auth == crate::auth::AuthState::LoggedOut {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("non connecté").size(11.5).color(palette.danger));
                        if ui.small_button("Se connecter").clicked() {
                            out.login = Some(id.clone());
                        }
                    });
                }
            }
            if let Some((u, tip)) = &group.usage {
                usage_bars(ui, u, tip, palette);
            }
        }
        for &id in &group.sessions {
            let Some(s) = sessions.get(id) else { continue };
            let icon = SessionIcon::for_session(s.terminal.state(), &s.insights());
            let tooltip = format!("{} · {} · {}", group.label, s.name, icon.label());
            match session_row(ui, &s.name, icon, active == Some(id), collapsed, &tooltip, palette) {
                RowAction::Select => out.clicked = Some(id),
                RowAction::Close => out.close = Some(id),
                RowAction::Transfer => out.transfer = Some(id),
                RowAction::None => {}
            }
        }
        ui.add_space(8.0);
    }
    out
}
