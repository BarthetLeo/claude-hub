//! Presets de session et options de lancement de `claude`.

use serde::{Deserialize, Serialize};

/// Modèles proposés (alias de `claude --model`).
pub const MODELS: [&str; 3] = ["opus", "sonnet", "haiku"];
/// Niveaux d'effort proposés (`claude --effort`) ; ceux disponibles dépendent du modèle.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
/// Modes de permission proposés (`claude --permission-mode`).
pub const PERMISSION_MODES: [&str; 4] = ["default", "acceptEdits", "plan", "auto"];

/// Options passées à `claude` au lancement.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchOptions {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: Option<String>,
    pub worktree: Option<String>,
    pub start_prompt: Option<String>,
    /// Reprise d'une session passée (`--resume <id>`).
    pub resume: Option<String>,
}

fn set(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

impl LaunchOptions {
    /// Arguments de la ligne de commande, dans un ordre stable.
    pub fn args(&self) -> Vec<String> {
        let mut a = Vec::new();
        let mut flag = |name: &str, v: &Option<String>| {
            if let Some(v) = set(v) {
                a.push(name.to_owned());
                a.push(v.to_owned());
            }
        };
        flag("--resume", &self.resume);
        flag("--model", &self.model);
        flag("--effort", &self.effort);
        flag("--permission-mode", &self.permission_mode);
        flag("--worktree", &self.worktree);
        if let Some(p) = set(&self.start_prompt) {
            a.push(p.to_owned());
        }
        a
    }
}

/// Préréglage de session enregistré dans la config.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: String,
    pub account_id: String,
    pub cwd: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub permission_mode: Option<String>,
    #[serde(default)]
    pub start_prompt: Option<String>,
    #[serde(default)]
    pub worktree: Option<String>,
}

impl Preset {
    pub fn options(&self) -> LaunchOptions {
        LaunchOptions {
            model: self.model.clone(),
            effort: self.effort.clone(),
            permission_mode: self.permission_mode.clone(),
            worktree: self.worktree.clone(),
            start_prompt: self.start_prompt.clone(),
            resume: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_order_and_values() {
        let o = LaunchOptions {
            model: Some("opus".into()),
            effort: Some("xhigh".into()),
            permission_mode: Some("plan".into()),
            worktree: Some("feat-x".into()),
            start_prompt: Some("Explique le projet".into()),
            resume: None,
        };
        assert_eq!(
            o.args(),
            ["--model", "opus", "--effort", "xhigh", "--permission-mode", "plan", "--worktree", "feat-x", "Explique le projet"]
        );
        let r = LaunchOptions { resume: Some("abc-123".into()), ..Default::default() };
        assert_eq!(r.args(), ["--resume", "abc-123"]);
        assert!(LaunchOptions::default().args().is_empty());
    }

    #[test]
    fn blank_values_are_ignored() {
        let o = LaunchOptions { model: Some("  ".into()), start_prompt: Some("".into()), ..Default::default() };
        assert!(o.args().is_empty());
    }

    #[test]
    fn preset_to_options() {
        let p = Preset {
            name: "Revue".into(),
            account_id: "pro".into(),
            cwd: "D:/Code/api".into(),
            model: Some("sonnet".into()),
            effort: Some("low".into()),
            permission_mode: None,
            start_prompt: Some("/review".into()),
            worktree: None,
        };
        let o = p.options();
        assert_eq!(o.args(), ["--model", "sonnet", "--effort", "low", "/review"]);
        assert_eq!(EFFORTS, ["low", "medium", "high", "xhigh", "max"], "valeurs annoncées par claude --help");
    }
}
