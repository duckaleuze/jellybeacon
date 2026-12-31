//! What the worker shares with the WebSocket thread and its owner.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::jellyfin::Session;

/// Why the worker ended.
#[derive(Debug, PartialEq)]
pub enum Exit {
    /// It was asked to.
    Stopped,
    /// It cannot go on, for a reason that was logged.
    Failed,
}

#[derive(Default)]
struct State {
    stopped: bool,
    updated: bool,
    /// The latest sessions and when they came, while the WebSocket works.
    live: Option<(Arc<Vec<Session>>, f64)>,
}

#[derive(Default)]
pub struct Signal {
    state: Mutex<State>,
    changed: Condvar,
}

impl Signal {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn stop(&self) {
        self.state().stopped = true;
        self.changed.notify_all();
    }

    pub fn stopped(&self) -> bool {
        self.state().stopped
    }

    pub fn publish(&self, sessions: Vec<Session>) {
        let mut state = self.state();
        state.live = Some((Arc::new(sessions), now()));
        state.updated = true;
        self.changed.notify_all();
    }

    pub fn disconnected(&self) {
        self.state().live = None;
    }

    pub fn live(&self) -> Option<(Arc<Vec<Session>>, f64)> {
        self.state().live.clone()
    }

    /// Wait for the given time, or until stopped.
    pub fn sleep(&self, seconds: f64) -> Result<(), Exit> {
        self.wait(seconds, false)
    }

    /// Wait for new sessions, up to the given time, or until stopped.
    pub fn wait_update(&self, seconds: f64) -> Result<(), Exit> {
        self.wait(seconds, true)
    }

    fn wait(&self, seconds: f64, for_update: bool) -> Result<(), Exit> {
        let deadline = Instant::now() + Duration::from_secs_f64(seconds.max(0.0));
        let mut state = self.state();
        loop {
            if state.stopped {
                return Err(Exit::Stopped);
            }
            if for_update && state.updated {
                state.updated = false;
                return Ok(());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            state = self
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// Seconds since the Unix epoch.
pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}
