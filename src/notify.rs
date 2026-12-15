//! Notifications Windows quand une session attend une permission ou a terminé.

use std::sync::Arc;

use crate::ui::shapes::SessionIcon;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotifyKind {
    Waiting,
    Done,
}

/// Faut-il notifier le passage de `prev` à `now` ? Jamais pour l'onglet actif
/// d'une fenêtre au premier plan (l'utilisateur le voit déjà).
pub fn decide(prev: Option<SessionIcon>, now: SessionIcon, window_focused: bool, tab_active: bool) -> Option<NotifyKind> {
    if window_focused && tab_active {
        return None;
    }
    match (prev, now) {
        (Some(SessionIcon::Waiting(a)), SessionIcon::Waiting(b)) if b <= a => None,
        (_, SessionIcon::Waiting(_)) => Some(NotifyKind::Waiting),
        (Some(SessionIcon::Done), SessionIcon::Done) => None,
        (_, SessionIcon::Done) => Some(NotifyKind::Done),
        _ => None,
    }
}

/// Titre et texte de la notification.
pub fn message(kind: NotifyKind, session: &str) -> (String, String) {
    let text = match kind {
        NotifyKind::Waiting => "Attend ta permission",
        NotifyKind::Done => "A terminé",
    };
    (session.to_owned(), text.to_owned())
}

/// Envoi d'une notification (titre, texte).
pub type Sender = Arc<dyn Fn(String, String) + Send + Sync>;

/// Envoi par toast Windows, dans un thread (l'API peut bloquer un instant).
pub fn toast_sender() -> Sender {
    Arc::new(|title, text| {
        std::thread::spawn(move || {
            use tauri_winrt_notification::{Duration, Toast};
            // Échec (service indisponible…) : ignoré, la notification est un bonus.
            let _ = Toast::new(Toast::POWERSHELL_APP_ID)
                .title(&format!("claude-hub · {title}"))
                .text1(&text)
                .duration(Duration::Short)
                .show();
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::shapes::SessionIcon as I;

    #[test]
    fn waiting_transition_notifies_once() {
        assert_eq!(decide(Some(I::Running), I::Waiting(1), false, false), Some(NotifyKind::Waiting));
        assert_eq!(decide(Some(I::Waiting(1)), I::Waiting(1), false, false), None);
        assert_eq!(decide(Some(I::Waiting(1)), I::Waiting(2), false, false), Some(NotifyKind::Waiting));
        assert_eq!(decide(None, I::Waiting(1), false, false), Some(NotifyKind::Waiting));
    }

    #[test]
    fn active_tab_in_focused_window_is_silent() {
        assert_eq!(decide(Some(I::Running), I::Waiting(1), true, true), None);
        assert_eq!(decide(Some(I::Running), I::Waiting(1), true, false), Some(NotifyKind::Waiting));
        assert_eq!(decide(Some(I::Running), I::Done, false, true), Some(NotifyKind::Done));
    }

    #[test]
    fn done_transition_notifies() {
        assert_eq!(decide(Some(I::Running), I::Done, false, false), Some(NotifyKind::Done));
        assert_eq!(decide(Some(I::Done), I::Done, false, false), None);
        assert_eq!(decide(Some(I::Running), I::Idle, false, false), None);
        assert_eq!(decide(Some(I::Running), I::Stopped, false, false), None);
    }

    #[test]
    fn messages_in_french() {
        assert_eq!(message(NotifyKind::Waiting, "api"), ("api".to_owned(), "Attend ta permission".to_owned()));
        assert_eq!(message(NotifyKind::Done, "api"), ("api".to_owned(), "A terminé".to_owned()));
    }
}
