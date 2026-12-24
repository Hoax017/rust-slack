//! What the players and the child windows share.

use std::process::Command;

/// YouTube refuses to play without knowing who embeds it (error 153), and asks
/// web views to send their bundle identifier as the referrer.
pub(crate) const REFERER: &str = "https://com.fastslack.poc/";

/// A command without the app's environment, which can hold the Slack session.
pub(crate) fn bare(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    for name in ["HOME", "USER", "TMPDIR", "PATH", "LANG"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
}

/// Where the player may navigate, frames included.
pub(crate) fn stays(url: &str) -> bool {
    url.starts_with("about:")
        || [
            "https://www.youtube.com/",
            "https://www.youtube-nocookie.com/",
            "https://player.vimeo.com/",
        ]
        .iter()
        .any(|site| url.starts_with(site))
}

#[cfg(test)]
mod tests {
    use super::{bare, stays};

    #[test]
    fn the_player_does_not_inherit_the_environment() {
        // Cargo sets `CARGO_PKG_NAME` for tests.
        assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
        let out = bare("/usr/bin/env").output().expect("env");
        let seen = String::from_utf8_lossy(&out.stdout);
        assert!(seen.lines().any(|l| l.starts_with("HOME=")));
        assert!(!seen.contains("CARGO_") && !seen.contains("SLACK_"));
    }

    #[test]
    fn the_player_stays_on_the_video_sites() {
        assert!(stays("https://www.youtube.com/embed/x"));
        assert!(stays("about:blank"));
        assert!(!stays("https://www.youtube.com.evil.test/"));
        assert!(!stays("slack://open"));
    }
}
