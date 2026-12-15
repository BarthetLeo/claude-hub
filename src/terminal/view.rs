//! Widget egui qui affiche un `Terminal` et lui transmet clavier et souris.

use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::{TermMode, cell::Flags, point_to_viewport, viewport_to_point};
use alacritty_terminal::vte::ansi::CursorShape;
use egui::{
    Color32, Event, EventFilter, Id, Key, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2, ViewportCommand,
};

use super::colors::to_color32;
use super::font::{TERM_LINE_HEIGHT, term_font_id};
use super::input::{MouseAction, MouseButton, event_to_bytes, mouse_report};
use super::{GridSize, Terminal};
use crate::attach::references;
use crate::theme::Palette;

/// Largeur du liseré de compte (px).
const ACCOUNT_STRIPE: f32 = 3.0;

/// Nombre de cellules qui tiennent dans `avail` (minimum 2 × 1).
pub fn grid_size_for(avail: Vec2, cell: Vec2) -> GridSize {
    let fit = |len: f32, step: f32, min: u16| -> u16 {
        if step <= 0.0 || !len.is_finite() {
            return min;
        }
        ((len / step).floor().clamp(0.0, f32::from(u16::MAX)) as u16).max(min)
    };
    GridSize {
        cols: fit(avail.x, cell.x, 2),
        lines: fit(avail.y, cell.y, 1),
        cell_w: cell.x.round().max(1.0) as u16,
        cell_h: cell.y.round().max(1.0) as u16,
    }
}

/// Taille d'une cellule pour la police du terminal.
pub fn cell_size(ctx: &egui::Context) -> Vec2 {
    let font = term_font_id();
    ctx.fonts_mut(|f| {
        let w = f.glyph_width(&font, 'M');
        let h = f.row_height(&font) * TERM_LINE_HEIGHT;
        egui::vec2(w, h.round())
    })
}

/// Affichage d'un terminal dans une zone egui.
pub struct TerminalView<'a> {
    term: &'a mut Terminal,
    palette: &'a Palette,
    account_color: Option<Color32>,
    id: Option<Id>,
}

impl<'a> TerminalView<'a> {
    pub fn new(term: &'a mut Terminal, palette: &'a Palette, account_color: Option<Color32>) -> Self {
        Self { term, palette, account_color, id: None }
    }

    /// Identifiant stable du widget (focus, état de scroll).
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let avail = ui.available_size();
        let (rect, _) = ui.allocate_exact_size(avail, Sense::hover());
        // Identifiant explicite : l'app peut donner le focus à ce terminal par son id.
        let id = self.id.unwrap_or_else(|| ui.scope_id().with("terminal"));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let cell = cell_size(ui.ctx());
        let stripe = if self.account_color.is_some() { ACCOUNT_STRIPE } else { 0.0 };
        let text_rect = Rect::from_min_max(rect.min + egui::vec2(stripe + 2.0, 2.0), rect.max);

        let size = grid_size_for(text_rect.size(), cell);
        self.term.resize(size);

        if response.clicked() || response.drag_started() {
            response.request_focus();
        }
        let focused = response.has_focus();
        if focused {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true },
                );
            });
            self.handle_keyboard(ui);
        }
        self.handle_mouse(ui, &response, text_rect, cell, id);
        let drop_target = self.handle_files(ui, rect, focused);
        self.paint(ui, rect, text_rect, cell, focused);
        if drop_target {
            paint_drop_overlay(ui, rect, self.palette);
        }
        response
    }

    /// Fichiers glissés : vise le terminal sous le pointeur (sinon celui qui a le focus).
    /// Au dépôt, insère les références sans valider. Renvoie `true` pendant le survol.
    fn handle_files(&self, ui: &Ui, rect: Rect, focused: bool) -> bool {
        let (hovering, dropped, pointer) =
            ui.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone(), i.pointer.latest_pos()));
        let targeted = pointer.map_or(focused, |p| rect.contains(p));
        if !targeted {
            return false;
        }
        if !dropped.is_empty() {
            let paths: Vec<std::path::PathBuf> = dropped.iter().map(|f| f.path().to_path_buf()).collect();
            self.term.write(references(&paths).into_bytes());
        }
        hovering
    }

    fn handle_keyboard(&self, ui: &Ui) {
        let mode = *self.term.term().lock().mode();
        let events = ui.input(|i| i.events.clone());
        let mut wrote = false;
        let app_cursor = mode.contains(TermMode::APP_CURSOR);
        let bracketed = mode.contains(TermMode::BRACKETED_PASTE);
        for event in events {
            if let Event::Key { key, pressed: true, modifiers, .. } = event {
                if modifiers.ctrl && modifiers.shift && key == Key::C {
                    if let Some(text) = self.term.term().lock().selection_to_string() {
                        ui.ctx().copy_text(text);
                    }
                    continue;
                }
                if modifiers.ctrl && modifiers.shift && key == Key::V {
                    ui.ctx().send_viewport_cmd(ViewportCommand::RequestPaste);
                    continue;
                }
                if modifiers.shift && matches!(key, Key::PageUp | Key::PageDown) {
                    let s = if key == Key::PageUp { Scroll::PageUp } else { Scroll::PageDown };
                    self.term.term().lock().scroll_display(s);
                    continue;
                }
            }
            if let Some(bytes) = event_to_bytes(&event, app_cursor, bracketed) {
                self.term.write(bytes);
                wrote = true;
            }
        }
        if wrote {
            let mut term = self.term.term().lock();
            term.selection = None;
            term.scroll_display(Scroll::Bottom);
        }
    }

    fn handle_mouse(&self, ui: &Ui, response: &Response, text_rect: Rect, cell: Vec2, id: Id) {
        let mode = *self.term.term().lock().mode();
        let mods = ui.input(|i| i.modifiers);
        // L'application (Claude Code plein écran) suit la souris ; Maj force la sélection locale.
        let reporting = mode.intersects(TermMode::MOUSE_MODE) && !mods.shift;
        let size = self.term.grid_size();
        let cell_at = |pos: Pos2| {
            let rel = pos - text_rect.min;
            let col = ((rel.x / cell.x).max(0.0).floor() as usize).min(usize::from(size.cols) - 1);
            let line = ((rel.y / cell.y).max(0.0).floor() as usize).min(usize::from(size.lines) - 1);
            (col, line)
        };
        let report = |button: Option<MouseButton>, action: MouseAction, pos: Pos2| {
            let (col, line) = cell_at(pos);
            let sgr = mode.contains(TermMode::SGR_MOUSE);
            let utf8 = mode.contains(TermMode::UTF8_MOUSE);
            if let Some(bytes) = mouse_report(button, action, col, line, mods, sgr, utf8) {
                self.term.write(bytes);
            }
        };

        // Molette : rapportée à l'application, sinon flèches (écran alternatif), sinon historique.
        if response.hovered() {
            let dy = ui.input(|i| i.smooth_scroll_delta.y);
            if dy != 0.0 {
                let acc_id = id.with("scroll_acc");
                let acc = ui.data(|d| d.get_temp::<f32>(acc_id).unwrap_or(0.0)) + dy / cell.y;
                let lines = acc.trunc() as i32;
                ui.data_mut(|d| d.insert_temp(acc_id, acc - lines as f32));
                if lines != 0 {
                    let pointer = ui.input(|i| i.pointer.latest_pos()).unwrap_or(text_rect.min);
                    if reporting {
                        let button = if lines > 0 { MouseButton::WheelUp } else { MouseButton::WheelDown };
                        for _ in 0..lines.unsigned_abs() {
                            report(Some(button), MouseAction::Press, pointer);
                        }
                    } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
                        let seq: &[u8] = match (lines > 0, mode.contains(TermMode::APP_CURSOR)) {
                            (true, true) => b"\x1bOA",
                            (true, false) => b"\x1b[A",
                            (false, true) => b"\x1bOB",
                            (false, false) => b"\x1b[B",
                        };
                        self.term.write(seq.repeat(lines.unsigned_abs() as usize));
                    } else {
                        self.term.term().lock().scroll_display(Scroll::Delta(lines));
                    }
                }
            }
        }

        if reporting {
            self.report_buttons(ui, response, text_rect, mode, id, &cell_at, &report);
            return;
        }

        // Sélection à la souris.
        let Some(pos) = response.interact_pointer_pos() else { return };
        let mut term = self.term.term().lock();
        let offset = term.grid().display_offset();
        let (point, side) = pixel_to_point(pos, text_rect, cell, offset, size);
        if response.drag_started() {
            term.selection = Some(Selection::new(SelectionType::Simple, point, side));
        } else if response.dragged() {
            if let Some(sel) = term.selection.as_mut() {
                sel.update(point, side);
            }
        } else if response.clicked() {
            term.selection = None;
        }
    }

    /// Clics, relâchements et déplacements rapportés à l'application.
    #[allow(clippy::too_many_arguments)]
    fn report_buttons(
        &self,
        ui: &Ui,
        response: &Response,
        text_rect: Rect,
        mode: TermMode,
        id: Id,
        cell_at: &dyn Fn(Pos2) -> (usize, usize),
        report: &dyn Fn(Option<MouseButton>, MouseAction, Pos2),
    ) {
        let held_id = id.with("mouse_held");
        let last_id = id.with("mouse_cell");
        let mut held: Option<MouseButton> = ui.data(|d| d.get_temp(held_id)).flatten();
        let events = ui.input(|i| i.events.clone());
        for event in &events {
            match event {
                Event::PointerButton { pos, button, pressed, .. } => {
                    let b = match button {
                        egui::PointerButton::Primary => MouseButton::Left,
                        egui::PointerButton::Middle => MouseButton::Middle,
                        egui::PointerButton::Secondary => MouseButton::Right,
                        _ => continue,
                    };
                    if *pressed && response.contains_pointer() && text_rect.contains(*pos) {
                        held = Some(b);
                        report(Some(b), MouseAction::Press, *pos);
                        ui.data_mut(|d| d.insert_temp(last_id, cell_at(*pos)));
                    } else if !*pressed && held == Some(b) {
                        held = None;
                        report(Some(b), MouseAction::Release, *pos);
                    }
                }
                Event::PointerMoved(pos) => {
                    let wants_motion = match held {
                        Some(_) => mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION),
                        None => mode.contains(TermMode::MOUSE_MOTION) && text_rect.contains(*pos),
                    };
                    let cell = cell_at(*pos);
                    let changed = ui.data(|d| d.get_temp::<(usize, usize)>(last_id)) != Some(cell);
                    if wants_motion && changed {
                        ui.data_mut(|d| d.insert_temp(last_id, cell));
                        report(held, MouseAction::Motion, *pos);
                    }
                }
                _ => {}
            }
        }
        ui.data_mut(|d| d.insert_temp(held_id, held));
    }

    fn paint(&self, ui: &Ui, rect: Rect, text_rect: Rect, cell: Vec2, focused: bool) {
        let p = self.palette;
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, p.bg);
        if let Some(c) = self.account_color {
            let stripe = Rect::from_min_size(rect.min, egui::vec2(ACCOUNT_STRIPE, rect.height()));
            painter.rect_filled(stripe, 0.0, c);
        }

        let font = term_font_id();
        let row_h = ui.ctx().fonts_mut(|f| f.row_height(&font));
        let text_dy = ((cell.y - row_h) / 2.0).max(0.0);
        let term = self.term.term().lock();
        let content = term.renderable_content();
        let colors = content.colors;
        let selection = content.selection;
        let offset = content.display_offset;
        let cursor = content.cursor;
        let origin = text_rect.min;
        let cell_rect = |line: usize, col: usize, width: usize| {
            Rect::from_min_size(
                origin + egui::vec2(col as f32 * cell.x, line as f32 * cell.y),
                egui::vec2(cell.x * width as f32, cell.y),
            )
        };

        let mut run = Run::default();
        let flush = |run: &mut Run, painter: &egui::Painter| {
            if !run.text.is_empty() {
                let pos = cell_rect(run.line, run.col, 1).min + egui::vec2(0.0, text_dy);
                let galley = painter.layout_no_wrap(std::mem::take(&mut run.text), font.clone(), run.fg);
                painter.galley(pos, galley, run.fg);
            }
        };

        for indexed in content.display_iter {
            let Some(vp) = point_to_viewport(offset, indexed.point) else { continue };
            let (line, col) = (vp.line, vp.column.0);
            let flags = indexed.cell.flags;
            if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                flush(&mut run, &painter);
                continue;
            }
            let mut fg = to_color32(indexed.cell.fg, colors, p);
            let mut bg = to_color32(indexed.cell.bg, colors, p);
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if flags.contains(Flags::DIM) {
                fg = fg.gamma_multiply(0.66);
            }
            let width = if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
            let r = cell_rect(line, col, width);
            let selected = selection.is_some_and(|s| s.contains(indexed.point));
            if bg != p.bg {
                painter.rect_filled(r, 0.0, bg);
            }
            if selected {
                painter.rect_filled(r, 0.0, p.accent.gamma_multiply(0.35));
            }
            if flags.intersects(Flags::ALL_UNDERLINES) {
                let y = r.bottom() - 1.0;
                painter.line_segment([Pos2::new(r.left(), y), Pos2::new(r.right(), y)], Stroke::new(1.0, fg));
            }
            let c = indexed.cell.c;
            let visible = c != ' ' && c != '\t' && !flags.contains(Flags::HIDDEN);
            // Les caractères ASCII sont regroupés par segments de même couleur ;
            // les autres sont placés un par un sur leur colonne (largeurs de glyphe variables).
            let contiguous = run.line == line && run.col + run.len == col && run.fg == fg;
            if !visible || !c.is_ascii() || width == 2 || !contiguous {
                flush(&mut run, &painter);
            }
            if !visible {
                continue;
            }
            if c.is_ascii() && width == 1 {
                if run.text.is_empty() {
                    run = Run { line, col, len: 0, fg, text: String::new() };
                }
                run.text.push(c);
                run.len += 1;
            } else {
                let galley = painter.layout_no_wrap(c.to_string(), font.clone(), fg);
                painter.galley(r.min + egui::vec2(0.0, text_dy), galley, fg);
            }
        }
        flush(&mut run, &painter);

        // Curseur.
        if cursor.shape != CursorShape::Hidden
            && let Some(vp) = point_to_viewport(offset, cursor.point)
        {
            let r = cell_rect(vp.line, vp.column.0, 1);
            if focused {
                painter.rect_filled(r, 0.0, p.text.gamma_multiply(0.7));
            } else {
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, p.text_muted), StrokeKind::Inside);
            }
        }
    }
}

/// Voile + bordure accent + texte pendant le survol de fichiers.
fn paint_drop_overlay(ui: &Ui, rect: Rect, palette: &Palette) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, palette.bg.gamma_multiply(0.75));
    painter.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(2.0, palette.accent), StrokeKind::Inside);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "Déposer pour insérer @chemin",
        egui::FontId::proportional(15.0),
        palette.text,
    );
}

#[derive(Default)]
struct Run {
    line: usize,
    col: usize,
    len: usize,
    fg: Color32,
    text: String,
}

/// Position souris → point de la grille et côté de la cellule.
fn pixel_to_point(pos: Pos2, text_rect: Rect, cell: Vec2, offset: usize, size: GridSize) -> (Point, Side) {
    let rel = pos - text_rect.min;
    let x = (rel.x / cell.x).max(0.0);
    let col = (x.floor() as usize).min(usize::from(size.cols) - 1);
    let line = ((rel.y / cell.y).max(0.0).floor() as usize).min(usize::from(size.lines) - 1);
    let side = if x.fract() < 0.5 { Side::Left } else { Side::Right };
    (viewport_to_point(offset, Point::new(line, Column(col))), side)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_size_rounds_down() {
        let g = grid_size_for(egui::vec2(805.0, 410.0), egui::vec2(8.0, 16.0));
        assert_eq!((g.cols, g.lines), (100, 25));
    }

    #[test]
    fn grid_size_has_minimum() {
        let g = grid_size_for(egui::vec2(3.0, 0.0), egui::vec2(8.0, 16.0));
        assert_eq!((g.cols, g.lines), (2, 1));
    }
}
