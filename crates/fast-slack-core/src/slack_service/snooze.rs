//! Whose notifications are paused: yours (`dnd.info`) and the people you have
//! a direct message with (`dnd.teamInfo`). Read only.
use super::*;
use crate::own::{Dnd, OwnUpdate};

const EVERY: Duration = Duration::from_secs(60);

/// Paused by hand (snooze), or inside the scheduled quiet hours.
pub(super) fn snoozed(body: &Value, now: i64) -> bool {
    let at = |key: &str| body[key].as_i64().unwrap_or(0);
    let on = |key: &str| body[key].as_bool() == Some(true);
    on("snooze_enabled")
        || (on("dnd_enabled")
            && at("next_dnd_start_ts") <= now
            && now < at("next_dnd_end_ts"))
}

pub(super) async fn watch(api: Arc<Api>, tx: async_channel::Sender<BackendUpdate>) {
    while !tx.is_closed() {
        match api.get("dnd.info", &[]).await {
            Ok(body) => {
                // Sent every time: the menu changes it too.
                let state = profile::dnd_state(&body, chrono::Utc::now().timestamp());
                if tx.send(BackendUpdate::Snoozed(state != Dnd::Off)).await.is_err() {
                    return;
                }
                let _ = tx.send(BackendUpdate::Own(OwnUpdate::Dnd(state))).await;
            }
            // Cosmetic: never worth an error on screen.
            Err(e) => tracing::warn!(error = %e, "do-not-disturb state unavailable"),
        }
        tokio::time::sleep(EVERY).await;
    }
}

/// Between two batches, then between two rounds.
const BATCH_PAUSE: Duration = Duration::from_secs(3);
const TEAM_EVERY: Duration = Duration::from_secs(120);

/// The other person of every one-to-one conversation, once each.
fn dm_peers(channels: &[SlackChannel], me: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    channels
        .iter()
        .filter(|c| c.kind == ChannelKind::Dm && c.member_ids.len() <= 2)
        .filter_map(|c| c.dm_peer_id(me))
        .filter(|peer| *peer != me && seen.insert(*peer))
        .map(str::to_string)
        .collect()
}

fn team_paused(body: &Value, now: i64) -> Vec<(String, bool)> {
    body["users"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(id, state)| (id.clone(), snoozed(state, now)))
        .collect()
}

pub(super) async fn watch_team(
    api: Arc<Api>,
    channels: Vec<SlackChannel>,
    me: String,
    tx: async_channel::Sender<BackendUpdate>,
) {
    let peers = dm_peers(&channels, &me);
    while !peers.is_empty() && !tx.is_closed() {
        for batch in peers.chunks(50) {
            let users = batch.join(",");
            match api.get("dnd.teamInfo", &[("users", &users)]).await {
                Ok(body) => {
                    let states = team_paused(&body, chrono::Utc::now().timestamp());
                    if tx.send(BackendUpdate::DmPaused(states)).await.is_err() {
                        return;
                    }
                }
                Err(e) => tracing::warn!(error = %e, "do-not-disturb state unavailable"),
            }
            tokio::time::sleep(BATCH_PAUSE).await;
        }
        tokio::time::sleep(TEAM_EVERY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn team_pauses_are_read_per_person() {
        let body = json!({"users": {
            "U2": {"dnd_enabled": true, "next_dnd_start_ts": 40, "next_dnd_end_ts": 60},
            "U3": {"dnd_enabled": false},
        }});
        let mut states = team_paused(&body, 50);
        states.sort();
        assert_eq!(states, [("U2".to_string(), true), ("U3".to_string(), false)]);
    }

    #[test]
    fn snooze_and_quiet_hours_are_both_paused() {
        assert!(snoozed(&json!({"snooze_enabled": true}), 50));
        let hours = json!({"dnd_enabled": true, "next_dnd_start_ts": 40, "next_dnd_end_ts": 60});
        assert!(snoozed(&hours, 50));
        assert!(!snoozed(&hours, 30));
        assert!(!snoozed(&hours, 60));
        assert!(!snoozed(&json!({"dnd_enabled": false}), 50));
    }
}
