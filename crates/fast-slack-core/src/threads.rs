//! "Fils de discussion": the threads the user follows, across conversations.

use crate::model::{ChannelKind, SlackMessage};

#[derive(Debug, Clone)]
pub struct ThreadReply {
    pub message: SlackMessage,
    /// "Also send to #channel".
    pub broadcast: bool,
}

#[derive(Debug, Clone)]
pub struct ThreadSummary {
    pub channel_id: String,
    /// Name and kind of a conversation the UI does not list.
    pub channel: Option<(String, ChannelKind)>,
    pub root: ThreadReply,
    /// The latest and the unread replies, oldest first.
    pub replies: Vec<ThreadReply>,
    pub reply_count: u32,
    /// Who wrote in it, as far as Slack says.
    pub participants: Vec<String>,
    /// Participants Slack counts without naming them.
    pub others: u32,
    pub unread: bool,
}

#[derive(Debug, Clone)]
pub enum ThreadsAction {
    /// One page of the view; `before` is the cursor of the previous one.
    Load {
        before: Option<String>,
        /// Conversations the UI can already name.
        known: Vec<String>,
    },
    /// Every reply of one thread.
    Expand { channel_id: String, thread_ts: String },
    Reply {
        channel_id: String,
        thread_ts: String,
        text: String,
        broadcast: bool,
        /// Id of the optimistic copy shown meanwhile.
        pending_id: String,
    },
    /// The user saw the thread up to the reply `ts`.
    Mark { channel_id: String, thread_ts: String, ts: String },
}

#[derive(Debug, Clone)]
pub enum ThreadsUpdate {
    Loaded {
        threads: Vec<ThreadSummary>,
        /// Cursor of the next page, if there is one.
        next: Option<String>,
        /// An older page, to add after what is shown.
        older: bool,
    },
    LoadFailed(String),
    Expanded {
        channel_id: String,
        thread_ts: String,
        replies: Result<Vec<ThreadReply>, String>,
    },
    Replied {
        channel_id: String,
        thread_ts: String,
        pending_id: String,
        /// The typed text, to give it back on failure.
        text: String,
        result: Result<Box<ThreadReply>, String>,
    },
    MarkFailed { channel_id: String, thread_ts: String },
}
