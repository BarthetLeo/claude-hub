//! Panneau contexte de la session active : infos, git, usage, sous-agents.

use egui::{ProgressBar, RichText, Ui};

use super::sidebar::section_title;
use super::status::session_line;
use crate::git::GitInfo;
use crate::insights::{Insights, Limit};
use crate::session::Session;
use crate::theme::Palette;
use crate::plugins::{PluginInfo, SkillInfo};

/// Largeur du panneau (px).
pub const WIDTH: f32 = 260.0;

/// Temps restant avant la fin d'une fenêtre de limite.
pub fn format_reset(resets_at: i64, now: i64) -> String {
    if resets_at <= 0 {
        return String::new();
    }
    let left = resets_at - now;
    if left <= 0 {
        return "reset passé".to_owned();
    }
    if left < 3600 {
        format!("reset dans {} min", (left / 60).max(1))
    } else {
        format!("reset dans {} h {:02}", left / 3600, (left % 3600) / 60)
    }
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Ce que l'utilisateur a demandé dans le panneau.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelAction {
    OpenDiff,
    /// Ouvrir l'onglet « Plugins & skills » du compte.
    ManagePlugins,
}

/// Plugins et skills disponibles pour la session (compte + dossier).
#[derive(Clone, Debug, Default)]
pub struct Extensions {
    pub plugins: Vec<PluginInfo>,
    /// Skills personnelles du compte.
    pub account_skills: Vec<SkillInfo>,
    /// Skills du projet (`.claude/skills` du dossier).
    pub project_skills: Vec<SkillInfo>,
}

/// Données affichées.
pub struct PanelData<'a> {
    pub session: Option<&'a Session>,
    pub account: Option<&'a str>,
    pub insights: Option<&'a Insights>,
    /// `None` : pas encore lu ; `Some(None)` : hors dépôt git.
    pub git: Option<Option<GitInfo>>,
    pub warning: Option<&'a str>,
    pub extensions: Option<&'a Extensions>,
}

fn field(ui: &mut Ui, title: &str, value: &str, palette: &Palette) {
    section_title(ui, title, palette);
    ui.label(value);
    ui.add_space(4.0);
}

fn bar(ui: &mut Ui, title: &str, pct: f32, extra: &str, palette: &Palette) {
    section_title(ui, title, palette);
    let pct = pct.clamp(0.0, 100.0);
    ui.add(ProgressBar::new(pct / 100.0).text(format!("{pct:.0} % {extra}")).desired_height(14.0));
    ui.add_space(4.0);
}

fn limit_bar(ui: &mut Ui, title: &str, l: &Limit, palette: &Palette) {
    bar(ui, title, l.used_pct, &format_reset(l.resets_at, now_unix()), palette);
}

/// Une ligne « ● nom » (actif) ou « ○ nom » (désactivé), description en infobulle.
fn extension_line(ui: &mut Ui, name: &str, description: &str, enabled: bool, palette: &Palette) {
    let (mark, color) = if enabled { ("●", palette.text) } else { ("○", palette.text_muted) };
    let r = ui.label(RichText::new(format!("{mark} {name}")).size(12.0).color(color));
    let tip = match (description.is_empty(), enabled) {
        (true, true) => "Activé".to_owned(),
        (true, false) => "Désactivé".to_owned(),
        (false, true) => format!("{description}\n(activé)"),
        (false, false) => format!("{description}\n(désactivé)"),
    };
    r.on_hover_text(tip);
}

fn extensions(ui: &mut Ui, ext: &Extensions, palette: &Palette) -> bool {
    let on = ext.plugins.iter().filter(|p| p.enabled).count();
    section_title(ui, &format!("Plugins ({on} actifs / {})", ext.plugins.len()), palette);
    if ext.plugins.is_empty() {
        ui.label(RichText::new("Aucun plugin installé").size(12.0).color(palette.text_muted));
    }
    for p in &ext.plugins {
        extension_line(ui, &p.name, &p.description, p.enabled, palette);
    }
    ui.add_space(4.0);
    let plugin_skills: usize = ext.plugins.iter().filter(|p| p.enabled).map(|p| p.skills.len()).sum();
    let total = ext.account_skills.len() + ext.project_skills.len();
    section_title(ui, &format!("Skills ({total} + {plugin_skills} via plugins)"), palette);
    if total == 0 {
        ui.label(RichText::new("Aucune skill personnelle ni de projet").size(12.0).color(palette.text_muted));
    }
    for s in &ext.project_skills {
        extension_line(ui, &format!("{} (projet)", s.name), &s.description, s.enabled, palette);
    }
    for s in &ext.account_skills {
        extension_line(ui, &s.name, &s.description, s.enabled, palette);
    }
    ui.add_space(2.0);
    ui.small_button("Gérer les plugins et skills…").clicked()
}

/// Dessine le panneau ; renvoie l'action demandée.
pub fn show(ui: &mut Ui, data: &PanelData<'_>, palette: &Palette) -> Option<PanelAction> {
    ui.add_space(6.0);
    section_title(ui, "Contexte", palette);
    ui.separator();
    let Some(s) = data.session else {
        ui.label(RichText::new("Aucune session active").color(palette.text_muted));
        return None;
    };
    let mut action = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        field(ui, "Session", &s.name, palette);
        field(ui, "Compte", data.account.unwrap_or("—"), palette);
        field(ui, "Dossier", &s.cwd.display().to_string(), palette);
        if let Some(w) = data.warning {
            ui.label(RichText::new(w).color(palette.danger).size(12.0));
        }
        let ins = data.insights;
        if let Some(i) = ins {
            if let Some(m) = &i.status.model {
                field(ui, "Modèle", m, palette);
            }
            if let Some(w) = &i.status.worktree {
                field(ui, "Worktree", w, palette);
            }
            if let Some(t) = &i.current_tool {
                field(ui, "Action", t, palette);
            }
        }
        match &data.git {
            Some(Some(g)) => {
                let mut branch = g.branch.clone().unwrap_or_else(|| "—".into());
                if g.ahead > 0 {
                    branch.push_str(&format!("  ↑{}", g.ahead));
                }
                if g.behind > 0 {
                    branch.push_str(&format!("  ↓{}", g.behind));
                }
                let changes = match g.files.len() {
                    0 => String::new(),
                    1 => " · 1 modification".to_owned(),
                    n => format!(" · {n} modifications"),
                };
                field(ui, "Branche", &format!("{branch}{changes}"), palette);
                if !g.files.is_empty() && ui.small_button("Voir le diff (Ctrl+Maj+D)").clicked() {
                    action = Some(PanelAction::OpenDiff);
                }
                ui.add_space(4.0);
            }
            Some(None) => field(ui, "Branche", "hors dépôt git", palette),
            None => {}
        }
        if let Some(i) = ins {
            if let Some(c) = i.status.context_pct {
                bar(ui, "Contexte", c, "", palette);
            }
            if let Some(l) = &i.status.five_hour {
                limit_bar(ui, "Limite 5 h", l, palette);
            }
            if let Some(l) = &i.status.seven_day {
                limit_bar(ui, "Limite 7 j", l, palette);
            }
            if let Some(c) = i.status.cost_usd {
                field(ui, "Coût de la session", &format!("{c:.2} $"), palette);
            }
        } else {
            field(ui, "État", &session_line(s.terminal.state()), palette);
        }
        if let Some(ext) = data.extensions {
            ui.separator();
            if extensions(ui, ext, palette) {
                action = Some(PanelAction::ManagePlugins);
            }
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_text() {
        assert_eq!(format_reset(1_000 + 2 * 3600 + 5 * 60, 1_000), "reset dans 2 h 05");
        assert_eq!(format_reset(1_000 + 90, 1_000), "reset dans 1 min");
        assert_eq!(format_reset(500, 1_000), "reset passé");
        assert_eq!(format_reset(0, 1_000), "");
    }
}
