//! Runs the tool calls of the MCP server (see `crate::mcp`), while switched on.

use super::*;
use std::os::unix::fs::PermissionsExt;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

struct Server {
    api: Arc<Api>,
    session: Arc<Session>,
    channels: Vec<SlackChannel>,
    tx: async_channel::Sender<BackendUpdate>,
}

pub(super) async fn serve(
    api: Arc<Api>,
    session: Arc<Session>,
    channels: Vec<SlackChannel>,
    tx: async_channel::Sender<BackendUpdate>,
) {
    let Some(dir) = crate::mcp::dir() else { return };
    let path = crate::mcp::socket_path(dir);
    let server = Arc::new(Server { api, session, channels, tx });
    let mut on = crate::mcp::switch().subscribe();
    loop {
        if on.wait_for(|on| *on).await.is_err() {
            return;
        }
        let listener = match listen(&path).await {
            Ok(listener) => listener,
            Err(e) => {
                tracing::warn!(error = %e, "MCP server unavailable");
                let _ = on.changed().await;
                continue;
            }
        };
        loop {
            tokio::select! {
                Ok((stream, _)) = listener.accept() => {
                    tokio::spawn(connection(server.clone(), stream));
                }
                changed = on.wait_for(|on| !*on) => {
                    if changed.is_err() {
                        return;
                    }
                    break;
                }
            }
        }
        drop(listener);
        let _ = std::fs::remove_file(&path);
    }
}

/// Only for this macOS user. Another running app keeps its socket.
async fn listen(path: &std::path::Path) -> Result<UnixListener> {
    if UnixStream::connect(path).await.is_ok() {
        bail!("another Fast Slack already serves");
    }
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

async fn connection(server: Arc<Server>, stream: UnixStream) {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let request: Value = serde_json::from_str(&line).unwrap_or_default();
        let done = if crate::mcp::enabled() {
            server
                .call(request["name"].as_str().unwrap_or_default(), &request["arguments"])
                .await
        } else {
            Err(anyhow!("Le serveur MCP est désactivé."))
        };
        let reply = match done {
            Ok(value) => json!({"ok": value.to_string()}),
            Err(e) => json!({"error": format!("{e:#}")}),
        };
        if write.write_all(format!("{reply}\n").as_bytes()).await.is_err() {
            return;
        }
    }
}

fn arg<'a>(args: &'a Value, name: &str) -> Result<&'a str> {
    args[name]
        .as_str()
        .filter(|v| !v.is_empty())
        .with_context(|| format!("missing argument: {name}"))
}

/// What a file of a message is, without its content.
fn file(f: &Value) -> Value {
    let kind = match f["subtype"].as_str() {
        Some("slack_audio") => "voice message",
        Some("slack_video") => "video clip",
        _ => f["mimetype"].as_str().unwrap_or("file"),
    };
    let mut out = json!({"name": f["name"], "type": kind, "link": f["permalink"]});
    if let Some(ms) = f["duration_ms"].as_u64() {
        out["seconds"] = json!(ms / 1000);
    }
    if let Some(said) = f["transcription"]["preview"]["content"].as_str() {
        out["transcript"] = json!(said);
    }
    out
}

fn limit(args: &Value) -> String {
    args["limit"].as_u64().unwrap_or(20).clamp(1, 100).to_string()
}

impl Server {
    /// An id, or a name that only one conversation has: never a guess.
    fn channel(&self, args: &Value) -> Result<String> {
        let asked = arg(args, "channel")?;
        if let Some(found) = self.channels.iter().find(|c| c.id == asked) {
            return Ok(found.id.clone());
        }
        let name = asked.trim_start_matches(['#', '@']).to_lowercase();
        let found: Vec<&SlackChannel> = self
            .channels
            .iter()
            .filter(|c| c.name.to_lowercase() == name)
            .collect();
        match found.as_slice() {
            [one] => Ok(one.id.clone()),
            [] => bail!("no conversation named {asked}; see list_conversations"),
            many => bail!(
                "several conversations are named {asked}, use an id: {}",
                many.iter().map(|c| c.id.as_str()).collect::<Vec<_>>().join(", ")
            ),
        }
    }

    fn name_of(&self, id: &str) -> String {
        self.session
            .users
            .get(id)
            .map_or_else(|| id.to_string(), |u| u.name.clone())
    }

    fn conversation(&self, c: &SlackChannel) -> Value {
        let kind = match c.kind {
            ChannelKind::Dm => "direct message",
            _ => "channel",
        };
        json!({"id": c.id, "name": c.name, "kind": kind})
    }

    fn message(&self, m: &Value) -> Value {
        let mut text = m["text"].as_str().unwrap_or_default().to_string();
        for (id, user) in &self.session.users {
            let mention = format!("<@{id}>");
            if text.contains(&mention) {
                text = text.replace(&mention, &format!("@{}", user.name));
            }
        }
        let author = m["user"].as_str().map(|id| self.name_of(id));
        let mut out = json!({
            "ts": m["ts"],
            "author": author.or_else(|| m["username"].as_str().map(str::to_string)),
            "text": text,
        });
        for (from, to) in [("thread_ts", "thread_ts"), ("reply_count", "replies")] {
            if !m[from].is_null() {
                out[to] = m[from].clone();
            }
        }
        // Without these, a voice message or a file reads as an empty message.
        let files: Vec<Value> = m["files"].as_array().into_iter().flatten().map(file).collect();
        if !files.is_empty() {
            out["files"] = files.into();
        }
        out
    }

    fn encoded(&self, text: &str) -> String {
        rich_links(&link_mentions(&escape(text), &self.session.users))
    }

    async fn call(&self, name: &str, args: &Value) -> Result<Value> {
        let api = &self.api;
        Ok(match name {
            "list_conversations" => {
                let query = args["query"].as_str().unwrap_or_default().to_lowercase();
                self.channels
                    .iter()
                    .filter(|c| c.name.to_lowercase().contains(&query))
                    .take(200)
                    .map(|c| self.conversation(c))
                    .collect()
            }
            "search_users" => {
                let query = arg(args, "query")?.to_lowercase();
                self.session
                    .users
                    .values()
                    .filter(|u| {
                        u.name.to_lowercase().contains(&query)
                            || u.handle.to_lowercase().contains(&query)
                    })
                    .take(50)
                    .map(|u| json!({"id": u.id, "name": u.name, "handle": u.handle, "title": u.title}))
                    .collect()
            }
            "read_messages" | "read_thread" => {
                let (channel, limit) = (self.channel(args)?, limit(args));
                let body = if name == "read_thread" {
                    let ts = arg(args, "thread_ts")?;
                    api.get("conversations.replies", &[("channel", &channel), ("ts", ts), ("limit", "100")])
                        .await?
                } else {
                    api.get("conversations.history", &[("channel", &channel), ("limit", &limit)])
                        .await?
                };
                let mut messages: Vec<Value> = body["messages"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|m| self.message(m))
                    .collect();
                // Slack lists history newest first.
                if name == "read_messages" {
                    messages.reverse();
                }
                json!({"channel_id": channel, "messages": messages})
            }
            "search_messages" => {
                let (query, count) = (arg(args, "query")?, limit(args));
                let body = api
                    .get("search.messages", &[("query", query), ("sort", "timestamp"), ("count", &count)])
                    .await?;
                body["messages"]["matches"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|m| {
                        let mut out = self.message(m);
                        out["channel_id"] = m["channel"]["id"].clone();
                        out["channel"] = m["channel"]["name"].clone();
                        out
                    })
                    .collect()
            }
            "unread_conversations" => {
                let body = api.post_form("client.counts", &[]).await?;
                ["channels", "ims", "mpims"]
                    .iter()
                    .flat_map(|key| body[*key].as_array().into_iter().flatten())
                    .filter(|c| c["has_unreads"] == true)
                    .filter_map(|c| {
                        let id = c["id"].as_str()?;
                        let channel = self.channels.iter().find(|k| k.id == id)?;
                        let mut out = self.conversation(channel);
                        out["mentions"] = c["mention_count"].clone();
                        Some(out)
                    })
                    .collect()
            }
            "send_message" => {
                let channel = self.channel(args)?;
                let mut body = json!({"channel": channel, "text": self.encoded(arg(args, "text")?)});
                if let Some(parent) = args["thread_ts"].as_str().filter(|v| !v.is_empty()) {
                    body["thread_ts"] = json!(parent);
                }
                let sent = api.post("chat.postMessage", body).await?;
                if let Some(message) = parse_message(&sent["message"], &channel, &self.session) {
                    let _ = self
                        .tx
                        .send(BackendUpdate::MessageReceived { channel_id: channel.clone(), message })
                        .await;
                }
                json!({"sent": true, "channel_id": channel, "ts": sent["ts"]})
            }
            "schedule_message" => {
                let channel = self.channel(args)?;
                let at = DateTime::parse_from_rfc3339(arg(args, "post_at")?)
                    .context("post_at is not RFC 3339")?
                    .timestamp();
                let body = json!({"channel": channel, "text": self.encoded(arg(args, "text")?), "post_at": at});
                let done = api.post("chat.scheduleMessage", body).await?;
                json!({"scheduled": true, "channel_id": channel, "id": done["scheduled_message_id"]})
            }
            "edit_message" => {
                let channel = self.channel(args)?;
                let body = json!({"channel": channel, "ts": arg(args, "ts")?, "text": self.encoded(arg(args, "text")?)});
                api.post("chat.update", body).await?;
                json!({"edited": true})
            }
            "delete_message" => {
                let body = json!({"channel": self.channel(args)?, "ts": arg(args, "ts")?});
                api.post("chat.delete", body).await?;
                json!({"deleted": true})
            }
            "react" => {
                let body = json!({
                    "channel": self.channel(args)?,
                    "timestamp": arg(args, "ts")?,
                    "name": arg(args, "emoji")?.trim_matches(':'),
                });
                let method = if args["remove"] == true { "reactions.remove" } else { "reactions.add" };
                api.post(method, body).await?;
                json!({"done": true})
            }
            "mark_read" => {
                let body = json!({"channel": self.channel(args)?, "ts": arg(args, "ts")?});
                api.post("conversations.mark", body).await?;
                json!({"done": true})
            }
            "set_status" => {
                let emoji = args["emoji"].as_str().unwrap_or_default().trim_matches(':');
                let minutes = args["minutes"].as_i64().unwrap_or(0);
                let until = if minutes > 0 { chrono::Utc::now().timestamp() + minutes * 60 } else { 0 };
                let profile = json!({
                    "status_text": args["text"].as_str().context("missing argument: text")?,
                    "status_emoji": if emoji.is_empty() { String::new() } else { format!(":{emoji}:") },
                    "status_expiration": until,
                });
                api.post("users.profile.set", json!({"profile": profile})).await?;
                json!({"done": true})
            }
            "pause_notifications" => {
                let minutes = args["minutes"].as_u64().context("missing argument: minutes")?;
                if minutes == 0 {
                    api.post_form("dnd.endSnooze", &[]).await?;
                } else {
                    api.post_form("dnd.setSnooze", &[("num_minutes", minutes.to_string())]).await?;
                }
                json!({"done": true})
            }
            "my_presence" => {
                let said = api.get("users.getPresence", &[]).await?;
                json!({
                    // What the real-time socket announced: what others see.
                    "announced_active": super::keep_active::announced_active().is_some(),
                    // Slack's answer about ourselves, which lags or disagrees.
                    "get_presence": said["presence"],
                    "manual_away": said["manual_away"],
                    "connections": said["connection_count"],
                    "stay_active_enabled": crate::active::enabled(),
                })
            }
            "open_conversation" => {
                let channel = self.channel(args)?;
                let _ = self.tx.send(BackendUpdate::OpenConversation(channel)).await;
                json!({"done": true})
            }
            other => bail!("unknown tool: {other}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(id: &str, name: &str) -> SlackChannel {
        parse_channel(&json!({"id": id, "name": name, "is_member": true}), "U1", &HashMap::new())
            .expect("a channel")
    }

    #[test]
    fn a_voice_message_is_described() {
        let described = file(&json!({
            "name": "audio_message.m4a", "subtype": "slack_audio", "duration_ms": 17400,
            "permalink": "https://example.slack.com/files/x",
            "transcription": {"preview": {"content": "bonjour"}},
        }));
        assert_eq!(described["type"], "voice message");
        assert_eq!(described["seconds"], 17);
        assert_eq!(described["transcript"], "bonjour");
    }

    #[tokio::test]
    async fn never_guesses_between_two_conversations() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let (tx, _rx) = async_channel::unbounded();
        let server = Server {
            api: Arc::new(Api {
                http: reqwest::Client::new(),
                cfg: SlackConfig {
                    token: "t".into(),
                    cookie: None,
                    client_id: None,
                    base_url: "http://127.0.0.1:1".into(),
                },
                oauth: Default::default(),
            }),
            session: Arc::new(Session {
                me: "U1".into(),
                users: Default::default(),
                photos: Default::default(),
                photos_requested: Default::default(),
                custom_emojis: Default::default(),
            }),
            channels: vec![channel("C1", "lab"), channel("C2", "lab"), channel("C3", "tech")],
            tx,
        };
        assert_eq!(server.channel(&json!({"channel": "#tech"})).unwrap(), "C3");
        assert_eq!(server.channel(&json!({"channel": "C2"})).unwrap(), "C2");
        assert!(server.channel(&json!({"channel": "lab"})).unwrap_err().to_string().contains("C1, C2"));
        assert!(server.channel(&json!({"channel": "none"})).is_err());
    }
}
