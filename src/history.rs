//! Historique des sessions Claude Code de chaque compte (transcripts `.jsonl`).

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::account::{Account, fold_accent};

/// Longueur maximale d'un titre tiré du premier message.
const TITLE_MAX: usize = 80;

/// Une session passée.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub account_id: String,
    pub session_id: String,
    pub title: String,
    pub cwd: Option<PathBuf>,
    pub modified: SystemTime,
    pub path: PathBuf,
}

fn first_text(content: &Value) -> Option<String> {
    match content {
        Value::String(s) => Some(s.clone()),
        Value::Array(items) => items
            .iter()
            .find(|i| i.get("type").and_then(Value::as_str) == Some("text"))
            .and_then(|i| i.get("text").and_then(Value::as_str))
            .map(str::to_owned),
        _ => None,
    }
}

fn shorten(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= TITLE_MAX {
        s
    } else {
        let mut t: String = s.chars().take(TITLE_MAX - 1).collect();
        t.push('…');
        t
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    // `str::contains` (algorithme two-way) est bien plus rapide sur les lignes de plusieurs Mo.
    match (std::str::from_utf8(hay), std::str::from_utf8(needle)) {
        (Ok(h), Ok(n)) => h.contains(n),
        _ => hay.windows(needle.len()).any(|w| w == needle),
    }
}

/// Titre et dossier d'un transcript ; `None` s'il n'a ni titre ni message.
pub fn read_entry(path: &Path) -> Option<(String, Option<PathBuf>)> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let (mut ai_title, mut first_prompt, mut cwd) = (None, None, None);
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line).ok()? == 0 {
            break;
        }
        // Filtre rapide : on ne décode que les lignes utiles.
        let is_title = contains(&line, b"\"aiTitle\"");
        let is_user = first_prompt.is_none() && contains(&line, b"\"type\":\"user\"");
        if !is_title && !is_user {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
        match v.get("type").and_then(Value::as_str) {
            Some("ai-title") => ai_title = v.get("aiTitle").and_then(Value::as_str).map(str::to_owned),
            Some("user") if v.get("isMeta").and_then(Value::as_bool) != Some(true) => {
                if cwd.is_none() {
                    cwd = v.get("cwd").and_then(Value::as_str).map(PathBuf::from);
                }
                let text = v.pointer("/message/content").and_then(first_text);
                if let Some(t) = text.filter(|t| !t.trim().is_empty() && !t.trim_start().starts_with('<')) {
                    first_prompt = Some(t);
                }
            }
            _ => {}
        }
    }
    let title = ai_title.or(first_prompt.map(|p| shorten(&p)))?;
    Some((title, cwd))
}

fn is_session_file(p: &Path) -> bool {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    name.ends_with(".jsonl") && !name.contains(".orphaned-") && !name.contains(".superseded-")
}

/// Titre et dossier d'un transcript.
type Summary = (String, Option<PathBuf>);

/// Cache des entrées lues : (taille, date) → (titre, dossier).
#[derive(Default, Debug)]
pub struct Cache {
    files: std::collections::HashMap<PathBuf, (u64, SystemTime, Option<Summary>)>,
    /// Nombre de fichiers réellement décodés (tests).
    pub parsed: usize,
}

/// Toutes les sessions passées des comptes, de la plus récente à la plus ancienne.
pub fn scan(accounts: &[Account], root: &Path) -> Vec<Entry> {
    scan_cached(accounts, root, &mut Cache::default())
}

/// Comme [`scan`], en ne relisant que les fichiers modifiés depuis le dernier passage.
pub fn scan_cached(accounts: &[Account], root: &Path, cache: &mut Cache) -> Vec<Entry> {
    let mut out = Vec::new();
    for acc in accounts {
        let projects = acc.config_dir(root).join("projects");
        let Ok(dirs) = std::fs::read_dir(&projects) else { continue };
        for dir in dirs.flatten().filter(|d| d.path().is_dir()) {
            let Ok(files) = std::fs::read_dir(dir.path()) else { continue };
            for f in files.flatten() {
                let path = f.path();
                if !path.is_file() || !is_session_file(&path) {
                    continue;
                }
                let Ok(meta) = f.metadata() else { continue };
                let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                let fresh = cache.files.get(&path).filter(|(len, m, _)| *len == meta.len() && *m == modified);
                let entry = match fresh {
                    Some((_, _, e)) => e.clone(),
                    None => {
                        cache.parsed += 1;
                        let e = read_entry(&path);
                        cache.files.insert(path.clone(), (meta.len(), modified, e.clone()));
                        e
                    }
                };
                let Some((title, cwd)) = entry else { continue };
                let session_id = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                out.push(Entry { account_id: acc.id.clone(), session_id, title, cwd, modified, path });
            }
        }
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.modified));
    out
}

fn normalize(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).map(fold_accent).collect()
}

/// Recherche dans le titre et le dossier (casse et accents ignorés).
pub fn matches(e: &Entry, query: &str) -> bool {
    let q = normalize(query.trim());
    if q.is_empty() {
        return true;
    }
    let cwd = e.cwd.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    normalize(&e.title).contains(&q) || normalize(&cwd).contains(&q)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::{Account, AccountColor};
    use std::io::Write;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("claude-hub-hist-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, lines: &[&str]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut f = std::fs::File::create(path).unwrap();
        for l in lines {
            writeln!(f, "{l}").unwrap();
        }
    }

    #[test]
    fn entry_prefers_ai_title() {
        let p = dir("title").join("s.jsonl");
        write(&p, &[
            r#"{"type":"user","cwd":"D:\\Code\\api","message":{"role":"user","content":"Corrige le bug"}}"#,
            r#"{"type":"ai-title","aiTitle":"Correction du bug d'auth","sessionId":"s"}"#,
        ]);
        let (title, cwd) = read_entry(&p).unwrap();
        assert_eq!(title, "Correction du bug d'auth");
        assert_eq!(cwd, Some(PathBuf::from(r"D:\Code\api")));
    }

    #[test]
    fn entry_falls_back_to_first_real_user_prompt() {
        let p = dir("prompt").join("s.jsonl");
        write(&p, &[
            r#"{"type":"user","isMeta":true,"cwd":"C:\\x","message":{"content":"<command>init</command>"}}"#,
            r#"{"type":"user","cwd":"C:\\x","message":{"content":[{"type":"text","text":"Ajoute des tests au module de paiement s'il te plaît, avec des cas limites et des cas d'erreur"}]}}"#,
        ]);
        let (title, _) = read_entry(&p).unwrap();
        assert!(title.starts_with("Ajoute des tests au module de paiement"), "{title}");
        assert!(title.chars().count() <= 80);
    }

    #[test]
    fn empty_transcript_has_no_entry() {
        let p = dir("empty").join("s.jsonl");
        write(&p, &[r#"{"type":"mode","mode":"x"}"#]);
        assert!(read_entry(&p).is_none());
    }

    #[test]
    fn big_lines_without_markers_are_not_parsed() {
        let p = dir("big").join("s.jsonl");
        let blob = format!(r#"{{"type":"api-request-blob","message":"{}"}}"#, "x".repeat(5_000_000));
        write(&p, &[&blob, r#"{"type":"ai-title","aiTitle":"Titre"}"#]);
        let t = std::time::Instant::now();
        assert_eq!(read_entry(&p).unwrap().0, "Titre");
        assert!(t.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn scan_sorts_by_date_skips_side_files_and_tags_account() {
        let root = dir("scan");
        let acc = Account { id: "perso".into(), name: "Perso".into(), color: AccountColor::Blue };
        let proj = acc.config_dir(&root).join("projects").join("D--x");
        write(&proj.join("old.jsonl"), &[r#"{"type":"ai-title","aiTitle":"Ancienne"}"#]);
        std::thread::sleep(std::time::Duration::from_millis(30));
        write(&proj.join("new.jsonl"), &[r#"{"type":"ai-title","aiTitle":"Récente"}"#]);
        write(&proj.join("new.orphaned-1-a.jsonl"), &[r#"{"type":"ai-title","aiTitle":"Orpheline"}"#]);
        write(&proj.join("x.jsonl.superseded-1"), &[r#"{"type":"ai-title","aiTitle":"Remplacée"}"#]);
        let entries = scan(&[acc], &root);
        let titles: Vec<&str> = entries.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["Récente", "Ancienne"]);
        assert_eq!(entries[0].session_id, "new");
        assert_eq!(entries[0].account_id, "perso");
    }

    #[test]
    fn cache_skips_unchanged_files() {
        let root = dir("cache");
        let acc = Account { id: "c".into(), name: "C".into(), color: AccountColor::Blue };
        let proj = acc.config_dir(&root).join("projects").join("D--x");
        write(&proj.join("a.jsonl"), &[r#"{"type":"ai-title","aiTitle":"A"}"#]);
        write(&proj.join("b.jsonl"), &[r#"{"type":"ai-title","aiTitle":"B"}"#]);
        let mut cache = Cache::default();
        assert_eq!(scan_cached(std::slice::from_ref(&acc), &root, &mut cache).len(), 2);
        assert_eq!(cache.parsed, 2);
        assert_eq!(scan_cached(std::slice::from_ref(&acc), &root, &mut cache).len(), 2);
        assert_eq!(cache.parsed, 2, "fichiers inchangés : relus depuis le cache");
        write(&proj.join("b.jsonl"), &[r#"{"type":"ai-title","aiTitle":"B modifiée"}"#]);
        let e = scan_cached(std::slice::from_ref(&acc), &root, &mut cache);
        assert_eq!(cache.parsed, 3);
        assert!(e.iter().any(|x| x.title == "B modifiée"));
    }

    #[test]
    fn matching_ignores_case_and_accents() {
        let e = Entry {
            account_id: "a".into(),
            session_id: "s".into(),
            title: "Réparer l'Écran".into(),
            cwd: Some(PathBuf::from(r"D:\Code\api")),
            modified: std::time::SystemTime::UNIX_EPOCH,
            path: PathBuf::new(),
        };
        assert!(matches(&e, "ecran"));
        assert!(matches(&e, "API"));
        assert!(matches(&e, ""));
        assert!(!matches(&e, "zzz"));
    }
}

#[cfg(test)]
mod real {
    /// `CLAUDE_HUB_REAL_CONFIG=<dossier contenant projects/> cargo test real_history -- --ignored`
    #[test]
    #[ignore = "lit de vrais transcripts locaux"]
    fn real_history_is_fast() {
        let Some(cfg) = std::env::var_os("CLAUDE_HUB_REAL_CONFIG") else { return };
        let cfg = std::path::PathBuf::from(cfg);
        let root = cfg.parent().unwrap().join("__fake_root__");
        // Compte fictif dont config_dir pointe sur le vrai dossier via un id relatif.
        let acc = crate::account::Account {
            id: format!("../../{}", cfg.file_name().unwrap().to_string_lossy()),
            name: "réel".into(),
            color: crate::account::AccountColor::Blue,
        };
        let t = std::time::Instant::now();
        let entries = super::scan(&[acc], &root);
        println!("{} sessions en {:?}", entries.len(), t.elapsed());
        assert!(!entries.is_empty());
    }
}
