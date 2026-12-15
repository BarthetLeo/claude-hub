//! Partie basse de l'écran central : un panneau par sous-agent de la session.

use std::collections::HashMap;
use std::time::Instant;

use egui::{Rect, RichText, Ui, UiBuilder};

use super::shapes::{self, SessionIcon};
use super::subagents::{format_duration, transcript_of};
use crate::insights::{Insights, Subagent};
use crate::theme::Palette;
use crate::transcript::{StepKind, StepReader};

/// Sous-agents visibles sans défiler.
pub const MAX_VISIBLE: usize = 8;
/// Étapes affichées au maximum dans un panneau.
const STEPS_SHOWN: usize = 40;

/// Disposition de la grille.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub cols: usize,
    /// Lignes visibles sans défiler.
    pub rows: usize,
    pub scroll: bool,
}

/// 1 à 4 agents : une ligne ; 5 à 8 : deux lignes ; au-delà : 4 × 2 visibles et défilement.
pub fn grid_for(n: usize) -> Grid {
    match n {
        0 | 1 => Grid { cols: 1, rows: 1, scroll: false },
        2..=4 => Grid { cols: n, rows: 1, scroll: false },
        5..=MAX_VISIBLE => Grid { cols: n.div_ceil(2), rows: 2, scroll: false },
        _ => Grid { cols: 4, rows: 2, scroll: true },
    }
}

/// En cours d'abord (du plus ancien au plus récent), puis terminés (du plus récent au plus ancien).
pub fn ordered(agents: &[Subagent]) -> Vec<&Subagent> {
    let mut running: Vec<&Subagent> = agents.iter().filter(|a| a.ended.is_none()).collect();
    let mut done: Vec<&Subagent> = agents.iter().filter(|a| a.ended.is_some()).collect();
    running.sort_by_key(|a| a.started);
    done.sort_by_key(|a| std::cmp::Reverse(a.ended));
    running.extend(done);
    running
}

fn card(ui: &mut Ui, a: &Subagent, reader: Option<&StepReader>, palette: &Palette, now: Instant) {
    let frame = egui::Frame::new()
        .fill(palette.panel)
        .stroke(egui::Stroke::new(1.0, palette.border))
        .corner_radius(4)
        .inner_margin(6);
    frame.show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
            let icon = if a.ended.is_some() { SessionIcon::Done } else { SessionIcon::Running };
            shapes::paint(ui.painter(), rect, icon, palette);
            let title = a.description.clone().unwrap_or_else(|| a.agent_type.clone());
            ui.label(RichText::new(title).strong().size(13.0));
        });
        let elapsed = a.ended.unwrap_or(now).saturating_duration_since(a.started);
        let state = if a.ended.is_some() { "terminé" } else { "en cours" };
        ui.label(
            RichText::new(format!("{} · {state} · {} · {} outils", a.agent_type, format_duration(elapsed), a.tool_count))
                .size(11.5)
                .color(palette.text_muted),
        );
        if let Some(t) = &a.current_tool {
            ui.label(RichText::new(format!("▶ {t}")).size(12.0).color(shapes::AMBER));
        }
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt(("agent-steps", &a.id))
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let steps = reader.map_or(&[][..], StepReader::steps);
                if steps.is_empty() && a.last_message.is_none() {
                    ui.label(RichText::new("En attente des premières actions…").size(11.5).color(palette.text_muted));
                }
                for step in &steps[steps.len().saturating_sub(STEPS_SHOWN)..] {
                    let (prefix, color) = match step.kind {
                        StepKind::Prompt => ("Consigne :", palette.accent),
                        StepKind::Text => ("", palette.text),
                        StepKind::Tool => ("▶", palette.text),
                        StepKind::Result => ("↳", palette.text_muted),
                    };
                    let text: String = step.text.chars().take(400).collect();
                    let line = if prefix.is_empty() { text } else { format!("{prefix} {text}") };
                    ui.label(RichText::new(line).size(11.5).color(color));
                }
                if let Some(m) = &a.last_message {
                    ui.label(RichText::new(format!("Réponse : {m}")).size(11.5).strong());
                }
            });
    });
}

/// Grille des sous-agents dans `rect`. `readers` garde un lecteur de transcript par agent.
pub fn show(ui: &mut Ui, rect: Rect, ins: &Insights, readers: &mut HashMap<String, StepReader>, palette: &Palette) {
    let agents = ordered(&ins.subagents);
    for a in &agents {
        if let Some(path) = transcript_of(ins, a) {
            readers.entry(a.id.clone()).or_default().update(&path);
        }
    }
    let grid = grid_for(agents.len());
    let now = Instant::now();
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        ui.painter().rect_filled(rect, 0.0, palette.bg);
        let title = format!("Sous-agents ({} en cours / {})", ins.running_subagents(), agents.len());
        ui.label(RichText::new(title.to_uppercase()).size(11.5).color(palette.text_muted));
        let gap = 6.0;
        let avail = ui.available_size();
        let card_w = ((avail.x - gap * (grid.cols as f32 - 1.0)) / grid.cols as f32).max(120.0);
        let card_h = ((avail.y - gap * (grid.rows as f32 - 1.0)) / grid.rows as f32).max(90.0);
        let body = |ui: &mut Ui| {
            for row in agents.chunks(grid.cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for a in row {
                        ui.allocate_ui(egui::vec2(card_w, card_h), |ui| {
                            ui.set_min_size(egui::vec2(card_w, card_h));
                            card(ui, a, readers.get(&a.id), palette, now);
                        });
                    }
                });
                ui.add_space(gap);
            }
        };
        if grid.scroll {
            egui::ScrollArea::vertical().id_salt("agents-grid").auto_shrink([false, false]).show(ui, body);
        } else {
            body(ui);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_adapts_up_to_eight_agents_then_scrolls() {
        // (agents) -> (colonnes, lignes visibles, défilement)
        assert_eq!(grid_for(1), Grid { cols: 1, rows: 1, scroll: false });
        assert_eq!(grid_for(2), Grid { cols: 2, rows: 1, scroll: false });
        assert_eq!(grid_for(3), Grid { cols: 3, rows: 1, scroll: false });
        assert_eq!(grid_for(4), Grid { cols: 4, rows: 1, scroll: false });
        assert_eq!(grid_for(5), Grid { cols: 3, rows: 2, scroll: false });
        assert_eq!(grid_for(6), Grid { cols: 3, rows: 2, scroll: false });
        assert_eq!(grid_for(7), Grid { cols: 4, rows: 2, scroll: false });
        assert_eq!(grid_for(8), Grid { cols: 4, rows: 2, scroll: false });
        assert_eq!(grid_for(9), Grid { cols: 4, rows: 2, scroll: true });
        assert_eq!(grid_for(20), Grid { cols: 4, rows: 2, scroll: true });
    }

    #[test]
    fn running_agents_come_first_then_most_recent() {
        use crate::insights::Subagent;
        use std::time::{Duration, Instant};
        let t = Instant::now();
        let a = |id: &str, start: u64, end: Option<u64>| Subagent {
            id: id.into(),
            agent_type: "Explore".into(),
            description: None,
            started: t + Duration::from_secs(start),
            ended: end.map(|e| t + Duration::from_secs(e)),
            current_tool: None,
            tool_count: 0,
            last_message: None,
            transcript: None,
        };
        let list = [a("fini-ancien", 0, Some(5)), a("en-cours", 1, None), a("fini-recent", 2, Some(9))];
        let ids: Vec<&str> = ordered(&list).iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["en-cours", "fini-recent", "fini-ancien"]);
    }
}
