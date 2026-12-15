//! Fichiers de configuration d'un compte : CLAUDE.md, settings.json, permissions, agents, MCP.
//!
//! Jamais `.credentials.json` ni `.claude.json` : MCP passe par la CLI `claude mcp`.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// Contenu d'un fichier texte ; absent ou illisible → chaîne vide.
pub fn read_text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Écrit `text` (fichier temporaire puis renommage), en créant les dossiers.
pub fn save_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", path.extension().map(|e| e.to_string_lossy()).unwrap_or_default()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

fn parse_object(text: &str) -> Result<Map<String, Value>, String> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err("settings.json doit être un objet JSON { … }".to_owned()),
        Err(e) => Err(format!("JSON invalide (ligne {}, colonne {}) : {e}", e.line(), e.column())),
    }
}

/// Vérifie qu'un `settings.json` est un objet JSON valide.
pub fn validate_settings(text: &str) -> Result<(), String> {
    parse_object(text).map(|_| ())
}

/// Listes de permissions de `settings.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Permissions {
    pub allow: Vec<String>,
    pub ask: Vec<String>,
    pub deny: Vec<String>,
}

fn list(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

/// Lit `permissions.allow|ask|deny`.
pub fn permissions(text: &str) -> Result<Permissions, String> {
    let root = parse_object(text)?;
    let p = root.get("permissions");
    Ok(Permissions {
        allow: list(p.and_then(|p| p.get("allow"))),
        ask: list(p.and_then(|p| p.get("ask"))),
        deny: list(p.and_then(|p| p.get("deny"))),
    })
}

/// Remplace les trois listes en gardant le reste du fichier (listes vides retirées).
pub fn set_permissions(text: &str, p: &Permissions) -> Result<String, String> {
    let mut root = parse_object(text)?;
    let perms = root.entry("permissions").or_insert_with(|| Value::Object(Map::new()));
    let Some(perms) = perms.as_object_mut() else { return Err("« permissions » n'est pas un objet".to_owned()) };
    for (key, items) in [("allow", &p.allow), ("ask", &p.ask), ("deny", &p.deny)] {
        let items: Vec<Value> =
            items.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).map(|s| Value::String(s.to_owned())).collect();
        if items.is_empty() {
            perms.remove(key);
        } else {
            perms.insert(key.to_owned(), Value::Array(items));
        }
    }
    serde_json::to_string_pretty(&Value::Object(root)).map_err(|e| e.to_string())
}

const RESERVED: [&str; 6] = ["con", "prn", "aux", "nul", "com1", "lpt1"];

/// Fichier d'un agent : `<config>/agents/<nom>.md` ; le nom ne peut pas sortir du dossier.
pub fn agent_path(config_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim().trim_end_matches(".md");
    let ok = !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !RESERVED.contains(&name.to_lowercase().as_str());
    if !ok {
        return Err("Nom d'agent : lettres, chiffres, - et _ uniquement".to_owned());
    }
    Ok(config_dir.join("agents").join(format!("{name}.md")))
}

/// Agents du compte (noms sans `.md`), triés.
pub fn list_agents(config_dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(config_dir.join("agents")) else { return Vec::new() };
    let mut names: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if !p.extension().is_some_and(|x| x == "md") {
                return None;
            }
            Some(p.file_stem()?.to_string_lossy().into_owned())
        })
        .collect();
    names.sort();
    names
}

/// Arguments de `claude mcp add` : portée `user` (le serveur sert dans toutes les sessions du compte).
pub fn mcp_add_args(name: &str, command: &str) -> Vec<String> {
    let mut a: Vec<String> = ["add", "-s", "user", name.trim(), "--"].iter().map(|s| (*s).to_owned()).collect();
    a.extend(command.split_whitespace().map(str::to_owned));
    a
}

pub fn mcp_remove_args(name: &str) -> Vec<String> {
    ["remove", "-s", "user", name.trim()].iter().map(|s| (*s).to_owned()).collect()
}

/// Refuse les caractères que `cmd.exe` réinterpréterait (`claude.cmd`, installation npm).
pub fn check_cmd_metachars(args: &[String]) -> Result<(), String> {
    match args.iter().find(|a| a.chars().any(|c| "&|<>^%\"\r\n".contains(c))) {
        Some(a) => Err(format!(
            "Avec claude.cmd (installation npm), « {a} » n'est pas accepté : pas de & | < > ^ % \" ni de saut de ligne"
        )),
        None => Ok(()),
    }
}

/// Lance `claude mcp <args>` pour le compte (sans fenêtre de console) ; sortie texte.
pub fn mcp(claude: &Path, config_dir: &Path, args: &[&str]) -> Result<String, String> {
    let is_cmd = claude.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if is_cmd {
        let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        check_cmd_metachars(&owned)?;
    }
    let mut cmd = if is_cmd {
        let mut c = std::process::Command::new("cmd.exe");
        c.arg("/c").arg(claude);
        c
    } else {
        std::process::Command::new(claude)
    };
    cmd.arg("mcp").args(args).env("CLAUDE_CONFIG_DIR", config_dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if out.status.success() { Ok(text) } else { Err(text) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("claude-hub-cfg-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn invalid_settings_rejected() {
        assert!(validate_settings("{\"model\":\"opus\"}").is_ok());
        assert!(validate_settings("").is_ok());
        assert!(validate_settings("[1,2]").is_err());
        assert!(validate_settings("{ pas json").unwrap_err().contains("ligne"));
    }

    #[test]
    fn permissions_roundtrip_keeps_other_keys() {
        let text = r#"{"model":"opus","permissions":{"allow":["Bash(git status)"],"defaultMode":"plan"}}"#;
        let p = permissions(text).unwrap();
        assert_eq!(p.allow, ["Bash(git status)"]);
        assert!(p.deny.is_empty());
        let new = Permissions { allow: vec!["Read".into()], ask: vec![], deny: vec!["Bash(rm:*)".into()] };
        let out = set_permissions(text, &new).unwrap();
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["model"], "opus");
        assert_eq!(v["permissions"]["defaultMode"], "plan");
        assert_eq!(v["permissions"]["deny"][0], "Bash(rm:*)");
        assert!(v["permissions"].get("ask").is_none(), "liste vide : clé retirée");
    }

    #[test]
    fn agent_name_cannot_escape() {
        let d = Path::new("C:/cfg");
        assert_eq!(agent_path(d, "revue-code").unwrap(), Path::new("C:/cfg/agents/revue-code.md"));
        for bad in ["../x", "a/b", "a\\b", "", "  ", "con.md"] {
            assert!(agent_path(d, bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn list_agents_sorted_md_only() {
        let d = dir("agents");
        std::fs::create_dir_all(d.join("agents")).unwrap();
        for f in ["zeta.md", "alpha.md", "notes.txt"] {
            std::fs::write(d.join("agents").join(f), "x").unwrap();
        }
        assert_eq!(list_agents(&d), ["alpha", "zeta"]);
        assert!(list_agents(&dir("none")).is_empty());
    }

    #[test]
    fn mcp_add_and_remove_use_user_scope() {
        assert_eq!(mcp_add_args("docs", "npx -y @org/srv"), ["add", "-s", "user", "docs", "--", "npx", "-y", "@org/srv"]);
        assert_eq!(mcp_remove_args("docs"), ["remove", "-s", "user", "docs"]);
    }

    #[test]
    fn cmd_metacharacters_are_refused_for_cmd_shim() {
        assert!(check_cmd_metachars(&["add".into(), "-s".into(), "npx".into()]).is_ok());
        assert!(check_cmd_metachars(&["https://x/?a=1&b=2".into()]).is_err());
        assert!(check_cmd_metachars(&["%TEMP%".into()]).is_err());
    }

    #[test]
    fn save_is_atomic_and_creates_dirs() {
        let d = dir("save");
        let p = d.join("agents").join("a.md");
        save_atomic(&p, "contenu").unwrap();
        assert_eq!(read_text(&p), "contenu");
        assert_eq!(read_text(&d.join("absent.md")), "");
        assert!(!d.join("agents").join("a.md.tmp").exists());
    }
}
