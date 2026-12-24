//! The user's own Slack web session (`xoxc` token and `d` cookie), kept in the
//! macOS Keychain after signing in through the app's window.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

const SERVICE: &str = "Fast Slack";
const ACCOUNT: &str = "slack-session";

#[derive(Clone, Serialize, Deserialize)]
pub struct Session {
    pub token: String,
    pub cookie: String,
}

/// `errSecItemNotFound`: nothing saved yet, as opposed to access refused.
const NOT_FOUND: i32 = -25300;

/// Keeps the session once read: every Keychain read can prompt the user.
static CACHE: std::sync::Mutex<Option<Session>> = std::sync::Mutex::new(None);

fn cache() -> std::sync::MutexGuard<'static, Option<Session>> {
    CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `Err` when the Keychain refuses access.
pub fn try_load() -> Result<Option<Session>> {
    let mut cached = cache();
    if cached.is_none() {
        *cached = read()?;
    }
    Ok(cached.clone())
}

fn read() -> Result<Option<Session>> {
    match security_framework::passwords::get_generic_password(SERVICE, ACCOUNT) {
        // An unreadable entry counts as absent: signing in again replaces it.
        Ok(raw) => Ok(serde_json::from_slice(&raw).ok()),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(e).context("Keychain access refused"),
    }
}

pub fn load() -> Option<Session> {
    try_load().ok().flatten()
}

pub fn save(session: &Session) -> Result<()> {
    *cache() = None;
    security_framework::passwords::set_generic_password(
        SERVICE,
        ACCOUNT,
        &serde_json::to_vec(session)?,
    )
    .context("Keychain write failed")
}

pub fn delete() -> Result<()> {
    *cache() = None;
    security_framework::passwords::delete_generic_password(SERVICE, ACCOUNT)
        .context("Keychain delete failed")
}
