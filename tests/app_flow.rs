//! Parcours de l'app sans fenêtre : ouverture, fermeture, confirmation.

use std::path::PathBuf;

use claude_hub::app::HubApp;
use egui::{Event, Key, Modifiers, Pos2, RawInput, Rect};

fn tempdir() -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir()
        .join(format!("claude-hub-app-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// App sur un dossier de données vide ; `cmd.exe` remplace `claude`.
fn new_app(ctx: &egui::Context) -> HubApp {
    let mut app = HubApp::with_root(ctx, tempdir());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

fn collect_text(shape: &egui::epaint::Shape, out: &mut String) {
    match shape {
        egui::epaint::Shape::Text(t) => {
            out.push_str(t.galley.text());
            out.push('|');
        }
        egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_text(s, out)),
        _ => {}
    }
}

/// Une frame ; renvoie le texte peint.
fn frame_text(ctx: &egui::Context, app: &mut HubApp, events: Vec<Event>) -> String {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 700.0))),
        events,
        focused: true,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.show(ui));
    out.textures_delta.clear();
    let mut text = String::new();
    out.shapes.iter().for_each(|s| collect_text(&s.shape, &mut text));
    text
}

fn frame(ctx: &egui::Context, app: &mut HubApp, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 700.0))),
        events,
        focused: true,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.show(ui));
    out.textures_delta.clear();
}

#[test]
fn ctrl_n_opens_tabs_and_ctrl_w_asks_before_closing_running_session() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.session_count(), 0);

    app.open_shell();
    app.open_shell();
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.session_count(), 2);

    frame(&ctx, &mut app, vec![key(Key::W, Modifiers::CTRL)]);
    assert!(app.pending_close().is_some(), "une session active doit demander confirmation");
    assert_eq!(app.session_count(), 2);

    frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut app, vec![]);
    assert!(app.pending_close().is_none());
    assert_eq!(app.session_count(), 1);
}

#[test]
fn ctrl_w_on_empty_app_does_nothing() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    frame(&ctx, &mut app, vec![key(Key::W, Modifiers::CTRL)]);
    frame(&ctx, &mut app, vec![key(Key::Tab, Modifiers::CTRL)]);
    frame(&ctx, &mut app, vec![key(Key::Backslash, Modifiers::CTRL)]);
    assert_eq!(app.session_count(), 0);
    assert!(app.pending_close().is_none());
}

#[test]
fn ctrl_shift_b_and_j_toggle_side_panels_but_not_plain_ctrl() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    assert!(!app.sidebar_collapsed() && !app.context_collapsed());
    let cs = Modifiers::CTRL | Modifiers::SHIFT;
    frame(&ctx, &mut app, vec![key(Key::B, cs), key(Key::J, cs)]);
    assert!(app.sidebar_collapsed() && app.context_collapsed());
    frame(&ctx, &mut app, vec![key(Key::B, cs)]);
    assert!(!app.sidebar_collapsed());
    // Ctrl+B et Ctrl+J restent à Claude Code (tâche en arrière-plan, saut de ligne).
    frame(&ctx, &mut app, vec![key(Key::B, Modifiers::CTRL), key(Key::J, Modifiers::CTRL)]);
    assert!(!app.sidebar_collapsed() && app.context_collapsed());
}

#[test]
fn new_tab_has_keyboard_focus_and_exited_session_closes_without_confirmation() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    app.open_shell();
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![Event::Text("exit".into()), key(Key::Enter, Modifiers::NONE)]);
    let start = std::time::Instant::now();
    while app.running_count() > 0 && start.elapsed() < std::time::Duration::from_secs(5) {
        frame(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    assert_eq!(app.running_count(), 0, "« exit » tapé dans le nouvel onglet doit arrêter cmd.exe");
    frame(&ctx, &mut app, vec![key(Key::W, Modifiers::CTRL)]);
    assert!(app.pending_close().is_none());
    assert_eq!(app.session_count(), 0);
}

#[test]
fn shutdown_stops_every_session() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    app.open_shell();
    app.open_shell();
    assert_eq!(app.session_count(), 2);
    app.shutdown();
    assert_eq!(app.session_count(), 0);
}

#[test]
fn creating_an_account_asks_to_log_in_without_creating_a_session() {
    use claude_hub::auth::AuthState;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let ctx = egui::Context::default();
    let root = tempdir();
    let mut app = HubApp::with_root(&ctx, root.clone());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    let logged = Arc::new(AtomicBool::new(false));
    let l2 = Arc::clone(&logged);
    app.set_auth_check(move |_dir| Some(l2.load(Ordering::SeqCst)));
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![key(Key::N, Modifiers::CTRL)]);
    frame(&ctx, &mut app, vec![]);
    assert!(app.dialog_open());
    frame(&ctx, &mut app, vec![Event::Text("Perso Été".into())]);
    frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.account_count(), 1);
    assert!(app.login_open(), "une fenêtre de connexion s'ouvre");
    assert_eq!(app.session_count(), 0, "pas de session Claude créée d'office");
    assert!(root.join("accounts").join("perso-ete").is_dir());
    let cfg = std::fs::read_to_string(root.join("config.toml")).unwrap();
    assert!(cfg.contains("Perso Été"), "{cfg}");
    // L'utilisateur se connecte dans le navigateur : la vérification passe à « connecté ».
    logged.store(true, Ordering::SeqCst);
    let start = std::time::Instant::now();
    let mut text = String::new();
    while start.elapsed() < std::time::Duration::from_secs(8) && app.account_auth("perso-ete") != AuthState::LoggedIn {
        text = frame_text(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(app.account_auth("perso-ete"), AuthState::LoggedIn, "{text}");
    for _ in 0..3 {
        text = frame_text(&ctx, &mut app, vec![]);
    }
    assert!(text.contains("Connecté"), "{text}");
    app.shutdown();
    let app2 = HubApp::with_root(&ctx, root);
    assert_eq!(app2.account_count(), 1);
}

#[test]
fn new_session_on_logged_out_account_is_refused() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.set_auth_check(|_dir| Some(false));
    for _ in 0..10 {
        frame(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    assert!(app.launch_session("pro", std::env::temp_dir(), "x".into()).unwrap_err().contains("pas connecté"));
    assert_eq!(app.session_count(), 0);
}

#[test]
fn new_session_dialog_shows_error_for_missing_folder() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(
        root.join("config.toml"),
        "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n",
    )
    .unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    assert_eq!(app.account_count(), 1);
    frame(&ctx, &mut app, vec![key(Key::N, Modifiers::CTRL)]);
    frame(&ctx, &mut app, vec![]);
    assert!(app.dialog_open());
    frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut app, vec![]);
    assert!(app.dialog_open(), "dossier vide : le dialogue reste ouvert");
    assert_eq!(app.session_count(), 0);
}

#[test]
fn opening_a_dialog_takes_focus_away_from_the_terminal() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.open_shell();
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![]);
    assert!(app.terminal_has_focus());
    frame(&ctx, &mut app, vec![key(Key::N, Modifiers::CTRL)]);
    frame(&ctx, &mut app, vec![]);
    assert!(app.dialog_open());
    assert!(!app.terminal_has_focus(), "la saisie doit aller au dialogue, pas au terminal");
}

#[test]
fn enter_on_focused_cancel_button_keeps_the_session() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    app.open_shell();
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![key(Key::W, Modifiers::CTRL)]);
    assert!(app.pending_close().is_some());
    frame(&ctx, &mut app, vec![]);
    // Tab place le focus sur le premier bouton (« Annuler »), puis Entrée.
    frame(&ctx, &mut app, vec![key(Key::Tab, Modifiers::NONE)]);
    frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.session_count(), 1, "Entrée sur « Annuler » ne doit pas arrêter la session");
    assert!(app.pending_close().is_none());
}

#[test]
fn ctrl_digit_uses_physical_key_on_azerty() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    for _ in 0..4 {
        app.open_shell();
    }
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.active_index(), Some(3));
    // AZERTY : la touche physique « 4 » produit l'apostrophe (Key::Quote).
    let azerty_4 = Event::Key {
        key: Key::Quote,
        physical_key: Some(Key::Num4),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::CTRL,
    };
    frame(&ctx, &mut app, vec![key(Key::Num1, Modifiers::CTRL)]);
    assert_eq!(app.active_index(), Some(0));
    frame(&ctx, &mut app, vec![azerty_4]);
    assert_eq!(app.active_index(), Some(3));
}

#[test]
fn focus_returns_to_terminal_after_cancelling_close() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    app.open_shell();
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![key(Key::W, Modifiers::CTRL)]);
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![key(Key::Escape, Modifiers::NONE)]);
    for _ in 0..20 {
        frame(&ctx, &mut app, vec![]);
    }
    assert!(app.pending_close().is_none());
    assert_eq!(app.session_count(), 1);
    assert!(app.terminal_has_focus(), "on doit pouvoir retaper directement dans le terminal");
}

#[test]
fn hook_event_turns_session_icon_to_waiting() {
    use claude_hub::bridge::watch::RunFiles;
    use claude_hub::ui::shapes::SessionIcon;
    use std::io::Write;
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root.clone());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("pro", std::env::temp_dir(), "essai".into()).unwrap();
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.session_icon(0), Some(SessionIcon::Running));
    // Le settings.json du compte a reçu les hooks.
    let settings = std::fs::read_to_string(root.join("accounts").join("pro").join("settings.json")).unwrap();
    assert!(settings.contains("PreToolUse") && settings.contains("statusLine"));
    let run = RunFiles::for_session(&root, std::process::id(), 1);
    std::fs::OpenOptions::new().create(true).append(true).open(&run.events).unwrap()
        .write_all(b"{\"hook_event_name\":\"Notification\",\"notification_type\":\"permission_prompt\"}\n").unwrap();
    let start = std::time::Instant::now();
    while app.session_icon(0) != Some(SessionIcon::Waiting(1)) && start.elapsed() < std::time::Duration::from_secs(5) {
        frame(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(app.session_icon(0), Some(SessionIcon::Waiting(1)));
    app.shutdown();
    assert!(!run.events.exists(), "fichiers de session supprimés à la fermeture");
}

#[test]
fn subagent_appears_in_context_panel_with_its_action() {
    use claude_hub::bridge::watch::RunFiles;
    use std::io::Write;
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root.clone());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("pro", std::env::temp_dir(), "essai".into()).unwrap();
    let run = RunFiles::for_session(&root, std::process::id(), 1);
    let events = concat!(
        r#"{"hook_event_name":"PreToolUse","tool_name":"Agent","tool_input":{"description":"Auditer le code","subagent_type":"Explore"}}"#, "\n",
        r#"{"hook_event_name":"SubagentStart","agent_id":"a1","agent_type":"Explore"}"#, "\n",
        r#"{"hook_event_name":"PreToolUse","agent_id":"a1","tool_name":"Grep","tool_input":{"pattern":"unsafe"}}"#, "\n",
    );
    std::fs::OpenOptions::new().create(true).append(true).open(&run.events).unwrap().write_all(events.as_bytes()).unwrap();
    let start = std::time::Instant::now();
    let mut text = String::new();
    while start.elapsed() < std::time::Duration::from_secs(5) {
        text = frame_text(&ctx, &mut app, vec![]);
        if text.contains("Auditer le code") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(text.contains("SOUS-AGENTS (1 EN COURS / 1)"), "{text}");
    assert!(text.contains("Auditer le code") && text.contains("Grep unsafe"), "{text}");
    app.shutdown();
}

#[test]
fn history_lists_past_session_and_resumes_it() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let cwd = tempdir();
    let proj = root.join("accounts").join("pro").join("projects").join("D--x");
    std::fs::create_dir_all(&proj).unwrap();
    let user = serde_json::json!({"type":"user","cwd": cwd, "message":{"content":"Bonjour"}});
    std::fs::write(
        proj.join("sess-42.jsonl"),
        format!("{user}\n{{\"type\":\"ai-title\",\"aiTitle\":\"Refonte du module paiement\"}}\n"),
    )
    .unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    frame(&ctx, &mut app, vec![key(Key::H, Modifiers::CTRL | Modifiers::SHIFT)]);
    let start = std::time::Instant::now();
    let mut text = String::new();
    while start.elapsed() < std::time::Duration::from_secs(5) && !text.contains("Refonte du module paiement") {
        text = frame_text(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    assert!(text.contains("Refonte du module paiement"), "{text}");
    frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut app, vec![]);
    assert!(!app.dialog_open());
    assert_eq!(app.session_count(), 1);
    app.shutdown();
}

#[test]
fn rate_limits_from_statusline_are_saved_per_account() {
    use claude_hub::bridge::watch::RunFiles;
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root.clone());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("pro", std::env::temp_dir(), "essai".into()).unwrap();
    let run = RunFiles::for_session(&root, std::process::id(), 1);
    let resets = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + 3600;
    std::fs::write(&run.status, format!(r#"{{"rate_limits":{{"five_hour":{{"used_percentage":37.0,"resets_at":{resets}}}}}}}"#)).unwrap();
    let start = std::time::Instant::now();
    let cfg_path = root.join("config.toml");
    while start.elapsed() < std::time::Duration::from_secs(5)
        && !std::fs::read_to_string(&cfg_path).unwrap_or_default().contains("used_pct = 37")
    {
        frame(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let cfg = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(cfg.contains("[usage.pro.five_hour]") && cfg.contains("used_pct = 37"), "{cfg}");
    app.shutdown();
}

#[test]
fn stop_on_inactive_tab_sends_one_notification() {
    use claude_hub::bridge::watch::RunFiles;
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root.clone());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    let sent: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let s2 = Arc::clone(&sent);
    app.set_notifier(Arc::new(move |t, x| s2.lock().unwrap().push((t, x))));
    app.launch_session("pro", std::env::temp_dir(), "tache-a".into()).unwrap();
    app.launch_session("pro", std::env::temp_dir(), "tache-b".into()).unwrap(); // devient l'onglet actif
    frame(&ctx, &mut app, vec![]);
    let run = RunFiles::for_session(&root, std::process::id(), 1);
    std::fs::OpenOptions::new().create(true).append(true).open(&run.events).unwrap()
        .write_all(b"{\"hook_event_name\":\"Stop\"}\n").unwrap();
    let start = std::time::Instant::now();
    while sent.lock().unwrap().is_empty() && start.elapsed() < std::time::Duration::from_secs(5) {
        frame(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    for _ in 0..5 {
        frame(&ctx, &mut app, vec![]);
    }
    assert_eq!(*sent.lock().unwrap(), vec![("tache-a".to_owned(), "A terminé".to_owned())]);
    app.shutdown();
}

#[test]
fn diff_window_shows_changes_of_active_session() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let repo = tempdir();
    let git = |args: &[&str]| {
        std::process::Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap();
    };
    git(&["init", "-q"]);
    std::fs::write(repo.join("lib.rs"), "ancien\n").unwrap();
    git(&["add", "lib.rs"]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "x"]);
    std::fs::write(repo.join("lib.rs"), "nouveau\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("pro", repo.clone(), "repo".into()).unwrap();
    frame(&ctx, &mut app, vec![key(Key::D, Modifiers::CTRL | Modifiers::SHIFT)]);
    let start = std::time::Instant::now();
    let mut text = String::new();
    while start.elapsed() < std::time::Duration::from_secs(5) && !text.contains("+nouveau") {
        text = frame_text(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(text.contains("M lib.rs") && text.contains("-ancien") && text.contains("+nouveau"), "{text}");
    app.shutdown();
}

#[test]
fn broadcast_reaches_every_running_session_and_skips_stopped_ones() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    app.open_shell();
    app.open_shell();
    frame(&ctx, &mut app, vec![]);
    let ids = app.session_ids();
    app.send_to(&ids, "echo groupe-ok");
    let start = std::time::Instant::now();
    let done = |app: &HubApp| ids.iter().all(|id| app.session_screen(*id).matches("groupe-ok").count() >= 2);
    while !done(&app) && start.elapsed() < std::time::Duration::from_secs(5) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(done(&app), "{}\n---\n{}", app.session_screen(ids[0]), app.session_screen(ids[1]));
    // Session arrêtée : ignorée sans erreur.
    app.send_to(&ids[..1], "exit");
    let start = std::time::Instant::now();
    while app.running_count() > 1 && start.elapsed() < std::time::Duration::from_secs(5) {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    app.send_to(&ids, "echo encore");
    app.shutdown();
}

#[test]
fn palette_runs_history_command() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    frame(&ctx, &mut app, vec![key(Key::K, Modifiers::CTRL)]);
    frame(&ctx, &mut app, vec![]);
    assert!(app.dialog_open());
    frame(&ctx, &mut app, vec![Event::Text("histo".into())]);
    frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    let mut text = String::new();
    for _ in 0..5 {
        text = frame_text(&ctx, &mut app, vec![]);
    }
    assert!(text.contains("Historique des sessions") && text.contains("Rechercher (titre, dossier)"), "{text}");
}

#[test]
fn palette_opens_account_configuration() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    std::fs::create_dir_all(root.join("accounts").join("pro")).unwrap();
    std::fs::write(root.join("accounts").join("pro").join("CLAUDE.md"), "Réponds en français.").unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    frame(&ctx, &mut app, vec![key(Key::K, Modifiers::CTRL)]);
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![Event::Text("configurer pro".into())]);
    frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    let mut text = String::new();
    for _ in 0..5 {
        text = frame_text(&ctx, &mut app, vec![]);
    }
    assert!(text.contains("Configuration · Pro") && text.contains("Réponds en français."), "{text}");
}

#[test]
fn diff_works_from_a_repo_subfolder() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let repo = tempdir();
    let git = |args: &[&str]| {
        std::process::Command::new("git").arg("-C").arg(&repo).args(args).output().unwrap();
    };
    git(&["init", "-q"]);
    std::fs::create_dir_all(repo.join("sub")).unwrap();
    std::fs::write(repo.join("sub").join("f.txt"), "avant\n").unwrap();
    git(&["add", "."]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "x"]);
    std::fs::write(repo.join("sub").join("f.txt"), "apres\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("pro", repo.join("sub"), "sous-dossier".into()).unwrap();
    frame(&ctx, &mut app, vec![key(Key::D, Modifiers::CTRL | Modifiers::SHIFT)]);
    let start = std::time::Instant::now();
    let mut text = String::new();
    while start.elapsed() < std::time::Duration::from_secs(5) && !text.contains("+apres") {
        text = frame_text(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(text.contains("-avant") && text.contains("+apres"), "{text}");
    app.shutdown();
}

#[test]
fn config_window_takes_keyboard_and_ctrl_w_does_not_close_session_while_editing() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("pro", std::env::temp_dir(), "essai".into()).unwrap();
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![key(Key::K, Modifiers::CTRL)]);
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![Event::Text("configurer pro".into())]);
    frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    for _ in 0..30 {
        frame(&ctx, &mut app, vec![]);
    }
    assert!(!app.terminal_has_focus(), "la fenêtre de configuration doit avoir le clavier");
    frame(&ctx, &mut app, vec![key(Key::W, Modifiers::CTRL)]);
    assert!(app.pending_close().is_none(), "Ctrl+W dans l'éditeur ne ferme pas la session");
    let id = app.session_ids()[0];
    app.shutdown();
    let _ = id;
}

#[test]
fn tab_bar_is_hidden_sessions_are_listed_on_the_left() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    app.open_shell();
    app.open_shell();
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![]);
    assert!(app.tab_bars_hidden(), "plus de barre d'onglets en haut");
    // Le nom de la session n'est peint qu'une fois : dans la barre latérale, pas dans un onglet.
    let painted = frame_text(&ctx, &mut app, vec![]);
    let name = app.session_name(app.session_ids()[0]);
    assert_eq!(painted.matches(name.as_str()).count(), 1, "{painted}");
}

#[test]
fn session_can_be_closed_from_the_sidebar() {
    let ctx = egui::Context::default();
    let mut app = new_app(&ctx);
    app.open_shell();
    frame(&ctx, &mut app, vec![]);
    // Cherche le bouton « fermer » (✕) au bout de la ligne de la session, à droite de la barre latérale.
    let mut found = false;
    for y in (40..200).step_by(4) {
        let pos = Pos2::new(205.0, y as f32);
        let btn = |pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
        frame(&ctx, &mut app, vec![btn(true)]);
        frame(&ctx, &mut app, vec![btn(false)]);
        if app.pending_close().is_some() {
            found = true;
            break;
        }
    }
    assert!(found, "le ✕ de la ligne doit demander la fermeture (session active → confirmation)");
    frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.session_count(), 0);
}

#[test]
fn conversation_can_be_continued_on_another_account() {
    use claude_hub::bridge::watch::RunFiles;
    use std::io::Write;
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(
        root.join("config.toml"),
        "[[accounts]]\nid = \"perso\"\nname = \"Perso\"\ncolor = \"Blue\"\n\n[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Green\"\n",
    )
    .unwrap();
    let mut app = HubApp::with_root(&ctx, root.clone());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    let cwd = tempdir();
    app.launch_session("perso", cwd.clone(), "api".into()).unwrap();
    let id = app.session_ids()[0];
    // Pas encore de conversation : refus clair.
    assert!(app.transfer_session(id, "pro", true).unwrap_err().contains("conversation"));
    // Claude Code signale son transcript via les hooks.
    let transcript = root.join("accounts").join("perso").join("projects").join("D--x").join("sess-1.jsonl");
    std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    std::fs::write(&transcript, "{\"type\":\"user\",\"message\":{\"content\":\"Bonjour\"}}\n").unwrap();
    let run = RunFiles::for_session(&root, std::process::id(), id.0);
    let ev = serde_json::json!({"hook_event_name":"SessionStart","session_id":"sess-1","transcript_path": transcript});
    std::fs::OpenOptions::new().create(true).append(true).open(&run.events).unwrap()
        .write_all(format!("{ev}\n").as_bytes()).unwrap();
    let start = std::time::Instant::now();
    loop {
        frame(&ctx, &mut app, vec![]);
        match app.transfer_session(id, "pro", true) {
            Ok(()) => break,
            Err(e) if start.elapsed() > std::time::Duration::from_secs(5) => panic!("{e}"),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
    assert_eq!(app.session_count(), 1, "session d'origine fermée, nouvelle session ouverte");
    let copied = root.join("accounts").join("pro").join("projects").join(claude_hub::transfer::project_dir_name(&cwd)).join("sess-1.jsonl");
    assert!(copied.is_file(), "transcript copié dans le compte Pro");
    assert!(app.transfer_session(app.session_ids()[0], "pro", false).unwrap_err().contains("même compte"));
    app.shutdown();
}

#[test]
fn light_theme_paints_a_light_terminal() {
    use claude_hub::theme::Palette;
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "theme = \"Light\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.open_shell();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 700.0))),
        focused: true,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.show(ui));
    out.textures_delta.clear();
    // Plus grand rectangle plein peint : le fond du terminal.
    let mut biggest: Option<(f32, egui::Color32)> = None;
    fn walk(s: &egui::epaint::Shape, best: &mut Option<(f32, egui::Color32)>) {
        match s {
            egui::epaint::Shape::Rect(r) => {
                let area = r.rect.area();
                if r.fill.a() == 255 && best.is_none_or(|(a, _)| area > a) {
                    *best = Some((area, r.fill));
                }
            }
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|x| walk(x, best)),
            _ => {}
        }
    }
    out.shapes.iter().for_each(|c| walk(&c.shape, &mut biggest));
    let (_, fill) = biggest.unwrap();
    let light = Palette::light();
    assert!(fill == light.bg || fill == light.panel, "fond peint {fill:?}, attendu clair {:?}", light.bg);
    app.shutdown();
}

#[test]
fn plus_next_to_an_account_opens_a_session_dialog_for_that_account() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(
        root.join("config.toml"),
        "[[accounts]]\nid = \"perso\"\nname = \"Perso\"\ncolor = \"Blue\"\n\n[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Green\"\n",
    )
    .unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    let text = frame_text(&ctx, &mut app, vec![]);
    assert!(!text.contains("Nouvelle session|") || !text.contains("+ Nouvelle session"), "plus de bouton « + Nouvelle session » en bas");
    // Le « + » du 2e compte (Pro) : on parcourt le bord droit de la barre latérale.
    let mut heading = String::new();
    for y in (30..220).step_by(3) {
        let pos = Pos2::new(205.0, y as f32);
        let btn = |pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
        frame(&ctx, &mut app, vec![btn(true)]);
        frame(&ctx, &mut app, vec![btn(false)]);
        let t = frame_text(&ctx, &mut app, vec![]);
        if t.contains("Nouvelle session · Pro") {
            heading = t;
            break;
        }
        if app.dialog_open() {
            frame(&ctx, &mut app, vec![key(Key::Escape, Modifiers::NONE)]);
            for _ in 0..15 {
                frame(&ctx, &mut app, vec![]);
            }
        }
    }
    assert!(heading.contains("Nouvelle session · Pro"), "dialogue réglé sur le compte Pro");
    assert!(!heading.contains("Choisir…"), "pas de choix de compte à faire");
}

#[test]
fn palette_opens_plugins_and_skills_of_an_account() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let cfg = root.join("accounts").join("pro");
    std::fs::create_dir_all(cfg.join("plugins")).unwrap();
    std::fs::write(
        cfg.join("plugins").join("installed_plugins.json"),
        r#"{"plugins":{"formateur@outils":[{"scope":"user","installPath":"Z:/absent"}]}}"#,
    )
    .unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_auth_check(|_dir| Some(true));
    frame(&ctx, &mut app, vec![key(Key::K, Modifiers::CTRL)]);
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![Event::Text("plugins pro".into())]);
    frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    let mut text = String::new();
    for _ in 0..5 {
        text = frame_text(&ctx, &mut app, vec![]);
    }
    assert!(text.contains("PLUGINS (1)") && text.contains("formateur") && text.contains("outils"), "{text}");
}

#[test]
fn agents_split_the_center_and_right_panel_shows_plugins_not_files() {
    use claude_hub::bridge::watch::RunFiles;
    use std::io::Write;
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let cfg = root.join("accounts").join("pro");
    std::fs::create_dir_all(cfg.join("plugins")).unwrap();
    std::fs::write(
        cfg.join("plugins").join("installed_plugins.json"),
        r#"{"plugins":{"formateur@outils":[{"scope":"user","installPath":"Z:/absent"}]}}"#,
    )
    .unwrap();
    std::fs::write(cfg.join("settings.json"), r#"{"enabledPlugins":{"formateur@outils":true}}"#).unwrap();
    let repo = tempdir();
    std::process::Command::new("git").arg("-C").arg(&repo).args(["init", "-q"]).output().unwrap();
    std::fs::write(repo.join("modifie.txt"), "x").unwrap();
    std::fs::create_dir_all(repo.join(".claude").join("skills").join("deployer")).unwrap();
    std::fs::write(repo.join(".claude").join("skills").join("deployer").join("SKILL.md"), "---\nname: deployer\n---\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root.clone());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("pro", repo.clone(), "repo".into()).unwrap();
    let run = RunFiles::for_session(&root, std::process::id(), 1);
    let mut events = String::new();
    for (i, d) in ["Auditer A", "Auditer B", "Auditer C"].iter().enumerate() {
        events.push_str(&format!(
            "{{\"hook_event_name\":\"PreToolUse\",\"tool_name\":\"Agent\",\"tool_input\":{{\"description\":\"{d}\",\"subagent_type\":\"Explore\"}}}}\n\
             {{\"hook_event_name\":\"SubagentStart\",\"agent_id\":\"a{i}\",\"agent_type\":\"Explore\"}}\n"
        ));
    }
    std::fs::OpenOptions::new().create(true).append(true).open(&run.events).unwrap().write_all(events.as_bytes()).unwrap();
    let start = std::time::Instant::now();
    let mut text = String::new();
    while start.elapsed() < std::time::Duration::from_secs(5) && !(text.contains("Auditer C") && text.contains("formateur")) {
        text = frame_text(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(text.contains("Auditer A") && text.contains("Auditer B") && text.contains("Auditer C"), "{text}");
    assert!(!text.contains("modifie.txt") && !text.contains("FICHIERS"), "plus de liste de fichiers : {text}");
    assert!(text.contains("PLUGINS") && text.contains("formateur"), "{text}");
    assert!(text.contains("SKILLS") && text.contains("deployer"), "{text}");
    app.shutdown();
}

#[test]
fn ten_agents_scroll_without_panic() {
    use claude_hub::bridge::watch::RunFiles;
    use std::io::Write;
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root.clone());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("pro", std::env::temp_dir(), "beaucoup".into()).unwrap();
    let run = RunFiles::for_session(&root, std::process::id(), 1);
    let mut events = String::new();
    for i in 0..10 {
        events.push_str(&format!("{{\"hook_event_name\":\"SubagentStart\",\"agent_id\":\"a{i}\",\"agent_type\":\"Agent-{i}\"}}\n"));
    }
    std::fs::OpenOptions::new().create(true).append(true).open(&run.events).unwrap().write_all(events.as_bytes()).unwrap();
    let start = std::time::Instant::now();
    let mut text = String::new();
    while start.elapsed() < std::time::Duration::from_secs(5) && !text.contains("SOUS-AGENTS (10 EN COURS / 10)") {
        text = frame_text(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(text.contains("SOUS-AGENTS (10 EN COURS / 10)"), "{text}");
    app.shutdown();
}

#[test]
fn switch_account_button_in_terminal_bar_opens_transfer() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(
        root.join("config.toml"),
        "[[accounts]]\nid = \"perso\"\nname = \"Perso\"\ncolor = \"Blue\"\n\n[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Green\"\n",
    )
    .unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("perso", std::env::temp_dir(), "api".into()).unwrap();
    let text = frame_text(&ctx, &mut app, vec![]);
    assert!(text.contains("Changer de compte"), "{text}");
    // Clic sur le bouton, dans la barre sous le terminal (bas de l'écran, à gauche).
    let mut opened = false;
    'scan: for y in (640..690).step_by(4) {
        for x in (60..420).step_by(12) {
            let pos = Pos2::new(x as f32, y as f32);
            let btn = |pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            frame(&ctx, &mut app, vec![Event::PointerMoved(pos)]);
            frame(&ctx, &mut app, vec![btn(true)]);
            frame(&ctx, &mut app, vec![btn(false)]);
            if frame_text(&ctx, &mut app, vec![]).contains("Continuer sur un autre compte") {
                opened = true;
                break 'scan;
            }
        }
    }
    assert!(opened, "le bouton ouvre le dialogue de changement de compte");
    app.shutdown();
}

#[test]
fn no_switch_button_with_a_single_account() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("pro", std::env::temp_dir(), "api".into()).unwrap();
    assert!(!frame_text(&ctx, &mut app, vec![]).contains("Changer de compte"));
    app.shutdown();
}

#[test]
fn open_sessions_are_restored_and_resumed_after_restart() {
    use claude_hub::bridge::watch::RunFiles;
    use std::io::Write;
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let (cwd_a, cwd_b) = (tempdir(), tempdir());
    let transcript = root.join("accounts").join("pro").join("projects").join("D--x").join("conv-42.jsonl");
    std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    std::fs::write(&transcript, "{}\n").unwrap();
    {
        let mut app = HubApp::with_root(&ctx, root.clone());
        app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
        app.set_auth_check(|_dir| Some(true));
        app.launch_session("pro", cwd_a.clone(), "api".into()).unwrap();
        app.launch_session("pro", cwd_b.clone(), "web".into()).unwrap();
        // La 1re session a une conversation (Claude Code l'annonce par un hook).
        let run = RunFiles::for_session(&root, std::process::id(), 1);
        let ev = serde_json::json!({"hook_event_name":"SessionStart","session_id":"conv-42","transcript_path": transcript});
        std::fs::OpenOptions::new().create(true).append(true).open(&run.events).unwrap().write_all(format!("{ev}\n").as_bytes()).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(5)
            && !std::fs::read_to_string(root.join("config.toml")).unwrap().contains("conv-42")
        {
            frame(&ctx, &mut app, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        app.on_quit();
    }
    let cfg = std::fs::read_to_string(root.join("config.toml")).unwrap();
    assert!(cfg.contains("conv-42") && cfg.contains("web"), "{cfg}");
    // Redémarrage : les deux sessions reviennent, la première reprend sa conversation.
    let mut app = HubApp::with_root(&ctx, root.clone());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.session_count(), 2);
    let names: Vec<String> = app.session_ids().iter().map(|id| app.session_name(*id)).collect();
    assert_eq!(names, ["api", "web"]);
    let resumed = &app.launch_log()[0];
    assert_eq!(resumed[0], "--resume");
    assert!(PathBuf::from(&resumed[1]).ends_with("conv-42.jsonl") && !resumed[1].starts_with(r"\\?\"), "{resumed:?}");
    assert!(app.launch_log()[1].is_empty(), "pas de conversation : relancée telle quelle");
    app.shutdown();
}

/// Extinction du PC : Windows tue `claude` avant la fenêtre de l'app.
#[test]
fn sessions_killed_before_the_app_closes_are_still_remembered() {
    use claude_hub::ui::shapes::SessionIcon;
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root.clone());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("pro", tempdir(), "api".into()).unwrap();
    app.launch_session("pro", tempdir(), "web".into()).unwrap();
    frame(&ctx, &mut app, vec![]);
    let ids = app.session_ids();
    app.send_to(&ids[..1], "exit");
    let start = std::time::Instant::now();
    while app.session_icon(0) != Some(SessionIcon::Stopped) {
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "la session ne s'est pas arrêtée");
        frame(&ctx, &mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    frame(&ctx, &mut app, vec![]);
    app.on_quit();
    let cfg = std::fs::read_to_string(root.join("config.toml")).unwrap();
    assert!(cfg.contains("\"api\"") && cfg.contains("\"web\""), "{cfg}");
}

#[test]
fn restoring_can_be_disabled() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(
        root.join("config.toml"),
        format!(
            "restore_sessions = false\n\n[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n\n[[open_sessions]]\nname = \"api\"\naccount_id = \"pro\"\ncwd = '{}'\n",
            std::env::temp_dir().display()
        ),
    )
    .unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.session_count(), 0);
}

#[test]
fn transfer_refuses_a_transcript_outside_the_account() {
    use claude_hub::bridge::watch::RunFiles;
    use std::io::Write;
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(
        root.join("config.toml"),
        "[[accounts]]\nid = \"perso\"\nname = \"Perso\"\ncolor = \"Blue\"\n\n[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Green\"\n",
    )
    .unwrap();
    let mut app = HubApp::with_root(&ctx, root.clone());
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("perso", tempdir(), "api".into()).unwrap();
    let id = app.session_ids()[0];
    // Faux événement : un fichier quelconque de la machine.
    let secret = tempdir().join("secret.jsonl");
    std::fs::write(&secret, "{}").unwrap();
    let run = RunFiles::for_session(&root, std::process::id(), id.0);
    let ev = serde_json::json!({"hook_event_name":"SessionStart","session_id":"x","transcript_path": secret});
    std::fs::OpenOptions::new().create(true).append(true).open(&run.events).unwrap().write_all(format!("{ev}\n").as_bytes()).unwrap();
    let start = std::time::Instant::now();
    let mut last = String::new();
    while start.elapsed() < std::time::Duration::from_secs(5) {
        frame(&ctx, &mut app, vec![]);
        last = app.transfer_session(id, "pro", false).unwrap_err();
        if last.contains("invalide") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(last.contains("invalide"), "{last}");
    assert!(!root.join("accounts").join("pro").join("projects").exists(), "rien n'a été copié");
    app.shutdown();
}

#[test]
fn session_launched_from_dialog_gets_keyboard_focus() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.open_shell();
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    frame(&ctx, &mut app, vec![key(Key::N, Modifiers::CTRL)]);
    frame(&ctx, &mut app, vec![]);
    assert!(app.dialog_open());
    let dir = std::env::temp_dir().display().to_string();
    // Le focus est sur « Compte » : Tab passe au champ « Dossier ».
    frame(&ctx, &mut app, vec![key(Key::Tab, Modifiers::NONE)]);
    frame(&ctx, &mut app, vec![Event::Text(dir)]);
    frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    for _ in 0..40 {
        frame(&ctx, &mut app, vec![]);
    }
    assert!(!app.dialog_open());
    assert_eq!(app.session_count(), 2);
    assert_eq!(app.active_index(), Some(1), "la nouvelle session doit être affichée");
    assert!(app.terminal_has_focus(), "la nouvelle session doit avoir le clavier");
}

/// Centre du premier texte peint égal à `needle`.
fn text_pos(ctx: &egui::Context, app: &mut HubApp, needle: &str) -> Option<Pos2> {
    fn find(shape: &egui::epaint::Shape, needle: &str) -> Option<Pos2> {
        match shape {
            egui::epaint::Shape::Text(t) if t.galley.text() == needle => Some(t.pos + t.galley.size() / 2.0),
            egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| find(s, needle)),
            _ => None,
        }
    }
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 700.0))),
        focused: true,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.show(ui));
    out.textures_delta.clear();
    out.shapes.iter().find_map(|s| find(&s.shape, needle))
}

fn click(pos: Pos2) -> Vec<Event> {
    let button = |pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    vec![Event::PointerMoved(pos), button(true), button(false)]
}

#[test]
fn session_renamed_from_the_top_strip_keeps_its_name_after_restart() {
    use claude_hub::bridge::watch::RunFiles;
    use std::io::Write;
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    {
        let mut app = HubApp::with_root(&ctx, root.clone());
        app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
        app.set_auth_check(|_dir| Some(true));
        app.launch_session("pro", tempdir(), "api".into()).unwrap();
        frame(&ctx, &mut app, vec![]);
        // Bouton « Renommer » du bandeau, en haut de la zone de la session.
        let pos = text_pos(&ctx, &mut app, "Renommer").expect("bouton Renommer affiché");
        assert!(pos.y < 80.0, "le bouton doit être en haut : {pos:?}");
        frame(&ctx, &mut app, click(pos));
        frame(&ctx, &mut app, vec![]);
        // Le nom est déjà sélectionné : la saisie le remplace.
        frame(&ctx, &mut app, vec![Event::Text("Refonte UI".into())]);
        frame(&ctx, &mut app, vec![key(Key::Enter, Modifiers::NONE)]);
        frame(&ctx, &mut app, vec![]);
        let id = app.session_ids()[0];
        assert_eq!(app.session_name(id), "Refonte UI");
        assert!(app.saved_sessions()[0].renamed);
        // Échap annule un renommage.
        let pos = text_pos(&ctx, &mut app, "Renommer").unwrap();
        frame(&ctx, &mut app, click(pos));
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![Event::Text(" bis".into()), key(Key::Escape, Modifiers::NONE)]);
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.session_name(id), "Refonte UI");
        // La conversation démarre : le nom lui est associé (reprise depuis l'historique).
        let run = RunFiles::for_session(&root, std::process::id(), 1);
        let ev = serde_json::json!({"hook_event_name":"SessionStart","session_id":"conv-77"});
        std::fs::OpenOptions::new().create(true).append(true).open(&run.events).unwrap().write_all(format!("{ev}\n").as_bytes()).unwrap();
        let start = std::time::Instant::now();
        while app.session_names().get("conv-77").is_none() && start.elapsed() < std::time::Duration::from_secs(5) {
            frame(&ctx, &mut app, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(app.session_names().get("conv-77").map(String::as_str), Some("Refonte UI"));
        app.on_quit();
    }
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![]);
    let id = app.session_ids()[0];
    assert_eq!(app.session_name(id), "Refonte UI");
    assert!(app.saved_sessions()[0].renamed);
    app.shutdown();
}

#[test]
fn renaming_to_blank_keeps_the_old_name() {
    let ctx = egui::Context::default();
    let root = tempdir();
    std::fs::write(root.join("config.toml"), "[[accounts]]\nid = \"pro\"\nname = \"Pro\"\ncolor = \"Blue\"\n").unwrap();
    let mut app = HubApp::with_root(&ctx, root);
    app.set_program_override(PathBuf::from(r"C:\Windows\System32\cmd.exe"));
    app.set_auth_check(|_dir| Some(true));
    app.launch_session("pro", std::env::temp_dir(), "api".into()).unwrap();
    let id = app.session_ids()[0];
    assert!(!app.rename_session(id, "   "));
    assert_eq!(app.session_name(id), "api");
    app.shutdown();
}
