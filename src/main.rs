#![windows_subsystem = "windows"]

use claude_hub::app::HubApp;

fn main() -> eframe::Result {
    // Modes appelés par Claude Code (hooks, statusline) : aucune fenêtre.
    match std::env::args().nth(1) {
        Some(mode) if claude_hub::bridge::cli::dispatch(&mode) => return Ok(()),
        // Lancé par un hook sans argument (Claude Code trop ancien pour la forme exec) :
        // surtout ne pas ouvrir une fenêtre à chaque événement.
        None if std::env::var_os(claude_hub::bridge::cli::ENV_EVENTS).is_some() => return Ok(()),
        _ => {}
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("claude-hub")
            .with_inner_size([1280.0, 800.0])
            .with_drag_and_drop(true)
            .with_icon(claude_hub::icon::window_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "claude-hub",
        options,
        Box::new(|cc| Ok(Box::new(HubApp::new(cc)))),
    )
}
