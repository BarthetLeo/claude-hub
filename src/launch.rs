//! Lancement de `claude` (binaire non modifié) pour un compte.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::account::Account;
use crate::bridge::cli::{ENV_EVENTS, ENV_STATUS};
use crate::bridge::watch::RunFiles;
use crate::preset::LaunchOptions;
use crate::terminal::{GridSize, SpawnSpec, Terminal};

/// Échec du lancement d'une session.
#[derive(Debug)]
pub enum LaunchError {
    ClaudeNotFound,
    CwdMissing(PathBuf),
    /// Argument que `cmd.exe` réinterpréterait (installation npm `claude.cmd`).
    UnsafeArgs(String),
    /// Le compte n'est pas connecté (`claude auth status`).
    NotLoggedIn,
    Spawn(std::io::Error),
}

impl std::fmt::Display for LaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ClaudeNotFound => {
                f.write_str("Claude Code introuvable : installez-le ou ajoutez claude.exe au PATH")
            }
            Self::CwdMissing(p) => write!(f, "Dossier introuvable : {}", p.display()),
            Self::UnsafeArgs(a) => write!(
                f,
                "Avec claude.cmd (installation npm), « {a} » n'est pas accepté : pas de & | < > ^ % \" \
                 ni de saut de ligne, et pas de - au début"
            ),
            Self::NotLoggedIn => f.write_str("Ce compte n'est pas connecté : clique sur « Se connecter » à côté du compte"),
            Self::Spawn(e) => write!(f, "Échec du lancement : {e}"),
        }
    }
}

impl std::error::Error for LaunchError {}

/// Cherche `claude.exe`, puis `claude.cmd`, dans les dossiers de `path_var`.
pub fn find_claude(path_var: &OsStr) -> Option<PathBuf> {
    let dirs: Vec<PathBuf> = std::env::split_paths(path_var).collect();
    ["claude.exe", "claude.cmd"]
        .iter()
        .find_map(|name| dirs.iter().map(|d| d.join(name)).find(|p| p.is_file()))
}

fn cmd_exe() -> PathBuf {
    std::env::var_os("ComSpec")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"))
}

const KNOWN_FLAGS: [&str; 5] = ["--model", "--effort", "--permission-mode", "--worktree", "--resume"];

/// Vérifie les arguments passés via `cmd /c claude.cmd` : cmd.exe interprète
/// `& | < > ^ %` et les guillemets, coupe aux sauts de ligne, et un `-` initial
/// serait lu comme une option. On refuse plutôt que de risquer une commande.
pub fn check_cmd_args(args: &[String]) -> Result<(), String> {
    for a in args {
        if KNOWN_FLAGS.contains(&a.as_str()) {
            continue;
        }
        if a.starts_with('-') || a.chars().any(|c| "&|<>^%\"\r\n".contains(c)) {
            return Err(a.clone());
        }
    }
    Ok(())
}

fn is_cmd_shim(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

/// Commande qui lance `claude` pour `account` dans `cwd`.
pub fn claude_spawn_spec(
    claude: &Path,
    account: &Account,
    root: &Path,
    cwd: &Path,
    extra_args: &[String],
) -> SpawnSpec {
    let is_cmd = is_cmd_shim(claude);
    let (program, args) = if is_cmd {
        let mut args = vec!["/c".to_owned(), claude.to_string_lossy().into_owned()];
        args.extend_from_slice(extra_args);
        (cmd_exe(), args)
    } else {
        (claude.to_path_buf(), extra_args.to_vec())
    };
    let config_dir = account.config_dir(root).to_string_lossy().into_owned();
    SpawnSpec {
        program,
        args,
        cwd: cwd.to_path_buf(),
        env: HashMap::from([("CLAUDE_CONFIG_DIR".to_owned(), config_dir)]),
    }
}

/// Terminal de connexion : `claude auth login` avec le dossier du compte.
pub fn spawn_login(
    account: &Account,
    root: &Path,
    program: Option<&Path>,
    size: GridSize,
    waker: impl Fn() + Send + Sync + 'static,
) -> Result<Terminal, LaunchError> {
    let dir = account.config_dir(root);
    std::fs::create_dir_all(&dir).map_err(LaunchError::Spawn)?;
    let (claude, args) = match program {
        Some(p) => (p.to_path_buf(), Vec::new()),
        None => {
            let path_var = std::env::var_os("PATH").unwrap_or_default();
            (find_claude(&path_var).ok_or(LaunchError::ClaudeNotFound)?, vec!["auth".to_owned(), "login".to_owned()])
        }
    };
    let spec = claude_spawn_spec(&claude, account, root, &dir, &args);
    Terminal::spawn(&spec, size, waker).map_err(LaunchError::Spawn)
}

/// Tout ce qu'il faut pour lancer une session.
pub struct LaunchRequest<'a> {
    pub account: &'a Account,
    /// Dossier des données de l'app (`%APPDATA%\claude-hub`).
    pub root: &'a Path,
    pub cwd: &'a Path,
    /// Fichiers d'échange avec les hooks (suivi de la session).
    pub run: Option<&'a RunFiles>,
    pub options: &'a LaunchOptions,
    /// Programme imposé à la place de `claude` (tests).
    pub program: Option<&'a Path>,
}

/// Vérifie le dossier, trouve `claude`, crée le dossier du compte et lance la session.
pub fn launch(
    account: &Account,
    root: &Path,
    cwd: &Path,
    size: GridSize,
    waker: impl Fn() + Send + Sync + 'static,
) -> Result<Terminal, LaunchError> {
    let options = LaunchOptions::default();
    let req = LaunchRequest { account, root, cwd, run: None, options: &options, program: None };
    launch_with(&req, size, waker)
}

/// Lance la session décrite par `req`.
pub fn launch_with(
    req: &LaunchRequest<'_>,
    size: GridSize,
    waker: impl Fn() + Send + Sync + 'static,
) -> Result<Terminal, LaunchError> {
    if !req.cwd.is_dir() {
        return Err(LaunchError::CwdMissing(req.cwd.to_path_buf()));
    }
    let claude = match req.program {
        Some(p) => p.to_path_buf(),
        None => {
            let path_var = std::env::var_os("PATH").unwrap_or_default();
            find_claude(&path_var).ok_or(LaunchError::ClaudeNotFound)?
        }
    };
    std::fs::create_dir_all(req.account.config_dir(req.root)).map_err(LaunchError::Spawn)?;
    let args = if req.program.is_some() { Vec::new() } else { req.options.args() };
    if is_cmd_shim(&claude) {
        check_cmd_args(&args).map_err(LaunchError::UnsafeArgs)?;
    }
    let mut spec = claude_spawn_spec(&claude, req.account, req.root, req.cwd, &args);
    if let Some(run) = req.run {
        spec.env.insert(ENV_EVENTS.to_owned(), run.events.to_string_lossy().into_owned());
        spec.env.insert(ENV_STATUS.to_owned(), run.status.to_string_lossy().into_owned());
    }
    Terminal::spawn(&spec, size, waker).map_err(LaunchError::Spawn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::{Account, AccountColor};
    use std::ffi::OsString;

    fn tempdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("claude-hub-launch-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn path_of(dirs: &[&Path]) -> OsString {
        std::env::join_paths(dirs).unwrap()
    }

    fn account() -> Account {
        Account { id: "perso-ete".into(), name: "Perso Été".into(), color: AccountColor::Green }
    }

    #[test]
    fn finds_exe_in_later_path_entry() {
        let (a, b) = (tempdir("a"), tempdir("b"));
        std::fs::write(b.join("claude.exe"), b"").unwrap();
        assert_eq!(find_claude(&path_of(&[&a, &b])), Some(b.join("claude.exe")));
    }

    #[test]
    fn missing_claude_is_none() {
        let a = tempdir("none");
        assert_eq!(find_claude(&path_of(&[&a])), None);
    }

    #[test]
    fn cmd_shim_runs_through_cmd_exe() {
        let d = tempdir("cmd");
        std::fs::write(d.join("claude.cmd"), b"").unwrap();
        let claude = find_claude(&path_of(&[&d])).unwrap();
        let spec = claude_spawn_spec(&claude, &account(), Path::new(r"C:\root"), Path::new(r"C:\w"), &[]);
        assert!(spec.program.to_string_lossy().to_lowercase().ends_with("cmd.exe"));
        assert_eq!(spec.args[0], "/c");
        assert_eq!(PathBuf::from(&spec.args[1]), claude);
    }

    #[test]
    fn env_points_to_account_dir() {
        let spec = claude_spawn_spec(
            Path::new(r"C:\bin\claude.exe"),
            &account(),
            Path::new(r"C:\root"),
            Path::new(r"D:\Mes Projets\été"),
            &["--resume".into()],
        );
        assert_eq!(spec.program, PathBuf::from(r"C:\bin\claude.exe"));
        assert_eq!(spec.args, vec!["--resume".to_owned()]);
        assert_eq!(spec.cwd, PathBuf::from(r"D:\Mes Projets\été"));
        assert!(spec.env["CLAUDE_CONFIG_DIR"].ends_with(r"accounts\perso-ete"));
    }

    #[test]
    fn cmd_shim_rejects_arguments_cmd_would_reinterpret() {
        assert_eq!(check_cmd_args(&["--model".into(), "opus".into(), "Explique /review".into()]), Ok(()));
        for bad in ["a & b", "100%PATH%", "ligne 1\nligne 2", "x | y", "dire \"oui\"", "-p"] {
            assert!(check_cmd_args(&[bad.to_owned()]).is_err(), "{bad:?}");
        }
        // Les options elles-mêmes (--model…) restent permises.
        assert_eq!(check_cmd_args(&["--worktree".into(), "feat-x".into()]), Ok(()));
    }

    #[test]
    fn missing_cwd_is_rejected_before_spawn() {
        let root = tempdir("root");
        let size = crate::terminal::GridSize { cols: 80, lines: 24, cell_w: 8, cell_h: 16 };
        let err = launch(&account(), &root, Path::new(r"Z:\n'existe\pas"), size, || {}).err();
        assert!(matches!(err, Some(LaunchError::CwdMissing(_))), "{err:?}");
        assert_eq!(LaunchError::ClaudeNotFound.to_string(),
            "Claude Code introuvable : installez-le ou ajoutez claude.exe au PATH");
    }
}
