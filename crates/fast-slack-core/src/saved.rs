//! "Saved for later" items: what the "Listes de tâches" view asks and gets.
use crate::model::SlackMessage;

/// (conversation, message time), what identifies a saved message.
pub type SavedKey = (String, String);

#[derive(Debug, Clone, PartialEq)]
pub struct SavedEntry {
    pub key: SavedKey,
    pub done: bool,
    /// Unix time it was saved, 0 when unknown.
    pub saved_at: i64,
}

#[derive(Debug, Clone)]
pub struct SavedList {
    pub entries: Vec<SavedEntry>,
    /// Why the completed items could not be read.
    pub completed_error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum SavedAction {
    /// `seq` comes back with the answer, to ignore an outdated one.
    List { seq: u64 },
    Mark { key: SavedKey, done: bool, seq: u64 },
    Remove { key: SavedKey, seq: u64 },
    /// Load the saved messages themselves.
    Bodies { keys: Vec<SavedKey> },
}

#[derive(Debug, Clone)]
pub enum SavedUpdate {
    List {
        seq: u64,
        result: Result<SavedList, String>,
    },
    /// The messages around a saved one, oldest first.
    Around {
        key: SavedKey,
        messages: Vec<SlackMessage>,
    },
    /// `Ok(None)`: deleted or out of reach. `Err`: could not be asked.
    Bodies(Vec<(SavedKey, Result<Option<SlackMessage>, String>)>),
    /// Slack refused a change.
    Failed(String),
}
