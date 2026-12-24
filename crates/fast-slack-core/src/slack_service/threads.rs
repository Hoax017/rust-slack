//! The threads view. `subscriptions.thread.getView` and `.mark` are
//! undocumented and only served to browser sessions. Assumed shapes:
//! getView (form `current_ts`, `limit`) answers `{threads: [{root_msg:
//! {channel, ts, reply_count, reply_users, reply_users_count, last_read,
//! latest_reply, ..}, latest_replies: [..], unread_replies: [..]}], has_more}`,
//! the next page starting at the last thread's `last_read`; mark takes form
//! `channel`, `thread_ts`, `ts`, `read`.
use super::*;
use crate::threads::{ThreadReply, ThreadSummary, ThreadsAction, ThreadsUpdate};
use std::time::SystemTime;

const PAGE: &str = "20";

pub(super) async fn run(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    action: ThreadsAction,
) {
    let update = match action {
        ThreadsAction::Load { before, known } => {
            match load(api, session, tx, before, &known).await {
                Ok(update) => update,
                Err(e) => ThreadsUpdate::LoadFailed(format!("{e:#}")),
            }
        }
        ThreadsAction::Expand { channel_id, thread_ts } => {
            let replies = expand(api, session, tx, &channel_id, &thread_ts)
                .await
                .map_err(|e| format!("{e:#}"));
            ThreadsUpdate::Expanded { channel_id, thread_ts, replies }
        }
        ThreadsAction::Reply { channel_id, thread_ts, text, broadcast, pending_id } => {
            let result = reply(api, session, &channel_id, &thread_ts, &text, broadcast)
                .await
                .map(Box::new)
                .map_err(|e| format!("{e:#}"));
            ThreadsUpdate::Replied { channel_id, thread_ts, pending_id, text, result }
        }
        ThreadsAction::Mark { channel_id, thread_ts, ts } => {
            if api.cfg.cookie.is_none() {
                return;
            }
            let fields = [
                ("channel", channel_id.clone()),
                ("thread_ts", thread_ts.clone()),
                ("ts", ts),
                ("read", "1".to_string()),
            ];
            match api.post_form("subscriptions.thread.mark", &fields).await {
                Ok(_) => return,
                Err(e) => {
                    tracing::warn!(error = %e, "mark thread as read failed");
                    ThreadsUpdate::MarkFailed { channel_id, thread_ts }
                }
            }
        }
    };
    let _ = tx.send(BackendUpdate::Threads(update)).await;
}

fn parse_reply(v: &Value, channel_id: &str, session: &Session) -> Option<ThreadReply> {
    Some(ThreadReply {
        message: parse_message(v, channel_id, session)?,
        broadcast: v["subtype"].as_str() == Some("thread_broadcast"),
    })
}

/// Parses replies in time order, each once, without the parent.
fn parse_replies<'a>(
    raw: impl Iterator<Item = &'a Value>,
    root_ts: &str,
    channel_id: &str,
    session: &Session,
) -> Vec<ThreadReply> {
    let mut replies: Vec<ThreadReply> = raw
        .filter(|m| m["ts"].as_str() != Some(root_ts))
        .filter_map(|m| parse_reply(m, channel_id, session))
        .collect();
    let time = |r: &ThreadReply| r.message.id.parse::<f64>().unwrap_or(0.0);
    replies.sort_by(|a, b| time(a).total_cmp(&time(b)));
    replies.dedup_by(|a, b| a.message.id == b.message.id);
    replies
}

fn parse_thread(v: &Value, session: &Session) -> Option<ThreadSummary> {
    let root_msg = &v["root_msg"];
    let channel_id = root_msg["channel"].as_str()?.to_string();
    let root = parse_reply(root_msg, &channel_id, session)?;
    let list = |key: &str| v[key].as_array().into_iter().flatten();
    let replies = parse_replies(
        list("latest_replies").chain(list("unread_replies")),
        &root.message.id,
        &channel_id,
        session,
    );
    let reply_users: Vec<&str> = root_msg["reply_users"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut participants = vec![root.message.user_id.clone()];
    let mut repliers: Vec<&str> = Vec::new();
    for id in reply_users
        .into_iter()
        .chain(replies.iter().map(|r| r.message.user_id.as_str()))
    {
        if !repliers.contains(&id) {
            repliers.push(id);
        }
        if !participants.iter().any(|p| p == id) {
            participants.push(id.to_string());
        }
    }
    let others = root_msg["reply_users_count"]
        .as_u64()
        .map_or(0, |n| (n as usize).saturating_sub(repliers.len())) as u32;
    let time = |key: &str| root_msg[key].as_str().and_then(|t| t.parse::<f64>().ok());
    let unread = list("unread_replies").next().is_some()
        || matches!((time("last_read"), time("latest_reply")), (Some(read), Some(last)) if read < last);
    Some(ThreadSummary {
        channel: None,
        reply_count: root.message.reply_count.max(replies.len() as u32),
        channel_id,
        root,
        replies,
        participants,
        others,
        unread,
    })
}

async fn load(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    before: Option<String>,
    known: &[String],
) -> Result<ThreadsUpdate> {
    anyhow::ensure!(
        api.cfg.cookie.is_some(),
        "les fils de discussion demandent la session du navigateur"
    );
    let older = before.is_some();
    let current_ts = before.unwrap_or_else(|| {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        format!("{}.{:06}", now.as_secs(), now.subsec_micros())
    });
    let body = api
        .post_form(
            "subscriptions.thread.getView",
            &[("current_ts", current_ts), ("limit", PAGE.to_string())],
        )
        .await?;
    // An unexpected answer must not look like "no thread".
    let raw = body["threads"]
        .as_array()
        .context("réponse de Slack inattendue")?;
    let mut threads: Vec<ThreadSummary> =
        raw.iter().filter_map(|t| parse_thread(t, session)).collect();
    anyhow::ensure!(
        raw.is_empty() || !threads.is_empty(),
        "réponse de Slack illisible"
    );
    let next = (body["has_more"].as_bool() == Some(true))
        .then(|| {
            // As emacs-slack pages it.
            raw.last()?["root_msg"]["last_read"]
                .as_str()
                .map(str::to_string)
        })
        .flatten();
    // Name the conversations the sidebar does not list.
    let mut names: HashMap<String, Option<(String, ChannelKind)>> = HashMap::new();
    for thread in &mut threads {
        let id = &thread.channel_id;
        if known.contains(id) {
            continue;
        }
        if !names.contains_key(id) {
            let found = api.get("conversations.info", &[("channel", id)]).await;
            let name = found
                .ok()
                .and_then(|b| parse_channel(&b["channel"], &session.me, &session.users))
                .map(|c| (c.name, c.kind));
            names.insert(id.clone(), name);
        }
        thread.channel = names[id].clone();
    }
    let messages: Vec<SlackMessage> = threads
        .iter()
        .flat_map(|t| std::iter::once(&t.root).chain(&t.replies))
        .map(|r| r.message.clone())
        .collect();
    load_message_images(api, session, tx, &messages);
    load_photos(api, session, tx, threads.iter().flat_map(|t| t.participants.iter().map(String::as_str)));
    Ok(ThreadsUpdate::Loaded { threads, next, older })
}

async fn expand(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    channel_id: &str,
    thread_ts: &str,
) -> Result<Vec<ThreadReply>> {
    let raw = api
        .paged(
            "conversations.replies",
            "messages",
            &[("channel", channel_id), ("ts", thread_ts)],
        )
        .await?;
    let replies = parse_replies(raw.iter(), thread_ts, channel_id, session);
    let messages: Vec<SlackMessage> = replies.iter().map(|r| r.message.clone()).collect();
    load_message_images(api, session, tx, &messages);
    Ok(replies)
}

async fn reply(
    api: &Api,
    session: &Session,
    channel_id: &str,
    thread_ts: &str,
    text: &str,
    broadcast: bool,
) -> Result<ThreadReply> {
    let mut body = json!({
        "channel": channel_id,
        "thread_ts": thread_ts,
        "text": rich_links(&link_mentions(&escape(text), &session.users)),
    });
    if broadcast {
        body["reply_broadcast"] = json!(true);
    }
    let sent = api.post("chat.postMessage", body).await?;
    let mut reply = parse_reply(&sent["message"], channel_id, session)
        .context("no message in response")?;
    reply.message.user_id = session.me.clone();
    reply.broadcast |= broadcast;
    Ok(reply)
}
