//! What the "Activité" view lists.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    Dm,
    Mention,
    Thread,
    Reaction,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActivityItem {
    /// Stable across refreshes.
    pub key: String,
    pub kind: ActivityKind,
    pub unread: bool,
    pub channel_id: String,
    /// The message shown.
    pub ts: String,
    /// Parent of the thread the message is a reply in.
    pub thread_ts: Option<String>,
    /// Unix time of the activity: a reaction can be younger than its message.
    pub time: f64,
    /// Who wrote, or who reacted.
    pub user_id: String,
    pub author: String,
    pub initials: String,
    pub color: u32,
    /// Written by an app.
    pub is_app: bool,
    /// The message, as plain text with Markdown links.
    pub text: String,
    /// (emoji name, count, you are among them).
    pub reaction: Option<(String, u32, bool)>,
}

#[derive(Debug, Clone, Default)]
pub struct ActivityFeed {
    /// Newest first.
    pub items: Vec<ActivityItem>,
    /// Comes from Slack's own activity feed: its unread marks can be counted.
    pub from_feed: bool,
    /// What could not be read, in French, to say it on screen.
    pub missing: Option<String>,
}
