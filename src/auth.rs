//! État de connexion d'un compte (`claude auth status`), vérifié en arrière-plan.
//!
//! On n'ouvre jamais les fichiers d'identifiants : seul le code de sortie de la
//! commande officielle compte (0 = connecté).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

use crate::launch::find_claude;

/// Connexion d'un compte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthState {
    /// Pas encore vérifié (ou vérification impossible).
    Unknown,
    LoggedIn,
    LoggedOut,
}

/// `claude auth status` avec le `CLAUDE_CONFIG_DIR` du compte ; `None` si la commande échoue.
pub fn check_with_claude(config_dir: &Path) -> Option<bool> {
    let claude = find_claude(&std::env::var_os("PATH").unwrap_or_default())?;
    let mut cmd = if claude.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd")) {
        let mut c = std::process::Command::new("cmd.exe");
        c.arg("/c").arg(&claude);
        c
    } else {
        std::process::Command::new(&claude)
    };
    cmd.args(["auth", "status"])
        .env("CLAUDE_CONFIG_DIR", config_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let status = cmd.status().ok()?;
    match status.code() {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    }
}

/// Vérifie l'état de connexion des comptes dans un thread.
pub struct AuthChecker {
    tx: Sender<(String, PathBuf)>,
    states: Arc<Mutex<HashMap<String, AuthState>>>,
}

impl AuthChecker {
    pub fn start(
        check: impl Fn(&Path) -> Option<bool> + Send + 'static,
        waker: impl Fn() + Send + 'static,
    ) -> AuthChecker {
        let (tx, rx) = channel::<(String, PathBuf)>();
        let states: Arc<Mutex<HashMap<String, AuthState>>> = Arc::default();
        let s2 = Arc::clone(&states);
        std::thread::Builder::new()
            .name("claude-hub-auth".into())
            .spawn(move || {
                while let Ok((id, dir)) = rx.recv() {
                    let state = match check(&dir) {
                        Some(true) => AuthState::LoggedIn,
                        Some(false) => AuthState::LoggedOut,
                        None => AuthState::Unknown,
                    };
                    let changed = s2.lock().unwrap_or_else(|e| e.into_inner()).insert(id, state) != Some(state);
                    if changed {
                        waker();
                    }
                }
            })
            .expect("thread auth");
        AuthChecker { tx, states }
    }

    /// Demande une vérification du compte `id` (dossier `config_dir`).
    pub fn request(&self, id: &str, config_dir: PathBuf) {
        let _ = self.tx.send((id.to_owned(), config_dir));
    }

    pub fn state(&self, id: &str) -> AuthState {
        self.states.lock().unwrap_or_else(|e| e.into_inner()).get(id).copied().unwrap_or(AuthState::Unknown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    fn wait(c: &AuthChecker, id: &str, want: AuthState) -> bool {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(3) {
            if c.state(id) == want {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[test]
    fn checker_reports_state_from_injected_check() {
        let logged = Arc::new(AtomicBool::new(false));
        let l2 = Arc::clone(&logged);
        let c = AuthChecker::start(move |_dir| Some(l2.load(Ordering::SeqCst)), || {});
        assert_eq!(c.state("pro"), AuthState::Unknown);
        c.request("pro", PathBuf::from("C:/x"));
        assert!(wait(&c, "pro", AuthState::LoggedOut));
        logged.store(true, Ordering::SeqCst);
        c.request("pro", PathBuf::from("C:/x"));
        assert!(wait(&c, "pro", AuthState::LoggedIn));
    }

    #[test]
    fn failed_check_is_unknown() {
        let c = AuthChecker::start(|_dir| None, || {});
        c.request("x", PathBuf::from("C:/x"));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(c.state("x"), AuthState::Unknown);
    }
}
