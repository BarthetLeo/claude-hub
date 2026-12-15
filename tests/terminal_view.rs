//! Tests du widget terminal sans fenêtre : egui tourne en mode headless.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use claude_hub::terminal::view::TerminalView;
use claude_hub::terminal::{GridSize, SpawnSpec, Terminal, font};
use claude_hub::theme::Palette;
use egui::epaint::Shape;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};

fn spawn(args: &[&str]) -> Terminal {
    let spec = SpawnSpec {
        program: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
        args: args.iter().map(|s| (*s).to_owned()).collect(),
        cwd: std::env::temp_dir(),
        env: HashMap::new(),
    };
    Terminal::spawn(&spec, GridSize { cols: 80, lines: 24, cell_w: 8, cell_h: 16 }, || {}).unwrap()
}

fn input(events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 500.0))),
        events,
        focused: true,
        ..Default::default()
    }
}

fn collect_text(shape: &Shape, out: &mut String) {
    match shape {
        Shape::Text(t) => {
            out.push_str(t.galley.text());
            out.push('|');
        }
        Shape::Vec(v) => v.iter().for_each(|s| collect_text(s, out)),
        _ => {}
    }
}

/// Une frame egui avec le terminal plein écran ; renvoie le texte peint.
fn frame(ctx: &egui::Context, term: &mut Terminal, events: Vec<Event>) -> String {
    let palette = Palette::dark();
    let mut out = ctx.run_ui(input(events), |ui| {
        TerminalView::new(term, &palette, Some(palette.accent)).id(egui::Id::unique("t")).show(ui);
    });
    out.textures_delta.clear();
    let mut text = String::new();
    out.shapes.iter().for_each(|s| collect_text(&s.shape, &mut text));
    text
}

fn wait_frames(ctx: &egui::Context, term: &mut Terminal, needle: &str) -> String {
    let start = Instant::now();
    let mut last = String::new();
    while start.elapsed() < Duration::from_secs(5) {
        last = frame(ctx, term, vec![]);
        if last.contains(needle) {
            return last;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    last
}

fn ctx() -> egui::Context {
    let ctx = egui::Context::default();
    font::install_terminal_font(&ctx);
    ctx
}

#[test]
fn output_is_painted_including_box_drawing() {
    let ctx = ctx();
    let mut t = spawn(&["/k", "echo hello-render ┌─┐ été"]);
    let painted = wait_frames(&ctx, &mut t, "hello-render");
    assert!(painted.contains("hello-render"), "{painted}");
    assert!(painted.contains('┌') && painted.contains('é'), "{painted}");
}

#[test]
fn grid_follows_widget_size() {
    let ctx = ctx();
    let mut t = spawn(&["/k"]);
    frame(&ctx, &mut t, vec![]);
    let g = t.grid_size();
    assert!(g.cols > 80 && g.lines > 20, "{g:?}");
}

#[test]
fn typing_after_click_reaches_the_shell() {
    let ctx = ctx();
    let mut t = spawn(&["/k"]);
    frame(&ctx, &mut t, vec![]);
    let pos = Pos2::new(200.0, 200.0);
    let press = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(&ctx, &mut t, vec![Event::PointerMoved(pos), press(true)]);
    frame(&ctx, &mut t, vec![press(false)]);
    frame(&ctx, &mut t, vec![
        Event::Text("echo typed-ok".into()),
        Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE },
    ]);
    // La commande et sa sortie : « typed-ok » apparaît au moins deux fois.
    let painted = wait_frames_count(&ctx, &mut t, "typed-ok", 2, String::new());
    assert!(painted.matches("typed-ok").count() >= 2, "{painted}");
}

fn wait_frames_count(ctx: &egui::Context, term: &mut Terminal, needle: &str, n: usize, mut last: String) -> String {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) && last.matches(needle).count() < n {
        last = frame(ctx, term, vec![]);
        std::thread::sleep(Duration::from_millis(30));
    }
    last
}

#[derive(Debug)]
struct TestFile(std::path::PathBuf);

impl egui::DroppedFile for TestFile {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

#[test]
fn dropped_file_is_inserted_as_reference_without_enter() {
    let ctx = ctx();
    let mut t = spawn(&["/k"]);
    frame(&ctx, &mut t, vec![]);
    let pos = Pos2::new(200.0, 200.0);
    let press = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(&ctx, &mut t, vec![Event::PointerMoved(pos), press(true)]);
    frame(&ctx, &mut t, vec![press(false)]);
    let palette = Palette::dark();
    let mut raw = input(vec![]);
    raw.dropped_files = vec![std::sync::Arc::new(TestFile(r"C:\dossier test\notes.md".into()))];
    let mut out = ctx.run_ui(raw, |ui| {
        TerminalView::new(&mut t, &palette, None).id(egui::Id::unique("t")).show(ui);
    });
    out.textures_delta.clear();
    let painted = wait_frames(&ctx, &mut t, "notes.md");
    assert!(painted.contains(r#"@"C:\dossier"#) || painted.contains("@\"C:"), "{painted}");
}

/// Molette sur le terminal (une frame).
fn wheel(ctx: &egui::Context, term: &mut Terminal, dy: f32) {
    let ev = vec![
        Event::PointerMoved(Pos2::new(200.0, 200.0)),
        Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, dy), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel },
    ];
    frame(ctx, term, ev);
    for _ in 0..30 {
        frame(ctx, term, vec![Event::PointerMoved(Pos2::new(200.0, 200.0))]);
    }
}

#[test]
fn wheel_goes_to_the_application_when_it_tracks_the_mouse() {
    use alacritty_terminal::vte::ansi::{Handler, NamedPrivateMode, PrivateMode};
    let ctx = ctx();
    let mut t = spawn(&["/k", "for /l %i in (1,1,80) do @echo ligne-%i"]);
    wait_frames(&ctx, &mut t, "ligne-80");
    wheel(&ctx, &mut t, 3.0);
    let offset = t.term().lock().grid().display_offset();
    assert!(offset > 0, "sans suivi de la souris, la molette fait défiler l'historique");

    t.term().lock().scroll_display(alacritty_terminal::grid::Scroll::Bottom);
    t.term().lock().set_private_mode(PrivateMode::Named(NamedPrivateMode::ReportMouseClicks));
    t.term().lock().set_private_mode(PrivateMode::Named(NamedPrivateMode::SgrMouse));
    wheel(&ctx, &mut t, 3.0);
    assert_eq!(t.term().lock().grid().display_offset(), 0, "la molette doit être envoyée à l'application");
}
