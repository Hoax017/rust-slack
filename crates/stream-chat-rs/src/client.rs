use crate::models::*;
use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use reqwest::Client;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{RwLock, broadcast, watch};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::{debug, info, warn};
use url::Url;
use uuid::Uuid;

const DEFAULT_BASE_URL: &str = "https://chat.stream-io-api.com";
const USER_AGENT: &str = "fast-slack-rust-0.1.0";

#[derive(Debug, Clone)]
pub struct StreamChatConfig {
    pub api_key: String,
    pub user_id: String,
    pub user_token: String,
    pub base_url: String,
}

impl StreamChatConfig {
    pub fn new(
        api_key: impl Into<String>,
        user_id: impl Into<String>,
        user_token: impl Into<String>,
    ) -> Self {
        Self {
            api_key: api_key.into(),
            user_id: user_id.into(),
            user_token: user_token.into(),
            base_url: DEFAULT_BASE_URL.to_string(),
        }
    }

    pub fn ws_base_url(&self) -> String {
        if let Some(rest) = self.base_url.strip_prefix("https://") {
            format!("wss://{rest}")
        } else if let Some(rest) = self.base_url.strip_prefix("http://") {
            format!("ws://{rest}")
        } else {
            self.base_url.clone()
        }
    }
}

#[derive(Clone)]
pub struct StreamChatClient {
    config: Arc<StreamChatConfig>,
    http: Client,
    client_id: Arc<str>,
    connection_id: Arc<RwLock<Option<String>>>,
    events_tx: broadcast::Sender<ChatEvent>,
    shutdown_tx: Arc<watch::Sender<bool>>,
}

impl StreamChatClient {
    pub fn new(config: StreamChatConfig) -> Result<Self> {
        let http = Client::builder()
            .timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(60))
            .build()
            .context("build reqwest client")?;

        let client_id: Arc<str> = format!("{}--{}", config.user_id, Uuid::new_v4()).into();
        let (events_tx, _) = broadcast::channel(512);
        let (shutdown_tx, _) = watch::channel(false);

        Ok(Self {
            config: Arc::new(config),
            http,
            client_id,
            connection_id: Arc::new(RwLock::new(None)),
            events_tx,
            shutdown_tx: Arc::new(shutdown_tx),
        })
    }

    pub fn user_id(&self) -> &str {
        &self.config.user_id
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ChatEvent> {
        self.events_tx.subscribe()
    }

    pub async fn connection_id(&self) -> Option<String> {
        self.connection_id.read().await.clone()
    }

    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
    }

    /// Connect the multiplexed `/api/v2/connect` WebSocket, wait for the initial
    /// `health.check` / `connection_id`, and spawn a background reconnect + keepalive loop.
    pub async fn connect_ws(&self) -> Result<String> {
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<Result<String>>();
        let mut ready_tx = Some(ready_tx);

        let config = Arc::clone(&self.config);
        let client_id = Arc::clone(&self.client_id);
        let conn_id_slot = Arc::clone(&self.connection_id);
        let events_tx = self.events_tx.clone();
        let mut shutdown_rx = self.shutdown_tx.subscribe();

        tokio::spawn(async move {
            let mut backoff_ms = 500u64;

            loop {
                if *shutdown_rx.borrow() {
                    break;
                }

                let ws_url = match build_ws_url(&config) {
                    Ok(u) => u,
                    Err(e) => {
                        if let Some(tx) = ready_tx.take() {
                            let _ = tx.send(Err(e));
                        }
                        break;
                    }
                };

                debug!(user = %config.user_id, "connecting Stream Chat WebSocket");
                let connect_res = connect_async(ws_url.as_str()).await;
                let (ws_stream, _) = match connect_res {
                    Ok(s) => {
                        backoff_ms = 500;
                        s
                    }
                    Err(e) => {
                        warn!(user = %config.user_id, error = %e, "WS connect failed; retrying");
                        if let Some(tx) = ready_tx.take() {
                            let _ = tx.send(Err(anyhow!("WS connect failed: {e}")));
                            break;
                        }
                        tokio::select! {
                            _ = shutdown_rx.changed() => break,
                            _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                        }
                        backoff_ms = (backoff_ms * 2).min(10_000);
                        continue;
                    }
                };

                let (mut sink, mut stream) = ws_stream.split();

                // `/api/v2/connect` authenticates off the first frame within 10s.
                // `products: ["chat"]` is required to receive chat events & unreads.
                let auth_frame = json!({
                    "token": config.user_token,
                    "user_details": { "id": config.user_id },
                    "products": ["chat"],
                });

                if let Err(e) = sink.send(WsMessage::Text(auth_frame.to_string().into())).await {
                    warn!(user = %config.user_id, error = %e, "failed to send WS auth frame");
                    if let Some(tx) = ready_tx.take() {
                        let _ = tx.send(Err(anyhow!("failed to send WS auth frame: {e}")));
                        break;
                    }
                    tokio::select! {
                        _ = shutdown_rx.changed() => break,
                        _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                    }
                    backoff_ms = (backoff_ms * 2).min(10_000);
                    continue;
                }

                let mut ping_interval = tokio::time::interval(Duration::from_secs(20));
                ping_interval.tick().await; // consume immediate tick

                loop {
                    tokio::select! {
                        _ = shutdown_rx.changed() => {
                            let _ = sink.close().await;
                            return;
                        }
                        _ = ping_interval.tick() => {
                            let ping = json!([{
                                "type": "health.check",
                                "client_id": &*client_id,
                            }]);
                            if let Err(e) = sink.send(WsMessage::Text(ping.to_string().into())).await {
                                warn!(user = %config.user_id, error = %e, "WS health.check send failed");
                                break;
                            }
                        }
                        frame = stream.next() => {
                            let Some(frame) = frame else {
                                warn!(user = %config.user_id, "WS stream closed by server");
                                break;
                            };
                            match frame {
                                Ok(WsMessage::Text(txt)) => {
                                    debug!(user = %config.user_id, raw = %txt, "WS text frame");
                                    match serde_json::from_str::<ChatEvent>(&txt) {
                                        Ok(ev) => {
                                            if ev.event_type == "connection.error" {
                                                let msg = ev.extra.get("error")
                                                    .map(|v| v.to_string())
                                                    .unwrap_or_else(|| "connection.error".to_string());
                                                warn!(user = %config.user_id, error = %msg, "Stream Chat WS connection.error");
                                                if let Some(tx) = ready_tx.take() {
                                                    let _ = tx.send(Err(anyhow!("Stream Chat WS auth error: {msg}")));
                                                    return;
                                                }
                                                break;
                                            }
                                            if let Some(cid) = ev.connection_id.as_deref() {
                                                {
                                                    let mut slot = conn_id_slot.write().await;
                                                    if slot.as_deref() != Some(cid) {
                                                        *slot = Some(cid.to_owned());
                                                    }
                                                }
                                                if let Some(tx) = ready_tx.take() {
                                                    info!(user = %config.user_id, connection_id = %cid, "Stream Chat WS connected");
                                                    let _ = tx.send(Ok(cid.to_owned()));
                                                }
                                            }
                                            let _ = events_tx.send(ev);
                                        }
                                        Err(e) => {
                                            debug!(error = %e, raw = %txt, "unparsed WS text frame");
                                        }
                                    }
                                }
                                Ok(WsMessage::Ping(p)) => {
                                    let _ = sink.send(WsMessage::Pong(p)).await;
                                }
                                Ok(WsMessage::Close(_)) => {
                                    warn!(user = %config.user_id, "WS close frame received");
                                    break;
                                }
                                Err(e) => {
                                    warn!(user = %config.user_id, error = %e, "WS read error");
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                }

                // Reconnect backoff
                tokio::select! {
                    _ = shutdown_rx.changed() => break,
                    _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                }
                backoff_ms = (backoff_ms * 2).min(10_000);
            }
        });

        tokio::time::timeout(Duration::from_secs(12), ready_rx)
            .await
            .context("timed out waiting for Stream Chat WS handshake")?
            .context("WS task dropped before handshake")?
    }

    async fn authed_request(
        &self,
        method: reqwest::Method,
        path: &str,
        include_connection_id: bool,
    ) -> reqwest::RequestBuilder {
        let url = format!("{}{}", self.config.base_url, path);
        let mut req = self
            .http
            .request(method, url)
            .query(&[
                ("api_key", self.config.api_key.as_str()),
                ("user_id", self.config.user_id.as_str()),
            ])
            .header("Authorization", &self.config.user_token)
            .header("stream-auth-type", "jwt")
            .header("x-stream-client", USER_AGENT)
            .header("x-client-request-id", Uuid::new_v4().to_string());

        if include_connection_id
            && let Some(cid) = self.connection_id.read().await.as_deref()
        {
            req = req.query(&[("connection_id", cid)]);
        }

        req
    }

    /// Query all channels the user is a member of and watch them over our active WebSocket.
    pub async fn query_channels(
        &self,
        filter_conditions: Value,
        message_limit: u32,
        limit: u32,
    ) -> Result<QueryChannelsResponse> {
        let body = json!({
            "filter_conditions": filter_conditions,
            "sort": [{ "field": "last_message_at", "direction": -1 }],
            "state": true,
            "watch": true,
            "presence": true,
            "limit": limit,
            "message_limit": message_limit,
        });

        let resp = self
            .authed_request(reqwest::Method::POST, "/channels", true)
            .await
            .json(&body)
            .send()
            .await
            .context("POST /channels")?;

        parse_json_response(resp, "query_channels").await
    }

    /// Send a new message (or thread reply when `parent_id` is `Some`).
    pub async fn send_message(
        &self,
        channel_type: &str,
        channel_id: &str,
        text: &str,
        parent_id: Option<&str>,
    ) -> Result<Message> {
        let path = format!("/channels/{channel_type}/{channel_id}/message");
        let mut msg = json!({
            "text": text,
        });
        if let Some(pid) = parent_id {
            msg["parent_id"] = json!(pid);
        }

        let resp = self
            .authed_request(reqwest::Method::POST, &path, false)
            .await
            .json(&json!({ "message": msg }))
            .send()
            .await
            .with_context(|| format!("POST {path}"))?;

        let parsed: SendMessageResponse = parse_json_response(resp, "send_message").await?;
        Ok(parsed.message)
    }

    /// Fetch replies for a thread parent message.
    pub async fn get_replies(&self, parent_message_id: &str, limit: u32) -> Result<Vec<Message>> {
        let path = format!("/messages/{parent_message_id}/replies");
        let resp = self
            .authed_request(reqwest::Method::GET, &path, false)
            .await
            .query(&[("limit", limit.to_string())])
            .send()
            .await
            .with_context(|| format!("GET {path}"))?;

        let parsed: RepliesResponse = parse_json_response(resp, "get_replies").await?;
        Ok(parsed.messages)
    }

    /// Add an emoji reaction to a message.
    pub async fn send_reaction(&self, message_id: &str, reaction_type: &str) -> Result<Value> {
        let path = format!("/messages/{message_id}/reaction");
        let resp = self
            .authed_request(reqwest::Method::POST, &path, false)
            .await
            .json(&json!({
                "reaction": {
                    "type": reaction_type,
                }
            }))
            .send()
            .await
            .with_context(|| format!("POST {path}"))?;

        parse_json_response(resp, "send_reaction").await
    }

    /// Remove an emoji reaction from a message.
    pub async fn delete_reaction(&self, message_id: &str, reaction_type: &str) -> Result<Value> {
        let path = format!("/messages/{message_id}/reaction/{reaction_type}");
        let resp = self
            .authed_request(reqwest::Method::DELETE, &path, false)
            .await
            .send()
            .await
            .with_context(|| format!("DELETE {path}"))?;

        parse_json_response(resp, "delete_reaction").await
    }

    /// Broadcast a channel event (e.g., `typing.start`, `typing.stop`, or custom huddle signals).
    pub async fn send_channel_event(
        &self,
        channel_type: &str,
        channel_id: &str,
        event: Value,
    ) -> Result<Value> {
        let path = format!("/channels/{channel_type}/{channel_id}/event");
        let resp = self
            .authed_request(reqwest::Method::POST, &path, false)
            .await
            .json(&json!({ "event": event }))
            .send()
            .await
            .with_context(|| format!("POST {path}"))?;

        parse_json_response(resp, "send_channel_event").await
    }

    /// Mark a channel as read for the connected user.
    pub async fn mark_read(&self, channel_type: &str, channel_id: &str) -> Result<Value> {
        let path = format!("/channels/{channel_type}/{channel_id}/read");
        let resp = self
            .authed_request(reqwest::Method::POST, &path, false)
            .await
            .json(&json!({}))
            .send()
            .await
            .with_context(|| format!("POST {path}"))?;

        parse_json_response(resp, "mark_read").await
    }

    /// Partially update custom fields on a channel (used for live Canvas sync and active Huddle markers).
    pub async fn update_channel_partial(
        &self,
        channel_type: &str,
        channel_id: &str,
        set_fields: Value,
    ) -> Result<Value> {
        let path = format!("/channels/{channel_type}/{channel_id}");
        let resp = self
            .authed_request(reqwest::Method::PATCH, &path, false)
            .await
            .json(&json!({ "set": set_fields }))
            .send()
            .await
            .with_context(|| format!("PATCH {path}"))?;

        parse_json_response(resp, "update_channel_partial").await
    }
}

fn build_ws_url(config: &StreamChatConfig) -> Result<Url> {
    let mut url = Url::parse(&format!("{}/api/v2/connect", config.ws_base_url()))
        .context("parse Stream Chat WS URL")?;
    url.query_pairs_mut()
        .append_pair("api_key", &config.api_key)
        .append_pair("stream-auth-type", "jwt")
        .append_pair("X-Stream-Client", USER_AGENT);
    Ok(url)
}

async fn parse_json_response<T: serde::de::DeserializeOwned>(
    resp: reqwest::Response,
    op: &str,
) -> Result<T> {
    let status = resp.status();
    let body = resp.text().await.with_context(|| format!("{op}: read body"))?;
    if !status.is_success() {
        bail!("{op} failed ({status}): {body}");
    }
    serde_json::from_str(&body).with_context(|| {
        let end = body.floor_char_boundary(300);
        format!("{op}: decode JSON response: {}", &body[..end])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ws_url_derivation() {
        let mut cfg = StreamChatConfig::new("key123", "alice", "tok");
        assert_eq!(cfg.ws_base_url(), "wss://chat.stream-io-api.com");

        let ws = build_ws_url(&cfg).expect("build wss URL");
        assert_eq!(ws.scheme(), "wss");
        assert_eq!(ws.path(), "/api/v2/connect");
        assert!(ws.query().unwrap().contains("api_key=key123"));

        cfg.base_url = "http://localhost:3000".into();
        assert_eq!(cfg.ws_base_url(), "ws://localhost:3000");
    }
}
