//! Icônes d'état de session, dessinées au `Painter` (pas d'emoji ni de police d'icônes).

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke};

use crate::insights::{Activity, Insights};
use crate::terminal::ProcState;
use crate::theme::Palette;

/// Ambre des sessions en attente (maquette §5).
pub const AMBER: Color32 = Color32::from_rgb(0xE0, 0xA0, 0x30);

/// Forme d'état d'une session (maquette §5) : jamais la couleur seule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionIcon {
    /// ● disque plein : Claude travaille.
    Running,
    /// ▲ triangle ambre (+ compteur) : attend une permission.
    Waiting(u32),
    /// ✓ coche : terminée, pas encore consultée.
    Done,
    /// ○ cercle vide : au prompt.
    Idle,
    /// ■ carré rouge : processus arrêté.
    Stopped,
}

impl From<ProcState> for SessionIcon {
    fn from(s: ProcState) -> Self {
        match s {
            ProcState::Running => Self::Running,
            ProcState::Exited(_) => Self::Stopped,
        }
    }
}

impl SessionIcon {
    /// Icône d'une session : processus arrêté d'abord, puis état Claude Code.
    pub fn for_session(proc: ProcState, ins: &Insights) -> Self {
        if matches!(proc, ProcState::Exited(_)) {
            return Self::Stopped;
        }
        match ins.activity {
            Activity::WaitingPermission => Self::Waiting(ins.waiting_count.max(1)),
            Activity::Done if ins.unseen_done => Self::Done,
            Activity::Done | Activity::Idle => Self::Idle,
            Activity::Working | Activity::Unknown => Self::Running,
        }
    }

    /// Libellé (infobulles, barre d'état).
    pub fn label(self) -> String {
        match self {
            Self::Running => "En cours".into(),
            Self::Waiting(1) => "Attend une permission".into(),
            Self::Waiting(n) => format!("Attend {n} permissions"),
            Self::Done => "Terminée".into(),
            Self::Idle => "Au prompt".into(),
            Self::Stopped => "Arrêtée".into(),
        }
    }
}

/// Dessine l'icône centrée dans `rect`.
pub fn paint(painter: &Painter, rect: Rect, icon: SessionIcon, palette: &Palette) {
    let r = rect.width().min(rect.height()) / 2.0;
    let c = rect.center();
    match icon {
        SessionIcon::Running => {
            painter.circle_filled(c, r * 0.8, palette.text);
        }
        SessionIcon::Waiting(n) => {
            let pts = vec![
                Pos2::new(c.x, c.y - r),
                Pos2::new(c.x + r, c.y + r * 0.8),
                Pos2::new(c.x - r, c.y + r * 0.8),
            ];
            painter.add(egui::Shape::convex_polygon(pts, AMBER, Stroke::NONE));
            if n > 1 {
                painter.text(
                    Pos2::new(rect.right() + 3.0, c.y),
                    Align2::LEFT_CENTER,
                    n.to_string(),
                    FontId::proportional(10.0),
                    AMBER,
                );
            }
        }
        SessionIcon::Done => {
            let stroke = Stroke::new(2.0, palette.text);
            painter.line_segment([Pos2::new(c.x - r * 0.8, c.y), Pos2::new(c.x - r * 0.2, c.y + r * 0.6)], stroke);
            painter.line_segment([Pos2::new(c.x - r * 0.2, c.y + r * 0.6), Pos2::new(c.x + r * 0.9, c.y - r * 0.7)], stroke);
        }
        SessionIcon::Idle => {
            painter.circle_stroke(c, r * 0.7, Stroke::new(1.5, palette.text_muted));
        }
        SessionIcon::Stopped => {
            let sq = Rect::from_center_size(c, egui::vec2(r * 1.5, r * 1.5));
            painter.rect_filled(sq, 1.0, palette.danger);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::insights::{Activity, Insights};

    fn ins(activity: Activity, waiting: u32, unseen: bool) -> Insights {
        Insights { activity, waiting_count: waiting, unseen_done: unseen, ..Default::default() }
    }

    #[test]
    fn icon_mapping() {
        let run = ProcState::Running;
        assert_eq!(SessionIcon::for_session(ProcState::Exited(Some(0)), &ins(Activity::WaitingPermission, 1, false)), SessionIcon::Stopped);
        assert_eq!(SessionIcon::for_session(run, &ins(Activity::WaitingPermission, 2, false)), SessionIcon::Waiting(2));
        assert_eq!(SessionIcon::for_session(run, &ins(Activity::Done, 0, true)), SessionIcon::Done);
        assert_eq!(SessionIcon::for_session(run, &ins(Activity::Done, 0, false)), SessionIcon::Idle);
        assert_eq!(SessionIcon::for_session(run, &ins(Activity::Idle, 0, false)), SessionIcon::Idle);
        assert_eq!(SessionIcon::for_session(run, &ins(Activity::Working, 0, false)), SessionIcon::Running);
        assert_eq!(SessionIcon::for_session(run, &ins(Activity::Unknown, 0, false)), SessionIcon::Running);
    }
}
