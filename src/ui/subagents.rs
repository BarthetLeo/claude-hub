//! Outils pour les sous-agents : durées, chemin de leur transcript.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::insights::{Insights, Subagent};

/// Durée courte : `5 s`, `1 min 05 s`, `3 h 02`.
pub fn format_duration(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{s} s"),
        60..3600 => format!("{} min {:02} s", s / 60, s % 60),
        _ => format!("{} h {:02}", s / 3600, (s % 3600) / 60),
    }
}

/// Transcript d'un sous-agent en cours : `<dossier>/<session>/subagents/agent-<id>.jsonl`.
pub fn subagent_transcript_path(main_transcript: &Path, agent_id: &str) -> PathBuf {
    let dir = main_transcript.parent().unwrap_or(Path::new(""));
    let stem = main_transcript.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    dir.join(stem).join("subagents").join(format!("agent-{agent_id}.jsonl"))
}

/// Chemin du transcript d'un sous-agent (connu à la fin, sinon déduit).
pub fn transcript_of(ins: &Insights, a: &Subagent) -> Option<PathBuf> {
    a.transcript.clone().or_else(|| ins.transcript_path.as_ref().map(|m| subagent_transcript_path(m, &a.id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn durations_are_short_and_french() {
        assert_eq!(format_duration(Duration::from_secs(5)), "5 s");
        assert_eq!(format_duration(Duration::from_secs(65)), "1 min 05 s");
        assert_eq!(format_duration(Duration::from_secs(3 * 3600 + 120)), "3 h 02");
    }

    #[test]
    fn live_transcript_path_is_derived_from_main_transcript() {
        let main = std::path::Path::new("C:/cfg/projects/D--x/abc-123.jsonl");
        assert_eq!(
            subagent_transcript_path(main, "a1"),
            std::path::Path::new("C:/cfg/projects/D--x/abc-123/subagents/agent-a1.jsonl")
        );
    }
}
