//! What the "Fichiers" view asks Slack, and what it gets back.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HubFile {
    pub id: String,
    pub name: String,
    /// Slack's `filetype`: "pdf", "png", "quip" (canvas), "list"…
    pub filetype: String,
    /// Slack's `pretty_type`.
    pub kind: String,
    /// Author's user id.
    pub user: String,
    /// Unix time of creation, 0 when unknown.
    pub created: i64,
    pub permalink: String,
    /// Address of the bytes.
    pub download: String,
    /// Small preview picture of an image.
    pub thumb: String,
    pub starred: bool,
}

impl HubFile {
    pub fn is_canvas(&self) -> bool {
        matches!(self.filetype.as_str(), "quip" | "canvas" | "space" | "post")
    }

    pub fn is_list(&self) -> bool {
        self.filetype == "list"
    }

    /// Only bytes on Slack's file host can be saved.
    pub fn downloadable(&self) -> bool {
        self.download.starts_with("https://files.slack.com/")
            && !self.is_canvas()
            && !self.is_list()
    }
}

/// `generation` comes back with the answer, to drop one that is no longer wanted.
#[derive(Debug, Clone)]
pub enum FilesRequest {
    List {
        generation: u64,
        page: u32,
        /// Only the files of this user.
        user: Option<String>,
        /// `types` of `files.list`.
        types: Option<&'static str>,
    },
    Search {
        generation: u64,
        page: u32,
        query: String,
        oldest_first: bool,
    },
    Starred {
        generation: u64,
        page: u32,
    },
    /// What was shared in one conversation.
    Conversation {
        channel_id: String,
    },
    /// Previews of files kept from an earlier session.
    Thumbs {
        urls: Vec<String>,
    },
    SetStar {
        file_id: String,
        starred: bool,
    },
}

#[derive(Debug, Clone)]
pub enum FilesUpdate {
    Conversation {
        channel_id: String,
        files: Result<Vec<HubFile>, String>,
    },
    Loaded {
        generation: u64,
        files: Vec<HubFile>,
        /// Page to ask for next, if there is one.
        next: Option<u32>,
    },
    Failed {
        generation: u64,
        message: String,
    },
    StarFailed {
        file_id: String,
        starred: bool,
        message: String,
    },
}
