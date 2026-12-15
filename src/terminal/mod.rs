//! Terminal : PTY ConPTY + grille alacritty_terminal, E/S dans un thread dédié.

pub mod colors;
pub mod font;
pub mod input;
mod job;
pub mod view;
mod listener;

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{self, Term, test::TermSize};
use alacritty_terminal::tty;

pub use listener::{EventProxy, ProcState};

/// Lignes d'historique par terminal : ~24 octets par cellule, donc ~11 Mo à 150 colonnes.
pub const SCROLLBACK_LINES: usize = 3_000;

/// Processus à lancer dans un terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: HashMap<String, String>,
}

/// Taille de la grille (cellules) et d'une cellule (pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub cols: u16,
    pub lines: u16,
    pub cell_w: u16,
    pub cell_h: u16,
}

impl GridSize {
    fn window_size(self) -> WindowSize {
        WindowSize {
            num_lines: self.lines,
            num_cols: self.cols,
            cell_width: self.cell_w,
            cell_height: self.cell_h,
        }
    }

    fn term_size(self) -> TermSize {
        TermSize::new(usize::from(self.cols), usize::from(self.lines))
    }
}

/// Un terminal vivant : grille partagée + canal vers le thread d'E/S.
pub struct Terminal {
    term: Arc<FairMutex<Term<EventProxy>>>,
    sender: EventLoopSender,
    proxy: EventProxy,
    size: GridSize,
    pid: Option<u32>,
    /// Tue le processus et ses descendants à la fermeture du terminal.
    _job: Option<job::KillOnClose>,
}

impl Terminal {
    /// Lance `spec` dans un nouveau PTY. `waker` est appelé (depuis le thread d'E/S)
    /// à chaque changement visible.
    pub fn spawn(
        spec: &SpawnSpec,
        size: GridSize,
        waker: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        let proxy = EventProxy::new(waker);
        let config = term::Config { scrolling_history: SCROLLBACK_LINES, ..Default::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size.term_size(), proxy.clone())));
        let options = tty::Options {
            shell: Some(tty::Shell::new(
                spec.program.to_string_lossy().into_owned(),
                spec.args.clone(),
            )),
            working_directory: Some(spec.cwd.clone()),
            drain_on_exit: true,
            env: spec.env.clone(),
            escape_args: true,
        };
        let pty = tty::new(&options, size.window_size(), 0)?;
        let pid = pty.child_watcher().pid().map(|p| p.get());
        let job = pid.and_then(job::KillOnClose::attach);
        let event_loop = EventLoop::new(Arc::clone(&term), proxy.clone(), pty, true, false)?;
        let sender = event_loop.channel();
        proxy.set_sender(sender.clone());
        event_loop.spawn();
        Ok(Self { term, sender, proxy, size, pid, _job: job })
    }

    /// Écrit des octets dans le PTY (saisie utilisateur).
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            let _ = self.sender.send(Msg::Input(bytes));
        }
    }

    /// Redimensionne la grille et le PTY ; ne fait rien si le nombre de cellules est inchangé.
    pub fn resize(&mut self, size: GridSize) {
        if size.cols == self.size.cols && size.lines == self.size.lines {
            return;
        }
        self.size = size;
        self.term.lock().resize(size.term_size());
        let _ = self.sender.send(Msg::Resize(size.window_size()));
    }

    pub fn state(&self) -> ProcState {
        self.proxy.state()
    }

    pub fn title(&self) -> Option<String> {
        self.proxy.title()
    }

    pub fn term(&self) -> &Arc<FairMutex<Term<EventProxy>>> {
        &self.term
    }

    pub fn grid_size(&self) -> GridSize {
        self.size
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.sender.send(Msg::Shutdown);
    }
}
