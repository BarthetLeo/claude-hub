//! Pont entre les événements d'alacritty_terminal et l'application.

use std::sync::{Arc, Mutex, OnceLock};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::event_loop::{EventLoopSender, Msg};

/// État du processus lancé dans le terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcState {
    Running,
    Exited(Option<i32>),
}

struct Shared {
    waker: Box<dyn Fn() + Send + Sync>,
    title: Mutex<Option<String>>,
    state: Mutex<ProcState>,
    sender: OnceLock<EventLoopSender>,
}

/// Reçoit les événements du terminal (thread d'E/S) et réveille l'UI.
#[derive(Clone)]
pub struct EventProxy {
    shared: Arc<Shared>,
}

impl EventProxy {
    pub fn new(waker: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            shared: Arc::new(Shared {
                waker: Box::new(waker),
                title: Mutex::new(None),
                state: Mutex::new(ProcState::Running),
                sender: OnceLock::new(),
            }),
        }
    }

    /// Branche le canal d'écriture vers le PTY (après création de la boucle d'E/S).
    pub fn set_sender(&self, sender: EventLoopSender) {
        let _ = self.shared.sender.set(sender);
    }

    pub fn state(&self) -> ProcState {
        *self.shared.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn title(&self) -> Option<String> {
        self.shared.title.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set_state(&self, state: ProcState, only_if_running: bool) {
        let mut cur = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if !only_if_running || *cur == ProcState::Running {
            *cur = state;
        }
    }

    fn set_title(&self, title: Option<String>) {
        *self.shared.title.lock().unwrap_or_else(|e| e.into_inner()) = title;
    }

    fn wake(&self) {
        (self.shared.waker)();
    }
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup | Event::Bell => self.wake(),
            Event::Title(t) => {
                self.set_title(Some(t));
                self.wake();
            }
            Event::ResetTitle => {
                self.set_title(None);
                self.wake();
            }
            Event::ChildExit(status) => {
                self.set_state(ProcState::Exited(status.code()), false);
                self.wake();
            }
            Event::Exit => {
                self.set_state(ProcState::Exited(None), true);
                self.wake();
            }
            Event::ColorRequest(index, format) => {
                if let (Some(rgb), Some(tx)) =
                    (super::colors::query_reply(index, super::colors::current_theme()), self.shared.sender.get())
                {
                    let _ = tx.send(Msg::Input(format(rgb).into_bytes().into()));
                }
            }
            Event::PtyWrite(s) => {
                if let Some(tx) = self.shared.sender.get() {
                    let _ = tx.send(Msg::Input(s.into_bytes().into()));
                }
            }
            _ => {}
        }
    }
}
