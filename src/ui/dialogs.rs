//! Dialogues : ajouter un compte, nouvelle session, état vide.

use std::path::PathBuf;

use egui::{Key, RichText, Sense, Ui};

use crate::account::{Account, AccountColor, unique_id, validate_name};
use crate::config::AppConfig;
use crate::preset::{EFFORTS, LaunchOptions, MODELS, PERMISSION_MODES, Preset};
use crate::theme::{Palette, ThemeMode};

/// Ce que l'utilisateur a fait dans un dialogue pendant cette frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogAction {
    None,
    Cancel,
    Submit,
    /// Ouvrir le sélecteur de dossier natif.
    PickFolder,
}

/// Formulaire « Ajouter un compte ».
#[derive(Debug, Clone)]
pub struct AddAccountForm {
    pub name: String,
    pub color: AccountColor,
    pub error: Option<String>,
}

impl AddAccountForm {
    /// Formulaire vide ; couleur proposée : la première pas encore utilisée.
    pub fn new(cfg: &AppConfig) -> Self {
        let color = AccountColor::ALL
            .into_iter()
            .find(|c| !cfg.accounts.iter().any(|a| a.color == *c))
            .unwrap_or(AccountColor::Orange);
        Self { name: String::new(), color, error: None }
    }
}

/// Valide le formulaire et construit le compte.
pub fn submit_add_account(form: &AddAccountForm, cfg: &AppConfig) -> Result<Account, String> {
    let name = validate_name(&form.name, &cfg.accounts).map_err(|e| e.to_string())?;
    let id = unique_id(&name, &cfg.accounts);
    Ok(Account { id, name, color: form.color })
}

/// Erreurs affichées sous chaque champ du dialogue « Nouvelle session ».
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldErrors {
    pub account: Option<String>,
    pub cwd: Option<String>,
    pub name: Option<String>,
    pub launch: Option<String>,
}

/// Formulaire « Nouvelle session ».
#[derive(Debug, Clone, Default)]
pub struct NewSessionForm {
    pub account_id: Option<String>,
    pub cwd: String,
    pub name: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: Option<String>,
    pub start_prompt: String,
    pub worktree: String,
    pub save_preset: bool,
    pub preset_name: String,
    /// Compte imposé (ouvert depuis le « + » du compte) : pas de choix à faire.
    pub account_locked: bool,
    pub errors: FieldErrors,
}

impl NewSessionForm {
    /// Pré-remplit le formulaire avec un preset.
    pub fn apply_preset(&mut self, p: &Preset) {
        self.account_id = Some(p.account_id.clone());
        self.cwd = p.cwd.clone();
        self.model = p.model.clone();
        self.effort = p.effort.clone();
        self.permission_mode = p.permission_mode.clone();
        self.start_prompt = p.start_prompt.clone().unwrap_or_default();
        self.worktree = p.worktree.clone().unwrap_or_default();
    }

    fn options(&self) -> LaunchOptions {
        let opt = |s: &str| Some(s.trim().to_owned()).filter(|s| !s.is_empty());
        LaunchOptions {
            model: self.model.clone(),
            effort: self.effort.clone(),
            permission_mode: self.permission_mode.clone(),
            worktree: opt(&self.worktree),
            start_prompt: opt(&self.start_prompt),
            resume: None,
        }
    }
}

/// Session validée, prête à lancer.
#[derive(Debug, Clone)]
pub struct ValidSession {
    pub account: Account,
    pub cwd: PathBuf,
    pub name: String,
    pub options: LaunchOptions,
    /// Preset à enregistrer, si demandé.
    pub save_as: Option<Preset>,
}

/// Vérifie le formulaire : compte existant, dossier existant ; nom vide → nom du dossier.
pub fn validate_new_session(
    form: &NewSessionForm,
    cfg: &AppConfig,
) -> Result<ValidSession, FieldErrors> {
    let mut errors = FieldErrors::default();
    let account = form
        .account_id
        .as_ref()
        .and_then(|id| cfg.accounts.iter().find(|a| &a.id == id));
    if account.is_none() {
        errors.account = Some("Choisis un compte".to_owned());
    }
    let cwd = PathBuf::from(form.cwd.trim());
    if form.cwd.trim().is_empty() || !cwd.is_dir() {
        errors.cwd = Some("Dossier introuvable".to_owned());
    }
    if form.save_preset && form.preset_name.trim().is_empty() {
        errors.name = Some("Nom du preset obligatoire".to_owned());
    }
    match account {
        Some(account) if errors == FieldErrors::default() => {
            let name = match form.name.trim() {
                "" => cwd
                    .file_name()
                    .map_or_else(|| cwd.display().to_string(), |n| n.to_string_lossy().into_owned()),
                n => n.to_owned(),
            };
            let options = form.options();
            let save_as = form.save_preset.then(|| Preset {
                name: form.preset_name.trim().to_owned(),
                account_id: account.id.clone(),
                cwd: form.cwd.trim().to_owned(),
                model: options.model.clone(),
                effort: options.effort.clone(),
                permission_mode: options.permission_mode.clone(),
                start_prompt: options.start_prompt.clone(),
                worktree: options.worktree.clone(),
            });
            Ok(ValidSession { account: account.clone(), cwd, name, options, save_as })
        }
        _ => Err(errors),
    }
}

fn field_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5));
}

fn field_error(ui: &mut Ui, error: Option<&String>, palette: &Palette) {
    if let Some(e) = error {
        ui.label(RichText::new(e).color(palette.danger).size(12.0));
    }
}

/// Pastille de couleur de compte cliquable ; renvoie `true` si cliquée.
fn color_swatch(ui: &mut Ui, color: AccountColor, selected: bool, mode: ThemeMode, palette: &Palette) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect.shrink(3.0), 4.0, color.color(mode));
    if selected || response.has_focus() {
        painter.rect_stroke(rect, 4.0, egui::Stroke::new(2.0, palette.text), egui::StrokeKind::Inside);
    }
    response.on_hover_text(color.label()).clicked()
}

fn buttons(ui: &mut Ui, submit_label: &str) -> DialogAction {
    let mut action = DialogAction::None;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("Annuler").clicked() {
            action = DialogAction::Cancel;
        }
        if ui.button(submit_label).clicked() {
            action = DialogAction::Submit;
        }
    });
    if action == DialogAction::None && enter_submits(ui) {
        action = DialogAction::Submit;
    }
    action
}

/// Entrée valide le dialogue seulement si rien n'a le focus ou si c'est un champ
/// texte : sur un bouton focalisé (« Annuler ») ou une liste, Entrée agit sur lui.
pub fn enter_submits(ui: &Ui) -> bool {
    let ctx = ui.ctx();
    ui.input(|i| i.key_pressed(Key::Enter))
        && (ctx.memory(|m| m.focused().is_none()) || ctx.text_edit_focused())
}

fn modal<R>(ctx: &egui::Context, id: &str, content: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let response = egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_width(420.0);
        content(ui)
    });
    let closed = response.should_close();
    (response.inner, closed)
}

/// Dialogue « Ajouter un compte ».
pub fn add_account_ui(ctx: &egui::Context, form: &mut AddAccountForm, mode: ThemeMode, palette: &Palette) -> DialogAction {
    let (action, closed) = modal(ctx, "add_account", |ui| {
        ui.heading("Ajouter un compte");
        ui.label(
            RichText::new("Un onglet s'ouvrira avec Claude Code : tape /login pour connecter ce compte.")
                .color(palette.text_muted),
        );
        ui.add_space(8.0);
        field_label(ui, "Nom");
        let name = ui.text_edit_singleline(&mut form.name);
        if ui.memory(|m| m.focused().is_none()) {
            name.request_focus();
        }
        field_error(ui, form.error.as_ref(), palette);
        ui.add_space(6.0);
        field_label(ui, "Couleur");
        ui.horizontal(|ui| {
            for c in AccountColor::ALL {
                if color_swatch(ui, c, form.color == c, mode, palette) {
                    form.color = c;
                }
            }
        });
        buttons(ui, "Ajouter")
    });
    if closed && action == DialogAction::None { DialogAction::Cancel } else { action }
}

fn option_combo(ui: &mut Ui, id: &str, value: &mut Option<String>, choices: &[&str]) {
    let shown = value.clone().unwrap_or_else(|| "défaut".to_owned());
    egui::ComboBox::from_id_salt(id).selected_text(shown).show_ui(ui, |ui| {
        ui.selectable_value(value, None, "défaut");
        for c in choices {
            ui.selectable_value(value, Some((*c).to_owned()), *c);
        }
    });
}

/// Dialogue « Nouvelle session ».
pub fn new_session_ui(
    ctx: &egui::Context,
    form: &mut NewSessionForm,
    cfg: &AppConfig,
    mode: ThemeMode,
    palette: &Palette,
) -> DialogAction {
    let accounts = &cfg.accounts;
    let mut pick_folder = false;
    let (action, closed) = modal(ctx, "new_session", |ui| {
        let locked_name = form
            .account_id
            .as_ref()
            .filter(|_| form.account_locked)
            .and_then(|id| accounts.iter().find(|a| &a.id == id))
            .map(|a| a.name.clone());
        match &locked_name {
            Some(n) => ui.heading(format!("Nouvelle session · {n}")),
            None => ui.heading("Nouvelle session"),
        };
        ui.add_space(8.0);
        if !cfg.presets.is_empty() && locked_name.is_none() {
            field_label(ui, "Preset");
            let mut chosen: Option<usize> = None;
            egui::ComboBox::from_id_salt("preset").selected_text("Aucun").show_ui(ui, |ui| {
                for (i, p) in cfg.presets.iter().enumerate() {
                    if ui.selectable_label(false, &p.name).clicked() {
                        chosen = Some(i);
                    }
                }
            });
            if let Some(i) = chosen {
                form.apply_preset(&cfg.presets[i]);
            }
            ui.add_space(6.0);
        }
        if locked_name.is_some() {
            if ui.memory(|m| m.focused().is_none()) {
                ui.memory_mut(|m| m.request_focus(egui::Id::unique("new_session_cwd")));
            }
        } else {
        field_label(ui, "Compte");
        let selected = form
            .account_id
            .as_ref()
            .and_then(|id| accounts.iter().find(|a| &a.id == id))
            .map_or_else(|| "Choisir…".to_owned(), |a| a.name.clone());
        let combo = egui::ComboBox::from_id_salt("account").selected_text(selected).show_ui(ui, |ui| {
            for a in accounts {
                let text = RichText::new(format!("■ {}", a.name)).color(a.color.color(mode));
                ui.selectable_value(&mut form.account_id, Some(a.id.clone()), text);
            }
        });
        if ui.memory(|m| m.focused().is_none()) {
            combo.response.request_focus();
        }
        }
        field_error(ui, form.errors.account.as_ref(), palette);
        ui.add_space(6.0);
        field_label(ui, "Dossier");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut form.cwd)
                    .id(egui::Id::unique("new_session_cwd"))
                    .hint_text(r"D:\Code\projet")
                    .desired_width(340.0),
            );
            if ui.button("…").on_hover_text("Choisir un dossier").clicked() {
                pick_folder = true;
            }
        });
        field_error(ui, form.errors.cwd.as_ref(), palette);
        ui.add_space(6.0);
        field_label(ui, "Nom (facultatif : nom du dossier)");
        ui.text_edit_singleline(&mut form.name);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                field_label(ui, "Modèle");
                option_combo(ui, "model", &mut form.model, &MODELS);
            });
            ui.add_space(16.0);
            ui.vertical(|ui| {
                field_label(ui, "Effort");
                option_combo(ui, "effort", &mut form.effort, &EFFORTS);
            })
            .response
            .on_hover_text("Niveau de réflexion de Claude : plus haut = plus réfléchi, plus lent et plus coûteux. Les niveaux disponibles dépendent du modèle.");
            ui.add_space(16.0);
            ui.vertical(|ui| {
                field_label(ui, "Permissions");
                option_combo(ui, "perm", &mut form.permission_mode, &PERMISSION_MODES);
            });
        });
        ui.add_space(6.0);
        field_label(ui, "Prompt de départ (facultatif)");
        ui.add(egui::TextEdit::multiline(&mut form.start_prompt).desired_rows(2).desired_width(f32::INFINITY));
        ui.add_space(6.0);
        field_label(ui, "Worktree isolé (facultatif : nom)");
        ui.text_edit_singleline(&mut form.worktree);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut form.save_preset, "Enregistrer comme preset");
            if form.save_preset {
                ui.add(egui::TextEdit::singleline(&mut form.preset_name).hint_text("Nom du preset"));
            }
        });
        field_error(ui, form.errors.name.as_ref(), palette);
        field_error(ui, form.errors.launch.as_ref(), palette);
        buttons(ui, "Lancer")
    });
    if pick_folder {
        return DialogAction::PickFolder;
    }
    if closed && action == DialogAction::None { DialogAction::Cancel } else { action }
}

/// État vide ; renvoie `true` si le bouton a été cliqué.
pub fn empty_state(ui: &mut Ui, title: &str, text: &str, button: &str, palette: &Palette) -> bool {
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 60.0).max(0.0));
        ui.label(RichText::new(title).size(16.0).strong());
        ui.label(RichText::new(text).color(palette.text_muted));
        ui.add_space(8.0);
        clicked = ui.button(button).clicked();
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::tests::acc;
    use crate::account::AccountColor;
    use crate::config::AppConfig;

    fn cfg() -> AppConfig {
        AppConfig { accounts: vec![acc("perso", "Perso")], ..Default::default() }
    }

    #[test]
    fn add_account_validation() {
        let c = cfg();
        let form = |name: &str| AddAccountForm { name: name.into(), color: AccountColor::Blue, error: None };
        assert_eq!(submit_add_account(&form("  "), &c).unwrap_err(), "Le nom est obligatoire");
        assert_eq!(submit_add_account(&form("PERSO"), &c).unwrap_err(), "Ce nom est déjà utilisé");
        let a = submit_add_account(&form(" Pro "), &c).unwrap();
        assert_eq!((a.id.as_str(), a.name.as_str(), a.color), ("pro", "Pro", AccountColor::Blue));
    }

    #[test]
    fn new_session_requires_account_and_existing_folder() {
        let c = cfg();
        let f = NewSessionForm { cwd: r"Z:\n'existe\pas".into(), ..Default::default() };
        let e = validate_new_session(&f, &c).unwrap_err();
        assert_eq!(e.account.as_deref(), Some("Choisis un compte"));
        assert_eq!(e.cwd.as_deref(), Some("Dossier introuvable"));
    }

    #[test]
    fn new_session_defaults_name_to_folder() {
        let c = cfg();
        let dir = std::env::temp_dir().join("api");
        std::fs::create_dir_all(&dir).unwrap();
        let f = NewSessionForm {
            account_id: Some("perso".into()),
            cwd: format!("  {}  ", dir.display()),
            ..Default::default()
        };
        let v = validate_new_session(&f, &c).unwrap();
        assert_eq!(v.account.id, "perso");
        assert_eq!(v.cwd, dir);
        assert_eq!(v.name, "api");
        assert_eq!(v.options, crate::preset::LaunchOptions::default());
        assert_eq!(v.save_as, None);
    }

    #[test]
    fn form_from_preset_prefills_and_options_follow_form() {
        let mut c = cfg();
        let dir = std::env::temp_dir();
        c.presets.push(crate::preset::Preset {
            name: "Revue".into(),
            account_id: "perso".into(),
            cwd: dir.display().to_string(),
            model: Some("sonnet".into()),
            effort: Some("high".into()),
            permission_mode: Some("plan".into()),
            start_prompt: Some("/review".into()),
            worktree: None,
        });
        let mut f = NewSessionForm::default();
        f.apply_preset(&c.presets[0]);
        assert_eq!(f.account_id.as_deref(), Some("perso"));
        assert_eq!(f.model.as_deref(), Some("sonnet"));
        f.save_preset = true;
        f.preset_name = "  ".into();
        assert_eq!(validate_new_session(&f, &c).unwrap_err().name.as_deref(), Some("Nom du preset obligatoire"));
        f.preset_name = "Revue 2".into();
        let v = validate_new_session(&f, &c).unwrap();
        assert_eq!(v.options.args(), ["--model", "sonnet", "--effort", "high", "--permission-mode", "plan", "/review"]);
        assert_eq!(v.save_as.unwrap().name, "Revue 2");
    }

    #[test]
    fn new_session_rejects_unknown_account() {
        let c = cfg();
        let f = NewSessionForm {
            account_id: Some("supprime".into()),
            cwd: std::env::temp_dir().display().to_string(),
            ..Default::default()
        };
        assert_eq!(validate_new_session(&f, &c).unwrap_err().account.as_deref(), Some("Choisis un compte"));
    }
}
