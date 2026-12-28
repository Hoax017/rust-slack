use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use stream_chat_rs::{ChannelResponse, Message, User};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub domain: String,
    pub accent_hex: u32,
}

impl WorkspaceInfo {
    pub fn defaults() -> Vec<Self> {
        vec![
            Self {
                id: "stream-hq".into(),
                name: "Stream HQ".into(),
                short_name: "SH".into(),
                domain: "stream-hq.slack.com".into(),
                accent_hex: 0x4A154B,
            },
            Self {
                id: "rust-oss".into(),
                name: "Rust OSS".into(),
                short_name: "RO".into(),
                domain: "rust-oss.slack.com".into(),
                accent_hex: 0xB84A24,
            },
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelKind {
    Public,
    Private,
    Dm,
}

impl ChannelKind {
    pub fn from_custom(s: Option<&str>, channel_id: &str) -> Self {
        match s {
            Some("private") => Self::Private,
            Some("dm") => Self::Dm,
            Some("public") => Self::Public,
            _ if channel_id.starts_with("dm-") => Self::Dm,
            _ => Self::Public,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasBlock {
    pub kind: String, // "heading" | "paragraph" | "checkbox" | "code"
    pub text: String,
    #[serde(default)]
    pub checked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasDoc {
    pub title: String,
    #[serde(default)]
    pub blocks: Vec<CanvasBlock>,
}

impl CanvasDoc {
    pub fn default_for(channel_name: &str) -> Self {
        Self {
            title: format!("#{channel_name} Canvas"),
            blocks: vec![
                CanvasBlock {
                    kind: "heading".into(),
                    text: "Channel Notes".into(),
                    checked: false,
                },
                CanvasBlock {
                    kind: "paragraph".into(),
                    text: "Live collaborative Canvas synced via Stream Chat channel custom data."
                        .into(),
                    checked: false,
                },
                CanvasBlock {
                    kind: "checkbox".into(),
                    text: "Add action items for this channel".into(),
                    checked: false,
                },
            ],
        }
    }

    pub fn from_json(val: &Value) -> Option<Self> {
        Self::deserialize(val).ok()
    }
}

#[derive(Debug, Clone)]
pub struct UserProfile {
    pub id: String,
    pub name: String,
    /// First and last name, when Slack gives them; else empty.
    pub real_name: String,
    pub handle: String,
    pub title: String,
    pub status_emoji: String,
    pub status_text: String,
    pub avatar_color: u32,
    pub initials: String,
    pub online: bool,
    /// Account closed: its name is shown struck through.
    pub deactivated: bool,
    /// An app, not a person.
    pub bot: bool,
    /// Their workspace: another one for Slack Connect people.
    pub team: String,
}

impl UserProfile {
    pub fn from_stream(user: &User) -> Self {
        let name = user.display_name().to_string();
        let initials = user
            .custom_str("initials")
            .map(|s| s.to_string())
            .unwrap_or_else(|| compute_initials(&name));
        let avatar_color = user
            .custom_str("avatar_color")
            .and_then(parse_hex_color)
            .unwrap_or_else(|| stable_avatar_color(&user.id));
        let online = user.online || user.custom_str("presence") == Some("online");

        Self {
            real_name: String::new(),
            id: user.id.clone(),
            name,
            handle: user
                .custom_str("handle")
                .unwrap_or(&user.id)
                .to_string(),
            title: user
                .custom_str("title")
                .unwrap_or("Team Member")
                .to_string(),
            status_emoji: user.custom_str("status_emoji").unwrap_or("").to_string(),
            status_text: user.custom_str("status_text").unwrap_or("").to_string(),
            avatar_color,
            initials,
            online,
            deactivated: false,
            bot: false,
            team: String::new(),
        }
    }

    pub fn fallback(id: &str) -> Self {
        Self {
            id: id.to_string(),
            name: id.to_string(),
            real_name: String::new(),
            handle: id.to_string(),
            title: "Team Member".into(),
            status_emoji: String::new(),
            status_text: String::new(),
            avatar_color: stable_avatar_color(id),
            initials: compute_initials(id),
            online: false,
            deactivated: false,
            bot: false,
            team: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MessageReaction {
    pub kind: String,
    pub count: u32,
    pub reacted_by_me: bool,
}

#[derive(Debug, Clone)]
pub struct SlackMessage {
    pub id: String,
    pub channel_id: String,
    pub user_id: String,
    pub author_name: String,
    pub author_initials: String,
    pub author_color: u32,
    pub text: String,
    pub timestamp_iso: String,
    pub display_time: String,
    pub date_label: String,
    pub parent_id: Option<String>,
    pub reply_count: u32,
    pub reactions: Vec<MessageReaction>,
    pub pending: bool,
    /// Cards of the links Slack unfurled.
    pub previews: Vec<LinkPreview>,
    pub edited: bool,
}

/// What Slack knows of a link in a message. Missing strings are empty.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkPreview {
    /// Its number among the message's attachments: what removing it names.
    pub id: u64,
    /// Always `http` or `https`.
    pub url: String,
    pub title: String,
    pub author: String,
    pub service: String,
    pub service_icon: String,
    pub text: String,
    pub image: String,
    pub width: u32,
    pub height: u32,
    /// The picture spans the card, rather than sitting beside the text.
    pub large: bool,
    pub video: bool,
    /// Player page of a YouTube or Vimeo video, see `video::embed_url`.
    pub embed: String,
    /// What an app (Notion, Jira…) says of its link: a bar, not a card.
    pub bar: bool,
    /// The colour of that bar, when the app gives one.
    pub color: Option<u32>,
    pub footer: String,
    pub footer_icon: String,
    /// The title leads somewhere of its own: shown as a link.
    pub linked: bool,
    /// Named values under the text (name, value), two to a row.
    pub fields: Vec<(String, String)>,
}

impl SlackMessage {
    pub fn from_stream(
        msg: &Message,
        channel_id: &str,
        current_user_id: &str,
        users: &HashMap<String, UserProfile>,
    ) -> Self {
        let user_id = msg
            .user
            .as_ref()
            .map(|u| u.id.clone())
            .unwrap_or_else(|| "unknown".into());

        let (author_name, author_initials, author_color) = if let Some(p) = users.get(&user_id) {
            (p.name.clone(), p.initials.clone(), p.avatar_color)
        } else {
            let p = msg
                .user
                .as_ref()
                .map(UserProfile::from_stream)
                .unwrap_or_else(|| UserProfile::fallback(&user_id));
            (p.name, p.initials, p.avatar_color)
        };

        let ts_iso = msg
            .created_at
            .clone()
            .unwrap_or_else(|| Utc::now().to_rfc3339());
        let (display_time, date_label) = format_timestamp(&ts_iso);

        let own_set: std::collections::HashSet<&str> = msg
            .own_reactions
            .iter()
            .map(|r| r.reaction_type.as_str())
            .collect();

        let mut reactions: Vec<MessageReaction> = msg
            .reaction_counts
            .iter()
            .filter(|&(_, count)| *count > 0)
            .map(|(k, &count)| {
                let reacted = own_set.contains(k.as_str())
                    || msg.latest_reactions.iter().any(|r| {
                        r.reaction_type == *k
                            && (r.user_id.as_deref() == Some(current_user_id)
                                || r.user.as_ref().is_some_and(|u| u.id == current_user_id))
                    });
                MessageReaction {
                    kind: k.clone(),
                    count,
                    reacted_by_me: reacted,
                }
            })
            .collect();
        reactions.sort_by(|a, b| a.kind.cmp(&b.kind));

        Self {
            id: msg.id.clone(),
            channel_id: channel_id.to_string(),
            user_id,
            author_name,
            author_initials,
            author_color,
            text: msg.text.clone(),
            timestamp_iso: ts_iso,
            display_time,
            date_label,
            parent_id: msg.parent_id.clone(),
            reply_count: msg.reply_count,
            reactions,
            pending: false,
            previews: Vec::new(),
            edited: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SlackChannel {
    pub id: String,
    pub cid: String,
    pub channel_type: String,
    pub name: String,
    pub kind: ChannelKind,
    pub workspace_id: String,
    pub topic: String,
    pub starred: bool,
    /// Custom sidebar section: (position, name).
    pub section: Option<(usize, String)>,
    /// Non-zero when unread: bold in the sidebar.
    pub unread_count: u32,
    /// Number on the red badge: mentions, or messages of a DM.
    pub mention_count: u32,
    pub member_ids: Vec<String>,
    pub messages: Vec<SlackMessage>,
    pub threads: HashMap<String, Vec<SlackMessage>>,
    pub canvas: CanvasDoc,
    pub active_huddle_users: Vec<String>,
}

impl SlackChannel {
    pub fn from_stream(
        resp: &ChannelResponse,
        current_user_id: &str,
        users: &HashMap<String, UserProfile>,
    ) -> Self {
        let ch = &resp.channel;
        let kind = ChannelKind::from_custom(ch.custom_str("channel_kind"), &ch.id);
        let workspace_id = ch
            .custom_str("workspace")
            .unwrap_or("stream-hq")
            .to_string();

        let member_ids: Vec<String> = resp
            .members
            .iter()
            .filter_map(|m| {
                m.user_id
                    .clone()
                    .or_else(|| m.user.as_ref().map(|u| u.id.clone()))
            })
            .collect();

        // For 1:1 / group DMs, compute the display name from the *other* participants
        // so Client A sees "Bob Martinez" and Client B sees "Alice Chen"!
        let name = if kind == ChannelKind::Dm {
            let others: Vec<&str> = member_ids
                .iter()
                .filter(|id| id.as_str() != current_user_id)
                .map(|id| {
                    users
                        .get(id)
                        .map(|u| u.name.as_str())
                        .unwrap_or(id.as_str())
                })
                .collect();
            if others.is_empty() {
                ch.display_name().to_string()
            } else {
                others.join(", ")
            }
        } else {
            ch.display_name().to_string()
        };

        let topic = ch.custom_str("topic").unwrap_or("").to_string();
        let starred = ch.custom_bool("starred");

        let unread_count = resp
            .read
            .iter()
            .find(|r| r.user.as_ref().is_some_and(|u| u.id == current_user_id))
            .map(|r| r.unread_messages)
            .unwrap_or(0);

        let canvas = ch
            .custom_value("canvas")
            .and_then(CanvasDoc::from_json)
            .unwrap_or_else(|| CanvasDoc::default_for(&name));

        let active_huddle_users =
            parse_string_array(ch.custom_value("active_huddle_users")).unwrap_or_default();

        let messages: Vec<SlackMessage> = resp
            .messages
            .iter()
            .filter(|m| m.parent_id.is_none() && m.deleted_at.is_none())
            .map(|m| SlackMessage::from_stream(m, &ch.id, current_user_id, users))
            .collect();

        Self {
            id: ch.id.clone(),
            cid: if ch.cid.is_empty() {
                format!("{}:{}", ch.channel_type, ch.id)
            } else {
                ch.cid.clone()
            },
            channel_type: if ch.channel_type.is_empty() {
                "messaging".into()
            } else {
                ch.channel_type.clone()
            },
            name,
            kind,
            workspace_id,
            topic,
            starred,
            section: None,
            unread_count,
            mention_count: if kind == ChannelKind::Dm { unread_count } else { 0 },
            member_ids,
            messages,
            threads: HashMap::new(),
            canvas,
            active_huddle_users,
        }
    }

    pub fn dm_peer_id(&self, current_user_id: &str) -> Option<&str> {
        if self.kind != ChannelKind::Dm {
            return None;
        }
        self.member_ids
            .iter()
            .find(|id| id.as_str() != current_user_id)
            // The DM with yourself: you are the only member.
            .or_else(|| self.member_ids.iter().next().filter(|_| self.member_ids.len() == 1))
            .map(|s| s.as_str())
    }
}

/// Starts a line of a message's text that stands for an audio clip.
pub const AUDIO_MARK: char = '\u{E000}';

#[derive(Debug, Clone, PartialEq)]
pub struct AudioClip {
    pub url: String,
    pub seconds: f32,
    /// Loudness, 0 to 100.
    pub wave: Vec<u8>,
    /// File name of an audio attachment; empty for a voice message.
    pub name: String,
}

impl AudioClip {
    pub fn to_line(&self) -> String {
        let wave: Vec<String> = self.wave.iter().map(u8::to_string).collect();
        let name = self.name.replace(['\n', '\r'], " ");
        format!(
            "{AUDIO_MARK}{}|{}|{}|{name}",
            self.url,
            self.seconds,
            wave.join(",")
        )
    }

    pub fn from_line(line: &str) -> Option<Self> {
        let mut parts = line.strip_prefix(AUDIO_MARK)?.splitn(4, '|');
        Some(Self {
            url: parts.next()?.to_string(),
            seconds: parts.next()?.parse().ok()?,
            wave: parts.next()?.split(',').filter_map(|v| v.parse().ok()).collect(),
            name: parts.next().unwrap_or_default().to_string(),
        })
    }
}

/// Starts a line of a message's text that stands for an attached file.
pub const FILE_MARK: char = '\u{E001}';
const FIELD: char = '\u{1F}';

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileAttachment {
    pub name: String,
    /// Slack's `pretty_type`.
    pub kind: String,
    /// Page opened by a click.
    pub permalink: String,
    /// Address of the bytes; a path for a file still being sent.
    pub download: String,
    /// Preview picture, if Slack made one; a path for an image being sent.
    pub thumb: String,
    pub width: u32,
    pub height: u32,
    /// Bytes; 0 when unknown.
    pub size: u64,
    /// Length of a video, 0 when unknown.
    pub seconds: u32,
}

impl FileAttachment {
    pub fn to_line(&self) -> String {
        let clean = |s: &str| s.replace(['\n', '\r', FIELD], " ");
        let fields = [
            clean(&self.name),
            clean(&self.kind),
            clean(&self.permalink),
            clean(&self.download),
            clean(&self.thumb),
            self.width.to_string(),
            self.height.to_string(),
            self.size.to_string(),
            self.seconds.to_string(),
        ];
        format!("{FILE_MARK}{}", fields.join(&FIELD.to_string()))
    }

    pub fn from_line(line: &str) -> Option<Self> {
        let mut parts = line.strip_prefix(FILE_MARK)?.split(FIELD);
        let mut next = || parts.next().map(str::to_string);
        Some(Self {
            name: next()?,
            kind: next()?,
            permalink: next()?,
            download: next()?,
            thumb: next()?,
            width: next()?.parse().ok()?,
            height: next()?.parse().ok()?,
            // Lines written before the size was kept have none.
            size: next().and_then(|s| s.parse().ok()).unwrap_or(0),
            seconds: next().and_then(|s| s.parse().ok()).unwrap_or(0),
        })
    }

    pub fn is_video(&self) -> bool {
        self.name.rsplit_once('.').is_some_and(|(_, e)| {
            ["mp4", "mov", "webm", "m4v"].iter().any(|v| e.eq_ignore_ascii_case(v))
        })
    }

    /// What the grey square of a file card says.
    pub fn badge(&self) -> String {
        if self.kind == "Binaire" {
            return "01".into();
        }
        let extension = self
            .name
            .rsplit_once('.')
            .map(|(_, e)| e)
            .filter(|e| !e.is_empty() && e.len() <= 4);
        extension
            .unwrap_or(&self.kind)
            .chars()
            .take(4)
            .collect::<String>()
            .to_uppercase()
    }
}

/// A message's text with its audio clips and files named rather than encoded.
pub fn plain_text(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(|l| {
            if l.starts_with(AUDIO_MARK) {
                "🎤 Message vocal".to_string()
            } else if let Some(file) = FileAttachment::from_line(l) {
                format!("📎 {}", file.name)
            } else {
                l.to_string()
            }
        })
        .collect();
    lines.join("\n")
}

pub fn reaction_emoji(kind: &str) -> &str {
    match kind {
        "rocket" => "🚀",
        "fire" => "🔥",
        "eyes" => "👀",
        "100" => "💯",
        "tada" => "🎉",
        "thumbsup" | "+1" => "👍",
        "heart" => "❤️",
        "laugh" | "joy" => "😂",
        "check" | "white_check_mark" => "✅",
        "crab" => "🦀",
        "zap" => "⚡",
        other => crate::shortcode::emoji_char(other).unwrap_or("✨"),
    }
}

fn parse_hex_color(s: &str) -> Option<u32> {
    let hex = s.trim().trim_start_matches('#');
    u32::from_str_radix(hex, 16).ok()
}

pub(crate) fn compute_initials(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().collect();
    match parts.as_slice() {
        [] => "?".into(),
        [one] => one.chars().take(2).collect::<String>().to_uppercase(),
        [first, .., last] => format!(
            "{}{}",
            first.chars().next().unwrap_or('?'),
            last.chars().next().unwrap_or('?')
        )
        .to_uppercase(),
    }
}

fn stable_avatar_color(seed: &str) -> u32 {
    const PALETTE: &[u32] = &[
        0x4A154B, 0x1264A3, 0x2BAC76, 0xE01E5A, 0xD99018, 0x2F85A3, 0x6F42C1,
    ];
    let hash = seed
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    PALETTE[hash % PALETTE.len()]
}

pub(crate) fn parse_string_array(val: Option<&Value>) -> Option<Vec<String>> {
    val.and_then(|v| v.as_array()).map(|arr| {
        arr.iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect()
    })
}

pub(crate) fn format_timestamp(iso: &str) -> (String, String) {
    if let Ok(dt) = DateTime::parse_from_rfc3339(iso) {
        let local = dt.with_timezone(&Local);
        let today = Local::now().date_naive();
        let date_label = if local.date_naive() == today {
            "Today".to_string()
        } else {
            local.format("%A, %b %-d").to_string()
        };
        (local.format("%-I:%M %p").to_string(), date_label)
    } else {
        ("Now".into(), "Today".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use stream_chat_rs::{ChannelData, ChannelMember, ChannelResponse};

    #[test]
    fn channel_kind_classification() {
        assert_eq!(ChannelKind::from_custom(Some("public"), "general"), ChannelKind::Public);
        assert_eq!(ChannelKind::from_custom(Some("private"), "exec-only"), ChannelKind::Private);
        assert_eq!(ChannelKind::from_custom(Some("dm"), "room-42"), ChannelKind::Dm);
        assert_eq!(ChannelKind::from_custom(None, "dm-alice-bob"), ChannelKind::Dm);
        assert_eq!(ChannelKind::from_custom(Some("unknown"), "dm-1-2"), ChannelKind::Dm);
        assert_eq!(ChannelKind::from_custom(None, "engineering"), ChannelKind::Public);
    }

    #[test]
    fn dm_peer_display_name_derivation() {
        let mut users = HashMap::new();
        let mut alice = UserProfile::fallback("alice");
        alice.name = "Alice Chen".into();
        let mut bob = UserProfile::fallback("bob");
        bob.name = "Bob Martinez".into();
        users.insert("alice".into(), alice);
        users.insert("bob".into(), bob);

        let resp = ChannelResponse {
            channel: ChannelData {
                id: "dm-alice-bob".into(),
                channel_type: "messaging".into(),
                cid: "messaging:dm-alice-bob".into(),
                ..Default::default()
            },
            members: vec![
                ChannelMember {
                    user_id: Some("alice".into()),
                    ..Default::default()
                },
                ChannelMember {
                    user_id: Some("bob".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let alice_view = SlackChannel::from_stream(&resp, "alice", &users);
        assert_eq!(alice_view.kind, ChannelKind::Dm);
        assert_eq!(alice_view.name, "Bob Martinez");
        assert_eq!(alice_view.dm_peer_id("alice"), Some("bob"));

        let bob_view = SlackChannel::from_stream(&resp, "bob", &users);
        assert_eq!(bob_view.kind, ChannelKind::Dm);
        assert_eq!(bob_view.name, "Alice Chen");
        assert_eq!(bob_view.dm_peer_id("bob"), Some("alice"));
    }

    #[test]
    fn canvas_doc_json_roundtrip() {
        let doc = CanvasDoc {
            title: "Launch Plan".into(),
            blocks: vec![
                CanvasBlock {
                    kind: "heading".into(),
                    text: "Milestones".into(),
                    checked: false,
                },
                CanvasBlock {
                    kind: "checkbox".into(),
                    text: "Ship native SFU huddles".into(),
                    checked: true,
                },
                CanvasBlock {
                    kind: "code".into(),
                    text: "cargo test --workspace".into(),
                    checked: false,
                },
            ],
        };

        let val = serde_json::to_value(&doc).expect("serialize CanvasDoc");
        let decoded = CanvasDoc::from_json(&val).expect("deserialize CanvasDoc");
        assert_eq!(decoded, doc);

        // Missing optional fields (`checked`, `blocks`) fall back cleanly via #[serde(default)]
        let minimal = json!({ "title": "Empty" });
        assert_eq!(
            CanvasDoc::from_json(&minimal),
            Some(CanvasDoc {
                title: "Empty".into(),
                blocks: vec![],
            })
        );
    }

    #[test]
    fn reaction_emoji_mapping() {
        assert_eq!(reaction_emoji("rocket"), "🚀");
        assert_eq!(reaction_emoji("fire"), "🔥");
        assert_eq!(reaction_emoji("thumbsup"), "👍");
        assert_eq!(reaction_emoji("+1"), "👍");
        assert_eq!(reaction_emoji("check"), "✅");
        assert_eq!(reaction_emoji("white_check_mark"), "✅");
        assert_eq!(reaction_emoji("crab"), "🦀");
        assert_eq!(reaction_emoji("unknown_custom"), "✨");
    }
}
