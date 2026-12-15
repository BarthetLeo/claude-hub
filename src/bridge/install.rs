//! Installe les hooks et la statusline de l'app dans le `settings.json` d'un compte.
//!
//! Les réglages de l'utilisateur sont conservés : on ne retire que nos propres
//! entrées (commande contenant [`MARKER`]) avant d'ajouter les nouvelles, et une
//! statusline personnelle n'est jamais remplacée.

use std::path::Path;

use serde_json::{Map, Value, json};

/// Événements suivis.
pub const HOOK_EVENTS: [&str; 9] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "Notification",
    "Stop",
    "SubagentStart",
    "SubagentStop",
];

/// Reconnaît nos anciennes commandes (forme shell) dans un `settings.json`.
pub const MARKER: &str = "claude-hub";

/// Échec de l'installation.
#[derive(Debug)]
pub enum InstallError {
    /// Le `settings.json` existant n'est pas du JSON objet : on n'y touche pas.
    InvalidJson,
    Io(std::io::Error),
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidJson => f.write_str("Suivi désactivé : settings.json invalide"),
            Self::Io(e) => write!(f, "Suivi désactivé : {e}"),
        }
    }
}

/// Commande de la statusline (toujours lancée par un shell : Git Bash ou PowerShell).
/// Sans guillemets quand le chemin ne contient que des caractères sûrs (valable dans
/// les deux shells) ; sinon entre guillemets, forme comprise par Git Bash.
pub fn statusline_command(exe: &Path) -> String {
    let path = exe.to_string_lossy().replace('\\', "/");
    let safe = path.chars().all(|c| c.is_ascii_alphanumeric() || "/:._-".contains(c));
    if safe { format!("{path} statusline") } else { format!("\"{path}\" statusline") }
}

/// Hook en forme « exec » : l'exe est lancé directement, sans shell.
fn hook_entry(exe: &Path) -> Value {
    json!({"type": "command", "command": exe.to_string_lossy(), "args": ["hook"]})
}

fn same_path(a: &str, b: &Path) -> bool {
    a.replace('\\', "/").eq_ignore_ascii_case(&b.to_string_lossy().replace('\\', "/"))
}

/// Ancienne forme shell : `"<…claude-hub….exe>" hook|statusline`.
fn is_legacy_command(c: &str) -> bool {
    let c = c.trim();
    let Some(rest) = c.strip_prefix('"') else { return false };
    let Some((exe, mode)) = rest.split_once('"') else { return false };
    exe.to_lowercase().contains(MARKER) && exe.ends_with(".exe") && matches!(mode.trim(), "hook" | "statusline")
}

/// Hook installé par l'app : forme exec `<…claude-hub….exe | exe actuel> ["hook"]`, ou ancienne forme.
fn is_ours(hook: &Value, exe: &Path) -> bool {
    let Some(cmd) = hook.get("command").and_then(Value::as_str) else { return false };
    let exec_hook = hook.get("args").and_then(Value::as_array).is_some_and(|a| a.len() == 1 && a[0] == "hook");
    if exec_hook {
        let stem = Path::new(cmd).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        return stem.contains(MARKER) || same_path(cmd, exe);
    }
    is_legacy_command(cmd)
}

fn is_our_statusline(cmd: &str, exe: &Path) -> bool {
    is_legacy_command(cmd) || {
        let c = cmd.trim().trim_end_matches("statusline").trim().trim_matches('"');
        c.to_lowercase().contains(MARKER) && c.ends_with(".exe") && cmd.trim().ends_with("statusline")
            || same_path(c, exe)
    }
}

/// Retire nos entrées d'une liste de groupes de hooks (groupes vidés supprimés).
fn strip_ours(groups: &mut Vec<Value>, exe: &Path) {
    for g in groups.iter_mut() {
        if let Some(hooks) = g.get_mut("hooks").and_then(Value::as_array_mut) {
            hooks.retain(|h| !is_ours(h, exe));
        }
    }
    groups.retain(|g| g.get("hooks").and_then(Value::as_array).is_none_or(|h| !h.is_empty()));
}

/// Fusionne nos hooks et notre statusline dans `existing` (texte de `settings.json`).
pub fn merge_settings(existing: Option<&str>, exe: &Path) -> Result<String, InstallError> {
    let mut root: Map<String, Value> = match existing.map(str::trim) {
        None | Some("") => Map::new(),
        Some(text) => match serde_json::from_str(text) {
            Ok(Value::Object(m)) => m,
            _ => return Err(InstallError::InvalidJson),
        },
    };
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let Some(hooks) = hooks.as_object_mut() else { return Err(InstallError::InvalidJson) };
    for event in HOOK_EVENTS {
        let groups = hooks.entry(event).or_insert_with(|| json!([]));
        let Some(groups) = groups.as_array_mut() else { return Err(InstallError::InvalidJson) };
        strip_ours(groups, exe);
        groups.push(json!({"hooks": [hook_entry(exe)]}));
    }
    let replace_status = root
        .get("statusLine")
        .is_none_or(|s| s.get("command").and_then(Value::as_str).is_some_and(|c| is_our_statusline(c, exe)));
    if replace_status {
        root.insert("statusLine".into(), json!({"type": "command", "command": statusline_command(exe)}));
    }
    serde_json::to_string_pretty(&Value::Object(root)).map_err(|e| InstallError::Io(std::io::Error::other(e)))
}

/// Installe dans `<config_dir>/settings.json` (écriture atomique).
pub fn install(config_dir: &Path, exe: &Path) -> Result<(), InstallError> {
    let path = config_dir.join("settings.json");
    let existing = match std::fs::read_to_string(&path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(InstallError::Io(e)),
    };
    let text = merge_settings(existing.as_deref(), exe)?;
    if existing.as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    std::fs::create_dir_all(config_dir).map_err(InstallError::Io)?;
    let tmp = config_dir.join("settings.json.claude-hub.tmp");
    std::fs::write(&tmp, text).map_err(InstallError::Io)?;
    std::fs::rename(&tmp, &path).map_err(InstallError::Io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const EXE: &str = r"C:\Program Files\claude hub\claude-hub.exe";

    fn merged_with(existing: Option<&str>, exe: &str) -> Value {
        serde_json::from_str(&merge_settings(existing, Path::new(exe)).unwrap()).unwrap()
    }

    fn merged(existing: Option<&str>) -> Value {
        merged_with(existing, EXE)
    }

    /// (command, args) de chaque hook d'un événement.
    fn hooks_of(v: &Value, event: &str) -> Vec<(String, Vec<String>)> {
        v["hooks"][event]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|g| g["hooks"].as_array().cloned().unwrap_or_default())
            .map(|h| {
                let args = h["args"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect());
                (h["command"].as_str().unwrap_or("").to_owned(), args.unwrap_or_default())
            })
            .collect()
    }

    #[test]
    fn hooks_use_exec_form_without_shell() {
        let v = merged(None);
        for e in HOOK_EVENTS {
            assert_eq!(hooks_of(&v, e), [(EXE.to_owned(), vec!["hook".to_owned()])], "{e}");
        }
        assert!(HOOK_EVENTS.contains(&"PostToolUseFailure"));
    }

    #[test]
    fn statusline_command_works_in_bash_and_powershell_when_possible() {
        assert_eq!(statusline_command(Path::new(r"D:\Tools\claude-hub.exe")), "D:/Tools/claude-hub.exe statusline");
        assert_eq!(statusline_command(Path::new(EXE)), "\"C:/Program Files/claude hub/claude-hub.exe\" statusline");
        let v = merged(None);
        assert_eq!(v["statusLine"]["command"], statusline_command(Path::new(EXE)));
    }

    #[test]
    fn user_hooks_and_keys_are_kept_in_order() {
        let user = r#"{"model":"opus","alwaysThinkingEnabled":true,"hooks":{"Stop":[{"hooks":[{"type":"command","command":"notify.sh"}]}]}}"#;
        let text = merge_settings(Some(user), Path::new(EXE)).unwrap();
        assert!(text.find("\"model\"").unwrap() < text.find("\"alwaysThinkingEnabled\"").unwrap(), "ordre des clés conservé");
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["model"], "opus");
        let stop = hooks_of(&v, "Stop");
        assert!(stop.iter().any(|(c, _)| c == "notify.sh") && stop.len() == 2, "{stop:?}");
    }

    #[test]
    fn user_statusline_is_not_replaced() {
        let user = json!({"statusLine": {"type": "command", "command": "my-line.sh"}});
        let v = merged(Some(&user.to_string()));
        assert_eq!(v["statusLine"]["command"], "my-line.sh");
    }

    #[test]
    fn reinstall_is_idempotent_and_updates_exe_path() {
        let old = merge_settings(None, Path::new(r"C:\old\claude-hub.exe")).unwrap();
        let v = merged(Some(&old));
        let again = merged(Some(&v.to_string()));
        assert_eq!(v, again);
        assert_eq!(hooks_of(&v, "PreToolUse"), [(EXE.to_owned(), vec!["hook".to_owned()])]);
        assert_eq!(v["statusLine"]["command"], statusline_command(Path::new(EXE)));
    }

    #[test]
    fn legacy_shell_form_hooks_are_replaced() {
        let legacy = json!({"hooks": {"Stop": [{"hooks": [
            {"type": "command", "command": "\"C:/old/claude-hub.exe\" hook"}]}]},
            "statusLine": {"type": "command", "command": "\"C:/old/claude-hub.exe\" statusline"}});
        let v = merged(Some(&legacy.to_string()));
        assert_eq!(hooks_of(&v, "Stop"), [(EXE.to_owned(), vec!["hook".to_owned()])]);
        assert_eq!(v["statusLine"]["command"], statusline_command(Path::new(EXE)));
    }

    #[test]
    fn renamed_exe_is_still_recognised() {
        let exe = r"C:\Outils\Hub.exe";
        let first = merge_settings(None, Path::new(exe)).unwrap();
        let v = merged_with(Some(&first), exe);
        assert_eq!(hooks_of(&v, "Stop").len(), 1, "pas de doublon à chaque lancement");
    }

    #[test]
    fn user_hook_mentioning_claude_hub_is_kept() {
        let user = json!({"hooks": {"Stop": [{"hooks": [
            {"type": "command", "command": "bash D:/Code/App/claude-hub/scripts/fin.sh"}]}]}});
        let v = merged(Some(&user.to_string()));
        assert!(hooks_of(&v, "Stop").iter().any(|(c, _)| c == "bash D:/Code/App/claude-hub/scripts/fin.sh"));
    }

    #[test]
    fn invalid_json_is_refused() {
        assert!(matches!(merge_settings(Some("{ pas json"), Path::new(EXE)), Err(InstallError::InvalidJson)));
    }
}
