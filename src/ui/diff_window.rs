//! Fenêtre « Diff » : fichiers modifiés de la session et diff coloré (lecture seule).

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use egui::{Color32, RichText};

use crate::diff::{self, Line, LineKind};
use crate::git;
use crate::theme::Palette;

/// Lignes affichées au maximum par fichier.
const MAX_LINES: usize = 5000;
/// Taille maximale lue pour un fichier non suivi.
const MAX_FILE: u64 = 1024 * 1024;

/// Contenu calculé dans un thread.
enum Loaded {
    Files(Vec<(String, String)>),
    Diff(Vec<Line>),
}

pub struct DiffWindow {
    pub title: String,
    pub cwd: PathBuf,
    pub open: bool,
    files: Vec<(String, String)>,
    selected: Option<usize>,
    lines: Vec<Line>,
    rx: Option<Receiver<Loaded>>,
}

/// Les chemins de `git status` sont relatifs à la racine du dépôt, pas au dossier de session.
fn load_diff(cwd: &std::path::Path, code: &str, path: &str) -> Vec<Line> {
    let top = git::run(cwd, &["rev-parse", "--show-toplevel"])
        .map(|t| PathBuf::from(t.trim()))
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| cwd.to_path_buf());
    if code == "??" {
        let full = top.join(path);
        let too_big = std::fs::metadata(&full).map(|m| m.len() > MAX_FILE).unwrap_or(true);
        return match (too_big, std::fs::read(&full)) {
            (false, Ok(bytes)) => match String::from_utf8(bytes) {
                Ok(text) => diff::untracked_as_added(&text, MAX_LINES),
                Err(_) => vec![Line { kind: LineKind::Meta, text: "Fichier binaire".into() }],
            },
            _ => vec![Line { kind: LineKind::Meta, text: "Fichier trop gros ou illisible".into() }],
        };
    }
    let spec = format!(":(top){path}");
    match git::run(cwd, &["diff", "HEAD", "--", &spec]) {
        Some(out) if !out.trim().is_empty() => diff::parse(&out, MAX_LINES),
        Some(_) => vec![Line { kind: LineKind::Meta, text: "Aucune différence avec HEAD".into() }],
        None => vec![Line { kind: LineKind::Meta, text: "git diff a échoué".into() }],
    }
}

impl DiffWindow {
    pub fn new(title: String, cwd: PathBuf, waker: impl Fn() + Send + 'static) -> Self {
        let mut w = DiffWindow { title, cwd, open: true, files: Vec::new(), selected: None, lines: Vec::new(), rx: None };
        w.refresh(waker);
        w
    }

    /// Relit la liste des fichiers modifiés.
    pub fn refresh(&mut self, waker: impl Fn() + Send + 'static) {
        let (tx, rx) = channel();
        let cwd = self.cwd.clone();
        std::thread::spawn(move || {
            let files = git::status(&cwd).map(|g| g.files).unwrap_or_default();
            let _ = tx.send(Loaded::Files(files));
            waker();
        });
        self.rx = Some(rx);
    }

    fn select(&mut self, i: usize, waker: impl Fn() + Send + 'static) {
        self.selected = Some(i);
        self.lines.clear();
        let (code, path) = self.files[i].clone();
        let cwd = self.cwd.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(Loaded::Diff(load_diff(&cwd, &code, &path)));
            waker();
        });
        self.rx = Some(rx);
    }

    fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        match rx.try_recv() {
            Ok(Loaded::Files(f)) => {
                self.files = f;
                self.selected = None;
                self.lines.clear();
                self.rx = None;
                !self.files.is_empty()
            }
            Ok(Loaded::Diff(l)) => {
                self.lines = l;
                self.rx = None;
                false
            }
            Err(_) => false,
        }
    }

    /// Dessine la fenêtre.
    pub fn show(&mut self, ctx: &egui::Context, palette: &Palette, waker: impl Fn() + Send + Clone + 'static) {
        if self.poll() {
            self.select(0, waker.clone());
        }
        let mut open = self.open;
        let mut clicked = None;
        let mut refresh = false;
        egui::Window::new(format!("Diff · {}", self.title))
            .open(&mut open)
            .default_size([900.0, 560.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Actualiser").clicked() {
                        refresh = true;
                    }
                    ui.label(RichText::new(self.cwd.display().to_string()).color(palette.text_muted));
                });
                ui.separator();
                egui::Panel::left("diff_files").default_size(240.0).resizable(true).show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if self.files.is_empty() && self.rx.is_none() {
                            ui.label(RichText::new("Aucun fichier modifié").color(palette.text_muted));
                        }
                        for (i, (code, path)) in self.files.iter().enumerate() {
                            let text = format!("{} {path}", code.trim());
                            if ui.selectable_label(self.selected == Some(i), RichText::new(text).monospace().size(12.0)).clicked() {
                                clicked = Some(i);
                            }
                        }
                    });
                });
                egui::CentralPanel::default().show(ui, |ui| {
                    if self.rx.is_some() {
                        ui.label(RichText::new("Chargement…").color(palette.text_muted));
                    }
                    // Seules les lignes visibles sont mises en page.
                    let row_h = ui.text_style_height(&egui::TextStyle::Monospace).max(14.0);
                    egui::ScrollArea::both().auto_shrink([false, false]).show_rows(ui, row_h, self.lines.len(), |ui, range| {
                        for l in &self.lines[range] {
                            let color = match l.kind {
                                LineKind::Add => Color32::from_rgb(0x6B, 0xBF, 0x7A),
                                LineKind::Del => palette.danger,
                                LineKind::Hunk => palette.accent,
                                LineKind::Meta => palette.text_muted,
                                LineKind::Context => palette.text,
                            };
                            ui.add(egui::Label::new(RichText::new(&l.text).monospace().size(12.0).color(color)).extend());
                        }
                    });
                });
            });
        self.open = open;
        if refresh {
            self.refresh(waker.clone());
        }
        if let Some(i) = clicked {
            self.select(i, waker);
        }
    }
}
