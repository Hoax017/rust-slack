use crate::model::*;
use anyhow::Result;
use fast_slack_huddle::{HuddleSession, HuddleSnapshot};
use serde_json::json;
use std::collections::HashMap;
use std::time::Duration;
use stream_chat_rs::{ChatEvent, StreamChatClient, StreamChatConfig, StreamCredentials};
use tokio::sync::mpsc;
use tracing::{error, info, warn};

#[derive(Debug, Clone)]
pub enum BackendCommand {
    Connect {
        user_id: String,
    },
    SelectChannel {
        channel_id: String,
    },
    SendMessage {
        channel_id: String,
        text: String,
        parent_id: Option<String>,
    },
    ToggleReaction {
        channel_id: String,
        message_id: String,
        reaction_type: String,
        currently_reacted: bool,
    },
    SendTyping {
        channel_id: String,
        is_typing: bool,
    },
    LoadThread {
        channel_id: String,
        parent_message_id: String,
    },
    UpdateCanvas {
        channel_id: String,
        canvas: CanvasDoc,
    },
    StartOrJoinHuddle {
        channel_id: String,
    },
    LeaveHuddle,
    ToggleHuddleMic,
    ToggleHuddleDeafen,
    ToggleHuddleCamera,
}

#[derive(Debug, Clone)]
pub enum BackendUpdate {
    Connected {
        user_id: String,
        connection_id: String,
    },
    SyncedState {
        users: HashMap<String, UserProfile>,
        channels: Vec<SlackChannel>,
    },
    MessageReceived {
        channel_id: String,
        message: SlackMessage,
    },
    MessageUpdated {
        channel_id: String,
        message: SlackMessage,
    },
    ThreadRepliesLoaded {
        channel_id: String,
        parent_id: String,
        replies: Vec<SlackMessage>,
    },
    TypingChanged {
        channel_id: String,
        user_id: String,
        is_typing: bool,
    },
    PresenceChanged {
        user_id: String,
        online: bool,
    },
    ChannelCanvasUpdated {
        channel_id: String,
        canvas: CanvasDoc,
    },
    ChannelHuddleUsersUpdated {
        channel_id: String,
        users: Vec<String>,
    },
    HuddleSnapshot(HuddleSnapshot),
    HuddleLeft,
    Error(String),
}

#[derive(Clone)]
pub struct BackendHandle {
    pub cmd_tx: mpsc::UnboundedSender<BackendCommand>,
    pub update_rx: async_channel::Receiver<BackendUpdate>,
}

impl BackendHandle {
    pub fn send(&self, cmd: BackendCommand) {
        let _ = self.cmd_tx.send(cmd);
    }
}

/// Spawn a dedicated multi-threaded Tokio runtime running the Stream Chat WS/REST
/// client and Stream Video SFU Huddle manager, keeping the GPUI main thread 100% non-blocking.
pub fn spawn_backend(initial_user_id: String) -> BackendHandle {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCommand>();
    let (update_tx, update_rx) = async_channel::unbounded::<BackendUpdate>();

    std::thread::Builder::new()
        .name("fast-slack-backend".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("build tokio runtime");

            rt.block_on(async move {
                run_backend_loop(initial_user_id, &mut cmd_rx, update_tx).await;
            });
        })
        .expect("spawn backend thread");

    BackendHandle { cmd_tx, update_rx }
}

async fn run_backend_loop(
    initial_user_id: String,
    cmd_rx: &mut mpsc::UnboundedReceiver<BackendCommand>,
    update_tx: async_channel::Sender<BackendUpdate>,
) {
    let creds = match StreamCredentials::load() {
        Ok(c) => c,
        Err(e) => {
            let _ = update_tx.send(BackendUpdate::Error(format!("{e:#}"))).await;
            return;
        }
    };

    let mut current_user_id = initial_user_id.clone();
    let mut chat_client: Option<StreamChatClient> = None;
    let mut users_cache: HashMap<String, UserProfile> = HashMap::new();
    let mut active_huddle: Option<HuddleSession> = None;
    let (ws_fwd_tx, mut ws_fwd_rx) = mpsc::unbounded_channel::<ChatEvent>();

    // Kick off initial connection
    connect_and_sync(
        &creds,
        &current_user_id,
        &mut chat_client,
        &mut users_cache,
        &ws_fwd_tx,
        &update_tx,
    )
    .await;

    let mut huddle_poll = tokio::time::interval(Duration::from_millis(250));
    huddle_poll.tick().await;

    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else { break };
                match cmd {
                    BackendCommand::Connect { user_id } => {
                        if let Some(h) = active_huddle.take() {
                            let _ = h.leave().await;
                            let _ = update_tx.send(BackendUpdate::HuddleLeft).await;
                        }
                        if let Some(old) = chat_client.take() {
                            old.shutdown();
                        }
                        current_user_id = user_id;
                        connect_and_sync(
                            &creds,
                            &current_user_id,
                            &mut chat_client,
                            &mut users_cache,
                            &ws_fwd_tx,
                            &update_tx,
                        )
                        .await;
                    }
                    BackendCommand::SelectChannel { channel_id } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            tokio::spawn(async move {
                                let _ = client.mark_read("messaging", &channel_id).await;
                            });
                        }
                    }
                    BackendCommand::SendMessage { channel_id, text, parent_id } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            let tx = update_tx.clone();
                            tokio::spawn(async move {
                                if let Err(e) = client
                                    .send_message("messaging", &channel_id, &text, parent_id.as_deref())
                                    .await
                                {
                                    warn!(error = %e, "send_message failed");
                                    let _ = tx.send(BackendUpdate::Error(format!("Send failed: {e}"))).await;
                                }
                            });
                        }
                    }
                    BackendCommand::ToggleReaction { channel_id: _, message_id, reaction_type, currently_reacted } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            tokio::spawn(async move {
                                let res = if currently_reacted {
                                    client.delete_reaction(&message_id, &reaction_type).await
                                } else {
                                    client.send_reaction(&message_id, &reaction_type).await
                                };
                                if let Err(e) = res {
                                    warn!(error = %e, "toggle reaction failed");
                                }
                            });
                        }
                    }
                    BackendCommand::SendTyping { channel_id, is_typing } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            let ev_type = if is_typing { "typing.start" } else { "typing.stop" };
                            tokio::spawn(async move {
                                let _ = client
                                    .send_channel_event("messaging", &channel_id, json!({ "type": ev_type }))
                                    .await;
                            });
                        }
                    }
                    BackendCommand::LoadThread { channel_id, parent_message_id } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            let tx = update_tx.clone();
                            let uid = current_user_id.clone();
                            let users = users_cache.clone();
                            tokio::spawn(async move {
                                match client.get_replies(&parent_message_id, 50).await {
                                    Ok(msgs) => {
                                        let replies = msgs
                                            .iter()
                                            .map(|m| SlackMessage::from_stream(m, &channel_id, &uid, &users))
                                            .collect();
                                        let _ = tx
                                            .send(BackendUpdate::ThreadRepliesLoaded {
                                                channel_id,
                                                parent_id: parent_message_id,
                                                replies,
                                            })
                                            .await;
                                    }
                                    Err(e) => {
                                        warn!(error = %e, "get_replies failed");
                                    }
                                }
                            });
                        }
                    }
                    BackendCommand::UpdateCanvas { channel_id, canvas } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            let tx = update_tx.clone();
                            tokio::spawn(async move {
                                if let Err(e) = client
                                    .update_channel_partial(
                                        "messaging",
                                        &channel_id,
                                        json!({ "canvas": canvas }),
                                    )
                                    .await
                                {
                                    warn!(error = %e, "update canvas failed");
                                    let _ = tx.send(BackendUpdate::Error(format!("Canvas sync failed: {e}"))).await;
                                }
                            });
                        }
                    }
                    BackendCommand::StartOrJoinHuddle { channel_id } => {
                        if let Some(old) = active_huddle.take() {
                            let old_ch = old.channel_id().to_string();
                            let _ = old.leave().await;
                            announce_huddle_state(&chat_client, &old_ch, vec![]).await;
                        }
                        match HuddleSession::join(&creds, &current_user_id, &channel_id, true).await {
                            Ok(session) => {
                                let snap = session.snapshot().await;
                                let uids: Vec<String> = snap.participants.iter().map(|p| p.user_id.clone()).collect();
                                announce_huddle_state(&chat_client, &channel_id, uids).await;
                                let _ = update_tx.send(BackendUpdate::HuddleSnapshot(snap)).await;
                                active_huddle = Some(session);
                            }
                            Err(e) => {
                                error!(error = %e, "failed to join Stream Video Huddle");
                                let _ = update_tx.send(BackendUpdate::Error(format!("Huddle failed: {e:#}"))).await;
                            }
                        }
                    }
                    BackendCommand::LeaveHuddle => {
                        if let Some(h) = active_huddle.take() {
                            let ch = h.channel_id().to_string();
                            let remaining: Vec<String> = h
                                .snapshot()
                                .await
                                .participants
                                .into_iter()
                                .filter(|p| !p.is_local)
                                .map(|p| p.user_id)
                                .collect();
                            if let Err(e) = h.leave().await {
                                warn!(error = %e, "leave huddle error");
                            }
                            announce_huddle_state(&chat_client, &ch, remaining).await;
                            let _ = update_tx.send(BackendUpdate::HuddleLeft).await;
                        }
                    }
                    BackendCommand::ToggleHuddleMic => {
                        if let Some(h) = &active_huddle {
                            h.toggle_mic_muted();
                            let _ = update_tx.send(BackendUpdate::HuddleSnapshot(h.snapshot().await)).await;
                        }
                    }
                    BackendCommand::ToggleHuddleDeafen => {
                        if let Some(h) = &active_huddle {
                            h.toggle_deafened();
                            let _ = update_tx.send(BackendUpdate::HuddleSnapshot(h.snapshot().await)).await;
                        }
                    }
                    BackendCommand::ToggleHuddleCamera => {
                        if let Some(h) = &active_huddle {
                            h.toggle_camera();
                            let _ = update_tx.send(BackendUpdate::HuddleSnapshot(h.snapshot().await)).await;
                        }
                    }
                }
            }
            maybe_ev = ws_fwd_rx.recv() => {
                let Some(ev) = maybe_ev else { continue };
                handle_ws_event(ev, &current_user_id, &mut users_cache, &update_tx).await;
            }
            _ = huddle_poll.tick(), if active_huddle.is_some() => {
                if let Some(h) = &active_huddle {
                    let _ = update_tx.send(BackendUpdate::HuddleSnapshot(h.snapshot().await)).await;
                }
            }
        }
    }

    if let Some(h) = active_huddle {
        let _ = h.leave().await;
    }
    if let Some(c) = chat_client {
        c.shutdown();
    }
}

async fn announce_huddle_state(
    chat_client: &Option<StreamChatClient>,
    channel_id: &str,
    users: Vec<String>,
) {
    if let Some(client) = chat_client {
        let _ = client
            .update_channel_partial(
                "messaging",
                channel_id,
                json!({ "active_huddle_users": users }),
            )
            .await;
    }
}

async fn connect_and_sync(
    creds: &StreamCredentials,
    user_id: &str,
    chat_client: &mut Option<StreamChatClient>,
    users_cache: &mut HashMap<String, UserProfile>,
    ws_fwd_tx: &mpsc::UnboundedSender<ChatEvent>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) {
    let token = match creds.mint_user_token(user_id) {
        Ok(t) => t,
        Err(e) => {
            let _ = update_tx.send(BackendUpdate::Error(format!("Token error: {e}"))).await;
            return;
        }
    };

    let client = match StreamChatClient::new(StreamChatConfig::new(&creds.api_key, user_id, token)) {
        Ok(c) => c,
        Err(e) => {
            let _ = update_tx.send(BackendUpdate::Error(format!("Client init error: {e}"))).await;
            return;
        }
    };

    let mut rx = client.subscribe();
    let fwd = ws_fwd_tx.clone();
    tokio::spawn(async move {
        while let Ok(ev) = rx.recv().await {
            if fwd.send(ev).is_err() {
                break;
            }
        }
    });

    match client.connect_ws().await {
        Ok(conn_id) => {
            info!(user = %user_id, conn = %conn_id, "backend connected to Stream Chat");
            let _ = update_tx
                .send(BackendUpdate::Connected {
                    user_id: user_id.to_string(),
                    connection_id: conn_id,
                })
                .await;
        }
        Err(e) => {
            let _ = update_tx
                .send(BackendUpdate::Error(format!("WS connect error: {e:#}")))
                .await;
            return;
        }
    }

    match sync_initial_channels(&client, user_id, users_cache).await {
        Ok(channels) => {
            let _ = update_tx
                .send(BackendUpdate::SyncedState {
                    users: users_cache.clone(),
                    channels,
                })
                .await;
        }
        Err(e) => {
            let _ = update_tx
                .send(BackendUpdate::Error(format!("Channel sync error: {e:#}")))
                .await;
        }
    }

    *chat_client = Some(client);
}

async fn sync_initial_channels(
    client: &StreamChatClient,
    user_id: &str,
    users_cache: &mut HashMap<String, UserProfile>,
) -> Result<Vec<SlackChannel>> {
    let resp = client
        .query_channels(json!({ "members": { "$in": [user_id] } }), 50, 30)
        .await?;

    for ch in &resp.channels {
        for m in &ch.members {
            if let Some(u) = &m.user {
                users_cache.insert(u.id.clone(), UserProfile::from_stream(u));
            }
        }
        for msg in &ch.messages {
            if let Some(u) = &msg.user {
                users_cache.insert(u.id.clone(), UserProfile::from_stream(u));
            }
        }
    }

    let mut channels: Vec<SlackChannel> = resp
        .channels
        .iter()
        .map(|c| SlackChannel::from_stream(c, user_id, users_cache))
        .collect();
    channels.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(channels)
}

async fn handle_ws_event(
    ev: ChatEvent,
    current_user_id: &str,
    users_cache: &mut HashMap<String, UserProfile>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) {
    if let Some(u) = &ev.user {
        users_cache.insert(u.id.clone(), UserProfile::from_stream(u));
    }

    let channel_id = ev
        .channel_id
        .clone()
        .or_else(|| {
            ev.cid
                .as_deref()
                .and_then(|c| c.split_once(':').map(|(_, id)| id.to_string()))
        })
        .unwrap_or_default();

    match ev.event_type.as_str() {
        "message.new" | "notification.message_new" => {
            if let Some(msg) = &ev.message {
                if let Some(u) = &msg.user {
                    users_cache.insert(u.id.clone(), UserProfile::from_stream(u));
                }
                let slack_msg =
                    SlackMessage::from_stream(msg, &channel_id, current_user_id, users_cache);
                let _ = update_tx
                    .send(BackendUpdate::MessageReceived {
                        channel_id,
                        message: slack_msg,
                    })
                    .await;
            }
        }
        "message.updated" | "reaction.new" | "reaction.deleted" | "reaction.updated" => {
            if let Some(msg) = &ev.message {
                let slack_msg =
                    SlackMessage::from_stream(msg, &channel_id, current_user_id, users_cache);
                let _ = update_tx
                    .send(BackendUpdate::MessageUpdated {
                        channel_id,
                        message: slack_msg,
                    })
                    .await;
            }
        }
        "typing.start" | "typing.stop" => {
            if let Some(u) = &ev.user
                && u.id != current_user_id
            {
                let _ = update_tx
                    .send(BackendUpdate::TypingChanged {
                        channel_id,
                        user_id: u.id.clone(),
                        is_typing: ev.event_type == "typing.start",
                    })
                    .await;
            }
        }
        "user.presence.changed" => {
            if let Some(u) = &ev.user {
                let _ = update_tx
                    .send(BackendUpdate::PresenceChanged {
                        user_id: u.id.clone(),
                        online: u.online,
                    })
                    .await;
            }
        }
        "channel.updated" => {
            if let Some(ch) = &ev.channel {
                let cid = if channel_id.is_empty() {
                    ch.id.clone()
                } else {
                    channel_id
                };
                if let Some(canvas) = ch.custom_value("canvas").and_then(CanvasDoc::from_json) {
                    let _ = update_tx
                        .send(BackendUpdate::ChannelCanvasUpdated {
                            channel_id: cid.clone(),
                            canvas,
                        })
                        .await;
                }
                if let Some(arr) = ch
                    .custom_value("active_huddle_users")
                    .and_then(|v| v.as_array())
                {
                    let users = arr
                        .iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect();
                    let _ = update_tx
                        .send(BackendUpdate::ChannelHuddleUsersUpdated {
                            channel_id: cid,
                            users,
                        })
                        .await;
                }
            }
        }
        _ => {}
    }
}
