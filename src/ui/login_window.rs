//! Fenêtre « Connexion » d'un compte : `claude auth login` dans un terminal intégré.

use std::time::{Duration, Instant};

use egui::RichText;

use crate::auth::AuthState;
use crate::terminal::view::TerminalView;
use crate::terminal::{ProcState, Terminal};
use crate::theme::Palette;

/// Intervalle entre deux vérifications pendant l'attente.
const CHECK_EVERY: Duration = Duration::from_secs(2);

pub struct LoginWindow {
    pub account_id: String,
    pub account_name: String,
    pub terminal: Option<Terminal>,
    pub error: Option<String>,
    pub open: bool,
    last_check: Option<Instant>,
}

/// Ce que l'utilisateur demande depuis la fenêtre.
#[derive(Debug, PartialEq, Eq)]
pub enum LoginAction {
    None,
    /// Vérifier maintenant l'état de connexion.
    Check,
    /// Fermer et ouvrir « Nouvelle session » sur ce compte.
    NewSession,
}

impl LoginWindow {
    pub fn new(account_id: String, account_name: String, terminal: Result<Terminal, String>) -> Self {
        let (terminal, error) = match terminal {
            Ok(t) => (Some(t), None),
            Err(e) => (None, Some(e)),
        };
        LoginWindow { account_id, account_name, terminal, error, open: true, last_check: None }
    }

    pub fn show(&mut self, ctx: &egui::Context, state: AuthState, palette: &Palette) -> LoginAction {
        let mut action = LoginAction::None;
        // Vérification régulière tant que le compte n'est pas connecté.
        let due = self.last_check.is_none_or(|t| t.elapsed() >= CHECK_EVERY);
        if state != AuthState::LoggedIn && due {
            self.last_check = Some(Instant::now());
            action = LoginAction::Check;
        }
        if state != AuthState::LoggedIn {
            ctx.request_repaint_after(CHECK_EVERY);
        }
        let mut open = self.open;
        egui::Window::new(format!("Connexion · {}", self.account_name))
            .id(egui::Id::unique(("login", &self.account_id)))
            .open(&mut open)
            .default_size([760.0, 420.0])
            .show(ctx, |ui| {
                match state {
                    AuthState::LoggedIn => {
                        ui.label(RichText::new("Connecté ✓").color(palette.accent).strong().size(15.0));
                        ui.label("Ce compte est prêt. Tu peux maintenant lancer une session Claude Code avec lui.");
                        ui.horizontal(|ui| {
                            if ui.button("Nouvelle session sur ce compte").clicked() {
                                action = LoginAction::NewSession;
                            }
                            if ui.button("Terminer").clicked() {
                                self.open = false;
                            }
                        });
                    }
                    _ => {
                        ui.label(RichText::new("Connecte ce compte à Claude").strong().size(15.0));
                        ui.label(
                            RichText::new(
                                "Suis les étapes ci-dessous : une page de connexion s'ouvre dans ton navigateur. \
                                 L'app ne voit ni ne garde tes identifiants.",
                            )
                            .color(palette.text_muted),
                        );
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("En attente de connexion…").color(palette.text_muted));
                            if ui.small_button("Vérifier").clicked() {
                                action = LoginAction::Check;
                            }
                        });
                    }
                }
                if let Some(e) = &self.error {
                    ui.label(RichText::new(e).color(palette.danger));
                }
                ui.separator();
                if let Some(t) = &mut self.terminal {
                    let exited = t.state() != ProcState::Running;
                    ui.allocate_ui(egui::vec2(ui.available_width(), 300.0), |ui| {
                        TerminalView::new(t, palette, None).id(egui::Id::unique(("login-term", &self.account_id))).show(ui);
                    });
                    if exited && state != AuthState::LoggedIn && action == LoginAction::None && due {
                        action = LoginAction::Check;
                    }
                }
            });
        if !open {
            self.open = false;
        }
        action
    }
}
