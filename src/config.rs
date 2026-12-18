//! Configuration persistante de l'app : `%APPDATA%\claude-hub\config.toml`.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::account::Account;
use crate::theme::ThemeMode;

const FILE: &str = "config.toml";

/// Dossier racine des données de l'app (`%APPDATA%\claude-hub`).
pub fn app_root() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("claude-hub")
}

/// Tout ce que l'app garde entre deux lancements.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct AppConfig {
    pub theme: ThemeMode,
    pub sidebar_collapsed: bool,
    pub context_collapsed: bool,
    pub accounts: Vec<Account>,
    pub presets: Vec<crate::preset::Preset>,
    /// Notifications Windows (▲ attend une permission, ✓ terminée).
    pub notifications: bool,
    /// Dernier usage connu par compte (id → usage).
    pub usage: std::collections::BTreeMap<String, crate::usage::StoredUsage>,
    /// Rouvrir au démarrage les sessions ouvertes à la fermeture.
    pub restore_sessions: bool,
    /// Sessions ouvertes (mémoire entre deux lancements).
    pub open_sessions: Vec<SavedSession>,
    /// Noms donnés aux conversations (identifiant de session Claude Code → nom),
    /// repris quand la conversation est rouverte depuis l'historique.
    pub session_names: std::collections::BTreeMap<String, String>,
}

/// Une session ouverte, mémorisée pour être rouverte au prochain lancement.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SavedSession {
    pub name: String,
    pub account_id: String,
    pub cwd: PathBuf,
    /// Conversation Claude Code à reprendre (`--resume`), si elle a commencé.
    #[serde(default)]
    pub claude_session_id: Option<String>,
    #[serde(default)]
    pub transcript: Option<PathBuf>,
    /// Nom choisi par l'utilisateur (et non le nom par défaut).
    #[serde(default)]
    pub renamed: bool,
}

impl SavedSession {
    /// Argument de `--resume` : le transcript s'il existe encore, sinon l'identifiant.
    pub fn resume_target(&self) -> Option<String> {
        match &self.transcript {
            Some(t) if t.is_file() => Some(t.to_string_lossy().into_owned()),
            _ => self.claude_session_id.clone(),
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::default(),
            sidebar_collapsed: false,
            context_collapsed: false,
            accounts: Vec::new(),
            presets: Vec::new(),
            notifications: true,
            usage: std::collections::BTreeMap::new(),
            restore_sessions: true,
            open_sessions: Vec::new(),
            session_names: std::collections::BTreeMap::new(),
        }
    }
}

impl AppConfig {
    /// Lit la config ; fichier absent → défaut ; fichier illisible → renommé
    /// en `config.toml.bak` puis défaut (jamais de panique).
    pub fn load(root: &Path) -> AppConfig {
        let path = root.join(FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return AppConfig::default();
        };
        match toml::from_str(&text) {
            Ok(cfg) => cfg,
            Err(_) => {
                let _ = std::fs::rename(&path, root.join(format!("{FILE}.bak")));
                AppConfig::default()
            }
        }
    }

    /// Écrit la config de façon atomique (fichier temporaire puis renommage).
    pub fn save(&self, root: &Path) -> io::Result<()> {
        std::fs::create_dir_all(root)?;
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let tmp = root.join(format!("{FILE}.tmp"));
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, root.join(FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::tests::acc;

    fn tempdir() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "claude-hub-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn missing_file_gives_default() {
        let root = tempdir();
        let c = AppConfig::load(&root);
        assert!(c.accounts.is_empty());
        assert_eq!(c.theme, crate::theme::ThemeMode::Dark);
    }

    #[test]
    fn config_roundtrip_and_corrupt_file() {
        let root = tempdir();
        let mut c = AppConfig::default();
        c.accounts.push(acc("pro", "Pro"));
        c.theme = crate::theme::ThemeMode::Light;
        c.save(&root).unwrap();
        let back = AppConfig::load(&root);
        assert_eq!(back.accounts, c.accounts);
        assert_eq!(back.theme, crate::theme::ThemeMode::Light);
        std::fs::write(root.join("config.toml"), "pas du toml [[").unwrap();
        assert!(AppConfig::load(&root).accounts.is_empty());
        assert!(root.join("config.toml.bak").exists());
    }

    #[test]
    fn session_names_and_renamed_sessions_survive_a_restart() {
        let root = tempdir();
        let mut c = AppConfig::default();
        c.session_names.insert("abc-123".into(), "Refonte UI".into());
        c.open_sessions.push(SavedSession {
            name: "Refonte UI".into(),
            account_id: "pro".into(),
            cwd: root.clone(),
            claude_session_id: Some("abc-123".into()),
            transcript: None,
            renamed: true,
        });
        c.save(&root).unwrap();
        let back = AppConfig::load(&root);
        assert_eq!(back.session_names, c.session_names);
        assert_eq!(back.open_sessions, c.open_sessions);
    }

    #[test]
    fn old_config_without_rename_fields_still_loads() {
        let root = tempdir();
        let old = "[[open_sessions]]\nname = \"claude\"\naccount_id = \"pro\"\ncwd = 'C:\\\\x'\n";
        std::fs::write(root.join("config.toml"), old).unwrap();
        let c = AppConfig::load(&root);
        assert_eq!(c.open_sessions.len(), 1);
        assert!(!c.open_sessions[0].renamed);
        assert!(c.session_names.is_empty());
    }

    #[test]
    fn save_creates_root_directory() {
        let root = tempdir().join("sous dossier été");
        AppConfig::default().save(&root).unwrap();
        assert!(root.join("config.toml").exists());
    }
}
