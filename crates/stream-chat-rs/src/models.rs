use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// Deserialize timestamps that Stream REST sends as ISO-8601 strings and
/// Stream `/api/v2/connect` WS sends as Unix nanosecond integers.
fn de_opt_timestamp<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<Value>::deserialize(deserializer)?;
    Ok(match val {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        Some(Value::Number(n)) => n.as_i64().map(|raw| {
            // Heuristic: > 1e15 => nanoseconds, > 1e12 => milliseconds, else seconds
            let dt = if raw > 1_000_000_000_000_000 {
                DateTime::<Utc>::from_timestamp_nanos(raw)
            } else if raw > 1_000_000_000_000 {
                DateTime::<Utc>::from_timestamp_millis(raw).unwrap_or_default()
            } else {
                DateTime::<Utc>::from_timestamp(raw, 0).unwrap_or_default()
            };
            dt.to_rfc3339()
        }),
        Some(other) => Some(other.to_string()),
    })
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub online: bool,
    #[serde(default, deserialize_with = "de_opt_timestamp")]
    pub last_active: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

impl User {
    pub fn display_name(&self) -> &str {
        self.name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.id)
    }

    pub fn custom_str(&self, key: &str) -> Option<&str> {
        self.extra
            .get(key)
            .and_then(|v| v.as_str())
            .or_else(|| {
                self.extra
                    .get("custom")
                    .and_then(|c| c.get(key))
                    .and_then(|v| v.as_str())
            })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChannelMember {
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub user: Option<User>,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChannelData {
    pub id: String,
    #[serde(rename = "type")]
    pub channel_type: String,
    #[serde(default)]
    pub cid: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub member_count: Option<u32>,
    #[serde(default, deserialize_with = "de_opt_timestamp")]
    pub last_message_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

impl ChannelData {
    pub fn custom_value(&self, key: &str) -> Option<&Value> {
        self.extra
            .get(key)
            .or_else(|| self.extra.get("custom").and_then(|c| c.get(key)))
    }

    pub fn custom_str(&self, key: &str) -> Option<&str> {
        self.custom_value(key).and_then(|v| v.as_str())
    }

    pub fn custom_bool(&self, key: &str) -> bool {
        self.custom_value(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    pub fn display_name(&self) -> &str {
        self.name
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.custom_str("name").filter(|s| !s.is_empty()))
            .unwrap_or(&self.id)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Reaction {
    #[serde(rename = "type")]
    pub reaction_type: String,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub user: Option<User>,
    #[serde(default)]
    pub message_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub cid: Option<String>,
    #[serde(default)]
    pub user: Option<User>,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub reply_count: u32,
    #[serde(default, deserialize_with = "de_opt_timestamp")]
    pub created_at: Option<String>,
    #[serde(default, deserialize_with = "de_opt_timestamp")]
    pub updated_at: Option<String>,
    #[serde(default, deserialize_with = "de_opt_timestamp")]
    pub deleted_at: Option<String>,
    #[serde(default)]
    pub reaction_counts: HashMap<String, u32>,
    #[serde(default)]
    pub own_reactions: Vec<Reaction>,
    #[serde(default)]
    pub latest_reactions: Vec<Reaction>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReadState {
    #[serde(default)]
    pub user: Option<User>,
    #[serde(default, deserialize_with = "de_opt_timestamp")]
    pub last_read: Option<String>,
    #[serde(default)]
    pub unread_messages: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChannelResponse {
    pub channel: ChannelData,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub members: Vec<ChannelMember>,
    #[serde(default)]
    pub read: Vec<ReadState>,
    #[serde(default)]
    pub watcher_count: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QueryChannelsResponse {
    #[serde(default)]
    pub channels: Vec<ChannelResponse>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SendMessageResponse {
    pub message: Message,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepliesResponse {
    #[serde(default)]
    pub messages: Vec<Message>,
}

/// Real-time event frame received from Stream Chat `/api/v2/connect` WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatEvent {
    #[serde(rename = "type")]
    pub event_type: String,
    #[serde(default)]
    pub cid: Option<String>,
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default)]
    pub channel_type: Option<String>,
    #[serde(default)]
    pub connection_id: Option<String>,
    #[serde(default)]
    pub message: Option<Message>,
    #[serde(default)]
    pub reaction: Option<Reaction>,
    #[serde(default)]
    pub user: Option<User>,
    #[serde(default)]
    pub me: Option<User>,
    #[serde(default)]
    pub channel: Option<ChannelData>,
    #[serde(default, deserialize_with = "de_opt_timestamp")]
    pub created_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn flexible_timestamp_deserialization() {
        // ISO-8601 string (REST responses)
        let iso_msg: Message = serde_json::from_value(json!({
            "id": "m1",
            "text": "hello",
            "created_at": "2026-03-15T12:34:56Z"
        }))
        .expect("deserialize ISO timestamp");
        assert_eq!(iso_msg.created_at.as_deref(), Some("2026-03-15T12:34:56Z"));

        // Unix nanoseconds integer (Stream `/api/v2/connect` WS frames)
        // 2026-03-15T12:34:56Z = 1773578096s = 1_773_578_096_000_000_000 ns
        let ns_event: ChatEvent = serde_json::from_value(json!({
            "type": "message.new",
            "created_at": 1_773_578_096_000_000_000_i64,
            "message": {
                "id": "m2",
                "text": "from ws",
                "created_at": 1_773_578_096_500_000_000_i64
            }
        }))
        .expect("deserialize nanosecond timestamp");
        assert_eq!(
            ns_event.created_at.as_deref(),
            Some("2026-03-15T12:34:56+00:00")
        );
        assert_eq!(
            ns_event.message.as_ref().and_then(|m| m.created_at.as_deref()),
            Some("2026-03-15T12:34:56.500+00:00")
        );

        // Unix milliseconds and seconds
        let ms_msg: Message = serde_json::from_value(json!({
            "id": "m3",
            "created_at": 1_773_578_096_000_i64,
            "updated_at": 1_773_578_096_i64,
            "deleted_at": null
        }))
        .expect("deserialize ms/sec/null timestamps");
        assert_eq!(
            ms_msg.created_at.as_deref(),
            Some("2026-03-15T12:34:56+00:00")
        );
        assert_eq!(
            ms_msg.updated_at.as_deref(),
            Some("2026-03-15T12:34:56+00:00")
        );
        assert_eq!(ms_msg.deleted_at, None);
    }

    #[test]
    fn user_and_channel_display_name_helpers() {
        let user: User = serde_json::from_value(json!({
            "id": "alice",
            "name": "",
            "custom": { "title": "Engineer" }
        }))
        .expect("deserialize user");
        assert_eq!(user.display_name(), "alice");
        assert_eq!(user.custom_str("title"), Some("Engineer"));

        let ch: ChannelData = serde_json::from_value(json!({
            "id": "eng",
            "type": "messaging",
            "name": "",
            "custom": { "name": "engineering", "starred": true }
        }))
        .expect("deserialize channel");
        assert_eq!(ch.display_name(), "engineering");
        assert!(ch.custom_bool("starred"));
    }
}
