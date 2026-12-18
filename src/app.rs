//! État global de l'application, raccourcis et mise en page.

use std::collections::HashMap;
use std::path::PathBuf;

use egui::{Color32, Key, Modifiers};
use egui_dock::{DockArea, DockState, Node, NodePath, Split};

use crate::account::Account;
use crate::bridge::install;
use crate::bridge::watch::{self, RunFiles, Watcher};
use crate::attach::{self, Picked, Picker};
use crate::auth::{self, AuthChecker, AuthState};
use crate::ui::login_window::{LoginAction, LoginWindow};
use crate::git::GitPoller;
use crate::preset::LaunchOptions;
use crate::insights::Activity;
use crate::notify;
use crate::usage;
use crate::session::Session;
use crate::transcript;
use crate::ui::shapes::SessionIcon;
use crate::config::{self, AppConfig};
use crate::dock::{HubTabViewer, cycle_tab};
use crate::launch::{self, LaunchError};
use crate::session::{SessionId, Sessions};
use crate::terminal::view::{cell_size, grid_size_for};
use crate::terminal::{SpawnSpec, Terminal, font};
use crate::theme::{self, Palette, ThemeMode};
use crate::ui::dialogs::{self, AddAccountForm, DialogAction, NewSessionForm};
use crate::palette::{Command, Item};
use crate::ui::broadcast::{self, BroadcastAction, BroadcastState};
use crate::ui::palette_window::{self, PaletteAction, PaletteState};
use crate::ui::config_window::ConfigWindow;
use crate::ui::diff_window::DiffWindow;
use crate::ui::history_dialog::{self, HistoryAction, HistoryState};
use crate::ui::{context_panel, sidebar, status};

/// Nombre maximal de frames pendant lesquelles on redonne le focus au terminal.
const REFOCUS_FRAMES: u8 = 30;

const DIGITS: [Key; 9] =
    [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];

/// Ctrl + chiffre de la rangée du haut, d'après la touche **physique** (en AZERTY,
/// la touche « 4 » produit l'apostrophe). Retire l'événement et renvoie l'index 0..9.
fn consume_ctrl_digit(input: &mut egui::InputState) -> Option<usize> {
    let mut found = None;
    input.events.retain(|e| match e {
        egui::Event::Key { key, physical_key, pressed: true, modifiers, .. }
            if found.is_none() && modifiers.ctrl && !modifiers.shift && !modifiers.alt =>
        {
            let k = physical_key.unwrap_or(*key);
            match DIGITS.iter().position(|d| *d == k) {
                Some(n) => {
                    found = Some(n);
                    false
                }
                None => true,
            }
        }
        _ => true,
    });
    found
}

/// Destination du résultat d'un sélecteur natif.
#[derive(Clone, Copy, Debug)]
enum PickTarget {
    Folder,
    Attach(SessionId),
}

/// Dialogue ouvert.
enum Dialog {
    AddAccount(AddAccountForm),
    NewSession(NewSessionForm),
    History(HistoryState),
    Broadcast(BroadcastState),
    Palette(PaletteState),
    Transfer(TransferState),
}

/// Dialogue « Continuer sur un autre compte ».
struct TransferState {
    session: SessionId,
    target: Option<String>,
    close_source: bool,
    error: Option<String>,
}

/// Application principale.
pub struct HubApp {
    ctx: egui::Context,
    theme: ThemeMode,
    sessions: Sessions,
    dock: DockState<SessionId>,
    account_colors: HashMap<String, Color32>,
    pending_close: Option<SessionId>,
    request_new: bool,
    error: Option<String>,
    sidebar_collapsed: bool,
    context_collapsed: bool,
    root: PathBuf,
    cfg: AppConfig,
    dialog: Option<Dialog>,
    last_account: Option<String>,
    program_override: Option<PathBuf>,
    modal_was_open: bool,
    refocus: u8,
    /// Le focus tenait déjà au début de la frame précédente.
    refocus_held: bool,
    watcher: Watcher,
    git: GitPoller,
    /// Sous-agent affiché dans le panneau contexte.
    /// Lecteurs de transcript des sous-agents, par session puis par agent.
    agent_readers: HashMap<SessionId, HashMap<String, transcript::StepReader>>,
    /// Plugins et skills lus pour (compte, dossier), relus toutes les 5 s au plus.
    extensions_cache: HashMap<(PathBuf, PathBuf), (std::time::Instant, context_panel::Extensions)>,
    /// Étapes du transcript du sous-agent ouvert : (chemin, date, étapes).
    /// Le panneau a demandé le diff.
    request_diff: bool,
    /// État de connexion des comptes.
    auth: AuthChecker,
    /// Vérifications initiales demandées (à la première frame).
    auth_requested: bool,
    /// Fenêtre de connexion ouverte.
    login: Option<LoginWindow>,
    /// Éditeur de configs ouvert.
    config_window: Option<ConfigWindow>,
    /// Fenêtre de diff ouverte.
    diff_window: Option<DiffWindow>,
    /// Sessions de la config déjà rouvertes au démarrage.
    restored: bool,
    /// Conversation reprise au démarrage, en attendant que Claude Code la confirme.
    resumed_from: HashMap<SessionId, (Option<String>, Option<PathBuf>)>,
    /// Renommage en cours dans le bandeau du haut : session et texte saisi.
    renaming: Option<(SessionId, String)>,
    /// Arguments `claude` de chaque lancement (tests, diagnostic).
    launch_log: Vec<Vec<String>>,
    /// Cache de l'historique (titres des transcripts déjà lus).
    history_cache: std::sync::Arc<std::sync::Mutex<crate::history::Cache>>,
    /// Envoi des notifications (toast Windows ; remplaçable dans les tests).
    notifier: notify::Sender,
    /// Dernière icône vue par session (détection des transitions).
    last_icons: HashMap<SessionId, SessionIcon>,
    /// Sélecteur natif en cours et sa destination.
    picker: Option<(PickTarget, Picker)>,
    /// Compte → message si les hooks n'ont pas pu être installés.
    bridge_warnings: HashMap<String, String>,
}

impl HubApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_root(&cc.egui_ctx, config::app_root())
    }

    /// Construit l'app sur un contexte egui avec ses données dans `root`
    /// (`%APPDATA%\claude-hub` en production, un dossier temporaire dans les tests).
    pub fn with_root(ctx: &egui::Context, root: PathBuf) -> Self {
        let cfg = AppConfig::load(&root);
        let theme = cfg.theme;
        crate::terminal::colors::set_theme(theme);
        watch::clear_run_dir(&root);
        let wake_ctx = ctx.clone();
        let watcher = Watcher::start(move || wake_ctx.request_repaint());
        theme::apply(ctx, theme);
        font::install_terminal_font(ctx);
        Self {
            ctx: ctx.clone(),
            theme,
            sessions: Sessions::default(),
            dock: DockState::new(Vec::new()),
            account_colors: HashMap::new(),
            pending_close: None,
            request_new: false,
            error: None,
            sidebar_collapsed: cfg.sidebar_collapsed,
            context_collapsed: cfg.context_collapsed,
            root,
            cfg,
            dialog: None,
            last_account: None,
            program_override: None,
            modal_was_open: false,
            refocus: 0,
            refocus_held: false,
            watcher,
            git: {
                let c = ctx.clone();
                GitPoller::start(move || c.request_repaint())
            },
            agent_readers: HashMap::new(),
            extensions_cache: HashMap::new(),
            request_diff: false,
            picker: None,
            history_cache: std::sync::Arc::default(),
            restored: false,
            resumed_from: HashMap::new(),
            renaming: None,
            launch_log: Vec::new(),
            diff_window: None,
            config_window: None,
            auth: {
                let c = ctx.clone();
                AuthChecker::start(auth::check_with_claude, move || c.request_repaint())
            },
            auth_requested: false,
            login: None,
            notifier: notify::toast_sender(),
            last_icons: HashMap::new(),
            bridge_warnings: HashMap::new(),
        }
    }

    /// Enregistre la config (thème, panneaux, comptes).
    fn persist(&mut self) {
        self.cfg.theme = self.theme;
        self.cfg.sidebar_collapsed = self.sidebar_collapsed;
        self.cfg.context_collapsed = self.context_collapsed;
        if let Err(e) = self.cfg.save(&self.root) {
            self.error = Some(format!("Impossible d'enregistrer la configuration : {e}"));
        }
    }

    fn initial_size(&self) -> crate::terminal::GridSize {
        grid_size_for(egui::vec2(800.0, 600.0), cell_size(&self.ctx))
    }

    fn insert_terminal(&mut self, name: String, account_id: Option<String>, cwd: PathBuf, term: Terminal) {
        let id = self.sessions.insert(name, account_id, cwd, term);
        self.dock.push_to_focused_leaf(id);
        self.focus_tab(id);
    }

    /// Lance `claude` pour `account` dans `cwd`, dans un nouvel onglet.
    fn launch_claude(
        &mut self,
        account: &Account,
        cwd: PathBuf,
        name: String,
        options: &LaunchOptions,
    ) -> Result<(), LaunchError> {
        if self.auth.state(&account.id) == AuthState::LoggedOut {
            return Err(LaunchError::NotLoggedIn);
        }
        let ctx = self.ctx.clone();
        let size = self.initial_size();
        let program = self.program_override.as_deref();
        // Hooks + statusline dans le settings.json du compte (idempotent).
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("claude-hub.exe"));
        match install::install(&account.config_dir(&self.root), &exe) {
            Ok(()) => self.bridge_warnings.remove(&account.id),
            Err(e) => self.bridge_warnings.insert(account.id.clone(), e.to_string()),
        };
        let id = self.sessions.peek_next_id();
        let run = RunFiles::for_session(&self.root, std::process::id(), id.0);
        self.launch_log.push(options.args());
        let req = launch::LaunchRequest {
            account,
            root: &self.root,
            cwd: &cwd,
            run: Some(&run),
            options,
            program,
        };
        let term = launch::launch_with(&req, size, move || ctx.request_repaint())?;
        self.last_account = Some(account.id.clone());
        self.insert_terminal(name, Some(account.id.clone()), cwd, term);
        if let Some(s) = self.sessions.get(id) {
            self.watcher.register(id.0, run, std::sync::Arc::clone(&s.insights));
        }
        Ok(())
    }

    /// « Nouvelle session » réglée sur un compte (le « + » du compte) ; s'il n'est pas
    /// connecté, ouvre plutôt sa fenêtre de connexion.
    fn open_new_session_for(&mut self, account_id: &str) {
        if self.auth.state(account_id) == AuthState::LoggedOut {
            self.open_login(account_id);
            return;
        }
        self.last_account = Some(account_id.to_owned());
        self.dialog = Some(Dialog::NewSession(NewSessionForm {
            account_id: Some(account_id.to_owned()),
            account_locked: true,
            ..Default::default()
        }));
    }

    /// Ouvre le bon dialogue : « Ajouter un compte » s'il n'y en a aucun.
    fn open_new_dialog(&mut self) {
        self.dialog = Some(if self.cfg.accounts.is_empty() {
            Dialog::AddAccount(AddAccountForm::new(&self.cfg))
        } else {
            let account_id = self
                .last_account
                .clone()
                .or_else(|| self.cfg.accounts.first().map(|a| a.id.clone()));
            Dialog::NewSession(NewSessionForm { account_id, ..Default::default() })
        });
    }

    /// Reprend une session passée (`claude --resume <id>`) dans son dossier d'origine.
    fn resume(&mut self, entry: &crate::history::Entry) -> Result<(), String> {
        let account = self
            .cfg
            .accounts
            .iter()
            .find(|a| a.id == entry.account_id)
            .cloned()
            .ok_or("Compte introuvable")?;
        let cwd = entry.cwd.clone().filter(|p| p.is_dir()).ok_or("Le dossier d'origine n'existe plus")?;
        let options = LaunchOptions { resume: Some(entry.session_id.clone()), ..Default::default() };
        // Nom donné par l'utilisateur à cette conversation, sinon début du titre.
        let custom = self.cfg.session_names.get(&entry.session_id).cloned();
        let name = custom.clone().unwrap_or_else(|| entry.title.chars().take(30).collect());
        let id = self.sessions.peek_next_id();
        self.launch_claude(&account, cwd, name, &options).map_err(|e| e.to_string())?;
        if custom.is_some()
            && let Some(s) = self.sessions.get_mut(id)
        {
            s.renamed = true;
        }
        Ok(())
    }

    /// Colle `text` puis Entrée dans chaque session (les sessions arrêtées sont ignorées).
    pub fn send_to(&self, ids: &[SessionId], text: &str) {
        for id in ids {
            let Some(s) = self.sessions.get(*id).filter(|s| s.is_running()) else { continue };
            let bracketed = s.terminal.term().lock().mode().contains(alacritty_terminal::term::TermMode::BRACKETED_PASTE);
            let bytes = broadcast::payload(text, bracketed);
            if !bytes.is_empty() {
                s.terminal.write(bytes);
            }
        }
    }

    /// Texte visible d'une session (tests, palette).
    pub fn session_screen(&self, id: SessionId) -> String {
        let Some(s) = self.sessions.get(id) else { return String::new() };
        let term = s.terminal.term().lock();
        let mut out = String::new();
        let mut last = None;
        for cell in term.grid().display_iter() {
            if last.is_some_and(|l| l != cell.point.line) {
                out.push('\n');
            }
            last = Some(cell.point.line);
            out.push(cell.c);
        }
        out
    }

    /// Identifiants des sessions, dans l'ordre de création.
    pub fn session_ids(&self) -> Vec<SessionId> {
        self.sessions.iter().map(|s| s.id).collect()
    }

    /// Entrées de la palette : actions, sessions, comptes.
    fn palette_items(&self) -> Vec<Item> {
        let item = |label: &str, shortcut, command| Item { label: label.to_owned(), shortcut, command };
        let mut items = vec![
            item("Nouvelle session", "Ctrl+N", Command::NewSession),
            item("Historique des sessions", "Ctrl+Maj+H", Command::History),
            item("Envoi groupé", "Ctrl+Maj+Entrée", Command::Broadcast),
            item("Voir le diff de la session", "Ctrl+Maj+D", Command::Diff),
            item("Basculer le thème clair / sombre", "Ctrl+Maj+T", Command::ToggleTheme),
            item("Replier la barre latérale", "Ctrl+Maj+B", Command::ToggleSidebar),
            item("Replier le panneau contexte", "Ctrl+Maj+J", Command::ToggleContext),
            item("Ajouter un compte", "", Command::AddAccount),
            item("Activer / couper les notifications", "", Command::ToggleNotifications),
            item("Rouvrir les sessions au démarrage : oui / non", "", Command::ToggleRestore),
        ];
        for a in &self.cfg.accounts {
            items.push(Item { label: format!("Configurer le compte : {}", a.name), shortcut: "", command: Command::Configure(a.id.clone()) });
            items.push(Item { label: format!("Se connecter : {}", a.name), shortcut: "", command: Command::Login(a.id.clone()) });
            items.push(Item { label: format!("Plugins et skills : {}", a.name), shortcut: "", command: Command::Plugins(a.id.clone()) });
        }
        for s in self.sessions.iter() {
            items.push(Item { label: format!("Aller à : {}", s.name), shortcut: "", command: Command::GoTo(s.id) });
            if s.account_id.is_some() && self.cfg.accounts.len() > 1 {
                items.push(Item {
                    label: format!("Continuer sur un autre compte : {}", s.name),
                    shortcut: "",
                    command: Command::Transfer(s.id),
                });
            }
        }
        items
    }

    fn run_command(&mut self, cmd: Command) {
        self.dialog = None;
        match cmd {
            Command::NewSession => self.open_new_dialog(),
            Command::History => self.open_history(),
            Command::Broadcast => self.dialog = Some(Dialog::Broadcast(BroadcastState::default())),
            Command::Diff => self.open_diff(),
            Command::ToggleTheme => self.toggle_theme(),
            Command::ToggleSidebar => {
                self.sidebar_collapsed = !self.sidebar_collapsed;
                self.persist();
            }
            Command::ToggleContext => {
                self.context_collapsed = !self.context_collapsed;
                self.persist();
            }
            Command::AddAccount => self.dialog = Some(Dialog::AddAccount(AddAccountForm::new(&self.cfg))),
            Command::ToggleRestore => {
                self.cfg.restore_sessions = !self.cfg.restore_sessions;
                self.persist();
            }
            Command::ToggleNotifications => {
                self.cfg.notifications = !self.cfg.notifications;
                self.persist();
            }
            Command::Configure(id) => self.open_config(&id),
            Command::Login(id) => self.open_login(&id),
            Command::Plugins(id) => self.open_plugins(&id),
            Command::Transfer(id) => self.open_transfer(id),
            Command::GoTo(id) => self.focus_tab(id),
        }
    }

    /// Ouvre le diff de la session active (Ctrl+D).
    fn open_diff(&mut self) {
        let Some(id) = self.active_tab() else { return };
        let Some(s) = self.sessions.get(id) else { return };
        // Dossier réel de la session (worktree inclus) d'après la statusline, sinon celui du lancement.
        let cwd = s
            .insights()
            .status
            .current_dir
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| s.cwd.clone());
        let c = self.ctx.clone();
        self.diff_window = Some(DiffWindow::new(s.name.clone(), cwd, move || c.request_repaint()));
        self.refocus = 0;
        self.refocus_held = false;
        self.modal_was_open = false;
    }

    /// Plugins et skills du compte et du dossier (lecture disque au plus toutes les 5 s).
    fn extensions_for(&mut self, config_dir: &std::path::Path, cwd: &std::path::Path) -> context_panel::Extensions {
        let key = (config_dir.to_path_buf(), cwd.to_path_buf());
        if let Some((t, e)) = self.extensions_cache.get(&key)
            && t.elapsed() < std::time::Duration::from_secs(5)
        {
            return e.clone();
        }
        let settings = crate::configs::read_text(&config_dir.join("settings.json"));
        let e = context_panel::Extensions {
            plugins: crate::plugins::list_plugins(config_dir, &settings),
            account_skills: crate::plugins::list_skills(config_dir, &settings),
            project_skills: crate::plugins::list_project_skills(cwd),
        };
        self.extensions_cache.insert(key, (std::time::Instant::now(), e.clone()));
        e
    }

    /// Ouvre l'onglet « Plugins & skills » d'un compte.
    fn open_plugins(&mut self, account_id: &str) {
        self.open_config(account_id);
        if let Some(w) = self.config_window.take() {
            self.config_window = Some(w.with_tab(crate::ui::config_window::Tab::Plugins));
        }
    }

    /// Ouvre l'éditeur de configs d'un compte.
    fn open_config(&mut self, account_id: &str) {
        if let Some(a) = self.cfg.accounts.iter().find(|a| a.id == account_id) {
            self.config_window = Some(ConfigWindow::new(&a.name, a.config_dir(&self.root)));
            // La fenêtre prend le clavier : pas de retour automatique au terminal.
            self.refocus = 0;
            self.refocus_held = false;
            self.modal_was_open = false;
        }
    }

    /// Ouvre l'historique (Ctrl+H).
    fn open_history(&mut self) {
        let c = self.ctx.clone();
        let cache = std::sync::Arc::clone(&self.history_cache);
        let st = HistoryState::start(self.cfg.accounts.clone(), self.root.clone(), cache, move || c.request_repaint());
        self.dialog = Some(Dialog::History(st));
    }

    /// Applique le résultat d'un sélecteur natif.
    fn poll_picker(&mut self) {
        let Some((target, picker)) = &self.picker else { return };
        let attach::PickState::Done(result) = picker.poll() else { return };
        let target = *target;
        self.picker = None;
        match (target, result) {
            (PickTarget::Folder, Some(Picked::Folder(dir))) => {
                if let Some(Dialog::NewSession(form)) = &mut self.dialog {
                    form.cwd = dir.display().to_string();
                    if form.name.trim().is_empty() {
                        form.errors.cwd = None;
                    }
                }
            }
            (PickTarget::Attach(id), Some(Picked::Files(files))) => {
                if let Some(s) = self.sessions.get(id) {
                    s.terminal.write(attach::references(&files).into_bytes());
                }
                self.focus_tab(id);
            }
            _ => {}
        }
    }

    fn handle_dialog(&mut self, ctx: &egui::Context, palette: &Palette) {
        let Some(mut dialog) = self.dialog.take() else { return };
        let keep = match &mut dialog {
            Dialog::Transfer(st) => {
                let current = self.sessions.get(st.session).and_then(|s| s.account_id.clone());
                let name = self.sessions.get(st.session).map(|s| s.name.clone()).unwrap_or_default();
                let mut action = DialogAction::None;
                let response = egui::Modal::new(egui::Id::unique("transfer")).show(ctx, |ui| {
                    ui.set_width(460.0);
                    ui.heading("Continuer sur un autre compte");
                    ui.label(format!("La conversation « {name} » sera reprise sur le compte choisi."));
                    ui.add_space(6.0);
                    for a in &self.cfg.accounts {
                        if Some(&a.id) == current.as_ref() {
                            continue;
                        }
                        let logged_out = self.auth.state(&a.id) == AuthState::LoggedOut;
                        let label = if logged_out { format!("■ {} (non connecté)", a.name) } else { format!("■ {}", a.name) };
                        let text = egui::RichText::new(label).color(a.color.color(self.theme));
                        ui.add_enabled_ui(!logged_out, |ui| {
                            ui.radio_value(&mut st.target, Some(a.id.clone()), text);
                        });
                    }
                    ui.checkbox(&mut st.close_source, "Fermer la session d'origine");
                    if let Some(e) = &st.error {
                        ui.label(egui::RichText::new(e).color(palette.danger));
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Annuler").clicked() {
                            action = DialogAction::Cancel;
                        }
                        if ui.add_enabled(st.target.is_some(), egui::Button::new("Continuer")).clicked() {
                            action = DialogAction::Submit;
                        }
                    });
                });
                if response.should_close() && action == DialogAction::None {
                    action = DialogAction::Cancel;
                }
                match action {
                    DialogAction::Submit => {
                        let (sid, target, close) = (st.session, st.target.clone().unwrap_or_default(), st.close_source);
                        match self.transfer_session(sid, &target, close) {
                            Ok(()) => false,
                            Err(e) => {
                                st.error = Some(e);
                                true
                            }
                        }
                    }
                    DialogAction::Cancel => false,
                    _ => true,
                }
            }
            Dialog::Palette(st) => {
                let items = self.palette_items();
                match palette_window::show(ctx, st, &items, palette) {
                    PaletteAction::None => true,
                    PaletteAction::Cancel => false,
                    PaletteAction::Run(cmd) => {
                        self.run_command(cmd);
                        // La commande a pu ouvrir un autre dialogue : ne pas l'écraser.
                        return;
                    }
                }
            }
            Dialog::Broadcast(st) => {
                let targets: Vec<(SessionId, String)> =
                    self.sessions.iter().filter(|s| s.is_running()).map(|s| (s.id, s.name.clone())).collect();
                match broadcast::show(ctx, st, &targets, palette) {
                    BroadcastAction::None => true,
                    BroadcastAction::Cancel => false,
                    BroadcastAction::Send(ids, text) => {
                        self.send_to(&ids, &text);
                        false
                    }
                }
            }
            Dialog::History(st) => match history_dialog::show(ctx, st, &self.cfg.accounts, self.theme, palette) {
                HistoryAction::None => true,
                HistoryAction::Cancel => false,
                HistoryAction::Resume(entry) => match self.resume(&entry) {
                    Ok(()) => false,
                    Err(e) => {
                        st.error = Some(e);
                        true
                    }
                },
            },
            Dialog::AddAccount(form) => match dialogs::add_account_ui(ctx, form, self.theme, palette) {
                DialogAction::None | DialogAction::PickFolder => true,
                DialogAction::Cancel => false,
                DialogAction::Submit => match dialogs::submit_add_account(form, &self.cfg) {
                    Err(e) => {
                        form.error = Some(e);
                        true
                    }
                    Ok(account) => {
                        self.add_account(account);
                        false
                    }
                },
            },
            Dialog::NewSession(form) => {
                match dialogs::new_session_ui(ctx, form, &self.cfg, self.theme, palette) {
                    DialogAction::None => true,
                    DialogAction::Cancel => false,
                    DialogAction::PickFolder => {
                        let c = self.ctx.clone();
                        let start = Some(PathBuf::from(form.cwd.trim())).filter(|p| p.is_dir());
                        self.picker = Some((PickTarget::Folder, Picker::folder(start, move || c.request_repaint())));
                        true
                    }
                    DialogAction::Submit => match dialogs::validate_new_session(form, &self.cfg) {
                        Err(errors) => {
                            form.errors = errors;
                            true
                        }
                        Ok(v) => match self.launch_claude(&v.account, v.cwd, v.name, &v.options) {
                            Ok(()) => {
                                if let Some(p) = v.save_as {
                                    self.cfg.presets.retain(|x| x.name != p.name);
                                    self.cfg.presets.push(p);
                                    self.persist();
                                }
                                false
                            }
                            Err(e) => {
                                form.errors = dialogs::FieldErrors::default();
                                match e {
                                    LaunchError::CwdMissing(_) => form.errors.cwd = Some(e.to_string()),
                                    LaunchError::NotLoggedIn => form.errors.account = Some(e.to_string()),
                                    _ => form.errors.launch = Some(e.to_string()),
                                }
                                true
                            }
                        },
                    },
                }
            }
        };
        if keep {
            self.dialog = Some(dialog);
        }
    }

    /// Enregistre le compte, crée son dossier et ouvre la fenêtre de connexion.
    /// Aucune session n'est créée : l'utilisateur en lance une ensuite s'il le veut.
    fn add_account(&mut self, account: Account) {
        self.cfg.accounts.push(account.clone());
        self.persist();
        self.open_login(&account.id);
    }

    /// Ouvre la fenêtre de connexion d'un compte (`claude auth login`).
    fn open_login(&mut self, account_id: &str) {
        let Some(account) = self.cfg.accounts.iter().find(|a| a.id == account_id).cloned() else { return };
        let ctx = self.ctx.clone();
        let size = grid_size_for(egui::vec2(720.0, 300.0), cell_size(&self.ctx));
        let term = launch::spawn_login(&account, &self.root, self.program_override.as_deref(), size, move || {
            ctx.request_repaint();
        })
        .map_err(|e| e.to_string());
        self.login = Some(LoginWindow::new(account.id.clone(), account.name.clone(), term));
        self.refocus = 0;
        self.refocus_held = false;
        self.modal_was_open = false;
        self.ctx.memory_mut(|m| m.request_focus(egui::Id::unique(("login-term", account.id.as_str()))));
    }

    /// Reprend la conversation d'une session sur un autre compte (à la demande de
    /// l'utilisateur, jamais automatiquement) : le transcript est copié dans le compte
    /// choisi puis repris avec `--resume`. `close_source` ferme la session d'origine.
    pub fn transfer_session(&mut self, id: SessionId, target_id: &str, close_source: bool) -> Result<(), String> {
        let session = self.sessions.get(id).ok_or("Session introuvable")?;
        if session.account_id.as_deref() == Some(target_id) {
            return Err("La session est déjà sur ce même compte".into());
        }
        let transcript = session
            .insights()
            .transcript_path
            .filter(|p| p.is_file())
            .ok_or("Pas encore de conversation à transférer : envoie d'abord un message à Claude")?;
        let source = session
            .account_id
            .as_ref()
            .and_then(|id| self.cfg.accounts.iter().find(|a| &a.id == id))
            .ok_or("Compte d'origine introuvable")?;
        let transcript = crate::transfer::validate_transcript(&transcript, &source.config_dir(&self.root))?;
        let target = self.cfg.accounts.iter().find(|a| a.id == target_id).cloned().ok_or("Compte introuvable")?;
        let (cwd, name) = (session.cwd.clone(), format!("{} → {}", session.name, target.name));
        let copied = crate::transfer::copy_transcript(&transcript, &target.config_dir(&self.root), &cwd)
            .map_err(|e| format!("Copie de la conversation impossible : {e}"))?;
        let options = LaunchOptions { resume: Some(copied.to_string_lossy().into_owned()), ..Default::default() };
        self.launch_claude(&target, cwd, name, &options).map_err(|e| e.to_string())?;
        if close_source {
            self.close_now(id);
        }
        Ok(())
    }

    fn open_transfer(&mut self, id: SessionId) {
        let current = self.sessions.get(id).and_then(|s| s.account_id.clone());
        let target = self
            .cfg
            .accounts
            .iter()
            .find(|a| Some(&a.id) != current.as_ref() && self.auth.state(&a.id) != AuthState::LoggedOut)
            .map(|a| a.id.clone());
        self.dialog = Some(Dialog::Transfer(TransferState { session: id, target, close_source: true, error: None }));
    }

    /// Sessions à mémoriser : celles d'un compte, avec leur conversation si elle a commencé.
    fn snapshot_sessions(&self) -> Vec<crate::config::SavedSession> {
        self.sessions
            .iter()
            // Onglet encore ouvert = mémorisé, même arrêté : à l'extinction du PC, Windows tue
            // `claude` avant l'app. Seule la fermeture de l'onglet fait oublier la session.
            .filter_map(|s| {
                let account_id = s.account_id.clone()?;
                let ins = s.insights();
                let fallback = self.resumed_from.get(&s.id).cloned().unwrap_or_default();
                Some(crate::config::SavedSession {
                    name: s.name.clone(),
                    account_id,
                    cwd: s.cwd.clone(),
                    claude_session_id: ins.claude_session_id.or(fallback.0),
                    transcript: ins.transcript_path.or(fallback.1),
                    renamed: s.renamed,
                })
            })
            .collect()
    }

    /// Met à jour la mémoire des sessions dans config.toml (seulement si elle change).
    fn update_saved_sessions(&mut self) {
        let snap = self.snapshot_sessions();
        let mut changed = false;
        // Nom choisi + conversation connue → nom retenu pour cette conversation.
        for s in snap.iter().filter(|s| s.renamed) {
            if let Some(cid) = &s.claude_session_id
                && self.cfg.session_names.get(cid) != Some(&s.name)
            {
                self.cfg.session_names.insert(cid.clone(), s.name.clone());
                changed = true;
            }
        }
        if snap != self.cfg.open_sessions {
            self.cfg.open_sessions = snap;
            changed = true;
        }
        if changed {
            self.persist();
        }
    }

    /// Renomme une session (le nom est enregistré à la frame suivante).
    pub fn rename_session(&mut self, id: SessionId, name: &str) -> bool {
        let ok = self.sessions.rename(id, name);
        if ok {
            self.update_saved_sessions();
        }
        ok
    }

    pub fn saved_sessions(&self) -> &[crate::config::SavedSession] {
        &self.cfg.open_sessions
    }

    pub fn session_names(&self) -> &std::collections::BTreeMap<String, String> {
        &self.cfg.session_names
    }

    /// Rouvre les sessions mémorisées (une fois, au démarrage).
    fn restore_sessions(&mut self) {
        if std::mem::replace(&mut self.restored, true) || !self.cfg.restore_sessions {
            return;
        }
        let saved = self.cfg.open_sessions.clone();
        let mut errors = Vec::new();
        for s in saved {
            let Some(account) = self.cfg.accounts.iter().find(|a| a.id == s.account_id).cloned() else { continue };
            // Transcript accepté seulement s'il est dans le dossier du compte ; sinon l'identifiant.
            let transcript = s
                .transcript
                .as_ref()
                .and_then(|t| crate::transfer::validate_transcript(t, &account.config_dir(&self.root)).ok());
            let resume = transcript.map(|t| t.to_string_lossy().into_owned()).or_else(|| s.claude_session_id.clone());
            let options = LaunchOptions { resume, ..Default::default() };
            let id = self.sessions.peek_next_id();
            match self.launch_claude(&account, s.cwd.clone(), s.name.clone(), &options) {
                Ok(()) => {
                    self.resumed_from.insert(id, (s.claude_session_id.clone(), s.transcript.clone()));
                    if let Some(x) = self.sessions.get_mut(id) {
                        x.renamed = s.renamed;
                    }
                }
                Err(e) => errors.push(format!("« {} » : {e}", s.name)),
            }
        }
        if !errors.is_empty() {
            self.error = Some(format!("Sessions non rouvertes :\n{}", errors.join("\n")));
        }
    }

    /// Fermeture de l'app : mémorise les sessions ouvertes, puis les arrête.
    pub fn on_quit(&mut self) {
        self.cfg.open_sessions = self.snapshot_sessions();
        self.persist();
        self.shutdown();
    }

    pub fn session_name(&self, id: SessionId) -> String {
        self.sessions.get(id).map(|s| s.name.clone()).unwrap_or_default()
    }

    /// Arguments `claude` de chaque lancement, dans l'ordre.
    pub fn launch_log(&self) -> &[Vec<String>] {
        &self.launch_log
    }

    /// Remplace la vérification de connexion (tests).
    pub fn set_auth_check(&mut self, check: impl Fn(&std::path::Path) -> Option<bool> + Send + 'static) {
        let c = self.ctx.clone();
        self.auth = AuthChecker::start(check, move || c.request_repaint());
        self.auth_requested = false;
    }

    /// État de connexion d'un compte.
    pub fn account_auth(&self, account_id: &str) -> AuthState {
        self.auth.state(account_id)
    }

    /// Une fenêtre de connexion est ouverte.
    pub fn login_open(&self) -> bool {
        self.login.is_some()
    }

    /// Lance `program` à la place de `claude` (tests).
    pub fn set_program_override(&mut self, program: PathBuf) {
        self.program_override = Some(program);
    }

    /// Toutes les zones du dock sont sans barre d'onglets (les sessions sont à gauche).
    pub fn tab_bars_hidden(&self) -> bool {
        self.dock.iter_leaves().all(|(_, l)| l.tab_bar_hidden)
    }

    /// Le terminal de l'onglet actif a le focus clavier.
    pub fn terminal_has_focus(&mut self) -> bool {
        let Some(id) = self.active_tab() else { return false };
        self.ctx.memory(|m| m.has_focus(egui::Id::unique(("terminal", id.0))))
    }

    /// Position de l'onglet actif dans l'ordre des onglets.
    pub fn active_index(&mut self) -> Option<usize> {
        let id = self.active_tab()?;
        self.tab_order().iter().position(|&t| t == id)
    }

    pub fn account_count(&self) -> usize {
        self.cfg.accounts.len()
    }

    pub fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// Ouvre un onglet `cmd.exe` sans compte dans le dossier courant (tests, dépannage).
    pub fn open_shell(&mut self) {
        let spec = SpawnSpec {
            program: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
            args: Vec::new(),
            cwd: std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir()),
            env: HashMap::new(),
        };
        let n = self.sessions.len() + 1;
        let ctx = self.ctx.clone();
        match Terminal::spawn(&spec, self.initial_size(), move || ctx.request_repaint()) {
            Ok(term) => self.insert_terminal(format!("terminal {n}"), None, spec.cwd.clone(), term),
            Err(e) => self.error = Some(format!("Échec du lancement : {e}")),
        }
    }

    /// Onglet actif du panneau focalisé, sinon du premier panneau.
    fn active_tab(&mut self) -> Option<SessionId> {
        if let Some((_, t)) = self.dock.find_active_focused() {
            return Some(*t);
        }
        self.dock
            .iter_leaves()
            .find_map(|(_, leaf)| leaf.tabs.get(leaf.active.0).copied())
    }

    fn tab_order(&self) -> Vec<SessionId> {
        self.dock.iter_all_tabs().map(|(_, t)| *t).collect()
    }

    fn focus_tab(&mut self, id: SessionId) {
        if let Some(path) = self.dock.find_tab(&id) {
            let _ = self.dock.set_active_tab(path);
            self.dock.set_focused_node_and_surface(NodePath { surface: path.surface, node: path.node });
            self.ctx.memory_mut(|m| m.request_focus(egui::Id::unique(("terminal", id.0))));
        }
    }

    /// Demande la fermeture d'un onglet : confirmation si la session tourne.
    fn request_close(&mut self, id: SessionId) {
        match self.sessions.get(id) {
            Some(s) if s.is_running() => self.pending_close = Some(id),
            _ => self.close_now(id),
        }
    }

    fn close_now(&mut self, id: SessionId) {
        if let Some(path) = self.dock.find_tab(&id) {
            self.dock.remove_tab(path);
        }
        self.sessions.remove(id);
        self.watcher.unregister(id.0);
        self.agent_readers.remove(&id);
    }

    /// Déplace l'onglet actif dans un nouveau panneau à droite.
    fn split_active_right(&mut self) {
        let Some(id) = self.active_tab() else { return };
        let Some(path) = self.dock.find_tab(&id) else { return };
        let node = NodePath { surface: path.surface, node: path.node };
        let alone = self.dock.leaf(node).map(|l| l.tabs.len() <= 1).unwrap_or(true);
        if alone {
            return;
        }
        self.dock.remove_tab(path);
        self.dock.split(node, Split::Right, 0.5, Node::leaf(id));
        self.focus_tab(id);
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // Dans un champ texte (éditeur de configs…), les raccourcis restent au champ.
        if ctx.text_edit_focused() {
            return;
        }
        let ctrl = Modifiers::CTRL;
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        // Ctrl+Maj : Ctrl+B (tâche en arrière-plan) et Ctrl+J (saut de ligne) restent à Claude Code.
        let (sidebar, context) =
            ctx.input_mut(|i| (i.consume_key(ctrl_shift, Key::B), i.consume_key(ctrl_shift, Key::J)));
        self.sidebar_collapsed ^= sidebar;
        self.context_collapsed ^= context;
        if sidebar || context {
            self.persist();
        }
        if ctx.input_mut(|i| i.consume_key(ctrl, Key::K)) {
            self.dialog = Some(Dialog::Palette(PaletteState::default()));
        }
        if ctx.input_mut(|i| i.consume_key(ctrl_shift, Key::Enter)) {
            self.dialog = Some(Dialog::Broadcast(BroadcastState::default()));
        }
        if ctx.input_mut(|i| i.consume_key(ctrl_shift, Key::D)) {
            self.open_diff();
        }
        if ctx.input_mut(|i| i.consume_key(ctrl_shift, Key::H)) {
            self.open_history();
        }
        let (new, close, prev, next, split, theme, digit) = ctx.input_mut(|i| {
            let digit = consume_ctrl_digit(i);
            (
                i.consume_key(ctrl, Key::N),
                i.consume_key(ctrl, Key::W),
                i.consume_key(ctrl_shift, Key::Tab),
                i.consume_key(ctrl, Key::Tab),
                i.consume_key(ctrl, Key::Backslash),
                i.consume_key(ctrl_shift, Key::T),
                digit,
            )
        });
        if new {
            self.request_new = true;
        }
        if close && let Some(id) = self.active_tab() {
            self.request_close(id);
        }
        if prev || next {
            let current = self.active_tab();
            if let Some(id) = cycle_tab(&self.tab_order(), current, next && !prev) {
                self.focus_tab(id);
            }
        }
        if let Some(n) = digit && let Some(&id) = self.tab_order().get(n) {
            self.focus_tab(id);
        }
        if split {
            self.split_active_right();
        }
        if theme {
            self.toggle_theme();
        }
    }

    fn toggle_theme(&mut self) {
        self.theme = self.theme.toggled();
        theme::apply(&self.ctx, self.theme);
        crate::terminal::colors::set_theme(self.theme);
        self.persist();
    }

    pub fn sidebar_collapsed(&self) -> bool {
        self.sidebar_collapsed
    }

    pub fn context_collapsed(&self) -> bool {
        self.context_collapsed
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        egui::Panel::top("topbar").exact_size(30.0).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(egui::RichText::new("claude-hub").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = match self.theme {
                        ThemeMode::Dark => "◐ Thème clair",
                        ThemeMode::Light => "◐ Thème sombre",
                    };
                    if ui.button(label).on_hover_text("Ctrl+Maj+T").clicked() {
                        self.toggle_theme();
                    }
                    if ui
                        .checkbox(&mut self.cfg.notifications, "Notifications")
                        .on_hover_text("Notification Windows quand une session attend ta permission ou a terminé")
                        .changed()
                    {
                        self.persist();
                    }
                    ui.label(egui::RichText::new("Ctrl+N nouvelle session").color(palette.text_muted).size(12.0));
                });
            });
        });
    }

    fn global_bar(&self, ui: &mut egui::Ui, palette: &Palette) {
        egui::Panel::bottom("statusbar").exact_size(status::BAR_HEIGHT).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let waiting = self
                    .sessions
                    .iter()
                    .filter(|s| s.is_running() && s.insights().activity == Activity::WaitingPermission)
                    .count();
                let text = status::global_summary(self.sessions.len(), self.sessions.running_count(), waiting);
                ui.label(egui::RichText::new(text).size(status::BAR_TEXT).color(palette.text_muted));
            });
        });
    }

    fn side_panels(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let active = self.active_tab();
        let width = if self.sidebar_collapsed { sidebar::WIDTH_COLLAPSED } else { sidebar::WIDTH };
        let mut groups: Vec<sidebar::Group<'_>> = self
            .cfg
            .accounts
            .iter()
            .map(|a| sidebar::Group {
                title: a.name.clone(),
                color: Some(a.color.color(self.theme)),
                sessions: self
                    .sessions
                    .iter()
                    .filter(|s| s.account_id.as_deref() == Some(a.id.as_str()))
                    .map(|s| s.id)
                    .collect(),
                label: &a.name,
                account_id: Some(a.id.clone()),
                auth: self.auth.state(&a.id),
                usage: self.cfg.usage.get(&a.id).map(|u| {
                    let mut tip = usage::tooltip(u, context_panel::now_unix());
                    let cost: f64 = self
                        .sessions
                        .iter()
                        .filter(|s| s.account_id.as_deref() == Some(a.id.as_str()))
                        .filter_map(|s| s.insights().status.cost_usd)
                        .sum();
                    if cost > 0.0 {
                        tip.push_str(&format!("\nSessions ouvertes : {cost:.2} $"));
                    }
                    (*u, tip)
                }),
            })
            .collect();
        let orphans: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|s| s.account_id.as_ref().is_none_or(|id| !self.cfg.accounts.iter().any(|a| &a.id == id)))
            .map(|s| s.id)
            .collect();
        if !orphans.is_empty() {
            groups.push(sidebar::Group {
                title: "Sans compte".to_owned(),
                color: None,
                sessions: orphans,
                label: "Sans compte",
                account_id: None,
                auth: AuthState::Unknown,
                usage: None,
            });
        }
        let collapsed = self.sidebar_collapsed;
        let (side, add) = egui::Panel::left("sidebar")
            .exact_size(width)
            .resizable(false)
            .show(ui, |ui| {
                let add = ui
                    .horizontal(|ui| {
                        if !collapsed {
                            sidebar::section_title(ui, "Comptes", palette);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = if collapsed { "+" } else { "+ Compte" };
                            ui.small_button(label).on_hover_text("Ajouter un compte").clicked()
                        })
                        .inner
                    })
                    .inner;
                (sidebar::show(ui, collapsed, &groups, &self.sessions, active, palette), add)
            })
            .inner;
        if let Some(id) = side.clicked {
            self.focus_tab(id);
        }
        if let Some(id) = side.transfer {
            self.open_transfer(id);
        }
        if let Some(id) = side.login {
            self.open_login(&id);
        }
        if let Some(id) = side.new_session {
            self.open_new_session_for(&id);
        }
        if let Some(id) = side.close {
            self.request_close(id);
        }
        if let Some(id) = side.plugins {
            self.open_plugins(&id);
        }
        if let Some(id) = side.configure {
            self.open_config(&id);
        }
        if add {
            self.dialog = Some(Dialog::AddAccount(AddAccountForm::new(&self.cfg)));
        }
        if !self.context_collapsed {
            let ext_key = active.and_then(|id| self.sessions.get(id)).and_then(|s| {
                let a = self.cfg.accounts.iter().find(|a| Some(&a.id) == s.account_id.as_ref())?;
                Some((a.config_dir(&self.root), s.cwd.clone()))
            });
            let extensions = ext_key.map(|(cfg, cwd)| self.extensions_for(&cfg, &cwd));
            let session = active.and_then(|id| self.sessions.get(id));
            let insights = session.filter(|s| s.account_id.is_some()).map(Session::insights);
            if let Some(s) = session {
                self.git.request(&s.cwd);
            }
            let git = session.and_then(|s| self.git.get(&s.cwd));
            let account = session
                .and_then(|s| s.account_id.as_ref())
                .and_then(|id| self.cfg.accounts.iter().find(|a| &a.id == id));
            let manage_id = account.map(|a| a.id.clone());
            let data = context_panel::PanelData {
                session,
                account: account.map(|a| a.name.as_str()),
                insights: insights.as_ref(),
                git,
                warning: account.and_then(|a| self.bridge_warnings.get(&a.id)).map(String::as_str),
                extensions: extensions.as_ref(),
            };
            let action = egui::Panel::right("context")
                .exact_size(context_panel::WIDTH)
                .resizable(false)
                .show(ui, |ui| context_panel::show(ui, &data, palette))
                .inner;
            match action {
                Some(context_panel::PanelAction::OpenDiff) => self.request_diff = true,
                Some(context_panel::PanelAction::ManagePlugins) => {
                    if let Some(id) = manage_id {
                        self.open_plugins(&id);
                    }
                }
                None => {}
            }
        }
    }

    fn confirm_close_modal(&mut self, ctx: &egui::Context) {
        let Some(id) = self.pending_close else { return };
        let name = self.sessions.get(id).map(|s| s.name.clone()).unwrap_or_default();
        let mut decision = None;
        let modal = egui::Modal::new(egui::Id::unique("confirm_close")).show(ctx, |ui| {
            ui.heading("Arrêter la session ?");
            ui.label(format!("« {name} » tourne encore. La fermer arrête le processus."));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Annuler").clicked() {
                    decision = Some(false);
                }
                if ui.button("Arrêter").clicked() {
                    decision = Some(true);
                }
            });
            if decision.is_none() && dialogs::enter_submits(ui) {
                decision = Some(true);
            }
        });
        if modal.should_close() && decision.is_none() {
            decision = Some(false);
        }
        match decision {
            Some(true) => {
                self.pending_close = None;
                self.close_now(id);
            }
            Some(false) => self.pending_close = None,
            None => {}
        }
    }
}

impl HubApp {
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    pub fn running_count(&self) -> usize {
        self.sessions.running_count()
    }

    pub fn pending_close(&self) -> Option<SessionId> {
        self.pending_close
    }

    /// Lance une session `claude` pour le compte `account_id` (palette, presets, tests).
    pub fn launch_session(&mut self, account_id: &str, cwd: PathBuf, name: String) -> Result<(), String> {
        let account = self
            .cfg
            .accounts
            .iter()
            .find(|a| a.id == account_id)
            .cloned()
            .ok_or_else(|| format!("Compte inconnu : {account_id}"))?;
        self.launch_claude(&account, cwd, name, &LaunchOptions::default()).map_err(|e| e.to_string())
    }

    /// Remplace l'envoi des notifications (tests).
    pub fn set_notifier(&mut self, sender: notify::Sender) {
        self.notifier = sender;
    }

    /// Notifie les passages à ▲ (permission) et ✓ (terminée).
    fn update_notifications(&mut self, window_focused: bool) {
        let active = self.active_tab();
        let mut current = HashMap::new();
        for s in self.sessions.iter() {
            let icon = SessionIcon::for_session(s.terminal.state(), &s.insights());
            let prev = self.last_icons.get(&s.id).copied();
            if self.cfg.notifications
                && let Some(kind) = notify::decide(prev, icon, window_focused, active == Some(s.id))
            {
                let (title, text) = notify::message(kind, &s.name);
                (self.notifier)(title, text);
            }
            current.insert(s.id, icon);
        }
        self.last_icons = current;
    }

    /// Mémorise les limites observées dans les sessions (écrit seulement si elles changent).
    fn update_usage(&mut self) {
        let now = context_panel::now_unix();
        let mut changed = false;
        let observed: Vec<(String, crate::insights::StatusInfo, i64)> = self
            .sessions
            .iter()
            .filter_map(|s| {
                let ins = s.insights();
                Some((s.account_id.clone()?, ins.status, ins.status_observed_at))
            })
            .filter(|(_, _, at)| *at > 0)
            .collect();
        for (account, status, at) in observed {
            if let Some(u) = usage::merge(self.cfg.usage.get(&account), &status, at, now) {
                self.cfg.usage.insert(account, u);
                changed = true;
            }
        }
        if changed {
            self.persist();
        }
    }

    /// Icône d'état de la n-ième session (ordre de création).
    pub fn session_icon(&self, index: usize) -> Option<SessionIcon> {
        let s = self.sessions.iter().nth(index)?;
        Some(SessionIcon::for_session(s.terminal.state(), &s.insights()))
    }

    /// Une frame complète de l'interface.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // L'onglet actif, fenêtre au premier plan, est « consulté ».
        if ctx.input(|i| i.focused)
            && let Some(id) = self.active_tab()
            && let Some(s) = self.sessions.get(id)
        {
            let mut ins = s.insights.lock().unwrap_or_else(|e| e.into_inner());
            if ins.unseen_done {
                ins.mark_seen();
            }
        }
        if self.refocus > 0 {
            // Le modal disparaît en fondu sur quelques frames et bloque le terminal
            // pendant ce temps : on redemande le focus jusqu'à ce qu'il tienne.
            // Le focus peut sembler acquis en début de frame puis être perdu pendant
            // celle-ci (modal pas encore retiré) : on attend deux frames de suite.
            if self.terminal_has_focus() {
                if std::mem::replace(&mut self.refocus_held, true) {
                    self.refocus = 0;
                    self.refocus_held = false;
                } else {
                    ctx.request_repaint();
                }
            } else if let Some(id) = self.active_tab() {
                self.refocus_held = false;
                self.refocus -= 1;
                self.focus_tab(id);
                ctx.request_repaint();
            } else {
                self.refocus = 0;
            }
        }
        if self.pending_close.is_none() && self.dialog.is_none() {
            self.handle_shortcuts(&ctx);
        }
        if std::mem::take(&mut self.request_new) {
            self.open_new_dialog();
        }
        if !std::mem::replace(&mut self.auth_requested, true) {
            for a in &self.cfg.accounts {
                self.auth.request(&a.id, a.config_dir(&self.root));
            }
        }
        self.restore_sessions();
        self.update_saved_sessions();
        self.update_usage();
        self.update_notifications(ctx.input(|i| i.focused));
        let palette = Palette::for_mode(self.theme);
        self.account_colors = self.cfg.accounts.iter().map(|a| (a.id.clone(), a.color.color(self.theme))).collect();
        self.top_bar(ui, &palette);
        self.global_bar(ui, &palette);
        self.side_panels(ui, &palette);

        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(palette.bg)).show(ui, |ui| {
            if self.sessions.is_empty() {
                let clicked = if self.cfg.accounts.is_empty() {
                    dialogs::empty_state(
                        ui,
                        "Aucun compte configuré",
                        "Ajoute un compte Claude pour lancer des sessions.",
                        "+ Ajouter un compte",
                        &palette,
                    )
                } else {
                    dialogs::empty_state(
                        ui,
                        "Aucune session ouverte",
                        "Lance Claude Code sur un dossier avec un de tes comptes.",
                        "Nouvelle session (Ctrl+N)",
                        &palette,
                    )
                };
                if clicked {
                    self.request_new = true;
                }
                return;
            }
            let mut attach_request = None;
            let mut transfer_request = None;
            // Pas de barre d'onglets : on choisit et ferme les sessions dans la barre latérale.
            for (_, node) in self.dock.iter_all_nodes_mut() {
                if node.is_leaf() {
                    node.set_tab_bar_hidden(true);
                }
            }
            let mut style = egui_dock::Style::from_egui(ui.style().as_ref());
            style.buttons.show_tab_bar_size = 0.0;
            style.buttons.show_tab_bar_hover_expand = 0.0;
            style.tab_bar.bg_fill = palette.panel;
            let mut viewer = HubTabViewer {
                sessions: &mut self.sessions,
                palette: &palette,
                account_colors: &self.account_colors,
                pending_close: &mut self.pending_close,
                request_new: &mut self.request_new,
                attach_request: &mut attach_request,
                agent_readers: &mut self.agent_readers,
                transfer_request: &mut transfer_request,
                several_accounts: self.cfg.accounts.len() > 1,
                renaming: &mut self.renaming,
            };
            DockArea::new(&mut self.dock)
                .style(style)
                // Sans `hidable_tab_bars`, egui_dock ignore `tab_bar_hidden` et affiche la barre.
                .hidable_tab_bars(true)
                .tab_context_menus(false)
                .show_add_buttons(false)
                .show_leaf_collapse_buttons(false)
                .show_inside(ui, &mut viewer);
            if let Some(id) = transfer_request {
                self.open_transfer(id);
            }
            if let Some(id) = attach_request.filter(|_| self.picker.is_none()) {
                let c = self.ctx.clone();
                let start = self.sessions.get(id).map(|s| s.cwd.clone());
                self.picker = Some((PickTarget::Attach(id), Picker::files(start, move || c.request_repaint())));
            }
        });

        if std::mem::take(&mut self.request_diff) {
            self.open_diff();
        }
        if let Some(w) = &mut self.login {
            let state = self.auth.state(&w.account_id);
            let action = w.show(&ctx, state, &palette);
            let id = w.account_id.clone();
            match action {
                LoginAction::Check => {
                    if let Some(a) = self.cfg.accounts.iter().find(|a| a.id == id) {
                        self.auth.request(&a.id, a.config_dir(&self.root));
                    }
                }
                LoginAction::NewSession => {
                    self.login = None;
                    self.last_account = Some(id);
                    self.open_new_dialog();
                }
                LoginAction::None => {}
            }
            if self.login.as_ref().is_some_and(|w| !w.open) {
                self.login = None;
            }
        }
        if let Some(w) = &mut self.config_window {
            let c = self.ctx.clone();
            w.show(&ctx, &palette, move || c.request_repaint());
            if !w.open {
                self.config_window = None;
            }
        }
        if let Some(w) = &mut self.diff_window {
            let c = self.ctx.clone();
            w.show(&ctx, &palette, move || c.request_repaint());
            if !w.open {
                self.diff_window = None;
            }
        }
        self.confirm_close_modal(&ctx);
        self.poll_picker();
        self.handle_dialog(&ctx, &palette);

        // Fermeture d'un dialogue : le clavier revient au terminal actif.
        let modal_open = self.pending_close.is_some() || self.dialog.is_some() || self.error.is_some();
        if self.modal_was_open && !modal_open {
            // Appliqué à la frame suivante : pendant celle-ci, le modal capte encore la saisie.
            self.refocus = REFOCUS_FRAMES;
            self.refocus_held = false;
            ctx.request_repaint();
        }
        self.modal_was_open = modal_open;
        if let Some(err) = self.error.clone() {
            egui::Modal::new(egui::Id::unique("error")).show(&ctx, |ui| {
                ui.label(err);
                if ui.button("OK").clicked() {
                    self.error = None;
                }
            });
        }
    }
}

impl HubApp {
    /// Arrête toutes les sessions (fermeture de l'app) : aucun processus orphelin.
    pub fn shutdown(&mut self) {
        let ids: Vec<SessionId> = self.sessions.iter().map(|s| s.id).collect();
        for id in ids {
            self.close_now(id);
        }
    }
}

impl eframe::App for HubApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    /// Fond de la fenêtre aux couleurs du thème (sinon gris foncé par défaut).
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Palette::for_mode(self.theme).bg.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.on_quit();
    }
}
