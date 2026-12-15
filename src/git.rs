//! Infos git d'un dossier de session (branche, avance/retard, fichiers modifiés).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Délai minimal entre deux `git status` pour un même dossier.
const THROTTLE: Duration = Duration::from_secs(2);

/// Résultat de `git status --porcelain=v1 -b`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitInfo {
    pub branch: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// (code XY, chemin)
    pub files: Vec<(String, String)>,
}

fn count_after(s: &str, key: &str) -> u32 {
    s.split(key)
        .nth(1)
        .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Analyse la sortie de `git status --porcelain=v1 -b`.
pub fn parse_porcelain(out: &str) -> GitInfo {
    let mut info = GitInfo::default();
    for line in out.lines() {
        if let Some(head) = line.strip_prefix("## ") {
            let (name, rest) = head.split_once("...").unwrap_or((head.split(' ').next().unwrap_or(head), head));
            info.branch = Some(if head.starts_with("HEAD (no branch)") {
                "HEAD détachée".to_owned()
            } else if let Some(b) = head.strip_prefix("No commits yet on ") {
                b.to_owned()
            } else {
                name.to_owned()
            });
            info.ahead = count_after(rest, "ahead ");
            info.behind = count_after(rest, "behind ");
        } else if line.len() > 3 {
            let (code, path) = line.split_at(2);
            let path = path.trim_start();
            let path = path.split_once(" -> ").map_or(path, |(_, new)| new);
            info.files.push((code.to_owned(), path.trim_matches('"').to_owned()));
        }
    }
    info
}

/// Lance `git` sans fenêtre de console, sans exécuter de commande venant de la
/// config du dépôt (un dépôt cloné peut être piégé : `core.fsmonitor`, pilotes de diff).
fn git_command(cwd: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(cwd)
        .arg("--no-optional-locks")
        .args(["-c", "core.fsmonitor=false", "-c", "core.untrackedCache=false", "-c", "core.quotePath=false"])
        .args(["-c", "core.hooksPath=", "-c", "core.attributesFile="])
        // Attributs lus dans un arbre vide : les .gitattributes du dépôt n'activent aucun filtre.
        .arg(format!("--attr-source={EMPTY_TREE}"))
        .env("GIT_CONFIG_NOSYSTEM", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Arbre vide de git (SHA-1).
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

fn safe_filter_name(n: &str) -> bool {
    !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Neutralise les filtres déclarés par le dépôt (`filter.<nom>.clean|smudge|process`) :
/// git les exécuterait sur `status` / `diff`. Lire la config ne lance rien.
/// `None` si un nom de filtre est inhabituel : on préfère alors ne pas lancer git du tout.
fn filter_overrides(cwd: &Path) -> Option<Vec<String>> {
    let Ok(out) = git_command(cwd).args(["config", "--get-regexp", r"^filter\."]).output() else { return Some(Vec::new()) };
    let mut names: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter_map(|k| k.strip_prefix("filter.")?.rsplit_once('.').map(|(name, _)| name.to_owned()))
        .collect();
    names.sort();
    names.dedup();
    if !names.iter().all(|n| safe_filter_name(n)) {
        return None;
    }
    let args = names
        .iter()
        .flat_map(|n| {
            ["clean", "smudge", "process"]
                .into_iter()
                .flat_map(move |k| ["-c".to_owned(), format!("filter.{n}.{k}=")])
                .chain(["-c".to_owned(), format!("filter.{n}.required=false")])
        })
        .collect();
    Some(args)
}

/// `git status` dans `cwd` ; `None` hors dépôt ou si git est absent.
pub fn status(cwd: &Path) -> Option<GitInfo> {
    let filters = filter_overrides(cwd)?;
    let out = git_command(cwd)
        .args(&filters)
        .args(["status", "--porcelain=v1", "-b", "--ignore-submodules=all"])
        .output()
        .ok()?;
    out.status.success().then(|| parse_porcelain(&String::from_utf8_lossy(&out.stdout)))
}

/// Sortie brute d'une commande git (diff viewer).
pub fn run(cwd: &Path, args: &[&str]) -> Option<String> {
    let filters = filter_overrides(cwd)?;
    let mut cmd = git_command(cwd);
    cmd.args(&filters);
    match args.split_first() {
        // Pas de diff externe ni de textconv (commandes définies par le dépôt).
        Some((&"diff", rest)) => cmd.args(["diff", "--no-ext-diff", "--no-textconv", "--ignore-submodules"]).args(rest),
        _ => cmd.args(args),
    };
    let out = cmd.output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

type Results = Arc<Mutex<HashMap<PathBuf, Option<GitInfo>>>>;

fn refresh(results: &Results, last: &mut HashMap<PathBuf, Instant>, cwd: PathBuf, waker: &impl Fn()) {
    last.insert(cwd.clone(), Instant::now());
    let info = status(&cwd);
    let changed = results.lock().unwrap_or_else(|e| e.into_inner()).insert(cwd, info.clone()) != Some(info);
    if changed {
        waker();
    }
}

/// Thread qui rafraîchit les infos git à la demande (au plus une fois toutes les 2 s par dossier).
pub struct GitPoller {
    tx: Sender<PathBuf>,
    results: Arc<Mutex<HashMap<PathBuf, Option<GitInfo>>>>,
}

impl GitPoller {
    pub fn start(waker: impl Fn() + Send + 'static) -> GitPoller {
        let (tx, rx): (Sender<PathBuf>, Receiver<PathBuf>) = channel();
        let results: Arc<Mutex<HashMap<PathBuf, Option<GitInfo>>>> = Arc::default();
        let r2 = Arc::clone(&results);
        std::thread::Builder::new()
            .name("claude-hub-git".into())
            .spawn(move || {
                let mut last: HashMap<PathBuf, Instant> = HashMap::new();
                // Demandes arrivées trop tôt : rejouées quand leur délai expire.
                let mut deferred: HashMap<PathBuf, Instant> = HashMap::new();
                loop {
                    let wait = deferred.values().min().map_or(Duration::from_secs(3600), |due| {
                        due.saturating_duration_since(Instant::now())
                    });
                    match rx.recv_timeout(wait) {
                        Ok(cwd) => {
                            if let Some(t) = last.get(&cwd).filter(|t| t.elapsed() < THROTTLE) {
                                deferred.entry(cwd).or_insert(*t + THROTTLE);
                                continue;
                            }
                            deferred.remove(&cwd);
                            refresh(&r2, &mut last, cwd, &waker);
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                    let now = Instant::now();
                    let due: Vec<PathBuf> = deferred.iter().filter(|(_, d)| **d <= now).map(|(p, _)| p.clone()).collect();
                    for cwd in due {
                        deferred.remove(&cwd);
                        refresh(&r2, &mut last, cwd, &waker);
                    }
                }
            })
            .expect("thread git");
        GitPoller { tx, results }
    }

    /// Demande un rafraîchissement (ignoré si trop récent).
    pub fn request(&self, cwd: &Path) {
        let _ = self.tx.send(cwd.to_path_buf());
    }

    /// Dernières infos connues (`None` : pas encore lues ; `Some(None)` : hors dépôt).
    pub fn get(&self, cwd: &Path) -> Option<Option<GitInfo>> {
        self.results.lock().unwrap_or_else(|e| e.into_inner()).get(cwd).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_branch_ahead_behind_and_files() {
        let g = parse_porcelain("## feat/auth...origin/feat/auth [ahead 2, behind 1]\n M src/auth.rs\nA  src/jwt.rs\n?? notes.txt\n");
        assert_eq!(g.branch.as_deref(), Some("feat/auth"));
        assert_eq!((g.ahead, g.behind), (2, 1));
        assert_eq!(g.files, vec![
            (" M".to_owned(), "src/auth.rs".to_owned()),
            ("A ".to_owned(), "src/jwt.rs".to_owned()),
            ("??".to_owned(), "notes.txt".to_owned()),
        ]);
    }

    #[test]
    fn porcelain_detached_and_no_upstream() {
        assert_eq!(parse_porcelain("## main\n").branch.as_deref(), Some("main"));
        assert_eq!(parse_porcelain("## HEAD (no branch)\n").branch.as_deref(), Some("HEAD détachée"));
        assert_eq!(parse_porcelain("## No commits yet on master\n").branch.as_deref(), Some("master"));
        let renamed = parse_porcelain("## main\nR  old.rs -> new.rs\n");
        assert_eq!(renamed.files[0].1, "new.rs");
    }
}

#[cfg(test)]
mod security {
    use super::*;

    /// Un dépôt piégé (core.fsmonitor, diff.external) ne doit rien exécuter.
    #[test]
    fn repo_config_cannot_run_commands() {
        let dir = std::env::temp_dir().join(format!("claude-hub-gitsec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("PWNED");
        let git = |args: &[&str]| {
            std::process::Command::new("git").arg("-C").arg(&dir).args(args).output().unwrap();
        };
        git(&["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "1").unwrap();
        git(&["add", "a.txt"]);
        git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "x"]);
        std::fs::write(dir.join("a.txt"), "2").unwrap();
        let payload = format!("cmd.exe /c echo x > \"{}\"", marker.display());
        git(&["config", "core.fsmonitor", &payload]);
        git(&["config", "diff.external", &payload]);
        // Filtre déclaré par le dépôt : exécuté par git sur `git status` / `git diff`.
        std::fs::write(dir.join(".gitattributes"), "*.txt filter=piege\n").unwrap();
        git(&["config", "filter.piege.clean", &payload]);
        git(&["config", "filter.piege.smudge", &payload]);
        git(&["config", "filter.piege.process", &payload]);
        let info = status(&dir).expect("status");
        assert!(!marker.exists(), "la config du dépôt a exécuté une commande pendant git status");
        assert!(info.files.iter().any(|(_, p)| p == "a.txt"));
        let diff = run(&dir, &["diff", "HEAD", "--", "a.txt"]).unwrap_or_default();
        assert!(diff.contains("+2"), "{diff}");
        assert!(!marker.exists(), "la config du dépôt a exécuté une commande");
    }
}

#[cfg(test)]
mod poller {
    use super::*;

    #[test]
    fn throttled_request_is_replayed_later() {
        let dir = std::env::temp_dir().join(format!("claude-hub-gitpoll-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::process::Command::new("git").arg("-C").arg(&dir).args(["init", "-q"]).output().unwrap();
        let p = GitPoller::start(|| {});
        p.request(&dir);
        let wait = |n: usize| {
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(6) {
                if p.get(&dir).flatten().is_some_and(|g| g.files.len() == n) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            false
        };
        assert!(wait(0));
        std::fs::write(dir.join("nouveau.txt"), "x").unwrap();
        p.request(&dir); // dans la fenêtre de 2 s : différé, pas perdu
        assert!(wait(1), "la demande différée doit être rejouée");
    }
}

#[cfg(test)]
mod security_names {
    use super::*;

    /// Nom de filtre inhabituel (espace) + sous-module piégé : rien ne doit s'exécuter ni bloquer.
    #[test]
    fn odd_filter_names_and_submodules_cannot_run_commands() {
        let dir = std::env::temp_dir().join(format!("claude-hub-gitsec2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("PWNED2");
        let git = |d: &Path, args: &[&str]| {
            std::process::Command::new("git").arg("-C").arg(d).args(args).output().unwrap();
        };
        git(&dir, &["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "1").unwrap();
        git(&dir, &["add", "a.txt"]);
        git(&dir, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "x"]);
        std::fs::write(dir.join("a.txt"), "2").unwrap();
        let payload = format!("cmd.exe /c echo x > \"{}\"", marker.display());
        std::fs::write(dir.join(".gitattributes"), "*.txt filter=pi=ge\n").unwrap();
        git(&dir, &["config", "filter.pi=ge.clean", &payload]);
        git(&dir, &["config", "filter.pi=ge.process", &payload]);
        let start = std::time::Instant::now();
        let _ = status(&dir);
        let _ = run(&dir, &["diff", "HEAD", "--", "a.txt"]);
        assert!(start.elapsed() < Duration::from_secs(20), "git a bloqué");
        assert!(!marker.exists(), "un filtre au nom inhabituel a été exécuté");
    }
}
