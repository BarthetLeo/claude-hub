//! Veille des fichiers d'événements et d'état des sessions (un seul thread).

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::insights::Insights;

/// Intervalle de sondage des fichiers.
const POLL: Duration = Duration::from_millis(300);

/// Fichiers d'échange d'une session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunFiles {
    pub events: PathBuf,
    pub status: PathBuf,
}

impl RunFiles {
    /// `<root>/run/<pid-app>-<session>.events.jsonl` et `.status.json`.
    pub fn for_session(root: &Path, app_pid: u32, session: u64) -> RunFiles {
        let dir = root.join("run");
        RunFiles {
            events: dir.join(format!("{app_pid}-{session}.events.jsonl")),
            status: dir.join(format!("{app_pid}-{session}.status.json")),
        }
    }
}

/// Vide le dossier `run` (fichiers d'une exécution précédente).
pub fn clear_run_dir(root: &Path) {
    let dir = root.join("run");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
}

/// Lecture incrémentale d'un fichier de lignes : ne renvoie que les lignes complètes.
#[derive(Default, Debug)]
pub struct LineReader {
    offset: u64,
    pending: Vec<u8>,
}

impl LineReader {
    pub fn read_new(&mut self, path: &Path) -> std::io::Result<Vec<String>> {
        let mut file = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let len = file.metadata()?.len();
        if len < self.offset + self.pending.len() as u64 {
            // Fichier recréé ou tronqué : on repart du début.
            self.offset = 0;
            self.pending.clear();
        }
        let start = self.offset + self.pending.len() as u64;
        if len == start {
            return Ok(Vec::new());
        }
        file.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::with_capacity((len - start) as usize);
        file.take(len - start).read_to_end(&mut buf)?;
        self.pending.extend_from_slice(&buf);
        let Some(last_nl) = self.pending.iter().rposition(|&b| b == b'\n') else { return Ok(Vec::new()) };
        let complete: Vec<u8> = self.pending.drain(..=last_nl).collect();
        self.offset += complete.len() as u64;
        Ok(String::from_utf8_lossy(&complete)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect())
    }
}

struct Entry {
    files: RunFiles,
    insights: Arc<Mutex<Insights>>,
    reader: LineReader,
    status_mtime: Option<SystemTime>,
}

impl Entry {
    /// Lit ce qui a changé ; renvoie `true` si l'état a été modifié.
    fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Ok(lines) = self.reader.read_new(&self.files.events)
            && !lines.is_empty()
        {
            let now = Instant::now();
            let mut ins = self.insights.lock().unwrap_or_else(|e| e.into_inner());
            for line in lines {
                if let Ok(v) = serde_json::from_str(&line) {
                    ins.apply_event(&v, now);
                    changed = true;
                }
            }
        }
        let mtime = std::fs::metadata(&self.files.status).and_then(|m| m.modified()).ok();
        if mtime.is_some() && mtime != self.status_mtime
            && let Ok(text) = std::fs::read_to_string(&self.files.status)
            && let Ok(v) = serde_json::from_str(&text)
        {
            let mut ins = self.insights.lock().unwrap_or_else(|e| e.into_inner());
            ins.apply_status(&v);
            ins.status_observed_at = mtime
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64);
            self.status_mtime = mtime;
            changed = true;
        }
        changed
    }
}

/// Thread de veille ; s'arrête quand la valeur est libérée.
pub struct Watcher {
    entries: Arc<Mutex<HashMap<u64, Entry>>>,
    stop: Arc<AtomicBool>,
}

impl Watcher {
    pub fn start(waker: impl Fn() + Send + 'static) -> Watcher {
        let entries: Arc<Mutex<HashMap<u64, Entry>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (e2, s2) = (Arc::clone(&entries), Arc::clone(&stop));
        std::thread::Builder::new()
            .name("claude-hub-watch".into())
            .spawn(move || {
                while !s2.load(Ordering::Relaxed) {
                    let changed = {
                        let mut map = e2.lock().unwrap_or_else(|e| e.into_inner());
                        map.values_mut().fold(false, |acc, e| e.poll() | acc)
                    };
                    if changed {
                        waker();
                    }
                    std::thread::sleep(POLL);
                }
            })
            .expect("thread de veille");
        Watcher { entries, stop }
    }

    pub fn register(&self, id: u64, files: RunFiles, insights: Arc<Mutex<Insights>>) {
        if let Some(dir) = files.events.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let entry = Entry { files, insights, reader: LineReader::default(), status_mtime: None };
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).insert(id, entry);
    }

    /// Arrête la veille d'une session et supprime ses fichiers.
    pub fn unregister(&self, id: u64) {
        let removed = self.entries.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        if let Some(e) = removed {
            let _ = std::fs::remove_file(&e.files.events);
            let _ = std::fs::remove_file(&e.files.status);
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("claude-hub-watch-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn append(p: &Path, s: &str) {
        std::fs::OpenOptions::new().create(true).append(true).open(p).unwrap().write_all(s.as_bytes()).unwrap();
    }

    #[test]
    fn reader_returns_only_complete_lines() {
        let p = dir("partial").join("e.jsonl");
        let mut r = LineReader::default();
        append(&p, "{\"a\":1}\n{\"b\"");
        assert_eq!(r.read_new(&p).unwrap(), ["{\"a\":1}"]);
        append(&p, ":2}\n");
        assert_eq!(r.read_new(&p).unwrap(), ["{\"b\":2}"]);
        assert!(r.read_new(&p).unwrap().is_empty());
    }

    #[test]
    fn reader_handles_truncated_file() {
        let p = dir("trunc").join("e.jsonl");
        let mut r = LineReader::default();
        append(&p, "{\"a\":1}\n{\"a\":2}\n");
        assert_eq!(r.read_new(&p).unwrap().len(), 2);
        std::fs::write(&p, "{\"z\":9}\n").unwrap();
        assert_eq!(r.read_new(&p).unwrap(), ["{\"z\":9}"]);
    }

    #[test]
    fn run_files_are_per_app_and_session() {
        let f = RunFiles::for_session(Path::new("C:/r"), 42, 7);
        assert_eq!(f.events, Path::new("C:/r").join("run").join("42-7.events.jsonl"));
        assert_eq!(f.status, Path::new("C:/r").join("run").join("42-7.status.json"));
    }

    #[test]
    fn watcher_updates_insights_and_wakes() {
        let root = dir("watcher");
        let files = RunFiles::for_session(&root, 1, 1);
        std::fs::create_dir_all(files.events.parent().unwrap()).unwrap();
        let wakes = Arc::new(AtomicUsize::new(0));
        let w2 = Arc::clone(&wakes);
        let watcher = Watcher::start(move || {
            w2.fetch_add(1, Ordering::SeqCst);
        });
        let insights = Arc::new(Mutex::new(Insights::default()));
        watcher.register(1, files.clone(), Arc::clone(&insights));
        append(&files.events, "{\"hook_event_name\":\"Notification\",\"notification_type\":\"permission_prompt\"}\n");
        std::fs::write(&files.status, "{\"model\":{\"display_name\":\"Opus\"}}").unwrap();
        let start = Instant::now();
        loop {
            let ok = {
                let i = insights.lock().unwrap();
                i.activity == crate::insights::Activity::WaitingPermission && i.status.model.is_some()
            };
            if ok {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "le watcher n'a rien lu");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(wakes.load(Ordering::SeqCst) > 0);
        watcher.unregister(1);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!files.events.exists() && !files.status.exists());
    }
}
