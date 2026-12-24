//! What the "Répertoires" page asks Slack for.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectoryTab {
    People,
    Channels,
    Groups,
    External,
}

#[derive(Debug, Clone)]
pub enum DirectoryRequest {
    List(DirectoryTab),
    Join { channel_id: String },
}

#[derive(Debug, Clone, Default)]
pub struct DirChannel {
    pub id: String,
    pub name: String,
    pub private: bool,
    pub members: u64,
    pub joined: bool,
    pub purpose: String,
}

#[derive(Debug, Clone)]
pub struct DirGroup {
    pub id: String,
    pub name: String,
    pub handle: String,
    pub members: Vec<String>,
    pub disabled: bool,
}

/// Another organisation this workspace shares conversations with.
#[derive(Debug, Clone)]
pub struct DirOrg {
    pub id: String,
    pub name: String,
    /// (conversation, its name, am I in it)
    pub conversations: Vec<(String, String, bool)>,
}

impl DirOrg {
    /// Its logo's key among the downloaded pictures.
    pub fn icon_key(id: &str) -> String {
        format!("team:{id}")
    }

    pub fn mine(&self) -> bool {
        self.conversations.iter().any(|c| c.2)
    }
}

#[derive(Debug, Clone)]
pub enum DirectoryUpdate {
    Channels(Vec<DirChannel>),
    Groups(Vec<DirGroup>),
    External(Vec<DirOrg>),
    Failed(DirectoryTab, String),
}
