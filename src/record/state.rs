//! Máquina de estados da gravação.

use std::path::PathBuf;

pub const MAX_SECONDS: u64 = 300;
pub const FPS: u32 = 15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Idle,
    Recording { path: PathBuf, tab: u64 },
    Ended(PathBuf),
}

#[derive(Debug)]
pub struct Recorder {
    state: State,
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

impl Recorder {
    pub fn new() -> Self {
        Self { state: State::Idle }
    }

    /// Inicia uma gravação; descarta o caminho de uma gravação já encerrada.
    pub fn start(&mut self, path: PathBuf, tab: u64) -> Result<(), String> {
        if self.is_recording() {
            return Err("O Cesar já está gravando".to_string());
        }
        self.state = State::Recording { path, tab };
        Ok(())
    }

    /// Recording -> Ended; devolve o caminho. `None` se não gravava.
    pub fn finish(&mut self) -> Option<PathBuf> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Recording { path, .. } => {
                self.state = State::Ended(path.clone());
                Some(path)
            }
            other => {
                self.state = other;
                None
            }
        }
    }

    /// Recording ou Ended -> Idle, com o caminho.
    pub fn stop(&mut self) -> Result<PathBuf, String> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Recording { path, .. } | State::Ended(path) => Ok(path),
            State::Idle => Err("Nenhuma gravação em andamento".to_string()),
        }
    }

    pub fn is_recording(&self) -> bool {
        matches!(self.state, State::Recording { .. })
    }

    pub fn recording_tab(&self) -> Option<u64> {
        match self.state {
            State::Recording { tab, .. } => Some(tab),
            _ => None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn start_while_recording_is_an_error() {
        let mut r = Recorder::new();
        assert!(r.start(p("/a.webm"), 1).is_ok());
        let e = r.start(p("/b.webm"), 2).unwrap_err();
        assert!(e.contains("já está gravando"));
    }

    #[test]
    fn start_after_ended_discards_the_old_path() {
        let mut r = Recorder::new();
        r.start(p("/a.webm"), 1).unwrap();
        assert_eq!(r.finish(), Some(p("/a.webm")));
        assert!(r.start(p("/b.webm"), 1).is_ok());
        assert_eq!(r.stop().unwrap(), p("/b.webm"));
    }

    #[test]
    fn stop_when_idle_is_an_error() {
        let mut r = Recorder::new();
        assert_eq!(r.stop().unwrap_err(), "Nenhuma gravação em andamento");
    }

    #[test]
    fn stop_after_finish_returns_the_path_once() {
        let mut r = Recorder::new();
        r.start(p("/a.webm"), 1).unwrap();
        r.finish();
        assert_eq!(r.stop().unwrap(), p("/a.webm"));
        assert!(r.stop().is_err());
    }

    #[test]
    fn finish_when_idle_is_none() {
        assert_eq!(Recorder::new().finish(), None);
    }

    #[test]
    fn recording_tab_reflects_state() {
        let mut r = Recorder::new();
        assert!(!r.is_recording());
        assert_eq!(r.recording_tab(), None);
        r.start(p("/a.webm"), 7).unwrap();
        assert!(r.is_recording());
        assert_eq!(r.recording_tab(), Some(7));
    }
}
