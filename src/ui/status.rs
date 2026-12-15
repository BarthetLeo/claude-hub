//! Textes et dessin des barres d'état (globale et sous chaque terminal).

use egui::{Align2, FontId, Rect, Ui};

use super::shapes::{self, SessionIcon};
use crate::terminal::ProcState;
use crate::theme::Palette;

/// Hauteur des barres d'état (px).
pub const BAR_HEIGHT: f32 = 22.0;
/// Taille du texte des barres d'état (px).
pub const BAR_TEXT: f32 = 12.0;

fn plural(n: usize, word: &str) -> String {
    if n > 1 { format!("{n} {word}s") } else { format!("{n} {word}") }
}

/// Résumé de la barre globale.
pub fn global_summary(total: usize, running: usize, waiting: usize) -> String {
    if total == 0 {
        return "Aucune session".to_owned();
    }
    let mut s = format!("{} · {running} en cours", plural(total, "session"));
    match waiting {
        0 => {}
        1 => s.push_str(" · 1 attend une permission"),
        n => s.push_str(&format!(" · {n} attendent une permission")),
    }
    s
}

/// État d'une session, en toutes lettres.
pub fn session_line(state: ProcState) -> String {
    match state {
        ProcState::Running => "En cours".to_owned(),
        ProcState::Exited(Some(code)) => format!("Arrêtée (code {code})"),
        ProcState::Exited(None) => "Arrêtée".to_owned(),
    }
}

/// Dessine la barre sous un terminal : icône d'état, état, puis `detail` à droite.
pub fn session_bar(ui: &Ui, rect: Rect, state: ProcState, icon: SessionIcon, detail: &str, palette: &Palette) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, palette.panel);
    painter.hline(rect.x_range(), rect.top(), egui::Stroke::new(1.0, palette.border));
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 12.0, rect.center().y),
        egui::vec2(10.0, 10.0),
    );
    shapes::paint(&painter, icon_rect, icon, palette);
    let font = FontId::proportional(BAR_TEXT);
    painter.text(
        egui::pos2(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        if matches!(state, ProcState::Exited(_)) { session_line(state) } else { icon.label() },
        font.clone(),
        palette.text,
    );
    painter.text(
        egui::pos2(rect.right() - 8.0, rect.center().y),
        Align2::RIGHT_CENTER,
        detail,
        font,
        palette.text_muted,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::ProcState;

    #[test]
    fn summary_text() {
        assert_eq!(global_summary(0, 0, 0), "Aucune session");
        assert_eq!(global_summary(1, 1, 0), "1 session · 1 en cours");
        assert_eq!(global_summary(3, 2, 0), "3 sessions · 2 en cours");
    }

    #[test]
    fn summary_mentions_waiting() {
        assert_eq!(global_summary(3, 3, 1), "3 sessions · 3 en cours · 1 attend une permission");
        assert_eq!(global_summary(3, 3, 2), "3 sessions · 3 en cours · 2 attendent une permission");
    }

    #[test]
    fn session_line_text() {
        assert_eq!(session_line(ProcState::Running), "En cours");
        assert_eq!(session_line(ProcState::Exited(Some(1))), "Arrêtée (code 1)");
        assert_eq!(session_line(ProcState::Exited(None)), "Arrêtée");
    }
}
