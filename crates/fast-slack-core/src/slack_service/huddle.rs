//! Slack huddles with the user's own session. Slack publishes no API for them:
//! `rooms.join` is what its web client calls, and the media is Amazon Chime,
//! run by the `--huddle` window (see `fast_slack_huddle::chime`).

use super::Api;
use crate::service::{BackendCommand, BackendUpdate};
use anyhow::{Context, Result, bail};
use fast_slack_huddle::{ChimeEvent, ChimeHuddle};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::process::Command;
use tokio::sync::mpsc;
use url::Url;

/// Only used if Slack creates the room; a running huddle keeps its own region.
const MEDIA_REGION: &str = "eu-west-3";

/// Starting a huddle can ring people, so it takes a second click this soon.
const CONFIRM_WITHIN: Duration = Duration::from_secs(15);
/// The app clears this message once in the huddle.
const CONFIRM: &str = "Huddle à confirmer : aucun en cours ici. Reclique sur le casque \
    pour le démarrer (les membres peuvent être sonnés).";

/// This app again, showing the huddle. It needs no credentials.
pub(super) fn window() -> Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("--huddle");
    for name in ["SLACK_XOXC", "SLACK_XOXD", "SLACK_USER_TOKEN"] {
        command.env_remove(name);
    }
    Ok(command)
}

/// Serves the huddle commands until the backend stops.
pub(super) async fn run(
    api: Arc<Api>,
    mut commands: mpsc::UnboundedReceiver<BackendCommand>,
    tx: async_channel::Sender<BackendUpdate>,
    window: impl Fn() -> Result<Command> + Send,
) {
    let mut current: Option<ChimeHuddle> = None;
    // The channel waiting for that second click, and since when.
    let mut asked: Option<(String, Instant)> = None;
    loop {
        tokio::select! {
            command = commands.recv() => {
                let toggle = match command {
                    Some(BackendCommand::StartOrJoinHuddle { channel_id }) => {
                        if current.as_ref().is_some_and(|h| h.channel_id() == channel_id) {
                            continue;
                        }
                        let confirmed = asked.take().is_some_and(|(channel, at)| {
                            channel == channel_id && at.elapsed() < CONFIRM_WITHIN
                        });
                        match join(&api, &channel_id, confirmed, &window).await {
                            // The old huddle is only left once the new one is open.
                            Ok(Some(huddle)) => {
                                if let Some(old) = current.replace(huddle) {
                                    old.leave().await;
                                    let _ = tx.send(BackendUpdate::HuddleLeft).await;
                                }
                            }
                            Ok(None) => {
                                asked = Some((channel_id, Instant::now()));
                                let _ = tx.send(BackendUpdate::Error(CONFIRM.into())).await;
                                if current.is_none() {
                                    let _ = tx.send(BackendUpdate::HuddleLeft).await;
                                }
                            }
                            Err(e) => {
                                let _ = tx.send(BackendUpdate::Error(format!("Huddle: {e:#}"))).await;
                                if current.is_none() {
                                    let _ = tx.send(BackendUpdate::HuddleLeft).await;
                                }
                            }
                        }
                        continue;
                    }
                    Some(BackendCommand::LeaveHuddle) => {
                        if let Some(old) = current.take() {
                            old.leave().await;
                        }
                        let _ = tx.send(BackendUpdate::HuddleLeft).await;
                        continue;
                    }
                    Some(BackendCommand::ToggleHuddleMic) => "mic",
                    Some(BackendCommand::ToggleHuddleDeafen) => "deafen",
                    Some(BackendCommand::ToggleHuddleCamera) => "camera",
                    Some(_) => continue,
                    None => break,
                };
                if let Some(huddle) = &mut current
                    && let Err(e) = huddle.toggle(toggle).await
                {
                    let _ = tx.send(BackendUpdate::Error(format!("Huddle: {e:#}"))).await;
                }
            }
            event = async {
                match current.as_mut() {
                    Some(huddle) => huddle.next_event().await,
                    None => std::future::pending().await,
                }
            } => match event {
                ChimeEvent::Snapshot(snapshot) => {
                    let _ = tx.send(BackendUpdate::HuddleSnapshot(snapshot)).await;
                }
                ChimeEvent::Error(e) => {
                    let _ = tx.send(BackendUpdate::Error(format!("Huddle: {e}"))).await;
                }
                ChimeEvent::Ended => {
                    if let Some(old) = current.take() {
                        old.leave().await;
                    }
                    let _ = tx.send(BackendUpdate::HuddleLeft).await;
                }
            },
        }
    }
    if let Some(huddle) = current {
        huddle.leave().await;
    }
}

async fn join(
    api: &Api,
    channel_id: &str,
    may_start: bool,
    window: &(impl Fn() -> Result<Command> + Send),
) -> Result<Option<ChimeHuddle>> {
    if api.cfg.cookie.is_none() {
        bail!("il faut être connecté avec la fenêtre Slack (session)");
    }
    // `rooms.join` also starts a huddle: only once confirmed.
    if !may_start && !has_live_huddle(api, channel_id).await? {
        return Ok(None);
    }
    let url = format!("{}/rooms.join", workspace_api(api).await?);
    let token = api.token().await?;
    let body = api
        .run(
            "rooms.join",
            api.http.post(url).form(&[
                ("token", token.as_str()),
                ("channel_id", channel_id),
                ("regions", MEDIA_REGION),
                ("multidevice", "true"),
            ]),
        )
        .await?;
    let (call_id, join) = parse_join(&body)?;
    ChimeHuddle::spawn(window()?, channel_id, &call_id, join)
        .await
        .map(Some)
}

async fn has_live_huddle(api: &Api, channel_id: &str) -> Result<bool> {
    let body = api
        .get(
            "conversations.history",
            &[("channel", channel_id), ("limit", "100")],
        )
        .await?;
    Ok(body["messages"].as_array().into_iter().flatten().any(is_live))
}

/// The root message of a huddle that has not ended.
fn is_live(message: &Value) -> bool {
    let room = &message["room"];
    message["subtype"] == "huddle_thread"
        && room.is_object()
        && room["has_ended"] != true
        && room["date_end"].as_f64().unwrap_or(0.0) <= 0.0
}

/// Client endpoints live under the workspace's own URL. The session is only
/// ever sent to `slack.com`.
async fn workspace_api(api: &Api) -> Result<String> {
    // The local mock of the tests (see `SlackConfig::from_env`).
    if api.cfg.base_url.starts_with("http://127.0.0.1:") {
        return Ok(api.cfg.base_url.clone());
    }
    let auth = api.get("auth.test", &[]).await?;
    workspace_api_of(auth["url"].as_str().unwrap_or_default())
}

fn workspace_api_of(workspace: &str) -> Result<String> {
    let url = Url::parse(workspace).context("workspace URL")?;
    match url.host_str() {
        Some(host) if url.scheme() == "https" && host.ends_with(".slack.com") => {
            Ok(format!("https://{host}/api"))
        }
        _ => bail!("unexpected workspace URL"),
    }
}

/// The call id, and what the Chime SDK needs. `rooms.join`'s reply holds a
/// credential: errors never quote it.
fn parse_join(body: &Value) -> Result<(String, Value)> {
    let chime = &body["call"]["free_willy"];
    let mut meeting = chime["meeting"].clone();
    let attendee = chime["attendee"].clone();
    let signaling = meeting["MediaPlacement"]["SignalingUrl"].as_str();
    let on_chime = signaling
        .and_then(|raw| Url::parse(raw).ok())
        .is_some_and(|url| {
            url.scheme() == "wss" && url.host_str().is_some_and(|h| h.ends_with(".chime.aws"))
        });
    if !on_chime || attendee["JoinToken"].as_str().is_none() {
        bail!("rooms.join n'a pas renvoyé de réunion Chime");
    }
    if meeting["MeetingFeatures"].is_null()
        && let Some(fields) = meeting.as_object_mut()
    {
        fields.remove("MeetingFeatures");
    }
    let call_id = body["call"]["call_id"]
        .as_str()
        .context("rooms.join: no call id")?;
    Ok((
        call_id.to_owned(),
        json!({ "meeting": meeting, "attendee": attendee }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slack_service::SlackConfig;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::Mutex;
    use std::time::Duration;

    fn reply(signaling: &str) -> Value {
        json!({"ok": true, "call": {"call_id": "R1", "free_willy": {
            "meeting": {"MediaPlacement": {"SignalingUrl": signaling}, "MeetingFeatures": null},
            "attendee": {"AttendeeId": "a1", "JoinToken": "secret"},
        }}})
    }

    /// Answers `method` with `reply(method)`, and records the methods called.
    fn mock(reply: fn(&str) -> Value) -> (Arc<Api>, Arc<Mutex<Vec<String>>>) {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let called = Arc::new(Mutex::new(Vec::new()));
        let seen = called.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let seen = seen.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.unwrap());
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        let path = line.split(' ').nth(1).unwrap_or("").to_string();
                        let method = path.trim_start_matches('/').split('?').next().unwrap();
                        let mut len = 0;
                        loop {
                            let mut header = String::new();
                            reader.read_line(&mut header).unwrap();
                            if header.trim().is_empty() {
                                break;
                            }
                            if let Some(v) = header.to_lowercase().strip_prefix("content-length:") {
                                len = v.trim().parse().unwrap();
                            }
                        }
                        reader.read_exact(&mut vec![0; len]).unwrap();
                        seen.lock().unwrap().push(method.to_string());
                        let body = reply(method).to_string();
                        write!(
                            reader.get_mut(),
                            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                            body.len()
                        )
                        .unwrap();
                    }
                });
            }
        });
        let api = Api {
            http: reqwest::Client::new(),
            cfg: SlackConfig {
                token: "test-token".into(),
                cookie: Some("xoxd-test".into()),
                client_id: None,
                base_url,
            },
            oauth: Default::default(),
        };
        (Arc::new(api), called)
    }

    fn live(method: &str) -> Value {
        match method {
            "conversations.history" => json!({"ok": true, "messages": [
                {"subtype": "huddle_thread", "room": {"id": "R1", "date_end": 0}},
            ]}),
            "rooms.join" => reply("wss://signal.m1.ue1.app.chime.aws/control/x"),
            _ => json!({"ok": false, "error": "unknown_method"}),
        }
    }

    #[tokio::test]
    async fn without_a_running_huddle_one_click_only_asks() {
        let (api, called) = mock(|_| json!({"ok": true, "messages": [{"text": "hi"}]}));
        let joined = join(&api, "C1", false, &|| panic!("no window expected"))
            .await
            .unwrap();
        assert!(joined.is_none());
        assert_eq!(*called.lock().unwrap(), ["conversations.history"]);
    }

    /// A shell script stands in for the window.
    #[tokio::test]
    async fn join_reports_the_huddle_then_its_end() {
        let (api, called) = mock(live);
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let (tx, updates) = async_channel::unbounded();
        let task = tokio::spawn(run(api, commands_rx, tx, || {
            let mut shell = Command::new("sh");
            shell.args([
                "-c",
                r#"read join
                case "$join" in *JoinToken*) ;; *) exit 1 ;; esac
                echo '{"type":"state","connected":true,"participants":[]}'
                read cmd
                echo "{\"type\":\"state\",\"connected\":true,\"muted\":true,\"participants\":[]}"
                read cmd"#,
            ]);
            Ok(shell)
        }));
        let next = async || {
            tokio::time::timeout(Duration::from_secs(10), updates.recv())
                .await
                .unwrap()
                .unwrap()
        };
        commands
            .send(BackendCommand::StartOrJoinHuddle { channel_id: "C1".into() })
            .unwrap();
        assert!(matches!(next().await, BackendUpdate::HuddleSnapshot(s) if !s.mic_muted));
        commands.send(BackendCommand::ToggleHuddleMic).unwrap();
        assert!(matches!(next().await, BackendUpdate::HuddleSnapshot(s) if s.mic_muted));
        commands.send(BackendCommand::LeaveHuddle).unwrap();
        assert!(matches!(next().await, BackendUpdate::HuddleLeft));
        drop(commands);
        task.await.unwrap();
        assert_eq!(*called.lock().unwrap(), ["conversations.history", "rooms.join"]);
    }

    #[tokio::test]
    async fn a_second_click_starts_the_huddle() {
        let (api, called) = mock(|method| match method {
            "rooms.join" => reply("wss://signal.m1.ue1.app.chime.aws/control/x"),
            _ => json!({"ok": true, "messages": []}),
        });
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let (tx, updates) = async_channel::unbounded();
        let task = tokio::spawn(run(api, commands_rx, tx, || {
            let mut shell = Command::new("sh");
            shell.args([
                "-c",
                r#"read join; echo '{"type":"state","connected":true,"participants":[]}'; read cmd"#,
            ]);
            Ok(shell)
        }));
        let next = async || {
            tokio::time::timeout(Duration::from_secs(10), updates.recv())
                .await
                .unwrap()
                .unwrap()
        };
        let click = |channel: &str| {
            let channel_id = channel.into();
            commands
                .send(BackendCommand::StartOrJoinHuddle { channel_id })
                .unwrap();
        };
        click("C1");
        assert!(matches!(next().await, BackendUpdate::Error(e) if e == CONFIRM));
        assert!(matches!(next().await, BackendUpdate::HuddleLeft));
        assert_eq!(*called.lock().unwrap(), ["conversations.history"]);
        click("C1");
        assert!(matches!(next().await, BackendUpdate::HuddleSnapshot(_)));
        assert_eq!(*called.lock().unwrap(), ["conversations.history", "rooms.join"]);
        // Asking about another channel keeps the running huddle.
        click("C2");
        assert!(matches!(next().await, BackendUpdate::Error(e) if e == CONFIRM));
        commands.send(BackendCommand::LeaveHuddle).unwrap();
        assert!(matches!(next().await, BackendUpdate::HuddleLeft));
        drop(commands);
        task.await.unwrap();
    }

    #[test]
    fn only_a_chime_meeting_is_handed_to_the_window() {
        let (call, join) = parse_join(&reply("wss://signal.m1.ue1.app.chime.aws/control/x")).unwrap();
        assert_eq!(call, "R1");
        assert!(join["meeting"].get("MeetingFeatures").is_none());
        for bad in [
            "wss://evil.test/control",
            "wss://chime.aws.evil.test/",
            "wss://signal.chime.aws@evil.test/",
            "https://signal.app.chime.aws/",
        ] {
            let error = parse_join(&reply(bad)).unwrap_err().to_string();
            assert!(!error.contains("secret"), "{error}");
        }
    }

    #[test]
    fn a_huddle_is_live_until_slack_says_it_ended() {
        let thread = |room: Value| json!({"subtype": "huddle_thread", "room": room});
        assert!(is_live(&thread(json!({"id": "R1", "date_end": 0}))));
        assert!(!is_live(&thread(json!({"has_ended": true}))));
        assert!(!is_live(&thread(json!({"date_end": 1_700_000_000}))));
        assert!(!is_live(&json!({"text": "hello"})));
    }

    #[test]
    fn the_session_only_goes_to_slack() {
        assert_eq!(
            workspace_api_of("https://acme.slack.com/").unwrap(),
            "https://acme.slack.com/api"
        );
        assert!(workspace_api_of("https://slack.com.evil.test/").is_err());
        assert!(workspace_api_of("http://acme.slack.com/").is_err());
    }
}
