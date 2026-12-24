//! `saved.*` is only served to browser sessions and is undocumented: the
//! `filter` and `mark` parameters below are assumed.
use super::*;
use crate::saved::{SavedAction, SavedEntry, SavedKey, SavedList, SavedUpdate};

/// A safety net against a cursor that never ends.
const MAX_PAGES: usize = 40;

pub(super) async fn run(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    action: SavedAction,
) {
    let mut wanted = None;
    let (change, seq) = match action {
        SavedAction::List { seq } => (None, seq),
        SavedAction::Mark { key, done, seq } => {
            let mut body = item(&key);
            wanted = Some((key, done));
            body["mark"] = json!(if done { "completed" } else { "uncompleted" });
            (Some(("saved.update", body)), seq)
        }
        SavedAction::Remove { key, seq } => (Some(("saved.delete", item(&key))), seq),
        SavedAction::Bodies { keys } => return bodies(api, session, tx, keys).await,
    };
    if let Some((method, body)) = change
        && let Err(e) = api.post(method, body).await
    {
        wanted = None;
        let failed = SavedUpdate::Failed(format!("{e:#}"));
        let _ = tx.send(BackendUpdate::Saved(failed)).await;
    }
    // Read back what Slack really has, rather than guessing.
    let result = list(api).await.map_err(|e| format!("{e:#}"));
    // Accepted but without effect would look like a dead button.
    if let (Ok(list), Some((key, done))) = (&result, wanted)
        && list.entries.iter().any(|e| e.key == key && e.done != done)
    {
        let failed = SavedUpdate::Failed("Slack n'a pas changé l'état de cet élément".into());
        let _ = tx.send(BackendUpdate::Saved(failed)).await;
    }
    let _ = tx
        .send(BackendUpdate::Saved(SavedUpdate::List { seq, result }))
        .await;
}

fn item((channel, ts): &SavedKey) -> Value {
    json!({"item_type": "message", "item_id": channel, "ts": ts})
}

/// The list as Slack gives it by default, then the completed items.
async fn list(api: &Api) -> Result<SavedList> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    pages(api, None, &mut seen, &mut entries).await?;
    // The filter is assumed: a refusal must not hide what was read.
    let completed_error = pages(api, Some("completed"), &mut seen, &mut entries)
        .await
        .err()
        .map(|e| format!("{e:#}"));
    Ok(SavedList {
        entries,
        completed_error,
    })
}

async fn pages(
    api: &Api,
    filter: Option<&str>,
    seen: &mut HashSet<SavedKey>,
    found: &mut Vec<SavedEntry>,
) -> Result<()> {
    let mut cursor = String::new();
    for _ in 0..MAX_PAGES {
        let mut query = vec![("limit", "50")];
        query.extend(filter.map(|f| ("filter", f)));
        if !cursor.is_empty() {
            query.push(("cursor", cursor.as_str()));
        }
        let body = api.get("saved.list", &query).await?;
        for entry in body["saved_items"].as_array().into_iter().flatten().filter_map(entry) {
            if seen.insert(entry.key.clone()) {
                found.push(entry);
            }
        }
        cursor = body["response_metadata"]["next_cursor"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if cursor.is_empty() {
            break;
        }
    }
    Ok(())
}

/// A saved message, grouped on what the item says of itself.
fn entry(v: &Value) -> Option<SavedEntry> {
    let state = v["state"].as_str().unwrap_or("");
    if state == "archived" || v["item_type"].as_str().is_some_and(|t| t != "message") {
        return None;
    }
    Some(SavedEntry {
        key: (v["item_id"].as_str()?.to_string(), v["ts"].as_str()?.to_string()),
        // An item put back in progress may keep its completion date.
        done: match state {
            "" => v["date_completed"].as_i64().unwrap_or(0) > 0,
            state => state == "completed",
        },
        saved_at: v["date_created"].as_i64().unwrap_or(0),
    })
}

async fn bodies(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    keys: Vec<SavedKey>,
) {
    for batch in keys.chunks(6) {
        let mut tasks = tokio::task::JoinSet::new();
        for key in batch.iter().cloned() {
            let (api, session) = (api.clone(), session.clone());
            tasks.spawn(async move {
                let found = body(&api, &session, &key).await;
                (key, found)
            });
        }
        let mut found = Vec::new();
        while let Some(done) = tasks.join_next().await {
            found.extend(done.ok());
        }
        let messages: Vec<SlackMessage> = found
            .iter()
            .filter_map(|(_, m)| m.as_ref().ok().cloned().flatten())
            .collect();
        load_message_images(api, session, tx, &messages);
        let _ = tx
            .send(BackendUpdate::Saved(SavedUpdate::Bodies(found)))
            .await;
    }
}

async fn body(
    api: &Api,
    session: &Session,
    (channel, ts): &SavedKey,
) -> Result<Option<SlackMessage>, String> {
    let exact = |body: Value| {
        let messages = body["messages"].as_array()?;
        let message = messages.iter().find(|m| m["ts"].as_str() == Some(ts))?;
        parse_message(message, channel, session)
    };
    let history = [
        ("channel", channel.as_str()),
        ("latest", ts),
        ("oldest", ts),
        ("inclusive", "true"),
        ("limit", "1"),
    ];
    match api.get("conversations.history", &history).await {
        Ok(body) => {
            if let Some(found) = exact(body) {
                return Ok(Some(found));
            }
        }
        Err(e) => return gone(e),
    }
    // A thread reply is not in the history.
    let replies = [("channel", channel.as_str()), ("ts", ts), ("limit", "200")];
    match api.get("conversations.replies", &replies).await {
        Ok(body) => Ok(exact(body)),
        Err(e) => gone(e),
    }
}

/// Only Slack saying so means there is nothing to read; anything else may work
/// the next time.
fn gone(e: anyhow::Error) -> Result<Option<SlackMessage>, String> {
    let text = format!("{e:#}");
    let missing = ["channel_not_found", "thread_not_found", "message_not_found", "not_in_channel"];
    if missing.iter().any(|code| text.contains(code)) {
        Ok(None)
    } else {
        Err(text)
    }
}

/// The messages around `ts`, oldest first, for a jump far back in time.
pub(super) async fn around(api: &Api, channel: &str, ts: &str) -> Result<Vec<Value>> {
    let older = [("channel", channel), ("latest", ts), ("inclusive", "true"), ("limit", "30")];
    let newer = [("channel", channel), ("oldest", ts), ("limit", "30")];
    let mut messages = Vec::new();
    for query in [&older[..], &newer[..]] {
        let body = api.get("conversations.history", query).await?;
        messages.extend(body["messages"].as_array().cloned().unwrap_or_default());
    }
    let time = |m: &Value| m["ts"].as_str().and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0);
    messages.sort_by(|a, b| time(a).total_cmp(&time(b)));
    messages.dedup_by(|a, b| a["ts"] == b["ts"]);
    Ok(messages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_are_grouped_on_their_own_state() {
        let read = |extra: Value| {
            let mut v = json!({"item_type": "message", "item_id": "C1", "ts": "1.2"});
            v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            entry(&v)
        };
        assert!(!read(json!({"state": "in_progress", "date_completed": 0})).unwrap().done);
        assert!(read(json!({"state": "completed"})).unwrap().done);
        assert!(read(json!({"date_completed": 5})).unwrap().done);
        assert!(!read(json!({"state": "in_progress", "date_completed": 5})).unwrap().done);
        assert_eq!(read(json!({"state": "archived"})), None);
        assert_eq!(read(json!({"item_type": "file"})), None);
    }
}
