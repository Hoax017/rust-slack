//! Slack counts someone as active while a client holds its real-time socket and
//! reports activity. While "stay active" is on, this does both, and keeps the
//! Mac from sleeping on its own. Sleep asked for (lid, menu) still happens.

use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use url::Url;

/// Under the delay after which Slack marks an idle client away.
const TICKLE: Duration = Duration::from_secs(60);
const PING: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_secs(30);
/// Slack treats a browser-like client as a person's.
const AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36";

/// Who Slack last announced as active on the socket: ourselves, or nobody.
static ACTIVE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// What other people are shown. `users.getPresence` about ourselves keeps
/// answering "away" while Slack announces "active".
/// Set when that announcement changes, for our own dot to follow at once.
pub(super) static CHANGED: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub(super) fn announced_active() -> Option<String> {
    ACTIVE.lock().ok()?.clone()
}

fn announce(who: Option<String>) {
    if let Ok(mut active) = ACTIVE.lock()
        && *active != who
    {
        *active = who;
        CHANGED.notify_one();
    }
}

pub(super) async fn run(api: Arc<Api>) {
    // Only the app, and only its own browser session.
    if crate::mcp::dir().is_none() || !api.cfg.token.starts_with("xoxc") {
        return;
    }
    let mut on = crate::active::switch().subscribe();
    loop {
        if on.wait_for(|on| *on).await.is_err() {
            return;
        }
        // `-i`: no idle sleep. `-w`: ends with the app, however it ends.
        let awake = tokio::process::Command::new("/usr/bin/caffeinate")
            .args(["-i", "-w", &std::process::id().to_string()])
            .kill_on_drop(true)
            .spawn();
        tokio::select! {
            _ = hold(&api) => {}
            _ = on.wait_for(|on| !*on) => {}
        }
        drop(awake);
        announce(None);
    }
}

async fn hold(api: &Api) {
    loop {
        let ended = session(api).await;
        announce(None);
        if let Err(e) = ended {
            tracing::warn!(error = %e, "real-time connection lost");
        }
        tokio::time::sleep(RETRY).await;
    }
}

/// The address the desktop client uses: a plain `rtm.connect` socket is not
/// counted as someone being there.
async fn address(api: &Api) -> Result<Url> {
    let auth = api.get("auth.test", &[]).await?;
    let team = auth["team_id"].as_str().context("no team id")?;
    Ok(Url::parse_with_params(
        "wss://wss-primary.slack.com/",
        [
            ("token", api.token().await?),
            ("gateway_server", format!("{team}-1")),
            ("slack_client", "desktop".into()),
            ("batch_presence_aware", "1".into()),
            ("sync_desync", "1".into()),
            ("flannel", "3".into()),
            ("lazy_channels", "1".into()),
            ("no_query_on_subscribe", "1".into()),
        ],
    )?)
}

async fn session(api: &Api) -> Result<()> {
    let me = api.get("auth.test", &[]).await?["user_id"].clone();
    let mut request = address(api).await?.as_str().into_client_request()?;
    let headers = request.headers_mut();
    if let Some(cookie) = &api.cfg.cookie {
        let mut value = reqwest::header::HeaderValue::from_str(&cookie_header(cookie))
            .context("invalid d cookie")?;
        value.set_sensitive(true);
        headers.insert(reqwest::header::COOKIE, value);
    }
    headers.insert(reqwest::header::ORIGIN, reqwest::header::HeaderValue::from_static("https://app.slack.com"));
    headers.insert(reqwest::header::USER_AGENT, reqwest::header::HeaderValue::from_static(AGENT));
    // The address holds the token: errors never quote it.
    let (socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .map_err(|_| anyhow!("cannot connect"))?;
    let (mut write, mut read) = socket.split();
    let mut ping = tokio::time::interval(PING);
    let mut tickle = tokio::time::interval(TICKLE);
    let mut heard = tokio::time::Instant::now();
    let (mut id, mut ready) = (0u64, false);
    loop {
        id += 1;
        tokio::select! {
            _ = ping.tick() => {
                if heard.elapsed() > PING * 4 {
                    bail!("no answer from Slack");
                }
                write.send(Message::text(json!({"type": "ping", "id": id}).to_string())).await?;
            }
            // Ignored by Slack before its `hello`.
            _ = tickle.tick(), if ready => {
                write.send(Message::text(json!({"type": "tickle", "reason": "polling", "id": id}).to_string())).await?;
            }
            message = read.next() => match message {
                Some(Ok(Message::Close(_))) | None => bail!("closed by Slack"),
                Some(Err(e)) => return Err(e.into()),
                // Events are read and dropped: the app still polls.
                Some(Ok(message)) => {
                    heard = tokio::time::Instant::now();
                    let event: Value = message.to_text().ok()
                        .and_then(|t| serde_json::from_str(t).ok())
                        .unwrap_or_default();
                    // We only subscribed to ourselves.
                    if event["type"] == "presence_change" {
                        let active = event["presence"] == "active";
                        announce(me.as_str().filter(|_| active).map(str::to_string));
                    }
                    let hello = event["type"] == "hello";
                    if hello && !ready {
                        ready = true;
                        write.send(Message::text(json!({"type": "presence_sub", "ids": [&me], "id": id}).to_string())).await?;
                        tickle.reset_immediately();
                    }
                }
            }
        }
    }
}
