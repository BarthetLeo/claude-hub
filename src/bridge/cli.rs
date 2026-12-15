//! Modes sans fenêtre de l'exe : `claude-hub hook` et `claude-hub statusline`.
//!
//! Ils sont lancés par Claude Code à chaque événement : ils doivent être rapides,
//! ne jamais échouer (code 0) et, pour `hook`, ne rien écrire sur stdout.

use std::io::{self, Read, Write};
use std::path::Path;

use serde_json::Value;

/// Variable d'environnement : fichier d'événements de la session.
pub const ENV_EVENTS: &str = "CLAUDE_HUB_EVENTS";
/// Variable d'environnement : fichier d'état (statusline) de la session.
pub const ENV_STATUS: &str = "CLAUDE_HUB_STATUS";

/// Taille maximale lue sur stdin (les entrées de hook sont petites).
const MAX_INPUT: u64 = 4 * 1024 * 1024;

fn read_json(mut stdin: impl Read) -> Option<Value> {
    let mut buf = Vec::new();
    (&mut stdin).take(MAX_INPUT).read_to_end(&mut buf).ok()?;
    // Lire le reste (sans le garder) : Claude Code ne doit pas buter sur un tube plein.
    let _ = io::copy(&mut stdin, &mut io::sink());
    serde_json::from_slice(&buf).ok()
}

/// Champs de premier niveau lus par l'app.
const KEEP: [&str; 11] = [
    "hook_event_name",
    "session_id",
    "transcript_path",
    "agent_id",
    "agent_type",
    "agent_transcript_path",
    "tool_name",
    "notification_type",
    "last_assistant_message",
    "message",
    "error",
];
/// Champs de `tool_input` utiles au résumé d'un outil.
const KEEP_INPUT: [&str; 8] =
    ["file_path", "notebook_path", "command", "pattern", "url", "query", "description", "subagent_type"];
/// Longueur maximale d'une valeur texte conservée.
const MAX_FIELD: usize = 500;

fn short(v: &Value) -> Value {
    match v {
        Value::String(s) if s.chars().count() > MAX_FIELD => Value::String(s.chars().take(MAX_FIELD).collect()),
        other => other.clone(),
    }
}

/// Ne garde que ce que le réducteur lit (les fichiers d'événements restent petits).
fn prune(v: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for k in KEEP {
        if let Some(x) = v.get(k) {
            // La réponse finale d'un sous-agent est affichée en entier (jusqu'à 8 000 caractères).
            let kept = match (k, x) {
                ("last_assistant_message", Value::String(t)) => Value::String(t.chars().take(8000).collect()),
                _ => short(x),
            };
            out.insert(k.to_owned(), kept);
        }
    }
    if let Some(input) = v.get("tool_input").and_then(Value::as_object) {
        let kept: serde_json::Map<String, Value> = KEEP_INPUT
            .iter()
            .filter_map(|k| input.get(*k).map(|x| ((*k).to_owned(), short(x))))
            .collect();
        out.insert("tool_input".to_owned(), Value::Object(kept));
    }
    Value::Object(out)
}

/// Ajoute l'événement (JSON compact, une ligne) au fichier de la session.
pub fn run_hook(stdin: impl Read, events_path: Option<&Path>) -> io::Result<()> {
    let Some(path) = events_path else { return Ok(()) };
    let Some(value) = read_json(stdin) else { return Ok(()) };
    let mut line = serde_json::to_vec(&prune(&value)).map_err(io::Error::other)?;
    line.push(b'\n');
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    // Une seule écriture : les ajouts concurrents (sous-agents parallèles) ne s'entremêlent pas.
    file.write_all(&line)
}

/// Enregistre l'état de la statusline et imprime la ligne affichée par Claude Code.
pub fn run_statusline(stdin: impl Read, status_path: Option<&Path>, mut out: impl Write) -> io::Result<()> {
    let value = read_json(stdin).unwrap_or(Value::Null);
    if let Some(path) = status_path
        && !value.is_null()
    {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&tmp, serde_json::to_vec(&value).map_err(io::Error::other)?)?;
        std::fs::rename(&tmp, path)?;
    }
    writeln!(out, "{}", status_line_text(&value))
}

/// Ligne courte : `Opus · ctx 42 % · 5 h 12 %`.
pub fn status_line_text(v: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(m) = v.pointer("/model/display_name").and_then(Value::as_str) {
        parts.push(m.to_owned());
    }
    if let Some(c) = v.pointer("/context_window/used_percentage").and_then(Value::as_f64) {
        parts.push(format!("ctx {c:.0} %"));
    }
    if let Some(f) = v.pointer("/rate_limits/five_hour/used_percentage").and_then(Value::as_f64) {
        parts.push(format!("5 h {f:.0} %"));
    }
    if parts.is_empty() { "claude-hub".to_owned() } else { parts.join(" · ") }
}

/// Point d'entrée des modes sans fenêtre ; renvoie `true` si `mode` en était un.
pub fn dispatch(mode: &str) -> bool {
    let env_path = |k| std::env::var_os(k).map(std::path::PathBuf::from);
    match mode {
        "hook" => {
            let _ = run_hook(io::stdin().lock(), env_path(ENV_EVENTS).as_deref());
            true
        }
        "statusline" => {
            let _ = run_statusline(io::stdin().lock(), env_path(ENV_STATUS).as_deref(), io::stdout().lock());
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("claude-hub-cli-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(name);
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn hook_appends_one_compact_line() {
        let p = tmp("events.jsonl");
        run_hook("{\n \"hook_event_name\": \"Stop\"\n}".as_bytes(), Some(&p)).unwrap();
        run_hook(r#"{"hook_event_name":"UserPromptSubmit"}"#.as_bytes(), Some(&p)).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines, [r#"{"hook_event_name":"Stop"}"#, r#"{"hook_event_name":"UserPromptSubmit"}"#]);
    }

    #[test]
    fn hook_keeps_only_useful_fields() {
        let p = tmp("pruned.jsonl");
        let big = "x".repeat(10_000);
        let input = serde_json::json!({
            "hook_event_name": "PostToolUse", "session_id": "s", "tool_name": "Write",
            "tool_input": {"file_path": "C:/a.rs", "content": big},
            "tool_response": {"output": big}, "agent_id": "a1"
        });
        run_hook(input.to_string().as_bytes(), Some(&p)).unwrap();
        let line = std::fs::read_to_string(&p).unwrap();
        assert!(line.len() < 300, "{} octets", line.len());
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["tool_input"]["file_path"], "C:/a.rs");
        assert_eq!(v["agent_id"], "a1");
        assert!(v.get("tool_response").is_none());
    }

    #[test]
    fn final_answer_keeps_more_text() {
        let p = tmp("final.jsonl");
        let answer = "r".repeat(3000);
        run_hook(serde_json::json!({"hook_event_name":"SubagentStop","last_assistant_message": answer}).to_string().as_bytes(), Some(&p)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(v["last_assistant_message"].as_str().unwrap().chars().count(), 3000);
    }

    #[test]
    fn hook_without_env_is_silent() {
        run_hook(r#"{"a":1}"#.as_bytes(), None).unwrap();
    }

    #[test]
    fn hook_ignores_invalid_json() {
        let p = tmp("bad.jsonl");
        run_hook("pas du json".as_bytes(), Some(&p)).unwrap();
        assert!(!p.exists() || std::fs::read_to_string(&p).unwrap().is_empty());
    }

    #[test]
    fn statusline_writes_file_and_prints_summary() {
        let p = tmp("status.json");
        let input = r#"{"model":{"display_name":"Opus"},"context_window":{"used_percentage":42.4},
            "rate_limits":{"five_hour":{"used_percentage":12.0,"resets_at":1}}}"#;
        let mut out = Vec::new();
        run_statusline(input.as_bytes(), Some(&p), &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap().trim_end(), "Opus · ctx 42 % · 5 h 12 %");
        let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(saved["model"]["display_name"], "Opus");
    }

    #[test]
    fn statusline_text_tolerates_missing_fields() {
        assert_eq!(status_line_text(&serde_json::json!({})), "claude-hub");
    }
}
