//! "Appels d'équipe": past huddles, read from the root messages that huddles
//! leave in their conversation. No documented method lists them, so the most
//! recently active conversations are scanned, a page each. Read only.
use super::*;
use crate::service::CallEntry;
use tokio::task::JoinSet;

/// Conversations scanned, newest activity first.
const MAX_CONVERSATIONS: usize = 40;
const AT_ONCE: usize = 4;

/// The huddle a history message stands for, if it does.
fn call_of(message: &Value, channel_id: &str) -> Option<CallEntry> {
    let room = &message["room"];
    if message["subtype"] != "huddle_thread" || !room.is_object() {
        return None;
    }
    let ts = message["ts"].as_str()?;
    // Read as floats, like `huddle.rs` does.
    let date = |key: &str| room[key].as_f64().unwrap_or(0.0).max(0.0) as i64;
    let start = match date("date_start") {
        0 => ts.parse::<f64>().ok()? as i64,
        start => start,
    };
    let people = |key: &str| -> Vec<String> {
        let list = room[key].as_array().into_iter().flatten();
        list.filter_map(|u| u.as_str().map(String::from)).collect()
    };
    // Who came; `participants` only holds who is there right now.
    let mut participants = people("participant_history");
    if participants.is_empty() {
        participants = people("participants");
    }
    let end = date("date_end");
    Some(CallEntry {
        channel_id: channel_id.to_string(),
        ts: ts.to_string(),
        start,
        end,
        ongoing: end == 0 && room["has_ended"] != true,
        created_by: room["created_by"].as_str().unwrap_or_default().to_string(),
        participants,
        was_missed: room["was_missed"] == true,
    })
}

/// `ids` with the most recently active first, as far as `client.counts` says;
/// the others keep their order.
fn by_activity(mut ids: Vec<String>, counts: &Value) -> Vec<String> {
    let latest: HashMap<&str, f64> = ["channels", "mpims", "ims"]
        .iter()
        .flat_map(|key| counts[*key].as_array().into_iter().flatten())
        .filter_map(|c| Some((c["id"].as_str()?, c["latest"].as_str()?.parse().ok()?)))
        .collect();
    let at = |id: &String| latest.get(id.as_str()).copied().unwrap_or(0.0);
    ids.sort_by(|a, b| at(b).total_cmp(&at(a)));
    ids
}

pub(super) async fn load(
    api: &Arc<Api>,
    tx: &async_channel::Sender<BackendUpdate>,
    mut ids: Vec<String>,
) {
    // Session tokens only; without it the order the app gave is used.
    if api.cfg.cookie.is_some()
        && let Ok(counts) = api.post("client.counts", json!({})).await
    {
        ids = by_activity(ids, &counts);
    }
    let total = ids.len();
    ids.truncate(MAX_CONVERSATIONS);
    let scanned = ids.len();
    let mut rest = ids.into_iter();
    let mut running = JoinSet::new();
    let (mut calls, mut failed, mut error) = (Vec::new(), 0, None);
    loop {
        while running.len() < AT_ONCE
            && let Some(id) = rest.next()
        {
            let api = api.clone();
            running.spawn(async move {
                let query = [("channel", id.as_str()), ("limit", "100")];
                let body = api.get("conversations.history", &query).await;
                body.map(|body| {
                    let messages = body["messages"].as_array().into_iter().flatten();
                    messages.filter_map(|m| call_of(m, &id)).collect::<Vec<_>>()
                })
            });
        }
        let Some(done) = running.join_next().await else {
            break;
        };
        match done {
            Ok(Ok(found)) => calls.extend(found),
            Ok(Err(e)) => {
                failed += 1;
                error = Some(format!("{e:#}"));
            }
            Err(e) => {
                failed += 1;
                error = Some(e.to_string());
            }
        }
    }
    calls.sort_by_key(|c: &CallEntry| std::cmp::Reverse(c.start));
    let _ = tx
        .send(BackendUpdate::Calls {
            calls,
            scanned,
            total,
            failed,
            error,
        })
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_huddle_roots_are_calls() {
        let message = json!({"subtype": "huddle_thread", "ts": "100.5", "room": {
            "date_start": 90, "date_end": 3090.0, "created_by": "U1",
            "participant_history": ["U1", "U2"], "participants": [],
        }});
        let call = call_of(&message, "C1").unwrap();
        assert_eq!((call.start, call.end, call.ongoing), (90, 3090, false));
        assert_eq!(call.participants, ["U1", "U2"]);
        assert!(call_of(&json!({"ts": "1.0", "text": "salut"}), "C1").is_none());
        let live = json!({"subtype": "huddle_thread", "ts": "100.5", "room": {"date_end": 0}});
        let live = call_of(&live, "C1").unwrap();
        assert_eq!((live.start, live.ongoing), (100, true));
    }

    #[test]
    fn most_recent_conversations_come_first() {
        let counts = json!({"channels": [{"id": "C1", "latest": "5.0"}],
            "ims": [{"id": "D1", "latest": "9.0"}]});
        let ids = ["X", "C1", "D1"].map(String::from).to_vec();
        assert_eq!(by_activity(ids, &counts), ["D1", "C1", "X"]);
    }
}
