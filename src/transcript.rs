//! Lecture d'un transcript `.jsonl` (sous-agent) en étapes lisibles.

use std::io::{BufRead, BufReader};
use std::path::Path;

use serde_json::Value;

use crate::insights::summarize_tool;

/// Longueur maximale affichée d'un résultat d'outil.
const RESULT_MAX: usize = 300;
/// Lignes plus longues ignorées (blobs de requêtes).
const LINE_MAX: usize = 2 * 1024 * 1024;
/// Longueur maximale gardée pour un texte ou une consigne.
pub const TEXT_MAX: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// Consigne reçue par l'agent.
    Prompt,
    /// Texte de l'assistant.
    Text,
    /// Appel d'outil (résumé).
    Tool,
    /// Résultat d'outil (tronqué).
    Result,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub kind: StepKind,
    pub text: String,
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        let mut t: String = s.chars().take(max).collect();
        t.push('…');
        t
    }
}

fn result_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(|i| i.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn push_steps(v: &Value, steps: &mut Vec<Step>) {
    let content = v.pointer("/message/content").unwrap_or(&Value::Null);
    match (v.get("type").and_then(Value::as_str), content) {
        (Some("user"), Value::String(s)) => steps.push(Step { kind: StepKind::Prompt, text: cut(s.trim(), TEXT_MAX) }),
        (Some("user"), Value::Array(items)) => {
            for i in items {
                match i.get("type").and_then(Value::as_str) {
                    Some("tool_result") => steps.push(Step {
                        kind: StepKind::Result,
                        text: cut(result_text(i.get("content").unwrap_or(&Value::Null)).trim(), RESULT_MAX),
                    }),
                    Some("text") => {
                        let t = i.get("text").and_then(Value::as_str).unwrap_or("").trim();
                        if !t.is_empty() {
                            steps.push(Step { kind: StepKind::Prompt, text: cut(t, TEXT_MAX) });
                        }
                    }
                    _ => {}
                }
            }
        }
        (Some("assistant"), Value::Array(items)) => {
            for i in items {
                match i.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        let t = i.get("text").and_then(Value::as_str).unwrap_or("").trim();
                        if !t.is_empty() {
                            steps.push(Step { kind: StepKind::Text, text: cut(t, TEXT_MAX) });
                        }
                    }
                    Some("tool_use") => {
                        let name = i.get("name").and_then(Value::as_str).unwrap_or("?");
                        steps.push(Step {
                            kind: StepKind::Tool,
                            text: summarize_tool(name, i.get("input").unwrap_or(&Value::Null)),
                        });
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn useful(line: &str) -> bool {
    line.len() <= LINE_MAX && (line.contains("\"type\":\"user\"") || line.contains("\"type\":\"assistant\""))
}

/// Lecture incrémentale d'un transcript : seules les nouvelles lignes sont décodées.
#[derive(Default, Debug)]
pub struct StepReader {
    path: Option<std::path::PathBuf>,
    lines: crate::bridge::watch::LineReader,
    steps: Vec<Step>,
}

impl StepReader {
    /// Lit la suite de `path` (repart de zéro si le chemin change) ; `true` si des étapes ont été ajoutées.
    pub fn update(&mut self, path: &Path) -> bool {
        if self.path.as_deref() != Some(path) {
            *self = StepReader { path: Some(path.to_path_buf()), ..Default::default() };
        }
        let before = self.steps.len();
        for line in self.lines.read_new(path).unwrap_or_default() {
            if useful(&line)
                && let Ok(v) = serde_json::from_str::<Value>(&line)
            {
                push_steps(&v, &mut self.steps);
            }
        }
        self.steps.len() != before
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
}

/// Étapes d'un transcript ; fichier absent ou illisible → liste vide.
pub fn read_steps(path: &Path) -> Vec<Step> {
    let Ok(file) = std::fs::File::open(path) else { return Vec::new() };
    let mut steps = Vec::new();
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        if !useful(&line) {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(&line) {
            push_steps(&v, &mut steps);
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_from_agent_transcript() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/agent.jsonl");
        let steps = read_steps(&path);
        let kinds: Vec<StepKind> = steps.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [StepKind::Prompt, StepKind::Text, StepKind::Tool, StepKind::Result, StepKind::Text]);
        assert_eq!(steps[0].text, "Cherche la fonction main");
        assert_eq!(steps[2].text, "Grep fn main");
        assert_eq!(steps[3].text.chars().count(), 301, "300 caractères + …");
        assert_eq!(steps[4].text, "Trouvé dans src/main.rs.");
    }

    #[test]
    fn step_reader_is_incremental_and_truncates_text() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("claude-hub-steps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("agent.jsonl");
        let _ = std::fs::remove_file(&p);
        let mut r = StepReader::default();
        assert!(!r.update(&p));
        let append = |s: &str| std::fs::OpenOptions::new().create(true).append(true).open(&p).unwrap().write_all(s.as_bytes()).unwrap();
        append("{\"type\":\"user\",\"message\":{\"content\":\"Go\"}}\n");
        assert!(r.update(&p));
        assert_eq!(r.steps().len(), 1);
        let long = "y".repeat(5000);
        append(&format!("{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"{long}\"}}]}}}}\n"));
        assert!(r.update(&p));
        assert_eq!(r.steps().len(), 2);
        assert_eq!(r.steps()[1].text.chars().count(), TEXT_MAX + 1);
        assert!(!r.update(&p), "rien de nouveau");
    }

    #[test]
    fn missing_file_gives_no_steps() {
        assert!(read_steps(std::path::Path::new("Z:/absent.jsonl")).is_empty());
    }
}

#[cfg(test)]
mod real {
    /// `CLAUDE_HUB_REAL_AGENT=<chemin> cargo test real_agent -- --ignored`
    #[test]
    #[ignore = "lit un vrai transcript local"]
    fn real_agent_transcript_parses() {
        let Some(p) = std::env::var_os("CLAUDE_HUB_REAL_AGENT") else { return };
        let steps = super::read_steps(std::path::Path::new(&p));
        let count = |k| steps.iter().filter(|s| s.kind == k).count();
        use super::StepKind::*;
        println!("prompt={} text={} tool={} result={}", count(Prompt), count(Text), count(Tool), count(Result));
        assert!(count(Tool) > 0);
    }
}
