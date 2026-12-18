//! Sessions : un processus `claude` (ou autre) dans un terminal, affiché dans un onglet.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::insights::Insights;
use crate::terminal::{ProcState, Terminal};

/// Identifiant d'une session (jamais réutilisé pendant la vie de l'app).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SessionId(pub u64);

/// Une session ouverte.
pub struct Session {
    pub id: SessionId,
    pub name: String,
    pub account_id: Option<String>,
    pub cwd: PathBuf,
    pub terminal: Terminal,
    /// État Claude Code, alimenté par le thread de veille.
    pub insights: Arc<Mutex<Insights>>,
    /// Nom choisi par l'utilisateur (gardé pour la conversation, même rouverte depuis l'historique).
    pub renamed: bool,
}

impl Session {
    /// Copie de l'état courant (le verrou n'est pas gardé).
    pub fn insights(&self) -> Insights {
        self.insights.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn is_running(&self) -> bool {
        self.terminal.state() == ProcState::Running
    }
}

/// Longueur maximale d'un nom de session (caractères).
pub const NAME_MAX: usize = 60;

/// Nom de session nettoyé : espaces de bord et retours à la ligne retirés, longueur limitée.
/// `None` s'il ne reste rien.
pub fn normalize_name(raw: &str) -> Option<String> {
    let flat: String = raw.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let name: String = flat.trim().chars().take(NAME_MAX).collect();
    let name = name.trim_end().to_owned();
    (!name.is_empty()).then_some(name)
}

/// Toutes les sessions ouvertes.
#[derive(Default)]
pub struct Sessions {
    next: u64,
    map: HashMap<SessionId, Session>,
}

impl Sessions {
    pub fn insert(
        &mut self,
        name: String,
        account_id: Option<String>,
        cwd: PathBuf,
        terminal: Terminal,
    ) -> SessionId {
        self.next += 1;
        let id = SessionId(self.next);
        let insights = Arc::default();
        self.map.insert(id, Session { id, name, account_id, cwd, terminal, insights, renamed: false });
        id
    }

    /// Renomme la session ; nom vide (après nettoyage) → refusé, rien ne change.
    pub fn rename(&mut self, id: SessionId, name: &str) -> bool {
        let Some(name) = normalize_name(name) else { return false };
        let Some(s) = self.map.get_mut(&id) else { return false };
        s.name = name;
        s.renamed = true;
        true
    }

    /// Identifiant que recevra la prochaine session insérée.
    pub fn peek_next_id(&self) -> SessionId {
        SessionId(self.next + 1)
    }

    pub fn get(&self, id: SessionId) -> Option<&Session> {
        self.map.get(&id)
    }

    pub fn get_mut(&mut self, id: SessionId) -> Option<&mut Session> {
        self.map.get_mut(&id)
    }

    /// Retire la session ; son terminal est arrêté quand la valeur est libérée.
    pub fn remove(&mut self, id: SessionId) -> Option<Session> {
        self.map.remove(&id)
    }

    /// Sessions triées par identifiant (ordre de création).
    pub fn iter(&self) -> impl Iterator<Item = &Session> {
        let mut v: Vec<&Session> = self.map.values().collect();
        v.sort_by_key(|s| s.id.0);
        v.into_iter()
    }

    pub fn running_count(&self) -> usize {
        self.map.values().filter(|s| s.is_running()).count()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::{GridSize, ProcState, SpawnSpec, Terminal};
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    fn cmd(args: &[&str]) -> Terminal {
        let spec = SpawnSpec {
            program: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
            args: args.iter().map(|s| (*s).to_owned()).collect(),
            cwd: std::env::temp_dir(),
            env: HashMap::new(),
        };
        Terminal::spawn(&spec, GridSize { cols: 80, lines: 24, cell_w: 8, cell_h: 16 }, || {}).unwrap()
    }

    #[test]
    fn ids_are_unique_and_increasing_after_removal() {
        let mut s = Sessions::default();
        let a = s.insert("a".into(), None, std::env::temp_dir(), cmd(&["/k"]));
        let b = s.insert("b".into(), None, std::env::temp_dir(), cmd(&["/k"]));
        assert!(b.0 > a.0);
        assert!(s.remove(b).is_some());
        let c = s.insert("c".into(), None, std::env::temp_dir(), cmd(&["/k"]));
        assert!(c.0 > b.0);
        assert_eq!(s.get(c).map(|x| x.name.as_str()), Some("c"));
        assert!(s.get(b).is_none());
    }

    #[test]
    fn names_are_trimmed_flattened_and_limited() {
        assert_eq!(normalize_name("  Mon projet  ").as_deref(), Some("Mon projet"));
        assert_eq!(normalize_name("a\nb").as_deref(), Some("a b"));
        assert_eq!(normalize_name("   "), None);
        assert_eq!(normalize_name(&"é".repeat(100)).map(|n| n.chars().count()), Some(NAME_MAX));
    }

    #[test]
    fn rename_marks_session_and_refuses_empty_names() {
        let mut s = Sessions::default();
        let id = s.insert("claude".into(), None, std::env::temp_dir(), cmd(&["/k"]));
        assert!(!s.rename(id, "  "));
        assert_eq!(s.get(id).map(|x| (x.name.as_str(), x.renamed)), Some(("claude", false)));
        assert!(s.rename(id, " Refonte UI "));
        assert_eq!(s.get(id).map(|x| (x.name.as_str(), x.renamed)), Some(("Refonte UI", true)));
        assert!(!s.rename(SessionId(999), "x"));
    }

    #[test]
    fn running_count_ignores_exited_sessions() {
        let mut s = Sessions::default();
        s.insert("live".into(), None, std::env::temp_dir(), cmd(&["/k"]));
        let done = s.insert("done".into(), None, std::env::temp_dir(), cmd(&["/c", "exit 0"]));
        let start = Instant::now();
        while s.get(done).unwrap().terminal.state() == ProcState::Running
            && start.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(s.running_count(), 1);
        assert_eq!(s.iter().count(), 2);
    }
}
