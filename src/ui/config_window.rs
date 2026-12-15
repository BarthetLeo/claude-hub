//! Fenêtre « Configuration » d'un compte.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use egui::{RichText, TextEdit};

use crate::configs::{self, Permissions};
use crate::plugins::{self, PluginInfo, SkillInfo};
use crate::launch::find_claude;
use crate::theme::Palette;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    ClaudeMd,
    Plugins,
    Settings,
    Permissions,
    Agents,
    Mcp,
}

pub struct ConfigWindow {
    pub open: bool,
    title: String,
    dir: PathBuf,
    tab: Tab,
    claude_md: String,
    /// Dernier settings.json lu ou enregistré.
    settings: String,
    /// Date du fichier au moment de la lecture (détection des modifications externes).
    settings_mtime: Option<std::time::SystemTime>,
    /// Texte en cours d'édition dans l'onglet settings.json.
    settings_buffer: String,
    allow: String,
    ask: String,
    deny: String,
    agents: Vec<String>,
    agent: Option<String>,
    agent_text: String,
    new_agent: String,
    mcp_out: String,
    mcp_name: String,
    mcp_command: String,
    mcp_rx: Option<Receiver<String>>,
    /// (succès ?, message)
    message: Option<(bool, String)>,
    /// Donner le clavier au premier éditeur à l'ouverture.
    focus_first: bool,
    plugins: Vec<PluginInfo>,
    skills: Vec<SkillInfo>,
}

fn lines(v: &[String]) -> String {
    v.join("\n")
}

fn split(s: &str) -> Vec<String> {
    s.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

impl ConfigWindow {
    pub fn new(account_name: &str, config_dir: PathBuf) -> Self {
        let mut w = ConfigWindow {
            open: true,
            title: account_name.to_owned(),
            dir: config_dir,
            tab: Tab::ClaudeMd,
            claude_md: String::new(),
            settings: String::new(),
            settings_mtime: None,
            settings_buffer: String::new(),
            allow: String::new(),
            ask: String::new(),
            deny: String::new(),
            agents: Vec::new(),
            agent: None,
            agent_text: String::new(),
            new_agent: String::new(),
            mcp_out: String::new(),
            mcp_name: String::new(),
            mcp_command: String::new(),
            mcp_rx: None,
            message: None,
            focus_first: true,
            plugins: Vec::new(),
            skills: Vec::new(),
        };
        w.reload();
        w
    }

    fn reload(&mut self) {
        self.claude_md = configs::read_text(&self.dir.join("CLAUDE.md"));
        self.load_settings();
        self.agents = configs::list_agents(&self.dir);
    }

    fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    fn file_mtime(&self) -> Option<std::time::SystemTime> {
        std::fs::metadata(self.settings_path()).and_then(|m| m.modified()).ok()
    }

    /// Relit settings.json et en déduit les listes de permissions.
    fn load_settings(&mut self) {
        self.settings = configs::read_text(&self.settings_path());
        self.settings_mtime = self.file_mtime();
        self.settings_buffer.clone_from(&self.settings);
        let p = configs::permissions(&self.settings).unwrap_or_default();
        (self.allow, self.ask, self.deny) = (lines(&p.allow), lines(&p.ask), lines(&p.deny));
        self.plugins = plugins::list_plugins(&self.dir, &self.settings);
        self.skills = plugins::list_skills(&self.dir, &self.settings);
    }

    /// Ouvre directement sur un onglet.
    pub fn with_tab(mut self, tab: Tab) -> Self {
        self.tab = tab;
        self.focus_first = tab == Tab::ClaudeMd;
        self
    }

    /// Active ou désactive le plugin n° `i` (fichier du compte ou du projet selon sa portée).
    fn toggle_plugin(&mut self, i: usize, on: bool) {
        let Some(p) = self.plugins.get(i).cloned() else { return };
        if p.project.is_none() {
            match plugins::set_plugin_enabled(&self.settings, &p.id, on) {
                Ok(text) => self.save_settings_text(text),
                Err(e) => self.report(Err(e), ""),
            }
        } else {
            let path = plugins::settings_file_for(&p, &self.dir);
            let r = plugins::set_plugin_enabled(&configs::read_text(&path), &p.id, on)
                .and_then(|t| configs::save_atomic(&path, &t).map_err(|e| e.to_string()));
            self.report(r, "Réglage du projet enregistré (settings.local.json)");
            self.load_settings();
        }
    }

    /// Active ou masque la skill personnelle n° `i` (`skillOverrides`).
    fn toggle_skill(&mut self, i: usize, on: bool) {
        let Some(name) = self.skills.get(i).map(|s| s.name.clone()) else { return };
        match plugins::set_skill_enabled(&self.settings, &name, on) {
            Ok(text) => self.save_settings_text(text),
            Err(e) => self.report(Err(e), ""),
        }
    }

    fn report(&mut self, r: Result<(), String>, ok: &str) {
        self.message = Some(match r {
            Ok(()) => (true, ok.to_owned()),
            Err(e) => (false, e),
        });
    }

    /// Enregistre `text` comme settings.json, sauf s'il est invalide ou si le fichier
    /// a été modifié ailleurs depuis la lecture (rechargé dans ce cas).
    fn save_settings_text(&mut self, text: String) {
        if self.file_mtime() != self.settings_mtime {
            self.load_settings();
            self.report(Err("settings.json a été modifié ailleurs : rechargé, rien n'a été écrasé".into()), "");
            return;
        }
        let r = configs::validate_settings(&text)
            .and_then(|()| configs::save_atomic(&self.settings_path(), &text).map_err(|e| e.to_string()));
        if r.is_ok() {
            self.load_settings();
        }
        self.report(r, "settings.json enregistré");
    }

    fn save_settings_buffer(&mut self) {
        self.save_settings_text(self.settings_buffer.clone());
    }

    /// Écrit les trois listes dans le dernier settings.json enregistré (pas le brouillon).
    fn save_permissions(&mut self) {
        let p = Permissions { allow: split(&self.allow), ask: split(&self.ask), deny: split(&self.deny) };
        match configs::set_permissions(&self.settings, &p) {
            Ok(text) => {
                let (a, k, d) = (self.allow.clone(), self.ask.clone(), self.deny.clone());
                self.save_settings_text(text);
                if matches!(self.message, Some((false, _))) {
                    return;
                }
                (self.allow, self.ask, self.deny) = (a, k, d);
            }
            Err(e) => self.report(Err(e), ""),
        }
    }

    fn run_mcp(&mut self, args: Vec<String>, waker: impl Fn() + Send + 'static) {
        let Some(claude) = find_claude(&std::env::var_os("PATH").unwrap_or_default()) else {
            self.mcp_out = "Claude Code introuvable dans le PATH".into();
            return;
        };
        let dir = self.dir.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let out = match configs::mcp(&claude, &dir, &refs) {
                Ok(t) => t,
                Err(t) => format!("Erreur :\n{t}"),
            };
            let _ = tx.send(out);
            waker();
        });
        self.mcp_out = "…".into();
        self.mcp_rx = Some(rx);
    }

    pub fn show(&mut self, ctx: &egui::Context, palette: &Palette, waker: impl Fn() + Send + Clone + 'static) {
        if let Some(rx) = &self.mcp_rx
            && let Ok(out) = rx.try_recv()
        {
            self.mcp_out = out;
            self.mcp_rx = None;
        }
        let mut open = self.open;
        egui::Window::new(format!("Configuration · {}", self.title))
            .open(&mut open)
            .default_size([760.0, 560.0])
            .show(ctx, |ui| {
                ui.label(RichText::new(self.dir.display().to_string()).color(palette.text_muted).size(12.0));
                ui.horizontal(|ui| {
                    for (t, label) in [
                        (Tab::ClaudeMd, "CLAUDE.md"),
                        (Tab::Plugins, "Plugins & skills"),
                        (Tab::Settings, "settings.json"),
                        (Tab::Permissions, "Permissions"),
                        (Tab::Agents, "Agents"),
                        (Tab::Mcp, "MCP"),
                    ] {
                        if ui.selectable_label(self.tab == t, label).clicked() {
                            self.tab = t;
                            self.message = None;
                        }
                    }
                });
                ui.separator();
                match self.tab {
                    Tab::ClaudeMd => {
                        ui.label("Instructions données à Claude dans toutes les sessions de ce compte.");
                        egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                            let r = ui.add(TextEdit::multiline(&mut self.claude_md).code_editor().desired_width(f32::INFINITY).desired_rows(20));
                            if std::mem::take(&mut self.focus_first) {
                                r.request_focus();
                            }
                        });
                        if ui.button("Enregistrer").clicked() {
                            let r = configs::save_atomic(&self.dir.join("CLAUDE.md"), &self.claude_md).map_err(|e| e.to_string());
                            self.report(r, "CLAUDE.md enregistré");
                        }
                    }
                    Tab::Plugins => {
                        ui.label("Coche pour activer. Pris en compte au prochain lancement d'une session.");
                        let mut plugin_toggle = None;
                        let mut skill_toggle = None;
                        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                            ui.label(RichText::new(format!("PLUGINS ({})", self.plugins.len())).size(11.5).color(palette.text_muted));
                            if self.plugins.is_empty() {
                                ui.label(RichText::new("Aucun plugin installé pour ce compte (commande /plugin dans Claude Code).").color(palette.text_muted));
                            }
                            for (i, p) in self.plugins.iter().enumerate() {
                                let mut on = p.enabled;
                                ui.horizontal(|ui| {
                                    if ui.checkbox(&mut on, RichText::new(&p.name).strong()).changed() {
                                        plugin_toggle = Some((i, on));
                                    }
                                    ui.label(RichText::new(&p.marketplace).color(palette.text_muted).size(11.5));
                                    if let Some(dir) = &p.project {
                                        ui.label(RichText::new(format!("projet : {dir}")).color(palette.accent).size(11.5))
                                            .on_hover_text("Installé pour ce projet : le réglage est écrit dans .claude/settings.local.json du projet");
                                    }
                                });
                                if !p.description.is_empty() {
                                    ui.label(RichText::new(&p.description).size(12.0).color(palette.text_muted));
                                }
                                if !p.skills.is_empty() {
                                    ui.label(RichText::new(format!("Skills : {}", p.skills.join(", "))).size(11.5).color(palette.text_muted));
                                }
                                ui.add_space(4.0);
                            }
                            ui.separator();
                            ui.label(RichText::new(format!("SKILLS PERSONNELLES ({})", self.skills.len())).size(11.5).color(palette.text_muted));
                            if self.skills.is_empty() {
                                ui.label(RichText::new(format!("Aucune skill dans {}", self.dir.join("skills").display())).color(palette.text_muted));
                            }
                            for (i, sk) in self.skills.iter().enumerate() {
                                let mut on = sk.enabled;
                                if ui.checkbox(&mut on, RichText::new(&sk.name).strong()).changed() {
                                    skill_toggle = Some((i, on));
                                }
                                if !sk.description.is_empty() {
                                    ui.label(RichText::new(&sk.description).size(12.0).color(palette.text_muted));
                                }
                            }
                        });
                        if let Some((i, on)) = plugin_toggle {
                            self.toggle_plugin(i, on);
                        }
                        if let Some((i, on)) = skill_toggle {
                            self.toggle_skill(i, on);
                        }
                    }
                    Tab::Settings => {
                        ui.label("Réglages Claude Code du compte (JSON). Les hooks claude-hub sont réinstallés au prochain lancement.");
                        egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                            ui.add(TextEdit::multiline(&mut self.settings_buffer).code_editor().desired_width(f32::INFINITY).desired_rows(20));
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Enregistrer").clicked() {
                                self.save_settings_buffer();
                            }
                            if ui.button("Recharger").clicked() {
                                self.reload();
                            }
                        });
                    }
                    Tab::Permissions => {
                        ui.label("Une règle par ligne, par exemple Bash(git status) ou Read.");
                        ui.columns(3, |cols| {
                            for (col, (title, text)) in cols.iter_mut().zip([("Autoriser", &mut self.allow), ("Demander", &mut self.ask), ("Refuser", &mut self.deny)]) {
                                col.label(RichText::new(title).strong());
                                col.add(TextEdit::multiline(text).desired_rows(14).desired_width(f32::INFINITY));
                            }
                        });
                        if ui.button("Enregistrer").clicked() {
                            self.save_permissions();
                        }
                    }
                    Tab::Agents => {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(180.0);
                                for name in self.agents.clone() {
                                    if ui.selectable_label(self.agent.as_deref() == Some(name.as_str()), &name).clicked()
                                        && let Ok(p) = configs::agent_path(&self.dir, &name)
                                    {
                                        self.agent_text = configs::read_text(&p);
                                        self.agent = Some(name);
                                    }
                                }
                                ui.separator();
                                ui.add(TextEdit::singleline(&mut self.new_agent).hint_text("nom-du-nouvel-agent"));
                                if ui.button("Créer").clicked() {
                                    match configs::agent_path(&self.dir, &self.new_agent) {
                                        Ok(p) => {
                                            let name = self.new_agent.trim().trim_end_matches(".md").to_owned();
                                            let template = format!("---\nname: {name}\ndescription: À quoi sert cet agent\n---\n\nInstructions de l'agent.\n");
                                            let r = configs::save_atomic(&p, &template).map_err(|e| e.to_string());
                                            self.report(r, "Agent créé");
                                            self.agents = configs::list_agents(&self.dir);
                                            self.agent_text = template;
                                            self.agent = Some(name);
                                            self.new_agent.clear();
                                        }
                                        Err(e) => self.report(Err(e), ""),
                                    }
                                }
                            });
                            ui.vertical(|ui| {
                                if let Some(name) = self.agent.clone() {
                                    ui.add(TextEdit::multiline(&mut self.agent_text).code_editor().desired_rows(18).desired_width(f32::INFINITY));
                                    ui.horizontal(|ui| {
                                        if ui.button("Enregistrer").clicked()
                                            && let Ok(p) = configs::agent_path(&self.dir, &name)
                                        {
                                            let r = configs::save_atomic(&p, &self.agent_text).map_err(|e| e.to_string());
                                            self.report(r, "Agent enregistré");
                                        }
                                        if ui.button("Supprimer…").on_hover_text("Double-clic pour confirmer").double_clicked()
                                            && let Ok(p) = configs::agent_path(&self.dir, &name)
                                        {
                                            let r = std::fs::remove_file(&p).map_err(|e| e.to_string());
                                            self.report(r, "Agent supprimé");
                                            self.agents = configs::list_agents(&self.dir);
                                            self.agent = None;
                                        }
                                    });
                                } else {
                                    ui.label(RichText::new("Choisis ou crée un agent").color(palette.text_muted));
                                }
                            });
                        });
                    }
                    Tab::Mcp => {
                        ui.label("Serveurs MCP du compte (portée utilisateur), gérés par « claude mcp ». Arguments séparés par des espaces, sans guillemets.");
                        if ui.button("Lister les serveurs").clicked() {
                            self.run_mcp(vec!["list".into()], waker.clone());
                        }
                        ui.horizontal(|ui| {
                            ui.add(TextEdit::singleline(&mut self.mcp_name).hint_text("nom").desired_width(120.0));
                            ui.add(TextEdit::singleline(&mut self.mcp_command).hint_text("commande, ex. npx -y @org/serveur").desired_width(320.0));
                            if ui.button("Ajouter").clicked() && !self.mcp_name.trim().is_empty() && !self.mcp_command.trim().is_empty() {
                                let args = configs::mcp_add_args(&self.mcp_name, &self.mcp_command);
                                self.run_mcp(args, waker.clone());
                            }
                            if ui.button("Retirer").clicked() && !self.mcp_name.trim().is_empty() {
                                self.run_mcp(configs::mcp_remove_args(&self.mcp_name), waker.clone());
                            }
                        });
                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            ui.label(RichText::new(&self.mcp_out).monospace().size(12.0));
                        });
                    }
                }
                if let Some((ok, msg)) = &self.message {
                    ui.label(RichText::new(msg).color(if *ok { palette.accent } else { palette.danger }));
                }
            });
        self.open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("claude-hub-cfgwin-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn permissions_follow_settings_saved_from_the_json_tab() {
        let d = dir("perm");
        let mut w = ConfigWindow::new("Pro", d.clone());
        w.settings_buffer = r#"{"permissions":{"allow":["Bash(npm test)"]}}"#.into();
        w.save_settings_buffer();
        assert_eq!(w.allow, "Bash(npm test)");
        w.deny = "Bash(rm:*)".into();
        w.save_permissions();
        let saved = std::fs::read_to_string(d.join("settings.json")).unwrap();
        assert!(saved.contains("Bash(npm test)") && saved.contains("Bash(rm:*)"), "{saved}");
    }

    #[test]
    fn unsaved_or_invalid_json_buffer_does_not_leak_into_permissions_save() {
        let d = dir("buffer");
        std::fs::write(d.join("settings.json"), r#"{"model":"opus"}"#).unwrap();
        let mut w = ConfigWindow::new("Pro", d.clone());
        w.settings_buffer = "{ pas json".into();
        w.allow = "Read".into();
        w.save_permissions();
        let saved = std::fs::read_to_string(d.join("settings.json")).unwrap();
        assert!(saved.contains("opus") && saved.contains("Read"), "{saved}");
    }

    #[test]
    fn plugins_and_skills_can_be_toggled_from_the_window() {
        let d = dir("plug");
        std::fs::create_dir_all(d.join("plugins")).unwrap();
        std::fs::write(
            d.join("plugins").join("installed_plugins.json"),
            r#"{"plugins":{"fmt@outils":[{"scope":"user","installPath":"Z:/absent"}]}}"#,
        )
        .unwrap();
        std::fs::create_dir_all(d.join("skills").join("revue")).unwrap();
        std::fs::write(d.join("skills").join("revue").join("SKILL.md"), "---\nname: revue\n---\n").unwrap();
        let mut w = ConfigWindow::new("Pro", d.clone());
        assert_eq!(w.plugins.len(), 1);
        assert!(!w.plugins[0].enabled);
        w.toggle_plugin(0, true);
        assert!(w.plugins[0].enabled, "liste relue après l'écriture");
        w.toggle_skill(0, false);
        assert!(!w.skills[0].enabled);
        let saved = std::fs::read_to_string(d.join("settings.json")).unwrap();
        assert!(saved.contains("\"fmt@outils\": true") && saved.contains("\"revue\": \"off\""), "{saved}");
    }

    #[test]
    fn external_change_is_detected_before_saving() {
        let d = dir("ext");
        std::fs::write(d.join("settings.json"), r#"{"model":"opus"}"#).unwrap();
        let mut w = ConfigWindow::new("Pro", d.clone());
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(d.join("settings.json"), r#"{"model":"sonnet"}"#).unwrap();
        w.allow = "Read".into();
        w.save_permissions();
        let saved = std::fs::read_to_string(d.join("settings.json")).unwrap();
        assert!(saved.contains("sonnet") && !saved.contains("Read"), "rien n'est écrasé : {saved}");
        assert!(matches!(&w.message, Some((false, m)) if m.contains("modifié")));
    }
}
