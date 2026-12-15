//! Tests d'intégration du PTY : lancent de vrais processus `cmd.exe`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Dimensions;

use claude_hub::terminal::{GridSize, ProcState, SpawnSpec, Terminal};

const SIZE: GridSize = GridSize { cols: 120, lines: 30, cell_w: 8, cell_h: 16 };

fn spawn(args: &[&str], cwd: PathBuf, env: HashMap<String, String>) -> Terminal {
    let spec = SpawnSpec {
        program: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
        args: args.iter().map(|s| (*s).to_owned()).collect(),
        cwd,
        env,
    };
    Terminal::spawn(&spec, SIZE, || {}).expect("spawn cmd.exe")
}

fn spawn_cmd(args: &[&str], cwd: PathBuf) -> Terminal {
    spawn(args, cwd, HashMap::new())
}

fn screen_text(t: &Terminal) -> String {
    let term = t.term().lock();
    let mut out = String::new();
    let mut last_line = None;
    for cell in term.grid().display_iter() {
        if last_line.is_some_and(|l| l != cell.point.line) {
            out.push('\n');
        }
        last_line = Some(cell.point.line);
        out.push(cell.c);
    }
    out
}

fn wait_until(f: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn process_alive(pid: u32) -> bool {
    let out = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH"])
        .output()
        .expect("tasklist");
    String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
}

#[test]
fn echo_output_reaches_grid() {
    let t = spawn_cmd(&["/c", "echo hello-hub"], std::env::temp_dir());
    assert!(wait_until(|| screen_text(&t).contains("hello-hub")), "{}", screen_text(&t));
}

#[test]
fn exit_code_is_reported() {
    let t = spawn_cmd(&["/c", "exit 3"], std::env::temp_dir());
    assert!(wait_until(|| t.state() == ProcState::Exited(Some(3))), "{:?}", t.state());
}

#[test]
fn cwd_with_spaces_and_accents() {
    let dir = std::env::temp_dir().join("hub test été");
    std::fs::create_dir_all(&dir).unwrap();
    let t = spawn_cmd(&["/c", "cd"], dir);
    assert!(wait_until(|| screen_text(&t).contains("hub test été")), "{}", screen_text(&t));
}

#[test]
fn env_var_is_passed() {
    let env = HashMap::from([("CLAUDE_CONFIG_DIR".to_owned(), r"C:\x\acc1".to_owned())]);
    let t = spawn(&["/c", "echo %CLAUDE_CONFIG_DIR%"], std::env::temp_dir(), env);
    assert!(wait_until(|| screen_text(&t).contains(r"C:\x\acc1")), "{}", screen_text(&t));
}

#[test]
fn drop_kills_child() {
    let t = spawn_cmd(&["/k"], std::env::temp_dir());
    let pid = t.pid().expect("pid");
    assert!(wait_until(|| process_alive(pid)));
    assert_eq!(t.state(), ProcState::Running);
    drop(t);
    assert!(wait_until(|| !process_alive(pid)), "cmd.exe {pid} toujours vivant");
}

/// Lance le vrai `claude.exe` dans un dossier de compte temporaire (pas de login) et
/// vérifie qu'il dessine quelque chose. Ignoré par défaut : `cargo test -- --ignored`.
#[test]
#[ignore = "lance le vrai Claude Code"]
fn real_claude_starts_in_pty() {
    use claude_hub::account::{Account, AccountColor};
    let root = std::env::temp_dir().join("claude-hub-real-claude");
    let account = Account { id: "essai".into(), name: "Essai".into(), color: AccountColor::Blue };
    let t = claude_hub::launch::launch(&account, &root, &std::env::temp_dir(), SIZE, || {}).expect("launch");
    let ok = wait_until(|| screen_text(&t).chars().filter(|c| !c.is_whitespace()).count() > 20);
    let text = screen_text(&t);
    drop(t);
    let _ = std::fs::remove_dir_all(&root);
    assert!(ok, "écran vide :\n{text}");
    println!("{text}");
}

#[test]
fn scrollback_is_capped_for_ram() {
    let t = spawn_cmd(&["/c", "for /L %i in (1,1,5000) do @echo ligne %i"], std::env::temp_dir());
    assert!(wait_until(|| t.state() != ProcState::Running));
    std::thread::sleep(Duration::from_millis(200));
    let history = t.term().lock().grid().history_size();
    assert!(history <= 3_000, "historique : {history} lignes");
    assert!(history >= 2_000, "historique trop court : {history}");
}
