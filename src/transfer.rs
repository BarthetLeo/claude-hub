//! « Continuer sur un autre compte » : la conversation est copiée dans le dossier
//! du compte choisi puis reprise là avec `claude --resume`. Toujours à la demande
//! de l'utilisateur, jamais déclenché automatiquement (voir README, « Utilisation responsable »).

use std::path::{Path, PathBuf};

/// Nom du dossier de projet de Claude Code : chaque caractère non alphanumérique ASCII → `-`.
pub fn project_dir_name(cwd: &Path) -> String {
    cwd.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// Le chemin annoncé par les hooks doit être un `.jsonl` situé (une fois résolu)
/// dans `<config du compte>/projects` : sinon un faux événement pourrait faire
/// copier ou reprendre n'importe quel fichier.
pub fn validate_transcript(path: &Path, config_dir: &Path) -> Result<PathBuf, String> {
    let refuse = || Err("Transcript invalide : il doit être dans le dossier du compte".to_owned());
    let (Ok(real), Ok(projects)) = (path.canonicalize(), config_dir.join("projects").canonicalize()) else {
        return refuse();
    };
    let is_jsonl = real.extension().is_some_and(|e| e.eq_ignore_ascii_case("jsonl"));
    if is_jsonl && real.is_file() && real.starts_with(&projects) { Ok(plain(real)) } else { refuse() }
}

/// `\\?\C:\…` (forme renvoyée par `canonicalize` sous Windows) → `C:\…`.
fn plain(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => p,
    }
}

/// Copie le transcript dans `<config cible>/projects/<projet>/` ; renvoie le chemin de la copie.
/// Une copie déjà présente n'est jamais écrasée (suffixe `-2`, `-3`…).
pub fn copy_transcript(src: &Path, target_config_dir: &Path, cwd: &Path) -> std::io::Result<PathBuf> {
    if !src.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "transcript introuvable"));
    }
    let dir = target_config_dir.join("projects").join(project_dir_name(cwd));
    std::fs::create_dir_all(&dir)?;
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "session".into());
    let mut dest = dir.join(format!("{stem}.jsonl"));
    let mut n = 2;
    while dest.exists() {
        dest = dir.join(format!("{stem}-{n}.jsonl"));
        n += 1;
    }
    std::fs::copy(src, &dest)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("claude-hub-transfer-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn project_dir_name_follows_claude_code_rule() {
        assert_eq!(project_dir_name(Path::new(r"D:\Code\App\claude-hub")), "D--Code-App-claude-hub");
        assert_eq!(project_dir_name(Path::new(r"C:\Mes Projets\été")), "C--Mes-Projets--t-");
    }

    #[test]
    fn transcript_is_copied_into_target_account() {
        let src_dir = dir("src");
        let src = src_dir.join("abc-123.jsonl");
        std::fs::write(&src, "{\"type\":\"user\"}\n").unwrap();
        let target = dir("target");
        let cwd = Path::new(r"D:\Code\api");
        let copied = copy_transcript(&src, &target, cwd).unwrap();
        assert_eq!(copied, target.join("projects").join("D--Code-api").join("abc-123.jsonl"));
        assert_eq!(std::fs::read_to_string(&copied).unwrap(), "{\"type\":\"user\"}\n");
    }

    #[test]
    fn existing_copy_is_not_overwritten() {
        let src_dir = dir("src2");
        let src = src_dir.join("s.jsonl");
        std::fs::write(&src, "nouveau").unwrap();
        let target = dir("target2");
        let dest = target.join("projects").join("D--x").join("s.jsonl");
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(&dest, "déjà là").unwrap();
        let copied = copy_transcript(&src, &target, Path::new(r"D:\x")).unwrap();
        assert_ne!(copied, dest, "une copie distincte est créée");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "déjà là");
    }

    #[test]
    fn only_transcripts_inside_the_account_projects_are_accepted() {
        let cfg = dir("valid-cfg");
        let good = cfg.join("projects").join("D--x").join("s.jsonl");
        std::fs::create_dir_all(good.parent().unwrap()).unwrap();
        std::fs::write(&good, "{}").unwrap();
        let ok = validate_transcript(&good, &cfg).unwrap();
        assert!(!ok.to_string_lossy().starts_with(r"\\?\"), "chemin classique : {}", ok.display());
        // Hors du dossier projects du compte : refusé.
        let outside = dir("valid-out").join("s.jsonl");
        std::fs::write(&outside, "{}").unwrap();
        assert!(validate_transcript(&outside, &cfg).is_err());
        // Mauvaise extension, ou remontée par « .. » : refusé.
        let txt = cfg.join("projects").join("D--x").join("secret.txt");
        std::fs::write(&txt, "x").unwrap();
        assert!(validate_transcript(&txt, &cfg).is_err());
        let sneaky = cfg.join("projects").join("..").join("..").join("valid-out").join("s.jsonl");
        assert!(validate_transcript(&sneaky, &cfg).is_err());
    }

    #[test]
    fn missing_transcript_is_an_error() {
        assert!(copy_transcript(Path::new("Z:/absent.jsonl"), &dir("t3"), Path::new("C:/x")).is_err());
    }
}
