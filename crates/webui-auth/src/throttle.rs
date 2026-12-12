use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use thiserror::Error;

const MAX_ATTEMPTS: u32 = 10;
const WINDOW: Duration = Duration::from_mins(15);
const MAX_TRACKED: usize = 4_096;

#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
#[error("too many failed logins for this account; try again later")]
pub struct LoginThrottled;

/// A per-username budget of password attempts. Every attempt is charged before
/// its verify runs, so concurrent guesses cannot outrun the budget; a success
/// clears the account's window.
#[derive(Debug, Default)]
pub struct LoginThrottle {
    windows: Mutex<HashMap<String, Window>>,
}

#[derive(Clone, Copy, Debug)]
struct Window {
    started: Instant,
    attempts: u32,
}

impl LoginThrottle {
    /// Charges one attempt to `username`.
    ///
    /// # Errors
    ///
    /// Returns `LoginThrottled` once the account has spent its budget in the
    /// current window; nothing is verified then.
    pub fn ensure_attempt(&self, username: &str) -> Result<(), LoginThrottled> {
        self.ensure_attempt_at(username, Instant::now())
    }

    /// Clears the account's window after a successful login.
    pub fn clear(&self, username: &str) {
        self.windows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(username);
    }

    pub(crate) fn ensure_attempt_at(
        &self,
        username: &str,
        now: Instant,
    ) -> Result<(), LoginThrottled> {
        let mut windows = self.windows.lock().unwrap_or_else(PoisonError::into_inner);
        if !windows.contains_key(username) && windows.len() >= MAX_TRACKED {
            windows.retain(|_, window| now.duration_since(window.started) < WINDOW);
            // Still full of live windows: the oldest gives way, so a flood of
            // names cannot stop the map from tracking a new one.
            if windows.len() >= MAX_TRACKED
                && let Some(oldest) = windows
                    .iter()
                    .min_by_key(|(_, window)| window.started)
                    .map(|(name, _)| name.clone())
            {
                windows.remove(&oldest);
            }
        }
        let window = windows.entry(username.to_owned()).or_insert(Window {
            started: now,
            attempts: 0,
        });
        if now.duration_since(window.started) >= WINDOW {
            *window = Window {
                started: now,
                attempts: 0,
            };
        }
        if window.attempts >= MAX_ATTEMPTS {
            return Err(LoginThrottled);
        }
        window.attempts += 1;
        Ok(())
    }
}
