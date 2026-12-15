//! Palette de commandes (Ctrl+K) : recherche floue sur les actions et les sessions.

use crate::account::fold_accent;
use crate::session::SessionId;

fn norm(s: &str) -> Vec<char> {
    s.chars().flat_map(char::to_lowercase).map(fold_accent).collect()
}

/// Score d'une recherche floue (sous-séquence, casse et accents ignorés) ;
/// `None` si `query` n'est pas une sous-séquence de `label`. Plus grand = mieux.
pub fn score(label: &str, query: &str) -> Option<u32> {
    let q = norm(query.trim());
    if q.is_empty() {
        return Some(0);
    }
    let l = norm(label);
    let mut total = 0u32;
    let mut qi = 0;
    let mut prev: Option<usize> = None;
    for (i, c) in l.iter().enumerate() {
        if qi < q.len() && *c == q[qi] {
            total += 1;
            if prev == Some(i.wrapping_sub(1)) {
                total += 5;
            }
            if i == 0 || !l[i - 1].is_alphanumeric() {
                total += 10;
            }
            prev = Some(i);
            qi += 1;
        }
    }
    (qi == q.len()).then_some(total)
}

/// Éléments qui correspondent, du meilleur au moins bon (ordre d'origine à égalité).
pub fn filter<'a, T>(items: &'a [T], query: &str, label: impl Fn(&T) -> &str) -> Vec<&'a T> {
    let mut scored: Vec<(u32, usize, &T)> =
        items.iter().enumerate().filter_map(|(i, it)| score(label(it), query).map(|s| (s, i, it))).collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, it)| it).collect()
}

/// Action de la palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    NewSession,
    History,
    Broadcast,
    Diff,
    ToggleTheme,
    ToggleSidebar,
    ToggleContext,
    AddAccount,
    ToggleNotifications,
    ToggleRestore,
    Configure(String),
    Login(String),
    Plugins(String),
    Transfer(SessionId),
    GoTo(SessionId),
}

/// Une entrée de la palette : libellé, raccourci, action.
#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub shortcut: &'static str,
    pub command: Command,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsequence_matches() {
        assert!(score("Nouvelle session", "nses").is_some());
        assert!(score("Nouvelle session", "xyz").is_none());
        assert_eq!(score("Historique", ""), Some(0));
    }

    #[test]
    fn accents_ignored() {
        assert!(score("Réglages du compte", "reglages").is_some());
        assert!(score("Thème clair", "THEME").is_some());
    }

    #[test]
    fn word_start_ranks_first() {
        let items = ["Basculer le thème", "Historique", "Aller à : historique-api"];
        let ranked = filter(&items, "hist", |s| s);
        assert_eq!(ranked.first().map(|s| **s), Some("Historique"));
        assert_eq!(ranked.len(), 2);
    }
}
