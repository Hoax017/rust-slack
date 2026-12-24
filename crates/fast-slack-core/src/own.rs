//! What the own-avatar menu reads and changes: status, presence, paused
//! notifications, the files saved to Downloads and the saved session.
use anyhow::Result;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub enum OwnAction {
    /// Read the profile, presence and notification state.
    Load,
    /// `emoji` is a name without colons; both empty clears the status.
    SetStatus { emoji: String, text: String },
    SetAway(bool),
    /// Pause notifications for this many minutes.
    Snooze(u32),
    Resume,
}

#[derive(Debug, Clone, Default)]
pub struct OwnProfile {
    pub real_name: String,
    pub display_name: String,
    pub title: String,
    pub email: String,
    pub phone: String,
    /// Name without colons.
    pub status_emoji: String,
    pub status_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Presence {
    /// What others see.
    pub away: bool,
    /// Set by hand, as opposed to Slack noticing no activity.
    pub manual_away: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Dnd {
    #[default]
    Off,
    /// Paused by hand until this Unix time.
    Snoozed(i64),
    /// Inside the scheduled quiet hours, until this Unix time.
    Quiet(i64),
}

#[derive(Debug, Clone)]
pub enum OwnUpdate {
    Profile(OwnProfile),
    Presence(Presence),
    Dnd(Dnd),
    StatusSaved {
        user_id: String,
        /// Ready to show: a glyph, or `:name:` for a custom emoji.
        emoji: String,
        name: String,
        text: String,
    },
    StatusFailed(String),
}

fn downloads_log() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join("Library/Application Support/Fast Slack/downloads"))
}

/// Remembers a file this app saved to the Downloads folder.
pub fn record_download(file: &Path) {
    if let Some(log) = downloads_log()
        && let Err(e) = record_in(&log, file)
    {
        tracing::warn!(error = %e, "download not remembered");
    }
}

/// Saved files still there, newest first.
pub fn downloads() -> Vec<PathBuf> {
    downloads_log().map_or_else(Vec::new, |log| list_in(&log))
}

fn record_in(log: &Path, file: &Path) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?;
    writeln!(out, "{}", file.display())
}

fn list_in(log: &Path) -> Vec<PathBuf> {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    text.lines()
        .rev()
        .filter(|l| !l.is_empty() && seen.insert(*l))
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .take(50)
        .collect()
}

/// Forgets the session this app saved. Slack is not told: the token is not
/// revoked. A missing entry is fine, a refusal of the Keychain is not.
pub fn forget_session() -> Result<()> {
    gone(crate::slack_session::delete())?;
    gone(crate::slack_oauth::logout())
}

fn gone(result: Result<()>) -> Result<()> {
    const NOT_FOUND: i32 = -25300;
    match result {
        Err(e)
            if e.downcast_ref::<security_framework::base::Error>()
                .is_some_and(|k| k.code() == NOT_FOUND) =>
        {
            Ok(())
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_are_listed_newest_first_once_and_only_if_still_there() {
        let dir = std::env::temp_dir().join(format!("fast-slack-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (log, a, b) = (dir.join("sub/log"), dir.join("a"), dir.join("b"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        for file in [&a, &b, &a, &dir.join("removed")] {
            record_in(&log, file).unwrap();
        }
        assert_eq!(list_in(&log), vec![a, b]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_keychain_entry_is_already_forgotten() {
        let error = |code| {
            let e = security_framework::base::Error::from_code(code);
            Err(anyhow::Error::new(e).context("Keychain delete failed"))
        };
        assert!(gone(error(-25300)).is_ok());
        assert!(gone(error(-25293)).is_err());
        assert!(gone(Ok(())).is_ok());
    }
}
