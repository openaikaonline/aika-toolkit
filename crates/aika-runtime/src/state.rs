//! Runtime state machine with change notification.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeState {
    Uninitialized,
    Bootstrapping,
    Running,
    Reloading,
    Degraded(String),
    ShuttingDown,
    Failed(String),
}

impl RuntimeState {
    pub fn name(&self) -> &'static str {
        match self {
            RuntimeState::Uninitialized => "uninitialized",
            RuntimeState::Bootstrapping => "bootstrapping",
            RuntimeState::Running => "running",
            RuntimeState::Reloading => "reloading",
            RuntimeState::Degraded(_) => "degraded",
            RuntimeState::ShuttingDown => "shutting_down",
            RuntimeState::Failed(_) => "failed",
        }
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            RuntimeState::Degraded(reason) | RuntimeState::Failed(reason) => Some(reason),
            _ => None,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, RuntimeState::ShuttingDown | RuntimeState::Failed(_))
    }
}

/// Thread-safe state cell that supports blocking waits with timeout.
#[derive(Debug)]
pub struct StateCell {
    state: Mutex<RuntimeState>,
    changed: Condvar,
}

impl Default for StateCell {
    fn default() -> Self {
        Self::new()
    }
}

impl StateCell {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(RuntimeState::Uninitialized),
            changed: Condvar::new(),
        }
    }

    pub fn get(&self) -> RuntimeState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set(&self, next: RuntimeState) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if *guard != next {
            *guard = next;
            drop(guard);
            self.changed.notify_all();
        }
    }

    /// Block until `predicate` accepts the state or `timeout` elapses.
    pub fn wait_until<F>(&self, predicate: F, timeout: Duration) -> Option<RuntimeState>
    where
        F: Fn(&RuntimeState) -> bool,
    {
        let deadline = Instant::now() + timeout;
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if predicate(&guard) {
                return Some(guard.clone());
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let (next, _) = self
                .changed
                .wait_timeout(guard, deadline - now)
                .unwrap_or_else(|e| e.into_inner());
            guard = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn stores_and_updates_state() {
        let cell = StateCell::new();
        assert_eq!(cell.get(), RuntimeState::Uninitialized);
        cell.set(RuntimeState::Running);
        assert_eq!(cell.get(), RuntimeState::Running);
        cell.set(RuntimeState::Degraded("lua failed".into()));
        assert_eq!(cell.get().name(), "degraded");
        assert_eq!(cell.get().detail(), Some("lua failed"));
    }

    #[test]
    fn wait_until_observes_transition() {
        let cell = Arc::new(StateCell::new());
        let writer = {
            let cell = Arc::clone(&cell);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(20));
                cell.set(RuntimeState::Running);
            })
        };
        let seen = cell.wait_until(|s| *s == RuntimeState::Running, Duration::from_secs(2));
        assert_eq!(seen, Some(RuntimeState::Running));
        writer.join().unwrap();
    }

    #[test]
    fn wait_until_times_out() {
        let cell = StateCell::new();
        assert_eq!(
            cell.wait_until(|s| *s == RuntimeState::Running, Duration::from_millis(10)),
            None
        );
    }
}
