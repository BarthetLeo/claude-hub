//! Plugins et skills d'un compte : liste de ce qui est installé et activation.
//!
//! - Plugins : `<config>/plugins/installed_plugins.json`, activés par `enabledPlugins`
//!   (`"nom@marketplace": true|false`) dans le `settings.json` du compte.
//! - Skills personnelles : `<config>/skills/<nom>/SKILL.md`, masquées par
//!   `skillOverrides` (`"nom": "off"`). Les skills d'un plugin suivent leur plugin.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// Un plugin installé.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    /// `nom@marketplace`, la clé de `enabledPlugins`.
    pub id: String,
    pub name: String,
    pub marketplace: String,
    pub description: String,
    /// Dossier du projet pour un plugin installé « pour ce projet » ; `None` = pour l'utilisateur.
    pub project: Option<String>,
    /// Noms des skills fournies par le plugin.
    pub skills: Vec<String>,
    pub enabled: bool,
}

/// Une skill personnelle du compte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    pub enabled: bool,
}

fn object(text: &str) -> Map<String, Value> {
    match serde_json::from_str(text) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

fn subdirs_with(dir: &Path, file: &str) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().join(file).is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Plugins installés pour le compte, triés par nom.
pub fn list_plugins(config_dir: &Path, settings: &str) -> Vec<PluginInfo> {
    let installed = std::fs::read_to_string(config_dir.join("plugins").join("installed_plugins.json")).unwrap_or_default();
    let installed = object(&installed);
    let enabled = object(settings).get("enabledPlugins").cloned().unwrap_or(Value::Null);
    let Some(plugins) = installed.get("plugins").and_then(Value::as_object) else { return Vec::new() };
    let mut out: Vec<PluginInfo> = plugins
        .iter()
        .map(|(id, entries)| {
            let entry = entries.as_array().and_then(|a| a.first()).or(Some(entries)).cloned().unwrap_or(Value::Null);
            let (name, marketplace) = id.split_once('@').unwrap_or((id.as_str(), ""));
            let path = entry.get("installPath").and_then(Value::as_str).map(PathBuf::from);
            let manifest = path
                .as_ref()
                .and_then(|p| std::fs::read_to_string(p.join(".claude-plugin").join("plugin.json")).ok())
                .map(|t| object(&t))
                .unwrap_or_default();
            let project = (entry.get("scope").and_then(Value::as_str) == Some("project"))
                .then(|| entry.get("projectPath").and_then(Value::as_str).unwrap_or("").to_owned());
            let state = |text: &str| object(text).get("enabledPlugins").and_then(|m| m.get(id)).and_then(Value::as_bool);
            let enabled = match &project {
                // Projet : settings.local.json (propre à la machine) prime sur settings.json (partagé).
                Some(dir) => {
                    let base = Path::new(dir).join(".claude");
                    let local = std::fs::read_to_string(base.join("settings.local.json")).unwrap_or_default();
                    let shared = std::fs::read_to_string(base.join("settings.json")).unwrap_or_default();
                    state(&local).or_else(|| state(&shared)).unwrap_or(false)
                }
                None => enabled.get(id).and_then(Value::as_bool).unwrap_or(false),
            };
            PluginInfo {
                id: id.clone(),
                name: name.to_owned(),
                marketplace: marketplace.to_owned(),
                description: manifest.get("description").and_then(Value::as_str).unwrap_or("").to_owned(),
                project,
                skills: path.map(|p| subdirs_with(&p.join("skills"), "SKILL.md")).unwrap_or_default(),
                enabled,
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Fichier où écrire l'activation d'un plugin : `settings.json` du compte pour un
/// plugin utilisateur, `settings.local.json` du projet pour un plugin de projet.
pub fn settings_file_for(plugin: &PluginInfo, config_dir: &Path) -> PathBuf {
    match &plugin.project {
        Some(dir) => Path::new(dir).join(".claude").join("settings.local.json"),
        None => config_dir.join("settings.json"),
    }
}

/// `description:` de l'en-tête YAML d'un `SKILL.md`.
fn frontmatter_description(text: &str) -> String {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return String::new();
    }
    lines
        .take_while(|l| l.trim() != "---")
        .find_map(|l| l.strip_prefix("description:"))
        .map(|d| d.trim().trim_matches('"').to_owned())
        .unwrap_or_default()
}

/// Skills personnelles du compte (dossiers de `<config>/skills` contenant un `SKILL.md`).
pub fn list_skills(config_dir: &Path, settings: &str) -> Vec<SkillInfo> {
    let overrides = object(settings).get("skillOverrides").cloned().unwrap_or(Value::Null);
    let dir = config_dir.join("skills");
    subdirs_with(&dir, "SKILL.md")
        .into_iter()
        .map(|name| {
            let text = std::fs::read_to_string(dir.join(&name).join("SKILL.md")).unwrap_or_default();
            let enabled = overrides.get(&name).and_then(Value::as_str) != Some("off");
            SkillInfo { description: frontmatter_description(&text), enabled, name }
        })
        .collect()
}

/// Skills du projet (`<dossier>/.claude/skills/*/SKILL.md`), avec les `skillOverrides`
/// du projet (`settings.local.json` puis `settings.json`).
pub fn list_project_skills(cwd: &Path) -> Vec<SkillInfo> {
    let base = cwd.join(".claude");
    let local = std::fs::read_to_string(base.join("settings.local.json")).unwrap_or_default();
    let shared = std::fs::read_to_string(base.join("settings.json")).unwrap_or_default();
    let off = |name: &str| {
        [&local, &shared].iter().find_map(|t| object(t).get("skillOverrides").and_then(|m| m.get(name)).and_then(Value::as_str).map(|v| v == "off"))
    };
    subdirs_with(&base.join("skills"), "SKILL.md")
        .into_iter()
        .map(|name| {
            let text = std::fs::read_to_string(base.join("skills").join(&name).join("SKILL.md")).unwrap_or_default();
            SkillInfo { description: frontmatter_description(&text), enabled: off(&name) != Some(true), name }
        })
        .collect()
}

fn edit(settings: &str, f: impl FnOnce(&mut Map<String, Value>)) -> Result<String, String> {
    let mut root = if settings.trim().is_empty() {
        Map::new()
    } else {
        match serde_json::from_str(settings) {
            Ok(Value::Object(m)) => m,
            _ => return Err("settings.json invalide : corrige-le dans l'onglet settings.json".into()),
        }
    };
    f(&mut root);
    serde_json::to_string_pretty(&Value::Object(root)).map_err(|e| e.to_string())
}

/// Active ou désactive un plugin (`enabledPlugins`), sans toucher au reste.
pub fn set_plugin_enabled(settings: &str, id: &str, on: bool) -> Result<String, String> {
    edit(settings, |root| {
        let map = root.entry("enabledPlugins").or_insert_with(|| Value::Object(Map::new()));
        if !map.is_object() {
            *map = Value::Object(Map::new());
        }
        if let Some(m) = map.as_object_mut() {
            m.insert(id.to_owned(), Value::Bool(on));
        }
    })
}

/// Active (clé retirée) ou masque (`"off"`) une skill personnelle via `skillOverrides`.
pub fn set_skill_enabled(settings: &str, name: &str, on: bool) -> Result<String, String> {
    edit(settings, |root| {
        let map = root.entry("skillOverrides").or_insert_with(|| Value::Object(Map::new()));
        if let Some(m) = map.as_object_mut() {
            if on {
                m.remove(name);
            } else {
                m.insert(name.to_owned(), Value::String("off".into()));
            }
        }
        if root.get("skillOverrides").and_then(Value::as_object).is_some_and(Map::is_empty) {
            root.remove("skillOverrides");
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("claude-hub-plugins-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Compte avec deux plugins (un utilisateur, un projet) et deux skills personnelles.
    fn fixture(tag: &str) -> PathBuf {
        let cfg = dir(tag);
        let fmt = cfg.join("plugins").join("cache").join("fmt");
        std::fs::create_dir_all(fmt.join(".claude-plugin")).unwrap();
        std::fs::write(fmt.join(".claude-plugin").join("plugin.json"), r#"{"name":"fmt","description":"Formate le code"}"#).unwrap();
        for s in ["format-rust", "format-js"] {
            std::fs::create_dir_all(fmt.join("skills").join(s)).unwrap();
            std::fs::write(fmt.join("skills").join(s).join("SKILL.md"), "---\nname: x\n---\n").unwrap();
        }
        let installed = serde_json::json!({"version": 2, "plugins": {
            "fmt@outils": [{"scope": "user", "installPath": fmt}],
            "deploy@equipe": [{"scope": "project", "projectPath": "D:/Code/api", "installPath": cfg.join("absent")}]
        }});
        std::fs::write(cfg.join("plugins").join("installed_plugins.json"), installed.to_string()).unwrap();
        for (name, desc) in [("revue", "Relit le code"), ("notes", "")] {
            let d = cfg.join("skills").join(name);
            std::fs::create_dir_all(&d).unwrap();
            let fm = if desc.is_empty() { "---\nname: notes\n---\nCorps".to_owned() } else { format!("---\nname: {name}\ndescription: {desc}\n---\n\nCorps") };
            std::fs::write(d.join("SKILL.md"), fm).unwrap();
        }
        std::fs::create_dir_all(cfg.join("skills").join("sans-fichier")).unwrap();
        cfg
    }

    #[test]
    fn plugins_are_listed_with_state_description_and_skills() {
        let cfg = fixture("list");
        let settings = r#"{"enabledPlugins":{"fmt@outils":true,"deploy@equipe":false}}"#;
        let p = list_plugins(&cfg, settings);
        assert_eq!(p.len(), 2);
        let fmt = p.iter().find(|x| x.id == "fmt@outils").unwrap();
        assert_eq!((fmt.name.as_str(), fmt.marketplace.as_str()), ("fmt", "outils"));
        assert!(fmt.enabled);
        assert_eq!(fmt.description, "Formate le code");
        assert_eq!(fmt.skills, ["format-js", "format-rust"]);
        let deploy = p.iter().find(|x| x.id == "deploy@equipe").unwrap();
        assert!(!deploy.enabled);
        assert_eq!(deploy.project.as_deref(), Some("D:/Code/api"));
    }

    #[test]
    fn project_plugins_follow_project_settings_and_local_override() {
        let cfg = dir("projet-cfg");
        let project = dir("projet");
        std::fs::create_dir_all(project.join(".claude")).unwrap();
        std::fs::write(project.join(".claude").join("settings.json"), r#"{"enabledPlugins":{"p@m":true}}"#).unwrap();
        let installed = serde_json::json!({"plugins": {"p@m": [{"scope": "project", "projectPath": project}]}});
        std::fs::create_dir_all(cfg.join("plugins")).unwrap();
        std::fs::write(cfg.join("plugins").join("installed_plugins.json"), installed.to_string()).unwrap();
        assert!(list_plugins(&cfg, "{}")[0].enabled, "activé par le settings.json du projet");
        // Désactivation : écrite dans settings.local.json du projet (le fichier partagé reste intact).
        let target = settings_file_for(&list_plugins(&cfg, "{}")[0], &cfg);
        assert_eq!(target, project.join(".claude").join("settings.local.json"));
        std::fs::write(&target, set_plugin_enabled("", "p@m", false).unwrap()).unwrap();
        assert!(!list_plugins(&cfg, "{}")[0].enabled);
        let shared = std::fs::read_to_string(project.join(".claude").join("settings.json")).unwrap();
        assert!(shared.contains("true"));
    }

    #[test]
    fn no_plugins_file_means_empty_list() {
        assert!(list_plugins(&dir("vide"), "{}").is_empty());
    }

    #[test]
    fn toggling_a_plugin_keeps_other_settings() {
        let out = set_plugin_enabled(r#"{"model":"opus","enabledPlugins":{"a@m":true}}"#, "b@m", false).unwrap();
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["model"], "opus");
        assert_eq!(v["enabledPlugins"]["a@m"], true);
        assert_eq!(v["enabledPlugins"]["b@m"], false);
        assert!(set_plugin_enabled("{ pas json", "x@y", true).is_err());
    }

    #[test]
    fn personal_skills_are_listed_from_frontmatter() {
        let cfg = fixture("skills");
        let s = list_skills(&cfg, r#"{"skillOverrides":{"notes":"off"}}"#);
        let names: Vec<&str> = s.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["notes", "revue"], "dossier sans SKILL.md ignoré, ordre alphabétique");
        assert!(!s[0].enabled);
        assert!(s[1].enabled);
        assert_eq!(s[1].description, "Relit le code");
    }

    #[test]
    fn project_skills_are_listed() {
        let project = dir("proj-skills");
        let d = project.join(".claude").join("skills").join("deployer");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("SKILL.md"), "---\nname: deployer\ndescription: Met en ligne\n---\n").unwrap();
        let s = list_project_skills(&project);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].name.as_str(), s[0].description.as_str(), s[0].enabled), ("deployer", "Met en ligne", true));
        assert!(list_project_skills(&dir("sans")).is_empty());
    }

    #[test]
    fn toggling_a_skill_uses_skill_overrides() {
        let off = set_skill_enabled("{}", "revue", false).unwrap();
        let v: serde_json::Value = serde_json::from_str(&off).unwrap();
        assert_eq!(v["skillOverrides"]["revue"], "off");
        let on = set_skill_enabled(&off, "revue", true).unwrap();
        let v: serde_json::Value = serde_json::from_str(&on).unwrap();
        assert!(v.get("skillOverrides").is_none(), "réactivée : clé retirée");
    }
}

#[cfg(test)]
mod real {
    /// `CLAUDE_HUB_REAL_CONFIG=<dossier> cargo test real_plugins -- --ignored --nocapture`
    #[test]
    #[ignore = "lit une vraie installation locale"]
    fn real_plugins() {
        let Some(cfg) = std::env::var_os("CLAUDE_HUB_REAL_CONFIG") else { return };
        let cfg = std::path::PathBuf::from(cfg);
        let settings = std::fs::read_to_string(cfg.join("settings.json")).unwrap_or_default();
        for p in super::list_plugins(&cfg, &settings) {
            println!("{} | projet={} | skills={} | desc={}", p.id, p.project.is_some(), p.skills.len(), !p.description.is_empty());
        }
        println!("skills perso : {}", super::list_skills(&cfg, &settings).len());
    }
}
