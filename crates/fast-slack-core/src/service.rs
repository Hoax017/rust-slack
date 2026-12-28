use crate::model::*;
use anyhow::Result;
use fast_slack_huddle::{HuddleSession, HuddleSnapshot};
use serde_json::json;
use std::collections::HashMap;
use std::time::Duration;
use stream_chat_rs::{ChatEvent, StreamChatClient, StreamChatConfig, StreamCredentials};
use tokio::sync::mpsc;
use tracing::{error, info, warn};

/// One message found in a conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub channel_id: String,
    pub channel_name: String,
    pub author: String,
    pub user_id: String,
    /// What was written, without the attached files' lines.
    pub text: String,
    pub clip: Option<crate::model::AudioClip>,
    /// What is said in the clip, when Slack transcribed it.
    pub transcript: Option<String>,
    pub ts: String,
    /// The message the thread hangs from, for a reply.
    pub parent: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    Files,
    Bookmarks,
    Saved,
    Drafts,
}

#[derive(Debug, Clone)]
pub enum PanelTarget {
    Url(String),
    Channel(String),
    User(String),
}

#[derive(Debug, Clone)]
pub struct PanelRow {
    pub title: String,
    pub detail: String,
    pub target: Option<PanelTarget>,
}

/// A sidebar section a conversation can be filed in.
#[derive(Debug, Clone)]
pub struct SectionInfo {
    pub id: String,
    /// Rank in the sidebar, as in [`SlackChannel::section`].
    pub position: usize,
    pub name: String,
    /// Title shown in the sidebar.
    pub label: String,
    /// Emoji name without colons, possibly empty.
    pub emoji: String,
    /// The favorites section.
    pub stars: bool,
}

/// Where a conversation filed at `(position, label)` in `old` sits in `new`.
pub fn remap_section(
    old: &[SectionInfo],
    new: &[SectionInfo],
    section: &(usize, String),
) -> Option<(usize, String)> {
    let was = old
        .iter()
        .find(|s| !s.stars && s.position == section.0 && s.label == section.1)?;
    let now = new.iter().find(|s| s.id == was.id)?;
    Some((now.position, now.label.clone()))
}

/// What Slack knows of one conversation's notifications.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChannelPref {
    /// Raw `desktop` value.
    pub level: Option<String>,
    pub muted: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NotifyPrefs {
    /// Raw workspace-wide desktop value.
    pub global: Option<String>,
    pub channels: HashMap<String, ChannelPref>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyLevel {
    All,
    Mentions,
    Muted,
}

impl NotifyPrefs {
    pub fn muted(&self, channel_id: &str) -> bool {
        self.channels.get(channel_id).is_some_and(|c| c.muted)
    }

    /// The choice in force, when it can be told.
    pub fn level(&self, channel_id: &str) -> Option<NotifyLevel> {
        if self.muted(channel_id) {
            return Some(NotifyLevel::Muted);
        }
        let own = self
            .channels
            .get(channel_id)
            .and_then(|c| c.level.as_deref())
            .filter(|l| *l != "default");
        match own.or(self.global.as_deref())? {
            "everything" => Some(NotifyLevel::All),
            "mentions" | "mentions_dms" => Some(NotifyLevel::Mentions),
            _ => None,
        }
    }
}

/// Secondary actions, only meaningful against Slack.
#[derive(Debug, Clone)]
pub enum Action {
    /// What the "Répertoires" page asks for.
    Directory(crate::directory::DirectoryRequest),
    Threads(crate::threads::ThreadsAction),
    /// Read the "Activité" list again now.
    RefreshActivity,
    Panel {
        kind: PanelKind,
        channel_id: String,
    },
    /// The "Listes de tâches" view.
    Saved(crate::saved::SavedAction),
    /// Open the conversation's canvas.
    Canvas {
        channel_id: String,
    },
    /// What the "Fichiers" view asks for.
    Files(crate::file_hub::FilesRequest),
    Star {
        channel_id: String,
        starred: bool,
    },
    Notify {
        channel_id: String,
        name: &'static str,
        value: &'static str,
        label: &'static str,
        /// Also take the conversation off mute.
        unmute: bool,
    },
    /// Read the notification preferences.
    Prefs,
    Leave {
        channel_id: String,
    },
    /// Close a DM or group DM.
    Close {
        channel_id: String,
    },
    Save {
        channel_id: String,
        message_id: String,
    },
    /// Take a link's card off one of one's own messages.
    RemovePreview {
        channel_id: String,
        message_id: String,
        attachment: u64,
    },
    Edit {
        channel_id: String,
        message_id: String,
        text: String,
    },
    Bookmark {
        channel_id: String,
        url: String,
    },
    Unbookmark {
        channel_id: String,
        url: String,
    },
    OpenDm {
        user_id: String,
    },
    /// Past huddles of these conversations.
    Calls {
        channel_ids: Vec<String>,
    },
    CreateChannel {
        name: String,
        private: bool,
    },
    /// Drafts, scheduled and sent messages.
    Outbox(crate::outbox::OutboxAction),
    /// The avatar menu: status, presence, notification pause.
    Own(crate::own::OwnAction),
    /// Save attached files, as (name, address), into the Downloads folder.
    DownloadFiles {
        files: Vec<(String, String)>,
    },
    /// Download a full-size picture into the temporary cache.
    Image {
        url: String,
    },
    /// Save one attached file into the Downloads folder, to show it there.
    RevealDownload {
        name: String,
        url: String,
    },
    /// Download an audio clip to play it.
    /// Downloads a video to play it.
    Video {
        url: String,
    },
    Audio {
        url: String,
    },
    /// Refile a conversation. `from` and `to` are custom section ids.
    Move {
        channel_id: String,
        from: Option<String>,
        to: Option<String>,
        /// Add to or take off the favorites.
        star: Option<bool>,
    },
    NewSection {
        name: String,
        channel_id: String,
        from: Option<String>,
        /// Take it off the favorites.
        unstar: bool,
    },
}

/// Read state of one conversation, from `client.counts`.
#[derive(Debug, Clone, PartialEq)]
pub struct Unread {
    pub channel_id: String,
    /// See [`SlackChannel::unread_count`].
    pub unread: u32,
    pub mentions: u32,
    /// Time of the last message.
    pub latest: f64,
}

/// Last message of a direct conversation, for its row in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct DmPreview {
    pub user_id: String,
    pub author_name: String,
    pub text: String,
    pub ts: f64,
}

#[derive(Debug, Clone)]
pub enum BackendCommand {
    Action(Action),
    /// Photos to download, by their key.
    LoadFaces {
        ids: Vec<String>,
    },
    /// The rows of the direct message list on screen that miss something:
    /// (conversation, time of its last message), and the people across them.
    /// What is left unsent in a conversation; empty once there is nothing.
    SaveDraft {
        channel_id: String,
        text: String,
    },
    /// How Slack would preview a link being written.
    UnfurlLink {
        channel_id: String,
        url: String,
    },
    /// Previews taken off the next message written here: all, or these links'.
    NoPreview {
        channel_id: String,
        urls: Vec<String>,
        all: bool,
    },
    /// Ask once who of these people is online.
    LoadPresence {
        ids: Vec<String>,
    },
    DmVisible {
        previews: Vec<(String, f64)>,
        peers: Vec<String>,
    },
    Connect {
        user_id: String,
    },
    SelectChannel {
        channel_id: String,
    },
    /// Show the messages around `ts` instead of the latest ones.
    SelectChannelAt {
        channel_id: String,
        ts: String,
    },
    /// The user has seen the conversation up to the message `ts`.
    MarkRead {
        channel_id: String,
        ts: String,
    },
    SendMessage {
        channel_id: String,
        text: String,
        parent_id: Option<String>,
    },
    UploadFile {
        channel_id: String,
        path: std::path::PathBuf,
    },
    /// Share several files as one message, with `comment` as its text.
    UploadFiles {
        channel_id: String,
        paths: Vec<std::path::PathBuf>,
        comment: String,
    },
    DeleteMessage {
        channel_id: String,
        message_id: String,
    },
    ScheduleMessage {
        channel_id: String,
        text: String,
        /// Unix time, in seconds.
        post_at: i64,
    },
    SearchChannel {
        channel_id: String,
        query: String,
        /// Newest first rather than most relevant.
        recent: bool,
    },
    /// Download the images of these custom emojis.
    LoadEmojis {
        names: Vec<String>,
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

/// One huddle, as its root message describes it. Times are Unix seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct CallEntry {
    pub channel_id: String,
    /// Of the root message.
    pub ts: String,
    pub start: i64,
    /// Zero when unknown.
    pub end: i64,
    pub ongoing: bool,
    pub created_by: String,
    /// Everyone who joined.
    pub participants: Vec<String>,
    /// Slack's own flag, when it sends one.
    pub was_missed: bool,
}

#[derive(Debug, Clone)]
pub enum BackendUpdate {
    /// Answer to [`BackendCommand::UnfurlLink`].
    LinkUnfurled {
        url: String,
        preview: Option<Box<crate::model::LinkPreview>>,
    },
    Directory(crate::directory::DirectoryUpdate),
    /// The answer to `Action::Image`; no path when it could not be fetched.
    ImageReady {
        url: String,
        path: Option<std::path::PathBuf>,
    },
    /// Where `Action::RevealDownload` saved the file.
    Downloaded {
        path: std::path::PathBuf,
    },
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
    ChannelHistoryLoaded {
        channel_id: String,
        messages: Vec<SlackMessage>,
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
    /// Time of the last message of each DM, to sort them.
    DmActivity(HashMap<String, f64>),
    /// Answer to [`BackendCommand::DmVisible`]; `latest` is the time asked for.
    DmPreview {
        channel_id: String,
        latest: f64,
        preview: Option<DmPreview>,
    },
    /// (user, whether their notifications are paused).
    DmPaused(Vec<(String, bool)>),
    Unreads(Vec<Unread>),
    Activity(crate::activity::ActivityFeed),
    /// Names of the workspace's own emojis.
    CustomEmojis(Vec<String>),
    Panel {
        kind: PanelKind,
        rows: Vec<PanelRow>,
    },
    OpenUrl(String),
    Saved(crate::saved::SavedUpdate),
    Files(crate::file_hub::FilesUpdate),
    /// The upload of this file is over: the message is in the history, or
    /// it failed.
    UploadDone {
        path: std::path::PathBuf,
    },
    /// A video of a message is on disk.
    /// Asked through the MCP server.
    OpenConversation(String),
    VideoReady {
        url: String,
        path: std::path::PathBuf,
    },
    AudioReady {
        url: String,
        path: std::path::PathBuf,
    },
    Sections(Vec<SectionInfo>),
    NotifyPrefs(NotifyPrefs),
    /// The user left or closed this conversation.
    ChannelRemoved {
        channel_id: String,
    },
    /// The conversation was filed in this newly created section.
    Filed {
        channel_id: String,
        section_id: String,
    },
    /// Slack accepted a move.
    Moved {
        channel_id: String,
    },
    /// Slack refused to move a conversation; `star_done` when the favorite
    /// part had already gone through.
    MoveFailed {
        channel_id: String,
        star_done: bool,
    },
    /// These files could not be shared; `comment` is set when the text that
    /// went with them was not sent either.
    UploadFailed {
        channel_id: String,
        paths: Vec<std::path::PathBuf>,
        comment: String,
    },
    /// Short confirmation to show above the composer.
    Notice(String),
    OpenChannel(Box<SlackChannel>),
    Outbox(crate::outbox::OutboxUpdate),
    /// A message was scheduled for this Unix time.
    Scheduled(i64),
    /// Matches in one conversation, newest first: (author, time, text).
    SearchResults {
        channel_id: String,
        /// What was asked, to drop a late answer to something else.
        query: String,
        hits: Vec<SearchHit>,
    },
    /// Slash commands of the workspace, as (name, description).
    SlashCommands(Vec<(String, String)>),
    MessageDeleted {
        channel_id: String,
        message_id: String,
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
    /// Past huddles, newest first: `scanned` of `total` conversations were
    /// looked at, `failed` of them could not be read.
    Calls {
        calls: Vec<CallEntry>,
        scanned: usize,
        total: usize,
        failed: usize,
        error: Option<String>,
    },
    /// Your notifications are paused, or no longer are.
    Snoozed(bool),
    Own(crate::own::OwnUpdate),
    /// New profile photos are available in [`crate::avatars`].
    AvatarsLoaded,
    /// The real workspace behind the current credentials.
    WorkspaceLoaded {
        name: String,
        domain: String,
    },
    Threads(crate::threads::ThreadsUpdate),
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
    if let Some(cfg) = crate::slack_service::SlackConfig::from_env() {
        return crate::slack_service::spawn_slack_backend(cfg);
    }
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
    if let Ok(expected) = std::env::var("STREAM_EXPECTED_APP_ID")
        && !expected.is_empty()
        && let Some(app_id) = creds.app_id.as_deref()
        && app_id != expected
    {
        warn!(
            app_id,
            expected,
            "Loaded Stream credentials do not match STREAM_EXPECTED_APP_ID"
        );
    }

    let mut current_user_id = initial_user_id;
    let mut chat_client: Option<StreamChatClient> = None;
    let mut last_connection_id: Option<String> = None;
    let mut users_cache: HashMap<String, UserProfile> = HashMap::new();
    let mut channel_types: HashMap<String, String> = HashMap::new();
    let mut active_huddle: Option<HuddleSession> = None;
    let mut huddle_gen: u64 = 0;
    let (ws_fwd_tx, mut ws_fwd_rx) = mpsc::unbounded_channel::<ChatEvent>();
    let (huddle_join_tx, mut huddle_join_rx) =
        mpsc::unbounded_channel::<(u64, String, Result<HuddleSession>)>();

    // Kick off initial connection
    connect_and_sync(
        &creds,
        &current_user_id,
        &mut chat_client,
        &mut last_connection_id,
        &mut users_cache,
        &mut channel_types,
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
                        huddle_gen = huddle_gen.wrapping_add(1);
                        if let Some(h) = active_huddle.take() {
                            leave_huddle_async(h, &chat_client, &channel_types).await;
                            let _ = update_tx.send(BackendUpdate::HuddleLeft).await;
                        }
                        if let Some(old) = chat_client.take() {
                            old.shutdown();
                        }
                        last_connection_id = None;
                        channel_types.clear();
                        current_user_id = user_id;
                        connect_and_sync(
                            &creds,
                            &current_user_id,
                            &mut chat_client,
                            &mut last_connection_id,
                            &mut users_cache,
                            &mut channel_types,
                            &ws_fwd_tx,
                            &update_tx,
                        )
                        .await;
                    }
                    BackendCommand::SelectChannel { channel_id } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            let ch_type = channel_type_for(&channel_types, &channel_id);
                            tokio::spawn(async move {
                                let _ = client.mark_read(&ch_type, &channel_id).await;
                            });
                        }
                    }
                    BackendCommand::SendMessage { channel_id, text, parent_id } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            let tx = update_tx.clone();
                            let ch_type = channel_type_for(&channel_types, &channel_id);
                            tokio::spawn(async move {
                                if let Err(e) = client
                                    .send_message(&ch_type, &channel_id, &text, parent_id.as_deref())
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
                            let ch_type = channel_type_for(&channel_types, &channel_id);
                            let ev_type = if is_typing { "typing.start" } else { "typing.stop" };
                            tokio::spawn(async move {
                                let _ = client
                                    .send_channel_event(&ch_type, &channel_id, json!({ "type": ev_type }))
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
                            let ch_type = channel_type_for(&channel_types, &channel_id);
                            tokio::spawn(async move {
                                if let Err(e) = client
                                    .update_channel_partial(
                                        &ch_type,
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
                        huddle_gen = huddle_gen.wrapping_add(1);
                        let join_gen = huddle_gen;
                        if let Some(old) = active_huddle.take() {
                            leave_huddle_async(old, &chat_client, &channel_types).await;
                        }
                        let creds = creds.clone();
                        let uid = current_user_id.clone();
                        let join_tx = huddle_join_tx.clone();
                        tokio::spawn(async move {
                            let res = HuddleSession::join(&creds, &uid, &channel_id, true).await;
                            let _ = join_tx.send((join_gen, channel_id, res));
                        });
                    }
                    BackendCommand::UploadFile { .. }
                    | BackendCommand::UploadFiles { .. }
                    | BackendCommand::DeleteMessage { .. }
                    | BackendCommand::LoadEmojis { .. }
                    | BackendCommand::LoadFaces { .. }
                    | BackendCommand::ScheduleMessage { .. }
                    | BackendCommand::SearchChannel { .. }
                    | BackendCommand::MarkRead { .. }
                    | BackendCommand::DmVisible { .. }
                    | BackendCommand::LoadPresence { .. }
                    | BackendCommand::UnfurlLink { .. }
                    | BackendCommand::SaveDraft { .. }
                    | BackendCommand::NoPreview { .. }
                    | BackendCommand::SelectChannelAt { .. } => {}
                    // There is no huddle history to read here.
                    BackendCommand::Action(Action::Calls { .. }) => {
                        let _ = update_tx
                            .send(BackendUpdate::Calls {
                                calls: Vec::new(),
                                scanned: 0,
                                total: 0,
                                failed: 0,
                                error: None,
                            })
                            .await;
                    }
                    BackendCommand::Action(Action::Threads(_)) => {
                        let failed = crate::threads::ThreadsUpdate::LoadFailed(
                            "indisponible hors de Slack".into(),
                        );
                        let _ = update_tx.send(BackendUpdate::Threads(failed)).await;
                    }
                    BackendCommand::Action(Action::Saved(crate::saved::SavedAction::List { seq })) => {
                        let result = Err("Disponible avec un compte Slack uniquement".into());
                        let update = crate::saved::SavedUpdate::List { seq, result };
                        let _ = update_tx.send(BackendUpdate::Saved(update)).await;
                    }
                    BackendCommand::Action(_) => {}
                    BackendCommand::LeaveHuddle => {
                        huddle_gen = huddle_gen.wrapping_add(1);
                        if let Some(h) = active_huddle.take() {
                            leave_huddle_async(h, &chat_client, &channel_types).await;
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
            maybe_join = huddle_join_rx.recv() => {
                let Some((join_gen, channel_id, res)) = maybe_join else { continue };
                match res {
                    Ok(session) if join_gen == huddle_gen => {
                        let snap = session.snapshot().await;
                        let uids: Vec<String> = snap.participants.iter().map(|p| p.user_id.clone()).collect();
                        spawn_announce_huddle_state(&chat_client, &channel_types, &channel_id, uids);
                        let _ = update_tx.send(BackendUpdate::HuddleSnapshot(snap)).await;
                        active_huddle = Some(session);
                    }
                    Ok(stale_session) => {
                        tokio::spawn(async move {
                            let _ = stale_session.leave().await;
                        });
                    }
                    Err(e) if join_gen == huddle_gen => {
                        error!(error = %e, "failed to join Stream Video Huddle");
                        let _ = update_tx.send(BackendUpdate::Error(format!("Huddle failed: {e:#}"))).await;
                    }
                    Err(_) => {}
                }
            }
            maybe_ev = ws_fwd_rx.recv() => {
                let Some(ev) = maybe_ev else { continue };
                if let Some(new_cid) = ev.connection_id.as_deref()
                    && last_connection_id.as_deref().is_some_and(|old| old != new_cid)
                {
                    info!(new_cid, "WS reconnected with new connection_id; re-watching channels");
                    last_connection_id = Some(new_cid.to_owned());
                    if let Some(client) = &chat_client {
                        match sync_initial_channels(client, &current_user_id, &mut users_cache, &mut channel_types).await {
                            Ok(channels) => {
                                let _ = update_tx
                                    .send(BackendUpdate::SyncedState {
                                        users: users_cache.clone(),
                                        channels,
                                    })
                                    .await;
                            }
                            Err(e) => warn!(error = %e, "re-sync channels after WS reconnect failed"),
                        }
                    }
                }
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

fn channel_type_for(channel_types: &HashMap<String, String>, channel_id: &str) -> String {
    channel_types
        .get(channel_id)
        .cloned()
        .unwrap_or_else(|| "messaging".to_string())
}

async fn leave_huddle_async(
    h: HuddleSession,
    chat_client: &Option<StreamChatClient>,
    channel_types: &HashMap<String, String>,
) {
    let ch = h.channel_id().to_string();
    let remaining: Vec<String> = h
        .snapshot()
        .await
        .participants
        .into_iter()
        .filter(|p| !p.is_local)
        .map(|p| p.user_id)
        .collect();
    let client = chat_client.clone();
    let ch_type = channel_type_for(channel_types, &ch);
    tokio::spawn(async move {
        if let Err(e) = h.leave().await {
            warn!(error = %e, "leave huddle error");
        }
        if let Some(client) = client {
            let _ = client
                .update_channel_partial(&ch_type, &ch, json!({ "active_huddle_users": remaining }))
                .await;
        }
    });
}

fn spawn_announce_huddle_state(
    chat_client: &Option<StreamChatClient>,
    channel_types: &HashMap<String, String>,
    channel_id: &str,
    users: Vec<String>,
) {
    if let Some(client) = chat_client.clone() {
        let ch_type = channel_type_for(channel_types, channel_id);
        let channel_id = channel_id.to_owned();
        tokio::spawn(async move {
            let _ = client
                .update_channel_partial(
                    &ch_type,
                    &channel_id,
                    json!({ "active_huddle_users": users }),
                )
                .await;
        });
    }
}

#[allow(clippy::too_many_arguments)]
async fn connect_and_sync(
    creds: &StreamCredentials,
    user_id: &str,
    chat_client: &mut Option<StreamChatClient>,
    last_connection_id: &mut Option<String>,
    users_cache: &mut HashMap<String, UserProfile>,
    channel_types: &mut HashMap<String, String>,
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
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if fwd.send(ev).is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    warn!(skipped, "WS event receiver lagged; continuing");
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    match client.connect_ws().await {
        Ok(conn_id) => {
            info!(user = %user_id, conn = %conn_id, "backend connected to Stream Chat");
            *last_connection_id = Some(conn_id.clone());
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

    match sync_initial_channels(&client, user_id, users_cache, channel_types).await {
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
    channel_types: &mut HashMap<String, String>,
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
    for ch in &channels {
        channel_types.insert(ch.id.clone(), ch.channel_type.clone());
    }
    channels.sort_by_cached_key(|a| a.name.to_lowercase());
    Ok(channels)
}

async fn handle_ws_event(
    mut ev: ChatEvent,
    current_user_id: &str,
    users_cache: &mut HashMap<String, UserProfile>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) {
    if let Some(u) = &ev.user {
        users_cache.insert(u.id.clone(), UserProfile::from_stream(u));
    }

    let channel_id = ev
        .channel_id
        .take()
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
                if let Some(users) = parse_string_array(ch.custom_value("active_huddle_users")) {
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
