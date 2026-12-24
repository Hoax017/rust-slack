//! Parent side of the `--huddle` window process (Slack huddles run on Amazon
//! Chime). The join data is a credential: it only ever goes down the pipe.

use crate::session::{HuddleParticipant, HuddleSnapshot};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

pub enum ChimeEvent {
    Snapshot(HuddleSnapshot),
    Error(String),
    Ended,
}

pub struct ChimeHuddle {
    channel_id: String,
    call_id: String,
    child: Child,
    stdin: ChildStdin,
    stdout: Lines<BufReader<ChildStdout>>,
}

impl ChimeHuddle {
    /// Opens the huddle window: `program` is this app's own executable.
    pub async fn spawn(
        mut program: Command,
        channel_id: &str,
        call_id: &str,
        join: Value,
    ) -> Result<Self> {
        let mut child = program
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("open the huddle window")?;
        let stdin = child.stdin.take().context("huddle stdin")?;
        let stdout = child.stdout.take().context("huddle stdout")?;
        let mut huddle = Self {
            channel_id: channel_id.to_owned(),
            call_id: call_id.to_owned(),
            child,
            stdin,
            stdout: BufReader::new(stdout).lines(),
        };
        huddle.write(&json!({ "join": join })).await?;
        Ok(huddle)
    }

    pub fn channel_id(&self) -> &str {
        &self.channel_id
    }

    async fn write(&mut self, message: &Value) -> Result<()> {
        self.stdin
            .write_all(format!("{message}\n").as_bytes())
            .await
            .context("write to the huddle window")
    }

    /// `mic`, `deafen` or `camera`.
    pub async fn toggle(&mut self, what: &str) -> Result<()> {
        self.write(&json!({ "cmd": what })).await
    }

    /// Cancel-safe, so it can sit in a `select!`.
    pub async fn next_event(&mut self) -> ChimeEvent {
        while let Ok(Some(line)) = self.stdout.next_line().await {
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            match value["type"].as_str() {
                Some("state") if value["connected"] == true => {
                    return ChimeEvent::Snapshot(snapshot(&self.channel_id, &self.call_id, &value));
                }
                Some("error") => {
                    return ChimeEvent::Error(
                        value["message"].as_str().unwrap_or("huddle error").into(),
                    );
                }
                Some("ended") => match value["reason"].as_str() {
                    // The window exits next, which ends the huddle.
                    Some(reason) if reason != "left" => {
                        return ChimeEvent::Error(format!("terminé par Chime : {reason}"));
                    }
                    _ => break,
                },
                _ => {}
            }
        }
        ChimeEvent::Ended
    }

    /// Asks the window to leave the meeting, then makes sure it is gone.
    pub async fn leave(mut self) {
        let _ = self.write(&json!({ "cmd": "leave" })).await;
        drop(self.stdin);
        if tokio::time::timeout(Duration::from_secs(5), self.child.wait())
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
    }
}

/// Slack's user id inside Chime's `ExternalUserId`, whose format is not
/// documented; the whole value when none is recognised.
fn slack_user_id(external: &str) -> &str {
    external
        .split(|c: char| !c.is_ascii_alphanumeric())
        .rfind(|part| {
            part.len() >= 9
                && part.starts_with(['U', 'W'])
                && part.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        })
        .unwrap_or(external)
}

fn snapshot(channel_id: &str, call_id: &str, state: &Value) -> HuddleSnapshot {
    let flag = |v: &Value| v.as_bool().unwrap_or(false);
    let participants = state["participants"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| HuddleParticipant {
            user_id: slack_user_id(p["user"].as_str().unwrap_or_default()).to_owned(),
            audio_level: p["level"].as_f64().unwrap_or(0.0) as f32,
            is_local: flag(&p["self"]),
            muted: flag(&p["muted"]),
        })
        .collect();
    HuddleSnapshot {
        channel_id: channel_id.to_owned(),
        call_cid: call_id.to_owned(),
        mic_muted: flag(&state["muted"]),
        deafened: flag(&state["deafened"]),
        camera_enabled: flag(&state["camera"]),
        participants,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slack_user_id_is_read_from_chime() {
        assert_eq!(slack_user_id("T012ABCDE_U012ABCDEF"), "U012ABCDEF");
        assert_eq!(slack_user_id("U012ABCDEF"), "U012ABCDEF");
        assert_eq!(slack_user_id("something-else"), "something-else");
    }

    #[tokio::test]
    async fn a_failure_is_reported_before_the_end() {
        let mut shell = Command::new("sh");
        shell.args([
            "-c",
            r#"read join; echo '{"type":"ended","reason":"SignalingBadRequest (4)"}'"#,
        ]);
        let mut huddle = ChimeHuddle::spawn(shell, "C1", "R1", json!({})).await.unwrap();
        let ChimeEvent::Error(error) = huddle.next_event().await else {
            panic!("expected an error");
        };
        assert!(error.contains("SignalingBadRequest"), "{error}");
        assert!(matches!(huddle.next_event().await, ChimeEvent::Ended));
    }

    /// A shell script stands in for the window.
    #[tokio::test]
    async fn window_lines_become_events_and_its_exit_ends_the_huddle() {
        let mut shell = Command::new("sh");
        shell.args([
            "-c",
            r#"read join
            echo '{"type":"state","connected":false}'
            echo '{"type":"state","connected":true,"muted":true,"participants":[{"user":"U012ABCDEF","self":true}]}'"#,
        ]);
        let mut huddle = ChimeHuddle::spawn(shell, "C1", "R1", json!({})).await.unwrap();
        let ChimeEvent::Snapshot(snap) = huddle.next_event().await else {
            panic!("expected a snapshot");
        };
        assert!(snap.mic_muted && snap.participants[0].is_local);
        assert_eq!(snap.channel_id, "C1");
        assert!(matches!(huddle.next_event().await, ChimeEvent::Ended));
    }
}
