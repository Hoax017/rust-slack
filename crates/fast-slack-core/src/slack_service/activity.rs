//! The "Activité" list, read only.
//!
//! `activity.feed` is what the web client uses. It is undocumented, served to
//! browser sessions only, and the request and answer shapes below are assumed,
//! not verified. It gives references to messages, fetched one by one. Without
//! it: mentions from `search.messages`, reactions to your latest messages and
//! the latest direct messages.
use super::*;
use crate::activity::{ActivityFeed, ActivityItem, ActivityKind};

const EVERY: Duration = Duration::from_secs(45);
/// Rounds after which messages are fetched again, for their reaction counts.
const CACHE_ROUNDS: u32 = 8;
const FEED_TYPES: &str = "thread_v2,message_reaction,bot_dm_bundle,at_user,at_user_group,at_channel,at_everyone,keyword";
const DMS_SHOWN: usize = 10;
const MINE_CHECKED: usize = 15;

static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Refresh now.
pub(super) fn wake() {
    WAKE.notify_one();
}

type Cache = HashMap<(String, String), Value>;

/// One entry of the feed, before its message is fetched.
#[derive(Debug, PartialEq)]
struct Entry {
    key: String,
    kind: ActivityKind,
    unread: bool,
    channel: String,
    ts: String,
    thread_ts: Option<String>,
    time: f64,
    /// (who, emoji name)
    reaction: Option<(String, String)>,
}

fn text_of(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok())
}

fn parse_entry(v: &Value) -> Option<Entry> {
    let item = &v["item"];
    let payload = &item["bundle_info"]["payload"];
    let message = if item["message"].is_object() { &item["message"] } else { &payload["message"] };
    let kind = match item["type"].as_str()? {
        "message_reaction" => ActivityKind::Reaction,
        "at_user" | "at_user_group" | "at_channel" | "at_everyone" | "keyword" => ActivityKind::Mention,
        "thread_v2" => ActivityKind::Thread,
        "bot_dm_bundle" | "dm" => ActivityKind::Dm,
        _ => return None,
    };
    let thread = &payload["thread_entry"];
    let (channel, ts, thread_ts) = match kind {
        ActivityKind::Thread if thread.is_object() => (
            text_of(&thread["channel_id"])?,
            text_of(&thread["latest_ts"]).or_else(|| text_of(&thread["thread_ts"]))?,
            text_of(&thread["thread_ts"]),
        ),
        _ => (
            text_of(&message["channel"])?,
            text_of(&message["ts"])?,
            text_of(&message["thread_ts"]),
        ),
    };
    let reaction = if kind == ActivityKind::Reaction {
        Some((text_of(&item["reaction"]["user"])?, text_of(&item["reaction"]["name"])?))
    } else {
        None
    };
    let key = text_of(&v["key"]).unwrap_or_else(|| {
        let emoji = reaction.as_ref().map_or("", |r| r.1.as_str());
        format!("{kind:?}:{channel}:{ts}:{emoji}")
    });
    Some(Entry {
        key,
        kind,
        unread: v["is_unread"].as_bool() == Some(true),
        time: number(&v["feed_ts"]).or_else(|| ts.parse().ok())?,
        channel,
        ts,
        thread_ts,
        reaction,
    })
}

/// `None` when nothing of a non-empty answer is understood.
fn parse_feed(body: &Value) -> Option<Vec<Entry>> {
    let raw = body["items"].as_array()?;
    let entries: Vec<Entry> = raw.iter().filter_map(parse_entry).collect();
    (raw.is_empty() || !entries.is_empty()).then_some(entries)
}

fn parent_of(message: &Value) -> Option<String> {
    let ts = message["ts"].as_str();
    message["thread_ts"].as_str().filter(|t| Some(*t) != ts).map(str::to_string)
}

/// `thread_ts` of a search match, which only its permalink tells.
fn permalink_thread(url: &str) -> Option<String> {
    let (_, query) = url.split_once('?')?;
    query
        .split('&')
        .find_map(|p| p.strip_prefix("thread_ts="))
        .map(str::to_string)
}

fn body_text(message: &Value, session: &Session) -> String {
    let mut raw = message["text"].as_str().unwrap_or("");
    // Apps often write in attachments only.
    if raw.is_empty() {
        let first = &message["attachments"][0];
        raw = first["fallback"].as_str().or_else(|| first["text"].as_str()).unwrap_or("");
    }
    let decoded = replace_emojis(&decode_text(raw, &session.users));
    crate::model::plain_text(&with_files(decoded, message))
}

/// The row of an entry, once its message is known.
fn item(entry: Entry, message: &Value, session: &Session) -> ActivityItem {
    let (user_id, reaction) = match &entry.reaction {
        Some((user, name)) => {
            let found = message["reactions"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| r["name"].as_str() == Some(name.as_str()));
            let count = found.and_then(|r| r["count"].as_u64()).unwrap_or(1) as u32;
            let mine = found
                .and_then(|r| r["users"].as_array())
                .is_some_and(|u| u.iter().any(|x| x.as_str() == Some(session.me.as_str())));
            (user.clone(), Some((name.clone(), count, mine)))
        }
        None => (
            text_of(&message["user"])
                .or_else(|| text_of(&message["bot_id"]))
                .unwrap_or_else(|| "unknown".into()),
            None,
        ),
    };
    let profile = session.users.get(&user_id).cloned().unwrap_or_else(|| {
        let mut p = UserProfile::fallback(&user_id);
        if reaction.is_none()
            && let Some(name) = text_of(&message["username"]).or_else(|| text_of(&message["bot_profile"]["name"]))
        {
            p.initials = compute_initials(&name);
            p.name = name;
        }
        p
    });
    let is_app = user_id == "USLACKBOT"
        || (reaction.is_none() && (message["bot_id"].is_string() || message["bot_profile"].is_object()));
    // A thread row opens its thread even when its parent is the message shown.
    let kind = entry.kind;
    let thread_ts = parent_of(message).or_else(|| {
        entry
            .thread_ts
            .filter(|t| kind == ActivityKind::Thread || *t != entry.ts)
    });
    ActivityItem {
        key: entry.key,
        kind: entry.kind,
        unread: entry.unread,
        thread_ts,
        channel_id: entry.channel,
        ts: entry.ts,
        time: entry.time,
        user_id,
        author: profile.name,
        initials: profile.initials,
        color: profile.avatar_color,
        is_app,
        text: body_text(message, session),
        reaction,
    }
}

fn exact(body: &Value, ts: &str) -> Option<Value> {
    body["messages"]
        .as_array()?
        .iter()
        .find(|m| m["ts"].as_str() == Some(ts))
        .cloned()
}

/// The message `ts`: in the history, or else a reply of a thread.
async fn fetch(api: &Api, cache: &mut Cache, channel: &str, ts: &str, thread: Option<&str>) -> Option<Value> {
    let key = (channel.to_string(), ts.to_string());
    if let Some(found) = cache.get(&key) {
        return Some(found.clone());
    }
    let mut found = None;
    if thread.is_none_or(|t| t == ts) {
        let query = [("channel", channel), ("latest", ts), ("inclusive", "true"), ("limit", "1")];
        match api.get("conversations.history", &query).await {
            Ok(body) => found = exact(&body, ts),
            Err(e) => tracing::warn!(error = %e, "activity message unavailable"),
        }
    }
    if found.is_none() {
        let query = [
            ("channel", channel),
            ("ts", thread.unwrap_or(ts)),
            ("latest", ts),
            ("oldest", ts),
            ("inclusive", "true"),
            ("limit", "2"),
        ];
        match api.get("conversations.replies", &query).await {
            Ok(body) => found = exact(&body, ts),
            Err(e) => tracing::warn!(error = %e, "activity reply unavailable"),
        }
    }
    if let Some(message) = &found {
        cache.insert(key, message.clone());
    }
    found
}

fn has_reaction(message: &Value, name: &str) -> bool {
    message["reactions"]
        .as_array()
        .is_some_and(|all| all.iter().any(|r| r["name"].as_str() == Some(name)))
}

async fn hydrate(api: &Api, session: &Session, cache: &mut Cache, entries: Vec<Entry>) -> Vec<ActivityItem> {
    let mut items = Vec::new();
    for entry in entries {
        // A cached message may predate the reaction.
        if let Some((_, name)) = &entry.reaction {
            let key = (entry.channel.clone(), entry.ts.clone());
            if cache.get(&key).is_some_and(|m| !has_reaction(m, name)) {
                cache.remove(&key);
            }
        }
        let thread = entry.thread_ts.as_deref();
        if let Some(message) = fetch(api, cache, &entry.channel, &entry.ts, thread).await {
            items.push(item(entry, &message, session));
        }
    }
    items
}

/// (channel, latest message, unread) of the most recent direct messages.
fn recent_dms(counts: &Value) -> Vec<(String, String, bool)> {
    let mut all: Vec<(String, String, bool)> = ["ims", "mpims"]
        .iter()
        .flat_map(|key| counts[*key].as_array().into_iter().flatten())
        .filter_map(|c| {
            let latest = text_of(&c["latest"]).filter(|t| t.parse::<f64>().is_ok_and(|t| t > 0.0))?;
            Some((text_of(&c["id"])?, latest, c["has_unreads"].as_bool() == Some(true)))
        })
        .collect();
    let time = |t: &str| t.parse::<f64>().unwrap_or(0.0);
    all.sort_by(|a, b| time(&b.1).total_cmp(&time(&a.1)));
    all.truncate(DMS_SHOWN);
    all
}

/// The latest message of recent direct messages, when the other side wrote it.
async fn dm_items(api: &Api, session: &Session, cache: &mut Cache) -> Result<Vec<ActivityItem>> {
    let counts = api.post("client.counts", json!({})).await?;
    let entries = recent_dms(&counts)
        .into_iter()
        .filter_map(|(channel, ts, unread)| {
            Some(Entry {
                key: format!("Dm:{channel}:{ts}"),
                kind: ActivityKind::Dm,
                unread,
                time: ts.parse().ok()?,
                channel,
                ts,
                thread_ts: None,
                reaction: None,
            })
        })
        .collect();
    let mut items = hydrate(api, session, cache, entries).await;
    items.retain(|i| i.user_id != session.me);
    Ok(items)
}

async fn search(api: &Api, query: &str, count: &str) -> Result<Vec<Value>> {
    let body = api
        .get("search.messages", &[("query", query), ("sort", "timestamp"), ("count", count)])
        .await?;
    Ok(body["messages"]["matches"].as_array().cloned().unwrap_or_default())
}

/// A search match as (entry, message).
fn matched(m: &Value, kind: ActivityKind) -> Option<(Entry, &Value)> {
    let channel = text_of(&m["channel"]["id"])?;
    let ts = text_of(&m["ts"])?;
    let entry = Entry {
        key: format!("{kind:?}:{channel}:{ts}:"),
        kind,
        unread: false,
        time: ts.parse().ok()?,
        thread_ts: m["permalink"].as_str().and_then(permalink_thread),
        channel,
        ts,
        reaction: None,
    };
    Some((entry, m))
}

async fn mention_items(api: &Api, session: &Session) -> Result<Vec<ActivityItem>> {
    let found = search(api, &format!("<@{}>", session.me), "20").await?;
    Ok(found
        .iter()
        .filter_map(|m| matched(m, ActivityKind::Mention))
        .map(|(entry, m)| item(entry, m, session))
        .filter(|i| i.user_id != session.me)
        .collect())
}

/// One row per emoji others put on your latest messages. Slack does not say
/// when: they are dated like the message.
async fn reaction_items(api: &Api, session: &Session) -> Result<Vec<ActivityItem>> {
    let found = search(api, &format!("from:<@{}>", session.me), &MINE_CHECKED.to_string()).await?;
    let mut items = Vec::new();
    for (mine, _) in found.iter().filter_map(|m| matched(m, ActivityKind::Reaction)) {
        let query = [("channel", mine.channel.as_str()), ("timestamp", mine.ts.as_str()), ("full", "true")];
        let body = api.get("reactions.get", &query).await?;
        let message = &body["message"];
        for r in message["reactions"].as_array().into_iter().flatten() {
            let other = r["users"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .rfind(|u| *u != session.me);
            let (Some(user), Some(name)) = (other, r["name"].as_str()) else {
                continue;
            };
            let entry = Entry {
                key: format!("Reaction:{}:{}:{name}", mine.channel, mine.ts),
                kind: ActivityKind::Reaction,
                unread: false,
                channel: mine.channel.clone(),
                ts: mine.ts.clone(),
                thread_ts: mine.thread_ts.clone(),
                time: mine.time,
                reaction: Some((user.to_string(), name.to_string())),
            };
            items.push(item(entry, message, session));
        }
    }
    Ok(items)
}

/// Adds what is not already listed, then puts the newest first.
fn merge(items: &mut Vec<ActivityItem>, more: Vec<ActivityItem>) {
    for new in more {
        if !items.iter().any(|i| i.channel_id == new.channel_id && i.ts == new.ts && i.reaction == new.reaction) {
            items.push(new);
        }
    }
    items.sort_by(|a, b| b.time.total_cmp(&a.time));
}

async fn feed(api: &Api, session: &Session, cache: &mut Cache) -> Result<Vec<ActivityItem>> {
    let fields = [
        ("limit", "20".to_string()),
        ("types", FEED_TYPES.to_string()),
        ("mode", "chrono_reads_and_unreads".to_string()),
    ];
    let body = api.post_form("activity.feed", &fields).await?;
    let Some(entries) = parse_feed(&body) else {
        // Keys and types only: what is needed to correct the assumed shape.
        tracing::warn!(shape = %shape(&body), "activity.feed: unknown answer");
        bail!("activity.feed: unknown answer");
    };
    let wanted = !entries.is_empty();
    let mut items = hydrate(api, session, cache, entries).await;
    if wanted && items.is_empty() {
        bail!("activity.feed: no message could be read");
    }
    merge(&mut items, Vec::new());
    Ok(items)
}

async fn fallback(api: &Api, session: &Session) -> ActivityFeed {
    let mut items = Vec::new();
    let mut failed = Vec::new();
    match mention_items(api, session).await {
        Ok(found) => merge(&mut items, found),
        Err(e) => {
            tracing::warn!(error = %e, "mentions unavailable");
            failed.push("mentions");
        }
    }
    match reaction_items(api, session).await {
        Ok(found) => merge(&mut items, found),
        Err(e) => {
            tracing::warn!(error = %e, "reactions unavailable");
            failed.push("réactions");
        }
    }
    let mut missing = "Flux d'activité Slack indisponible : pas de fils de discussion, réactions datées du message, mentions et réactions jamais marquées non lues.".to_string();
    if !failed.is_empty() {
        missing.push_str(&format!(" Illisible : {}.", failed.join(", ")));
    }
    ActivityFeed {
        items,
        from_feed: false,
        missing: Some(missing),
    }
}

/// Refreshes the list, for the view and the badge of the rail.
pub(super) async fn watch(api: Arc<Api>, session: Arc<Session>, tx: async_channel::Sender<BackendUpdate>) {
    let mut cache = Cache::new();
    let mut rounds = 0;
    let mut had_feed = false;
    while !tx.is_closed() {
        // Only reaction counts go stale: the rest is not asked again.
        if rounds % CACHE_ROUNDS == 0 {
            cache.retain(|_, m| !m["reactions"].is_array());
        }
        rounds += 1;
        // Both feed and counts are only served to browser sessions.
        let session_token = api.cfg.cookie.is_some();
        let found = if session_token {
            Some(feed(&api, &session, &mut cache).await)
        } else {
            None
        };
        let mut update = match found {
            Some(Ok(items)) => {
                had_feed = true;
                Some(ActivityFeed {
                    items,
                    from_feed: true,
                    missing: None,
                })
            }
            // A passing failure keeps what is on screen.
            Some(Err(e)) if had_feed => {
                tracing::warn!(error = %e, "activity feed unavailable");
                None
            }
            Some(Err(e)) => {
                tracing::warn!(error = %e, "activity feed unavailable");
                Some(fallback(&api, &session).await)
            }
            None => Some(fallback(&api, &session).await),
        };
        if let Some(feed) = &mut update {
            let dms = if session_token {
                dm_items(&api, &session, &mut cache).await
            } else {
                Err(anyhow!("no browser session"))
            };
            match dms {
                Ok(found) => merge(&mut feed.items, found),
                Err(e) => {
                    tracing::warn!(error = %e, "direct messages missing from activity");
                    let note = feed.missing.get_or_insert_default();
                    note.push_str(" Messages directs illisibles.");
                }
            }
            load_photos(&api, &session, &tx, feed.items.iter().map(|i| i.user_id.as_str()));
            let names = feed.items.iter().flat_map(|i| {
                shortcodes(&i.text).chain(i.reaction.iter().map(|r| r.0.as_str()))
            });
            request_emojis(&api, &session, &tx, names);
        }
        if let Some(feed) = update
            && tx.send(BackendUpdate::Activity(feed)).await.is_err()
        {
            return;
        }
        tokio::select! {
            _ = WAKE.notified() => {}
            _ = tokio::time::sleep(EVERY) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session {
            me: "ME".into(),
            ..Default::default()
        }
    }

    #[test]
    fn feed_entries_are_read_and_unknown_ones_skipped() {
        let body = json!({"items": [
            {"is_unread": true, "feed_ts": "30.0", "key": "k1", "item": {"type": "message_reaction",
                "message": {"channel": "C1", "ts": "10.0"}, "reaction": {"user": "U1", "name": "+1"}}},
            {"feed_ts": "20.0", "item": {"type": "at_user", "message": {"channel": "C1", "ts": "20.0", "thread_ts": "5.0"}}},
            {"feed_ts": "19.0", "item": {"type": "thread_v2", "bundle_info": {"payload": {"thread_entry":
                {"channel_id": "C2", "thread_ts": "1.0", "latest_ts": "19.0"}}}}},
            {"feed_ts": "18.0", "item": {"type": "bot_dm_bundle", "bundle_info": {"payload":
                {"message": {"channel": "D1", "ts": "18.0"}}}}},
            {"feed_ts": "17.0", "item": {"type": "internal_channel_invite"}},
        ]});
        let got = parse_feed(&body).unwrap();
        let kinds: Vec<_> = got.iter().map(|e| e.kind).collect();
        use ActivityKind::*;
        assert_eq!(kinds, [Reaction, Mention, Thread, Dm]);
        assert!(got[0].unread && got[0].time == 30.0 && got[0].key == "k1");
        assert_eq!(got[2].thread_ts.as_deref(), Some("1.0"));
        assert_eq!(got[2].ts, "19.0");
    }

    #[test]
    fn an_answer_nothing_is_understood_of_is_a_failure() {
        assert!(parse_feed(&json!({"items": [{"item": {"type": "new_thing"}}]})).is_none());
        assert!(parse_feed(&json!({})).is_none());
        assert_eq!(parse_feed(&json!({"items": []})), Some(Vec::new()));
    }

    #[test]
    fn a_reaction_row_shows_who_reacted_and_the_message() {
        let entry = parse_entry(&json!({"feed_ts": "30", "item": {"type": "message_reaction",
            "message": {"channel": "C1", "ts": "10.0"}, "reaction": {"user": "U1", "name": "eyes"}}}))
        .unwrap();
        let message = json!({"ts": "10.0", "user": "ME", "bot_id": "B1", "text": "see <https://a.b|this>",
            "thread_ts": "2.0", "reactions": [{"name": "eyes", "count": 2, "users": ["U1", "U2"]}]});
        let got = item(entry, &message, &session());
        assert_eq!(got.user_id, "U1");
        assert_eq!(got.reaction, Some(("eyes".into(), 2, false)));
        assert_eq!(got.text, "see [this](https://a.b)");
        assert_eq!(got.thread_ts.as_deref(), Some("2.0"));
        assert!(!got.is_app);
    }

    #[test]
    fn a_thread_row_keeps_its_thread_without_any_reply() {
        let entry = parse_entry(&json!({"feed_ts": "1", "item": {"type": "thread_v2", "bundle_info":
            {"payload": {"thread_entry": {"channel_id": "C1", "thread_ts": "1.0"}}}}}))
        .unwrap();
        let got = item(entry, &json!({"ts": "1.0", "user": "U1"}), &session());
        assert_eq!(got.thread_ts.as_deref(), Some("1.0"));
    }

    #[test]
    fn search_permalinks_tell_the_thread_and_dms_are_newest_first() {
        assert_eq!(permalink_thread("https://x/p1?thread_ts=1.5&cid=C1").as_deref(), Some("1.5"));
        assert_eq!(permalink_thread("https://x/p1"), None);
        let counts = json!({"ims": [{"id": "D1", "latest": "5.0"}],
            "mpims": [{"id": "G1", "latest": "9.0", "has_unreads": true}, {"id": "G2"}]});
        assert_eq!(
            recent_dms(&counts),
            [("G1".into(), "9.0".into(), true), ("D1".into(), "5.0".into(), false)]
        );
    }
}
