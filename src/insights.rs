//! État d'une session déduit des événements de hooks et de la statusline (réducteur pur).

use std::path::PathBuf;
use std::time::Instant;

use serde_json::Value;

/// Ce que fait Claude dans la session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Activity {
    #[default]
    Unknown,
    Working,
    WaitingPermission,
    Idle,
    Done,
}

/// Un sous-agent lancé par la session.
#[derive(Clone, Debug, PartialEq)]
pub struct Subagent {
    pub id: String,
    pub agent_type: String,
    pub description: Option<String>,
    pub started: Instant,
    pub ended: Option<Instant>,
    pub current_tool: Option<String>,
    pub tool_count: u32,
    pub last_message: Option<String>,
    pub transcript: Option<PathBuf>,
}

/// Une fenêtre de limite d'usage (abonnement).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub used_pct: f32,
    /// Fin de la fenêtre (secondes Unix).
    pub resets_at: i64,
}

/// Infos de la statusline (toutes optionnelles).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct StatusInfo {
    pub model: Option<String>,
    pub context_pct: Option<f32>,
    pub cost_usd: Option<f64>,
    pub five_hour: Option<Limit>,
    pub seven_day: Option<Limit>,
    pub current_dir: Option<String>,
    pub worktree: Option<String>,
}

/// État complet d'une session.
#[derive(Clone, Debug, Default)]
pub struct Insights {
    pub activity: Activity,
    pub waiting_count: u32,
    pub unseen_done: bool,
    pub claude_session_id: Option<String>,
    pub transcript_path: Option<PathBuf>,
    pub current_tool: Option<String>,
    pub subagents: Vec<Subagent>,
    /// Appels de l'outil `Agent` pas encore associés à un sous-agent : (type, description).
    pub pending_agents: Vec<(String, String)>,
    pub status: StatusInfo,
    /// Moment (secondes Unix) où la statusline a été écrite ; 0 si inconnu.
    pub status_observed_at: i64,
    /// Nombre d'événements reçus (sert à détecter un changement).
    pub revision: u64,
}

fn str_at<'a>(v: &'a Value, ptr: &str) -> Option<&'a str> {
    v.pointer(ptr).and_then(Value::as_str)
}

fn truncate(s: &str, max: usize) -> String {
    let s = s.lines().next().unwrap_or("").trim();
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        let mut t: String = s.chars().take(max - 1).collect();
        t.push('…');
        t
    }
}

fn file_name(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}

/// Résumé lisible d'un appel d'outil : `Read a.rs`, `Bash: cargo test`, `Grep motif`.
pub fn summarize_tool(name: &str, input: &Value) -> String {
    let field = |k: &str| input.get(k).and_then(Value::as_str);
    match name {
        "Read" | "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => match field("file_path").or(field("notebook_path")) {
            Some(p) => format!("{name} {}", file_name(p)),
            None => name.to_owned(),
        },
        "Bash" | "PowerShell" => match field("command") {
            Some(c) => format!("{name}: {}", truncate(c, 60 - name.len() - 2)),
            None => name.to_owned(),
        },
        "Grep" | "Glob" => match field("pattern") {
            Some(p) => format!("{name} {}", truncate(p, 50)),
            None => name.to_owned(),
        },
        "WebFetch" => field("url").map_or_else(|| name.to_owned(), |u| format!("{name} {}", truncate(u, 50))),
        "WebSearch" => field("query").map_or_else(|| name.to_owned(), |q| format!("{name} {}", truncate(q, 50))),
        "Agent" | "Task" => field("description").map_or_else(|| name.to_owned(), |d| format!("{name}: {}", truncate(d, 50))),
        _ => name.to_owned(),
    }
}

impl Insights {
    fn subagent_mut(&mut self, id: &str) -> Option<&mut Subagent> {
        self.subagents.iter_mut().find(|a| a.id == id)
    }

    /// Applique un événement de hook.
    pub fn apply_event(&mut self, v: &Value, now: Instant) {
        self.revision += 1;
        if let Some(id) = str_at(v, "/session_id") {
            self.claude_session_id = Some(id.to_owned());
        }
        if let Some(p) = str_at(v, "/transcript_path") {
            self.transcript_path = Some(PathBuf::from(p));
        }
        let agent_id = str_at(v, "/agent_id");
        let tool = || {
            let name = str_at(v, "/tool_name").unwrap_or("?");
            summarize_tool(name, v.get("tool_input").unwrap_or(&Value::Null))
        };
        match str_at(v, "/hook_event_name").unwrap_or("") {
            "SessionStart" => {
                self.activity = Activity::Idle;
                self.pending_agents.clear();
            }
            "UserPromptSubmit" => {
                self.activity = Activity::Working;
                self.waiting_count = 0;
                self.unseen_done = false;
                self.pending_agents.clear();
            }
            "PreToolUse" => {
                if self.activity != Activity::WaitingPermission {
                    self.activity = Activity::Working;
                }
                match agent_id {
                    Some(id) => {
                        let summary = tool();
                        if let Some(a) = self.subagent_mut(id) {
                            a.current_tool = Some(summary);
                            a.tool_count += 1;
                        }
                    }
                    None => {
                        let name = str_at(v, "/tool_name").unwrap_or("");
                        if matches!(name, "Agent" | "Task") {
                            let ty = str_at(v, "/tool_input/subagent_type").unwrap_or("general-purpose");
                            let desc = str_at(v, "/tool_input/description").unwrap_or("");
                            self.pending_agents.push((ty.to_owned(), desc.to_owned()));
                        }
                        self.current_tool = Some(tool());
                    }
                }
            }
            // Un outil approuvé qui échoue envoie PostToolUseFailure, pas PostToolUse.
            "PostToolUse" | "PostToolUseFailure" => {
                self.activity = Activity::Working;
                self.waiting_count = 0;
                match agent_id {
                    Some(id) => {
                        if let Some(a) = self.subagent_mut(id) {
                            a.current_tool = None;
                        }
                    }
                    None => self.current_tool = None,
                }
            }
            "Notification" => match str_at(v, "/notification_type") {
                Some("permission_prompt") => {
                    self.activity = Activity::WaitingPermission;
                    self.waiting_count += 1;
                }
                Some("idle_prompt") => self.activity = Activity::Idle,
                _ => {}
            },
            "Stop" => {
                self.activity = Activity::Done;
                self.waiting_count = 0;
                self.current_tool = None;
                self.unseen_done = true;
                self.pending_agents.clear();
            }
            "SubagentStart" => {
                let id = agent_id.unwrap_or("").to_owned();
                let ty = str_at(v, "/agent_type").unwrap_or("").to_owned();
                let description = self
                    .pending_agents
                    .iter()
                    .position(|(t, _)| *t == ty)
                    .map(|i| self.pending_agents.remove(i).1)
                    .filter(|d| !d.is_empty());
                self.subagents.push(Subagent {
                    id,
                    agent_type: ty,
                    description,
                    started: now,
                    ended: None,
                    current_tool: None,
                    tool_count: 0,
                    last_message: None,
                    transcript: None,
                });
            }
            "SubagentStop" => {
                if let Some(id) = agent_id
                    && let Some(a) = self.subagent_mut(id)
                {
                    a.ended = Some(now);
                    a.current_tool = None;
                    a.last_message = str_at(v, "/last_assistant_message").map(str::to_owned);
                    a.transcript = str_at(v, "/agent_transcript_path").map(PathBuf::from);
                }
            }
            _ => {}
        }
    }

    /// Applique le JSON de la statusline.
    pub fn apply_status(&mut self, v: &Value) {
        self.revision += 1;
        let limit = |ptr: &str| {
            let w = v.pointer(ptr)?;
            Some(Limit {
                used_pct: w.get("used_percentage")?.as_f64()? as f32,
                resets_at: w.get("resets_at").and_then(Value::as_i64).unwrap_or(0),
            })
        };
        self.status = StatusInfo {
            model: str_at(v, "/model/display_name").map(str::to_owned),
            context_pct: v.pointer("/context_window/used_percentage").and_then(Value::as_f64).map(|x| x as f32),
            cost_usd: v.pointer("/cost/total_cost_usd").and_then(Value::as_f64),
            five_hour: limit("/rate_limits/five_hour"),
            seven_day: limit("/rate_limits/seven_day"),
            current_dir: str_at(v, "/workspace/current_dir").map(str::to_owned),
            worktree: str_at(v, "/worktree/name").map(str::to_owned),
        };
    }

    /// L'utilisateur a vu la session (onglet actif).
    pub fn mark_seen(&mut self) {
        self.unseen_done = false;
    }

    pub fn running_subagents(&self) -> usize {
        self.subagents.iter().filter(|a| a.ended.is_none()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    fn ev(v: serde_json::Value, ins: &mut Insights, t: Instant) {
        ins.apply_event(&v, t);
    }

    #[test]
    fn prompt_then_tool_is_working_with_current_tool() {
        let (mut i, t) = (Insights::default(), Instant::now());
        ev(json!({"hook_event_name":"UserPromptSubmit","session_id":"s1","transcript_path":"C:/t.jsonl"}), &mut i, t);
        assert_eq!(i.activity, Activity::Working);
        assert_eq!(i.claude_session_id.as_deref(), Some("s1"));
        ev(json!({"hook_event_name":"PreToolUse","tool_name":"Read","tool_input":{"file_path":"D:/x/src/a.rs"}}), &mut i, t);
        assert_eq!(i.current_tool.as_deref(), Some("Read a.rs"));
        ev(json!({"hook_event_name":"PostToolUse","tool_name":"Read"}), &mut i, t);
        assert_eq!(i.current_tool, None);
    }

    #[test]
    fn permission_prompt_counts_and_is_waiting() {
        let (mut i, t) = (Insights::default(), Instant::now());
        ev(json!({"hook_event_name":"Notification","notification_type":"permission_prompt"}), &mut i, t);
        ev(json!({"hook_event_name":"Notification","notification_type":"permission_prompt"}), &mut i, t);
        assert_eq!((i.activity, i.waiting_count), (Activity::WaitingPermission, 2));
        ev(json!({"hook_event_name":"PostToolUse","tool_name":"Bash"}), &mut i, t);
        assert_eq!((i.activity, i.waiting_count), (Activity::Working, 0));
        ev(json!({"hook_event_name":"Notification","notification_type":"idle_prompt"}), &mut i, t);
        assert_eq!(i.activity, Activity::Idle);
    }

    #[test]
    fn failed_tool_after_permission_leaves_waiting() {
        let (mut i, t) = (Insights::default(), Instant::now());
        ev(json!({"hook_event_name":"Notification","notification_type":"permission_prompt"}), &mut i, t);
        ev(json!({"hook_event_name":"PostToolUseFailure","tool_name":"Bash","error":"exit 1"}), &mut i, t);
        assert_eq!((i.activity, i.waiting_count, i.current_tool.clone()), (Activity::Working, 0, None));
    }

    #[test]
    fn new_session_is_idle_and_stale_agent_descriptions_are_dropped() {
        let (mut i, t) = (Insights::default(), Instant::now());
        ev(json!({"hook_event_name":"SessionStart","session_id":"s"}), &mut i, t);
        assert_eq!(i.activity, Activity::Idle);
        ev(json!({"hook_event_name":"PreToolUse","tool_name":"Agent","tool_input":{"description":"refusé","subagent_type":"Explore"}}), &mut i, t);
        ev(json!({"hook_event_name":"Stop"}), &mut i, t);
        ev(json!({"hook_event_name":"SubagentStart","agent_id":"a","agent_type":"Explore"}), &mut i, t);
        assert_eq!(i.subagents[0].description, None, "la description d'un appel refusé ne doit pas être réutilisée");
    }

    #[test]
    fn stop_marks_done_until_seen() {
        let (mut i, t) = (Insights::default(), Instant::now());
        ev(json!({"hook_event_name":"Stop"}), &mut i, t);
        assert_eq!(i.activity, Activity::Done);
        assert!(i.unseen_done);
        i.mark_seen();
        assert!(!i.unseen_done);
    }

    #[test]
    fn subagent_lifecycle_with_description() {
        let (mut i, t) = (Insights::default(), Instant::now());
        ev(json!({"hook_event_name":"PreToolUse","tool_name":"Agent",
            "tool_input":{"description":"Explorer le code","subagent_type":"Explore"}}), &mut i, t);
        ev(json!({"hook_event_name":"SubagentStart","agent_id":"a1","agent_type":"Explore"}), &mut i, t);
        ev(json!({"hook_event_name":"PreToolUse","agent_id":"a1","agent_type":"Explore",
            "tool_name":"Grep","tool_input":{"pattern":"fn main"}}), &mut i, t);
        let a = &i.subagents[0];
        assert_eq!(a.description.as_deref(), Some("Explorer le code"));
        assert_eq!(a.current_tool.as_deref(), Some("Grep fn main"));
        assert_eq!(a.tool_count, 1);
        // La session principale exécute l'outil Agent ; le Grep du sous-agent ne l'écrase pas.
        assert_eq!(i.current_tool.as_deref(), Some("Agent: Explorer le code"));
        let end = t + Duration::from_secs(3);
        ev(json!({"hook_event_name":"SubagentStop","agent_id":"a1","agent_type":"Explore",
            "agent_transcript_path":"C:/p/s/subagents/agent-a1.jsonl","last_assistant_message":"Trouvé."}), &mut i, end);
        let a = &i.subagents[0];
        assert_eq!(a.ended, Some(end));
        assert_eq!(a.current_tool, None);
        assert_eq!(a.last_message.as_deref(), Some("Trouvé."));
        assert!(a.transcript.is_some());
    }

    #[test]
    fn parallel_subagents_of_same_type_keep_their_own_state() {
        let (mut i, t) = (Insights::default(), Instant::now());
        for d in ["A", "B"] {
            ev(json!({"hook_event_name":"PreToolUse","tool_name":"Task",
                "tool_input":{"description":d,"subagent_type":"general-purpose"}}), &mut i, t);
        }
        ev(json!({"hook_event_name":"SubagentStart","agent_id":"x","agent_type":"general-purpose"}), &mut i, t);
        ev(json!({"hook_event_name":"SubagentStart","agent_id":"y","agent_type":"general-purpose"}), &mut i, t);
        ev(json!({"hook_event_name":"PreToolUse","agent_id":"y","tool_name":"Bash","tool_input":{"command":"ls"}}), &mut i, t);
        assert_eq!(i.subagents[0].description.as_deref(), Some("A"));
        assert_eq!(i.subagents[1].description.as_deref(), Some("B"));
        assert_eq!(i.subagents[0].current_tool, None);
        assert_eq!(i.subagents[1].current_tool.as_deref(), Some("Bash: ls"));
    }

    #[test]
    fn status_fields_are_optional() {
        let mut i = Insights::default();
        i.apply_status(&json!({}));
        assert_eq!(i.status, StatusInfo::default());
        i.apply_status(&json!({"model":{"display_name":"Opus"},"context_window":{"used_percentage":42.5},
            "cost":{"total_cost_usd":1.25},"workspace":{"current_dir":"D:/x"},
            "rate_limits":{"five_hour":{"used_percentage":12,"resets_at":1700000000}},
            "worktree":{"name":"feat"}}));
        assert_eq!(i.status.model.as_deref(), Some("Opus"));
        assert_eq!(i.status.context_pct, Some(42.5));
        assert_eq!(i.status.cost_usd, Some(1.25));
        assert_eq!(i.status.five_hour, Some(Limit { used_pct: 12.0, resets_at: 1_700_000_000 }));
        assert_eq!(i.status.seven_day, None);
        assert_eq!(i.status.worktree.as_deref(), Some("feat"));
    }

    #[test]
    fn summaries() {
        assert_eq!(summarize_tool("Read", &json!({"file_path":"C:\\a\\b\\c.rs"})), "Read c.rs");
        let long = "x".repeat(100);
        let s = summarize_tool("Bash", &json!({"command": long}));
        assert!(s.starts_with("Bash: xxx") && s.chars().count() <= 61, "{s}");
        assert_eq!(summarize_tool("Grep", &json!({"pattern":"motif"})), "Grep motif");
        assert_eq!(summarize_tool("Bidule", &json!({})), "Bidule");
    }
}
