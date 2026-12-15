//! Aucun processus lancé par l'app ne doit survivre à l'app, même si elle s'arrête net.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use claude_hub::terminal::{GridSize, SpawnSpec, Terminal};

fn alive(pid: u32) -> bool {
    let out = Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
}

/// Processus enfant : lance un terminal `cmd /k`, affiche son PID, puis quitte sans rien fermer.
#[test]
#[ignore = "lancé par abrupt_exit_leaves_no_orphan"]
fn child_helper() {
    if std::env::var_os("CLAUDE_HUB_ORPHAN_CHILD").is_none() {
        return;
    }
    let spec = SpawnSpec {
        program: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
        args: vec!["/k".into()],
        cwd: std::env::temp_dir(),
        env: HashMap::new(),
    };
    let t = Terminal::spawn(&spec, GridSize { cols: 80, lines: 24, cell_w: 8, cell_h: 16 }, || {}).unwrap();
    println!("PID={}", t.pid().unwrap());
    if std::env::var_os("CLAUDE_HUB_ORPHAN_DROP").is_some() {
        // Fermeture normale (Msg::Shutdown) puis sortie juste après, comme en fin d'app.
        drop(t);
        std::thread::sleep(Duration::from_millis(50));
    } else {
        std::mem::forget(t);
    }
    std::process::exit(0);
}

fn run_child(drop_before_exit: bool) -> std::process::Output {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", "child_helper", "--ignored", "--nocapture"]).env("CLAUDE_HUB_ORPHAN_CHILD", "1");
    if drop_before_exit {
        cmd.env("CLAUDE_HUB_ORPHAN_DROP", "1");
    }
    cmd.output().unwrap()
}

#[test]
fn abrupt_exit_leaves_no_orphan() {
    check(run_child(false));
}

#[test]
fn closing_then_exiting_leaves_no_orphan() {
    check(run_child(true));
}

fn check(out: std::process::Output) {
    let text = String::from_utf8_lossy(&out.stdout);
    let pid: u32 = text
        .lines()
        .find_map(|l| l.strip_prefix("PID="))
        .and_then(|p| p.trim().parse().ok())
        .unwrap_or_else(|| panic!("pas de PID : {text}"));
    let start = Instant::now();
    while alive(pid) && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let survived = alive(pid);
    if survived {
        let _ = Command::new("taskkill").args(["/F", "/T", "/PID", &pid.to_string()]).output();
    }
    assert!(!survived, "cmd.exe {pid} a survécu à l'arrêt brutal de son parent");
}

/// Fermer un terminal tout juste lancé (processus encore en démarrage) ne doit rien laisser.
#[test]
fn closing_right_after_spawn_leaves_no_orphan() {
    let spec = SpawnSpec {
        program: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
        args: Vec::new(),
        cwd: std::env::temp_dir(),
        env: HashMap::new(),
    };
    let mut pids = Vec::new();
    for _ in 0..10 {
        let t = Terminal::spawn(&spec, GridSize { cols: 80, lines: 24, cell_w: 8, cell_h: 16 }, || {}).unwrap();
        pids.push(t.pid().unwrap());
        drop(t);
    }
    let start = Instant::now();
    while pids.iter().any(|p| alive(*p)) && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
    let survivors: Vec<u32> = pids.iter().copied().filter(|p| alive(*p)).collect();
    for p in &survivors {
        let _ = Command::new("taskkill").args(["/F", "/T", "/PID", &p.to_string()]).output();
    }
    assert!(survivors.is_empty(), "{} cmd.exe orphelins sur 10 : {survivors:?}", survivors.len());
}
