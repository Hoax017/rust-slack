//! "Brouillons et envoyés": drafts, scheduled messages and sent messages.

/// A draft of `drafts.list`, scheduled or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxDraft {
    pub id: String,
    /// `None` for a draft to people without a conversation yet.
    pub channel_id: Option<String>,
    pub thread_ts: Option<String>,
    /// Unix time it will be sent at; `None` for a plain draft.
    pub scheduled: Option<i64>,
    pub preview: String,
    /// The text to edit; `None` when a plain-text edit would lose formatting.
    pub editable: Option<String>,
    pub has_files: bool,
}

/// One of my messages, as found by `search.messages`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentMessage {
    pub channel_id: String,
    /// The peer's user id for a one-to-one conversation.
    pub channel_name: String,
    pub is_im: bool,
    pub private: bool,
    pub in_thread: bool,
    pub ts: String,
    pub preview: String,
}

#[derive(Debug, Clone)]
pub enum OutboxAction {
    Load,
    Edit { id: String, text: String },
    Reschedule { id: String, post_at: i64 },
    SendNow { id: String },
    Delete { id: String },
    /// Pages start at 1.
    Sent { page: u32 },
}

#[derive(Debug, Clone)]
pub enum OutboxUpdate {
    Drafts(Vec<OutboxDraft>),
    /// An action on a draft is over. `maybe_sent`: its message went out, or
    /// may have, so it must not be sent by hand again.
    Done { id: String, ok: bool, maybe_sent: bool },
    /// The list asked for by hand could not be read.
    LoadFailed,
    Sent { page: u32, messages: Vec<SentMessage>, more: bool },
    SentFailed,
}
