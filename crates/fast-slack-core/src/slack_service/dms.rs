//! What the "Messages directs" list asks for, read only and paced: the last
//! message of the rows on screen, and who paused their notifications.
use super::*;
use crate::service::DmPreview;
use std::time::Instant;

/// The rows on screen that still miss something.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Visible {
    /// (conversation, time of its last message), top row first.
    pub previews: Vec<(String, f64)>,
    /// Other person of the one-to-one rows.
    pub peers: Vec<String>,
}

/// `conversations.history` also refreshes the open conversation: after a first
/// screenful, previews take a small share of its budget.
const BURST: u32 = 8;
const PREVIEW_EVERY: Duration = Duration::from_millis(1500);
const RETRY: Duration = Duration::from_secs(60);
const DND_EVERY: Duration = Duration::from_secs(60);
/// Between two `dnd.*` calls, however fast the list scrolls.
const DND_GAP: Duration = Duration::from_millis(1500);

/// Starts both workers; the returned sender takes the rows on screen.
pub(super) fn start(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    channels: &[SlackChannel],
    view: watch::Receiver<(Option<String>, Option<String>, Option<String>)>,
) -> watch::Sender<Visible> {
    let dms = || channels.iter().filter(|c| c.kind == ChannelKind::Dm);
    // Group rows stack the photos of their members.
    load_photos(api, session, tx, dms().flat_map(|c| c.member_ids.iter().map(String::as_str)));
    let peers = dms()
        .filter(|c| c.member_ids.len() <= 2)
        .filter_map(|c| Some((c.id.clone(), c.dm_peer_id(&session.me)?.to_string())))
        .collect();
    let (visible_tx, visible_rx) = watch::channel(Visible::default());
    tokio::spawn(previews(api.clone(), session.clone(), visible_rx.clone(), tx.clone()));
    tokio::spawn(paused(api.clone(), session.me.clone(), peers, view, visible_rx, tx.clone()));
    visible_tx
}

/// A burst, then one call per period.
struct Pace {
    tokens: u32,
    refilled: Instant,
}

impl Pace {
    /// How long to wait before the next call; takes a token when zero.
    fn take(&mut self, now: Instant) -> Duration {
        let earned = (now - self.refilled).as_millis() / PREVIEW_EVERY.as_millis();
        if earned > 0 {
            self.tokens = self.tokens.saturating_add(earned.min(BURST as u128) as u32).min(BURST);
            self.refilled = now;
        }
        if self.tokens == 0 {
            return PREVIEW_EVERY.saturating_sub(now - self.refilled);
        }
        self.tokens -= 1;
        Duration::ZERO
    }
}

/// The last fetch of a conversation: what was asked, when, whether it worked.
struct Done {
    latest: f64,
    at: Instant,
    ok: bool,
}

/// The first row still to fetch.
fn due<'a>(
    wanted: &'a [(String, f64)],
    done: &HashMap<String, Done>,
    now: Instant,
) -> Option<&'a (String, f64)> {
    wanted.iter().find(|(id, latest)| match done.get(id) {
        None => true,
        Some(d) if !d.ok => now - d.at >= RETRY,
        Some(d) => *latest > d.latest,
    })
}

async fn previews(
    api: Arc<Api>,
    session: Arc<Session>,
    mut visible: watch::Receiver<Visible>,
    tx: async_channel::Sender<BackendUpdate>,
) {
    let mut done = HashMap::new();
    let mut pace = Pace {
        tokens: BURST,
        refilled: Instant::now(),
    };
    loop {
        // Read again before every call: rows scrolled away are dropped.
        let wanted = visible.borrow_and_update().previews.clone();
        let wait = match due(&wanted, &done, Instant::now()) {
            None => RETRY,
            Some((channel_id, latest)) => {
                let wait = pace.take(Instant::now());
                if wait.is_zero() {
                    let preview = last_message(&api, &session, &tx, channel_id).await;
                    done.insert(
                        channel_id.clone(),
                        Done {
                            latest: *latest,
                            at: Instant::now(),
                            ok: preview.is_ok(),
                        },
                    );
                    match preview {
                        Ok(preview) => {
                            let update = BackendUpdate::DmPreview {
                                channel_id: channel_id.clone(),
                                latest: *latest,
                                preview,
                            };
                            if tx.send(update).await.is_err() {
                                return;
                            }
                        }
                        Err(e) => tracing::warn!(error = %e, "preview unavailable"),
                    }
                    continue;
                }
                wait
            }
        };
        tokio::select! {
            changed = visible.changed() => if changed.is_err() { return },
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

/// `None` for a conversation without any message.
async fn last_message(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    channel_id: &str,
) -> Result<Option<DmPreview>> {
    let body = api
        .get("conversations.history", &[("channel", channel_id), ("limit", "1")])
        .await?;
    let Some(message) = body["messages"]
        .get(0)
        .and_then(|m| parse_message(m, channel_id, session))
    else {
        return Ok(None);
    };
    request_emojis(api, session, tx, shortcodes(&message.text));
    Ok(Some(DmPreview {
        ts: message.id.parse().unwrap_or(0.0),
        user_id: message.user_id,
        author_name: message.author_name,
        text: message.text,
    }))
}

/// `dnd.teamInfo`: the pause of each asked person, in one call.
fn team_paused(body: &Value, now: i64) -> Vec<(String, bool)> {
    body["users"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(id, state)| (id.clone(), snooze::snoozed(state, now)))
        .collect()
}

/// The person across the open conversation through `dnd.info`, for the band
/// above the composer; the others on screen in one batch, for their "z".
async fn paused(
    api: Arc<Api>,
    me: String,
    mut peers: HashMap<String, String>,
    mut view: watch::Receiver<(Option<String>, Option<String>, Option<String>)>,
    mut visible: watch::Receiver<Visible>,
    tx: async_channel::Sender<BackendUpdate>,
) {
    let mut asked: HashMap<String, Instant> = HashMap::new();
    // When a conversation unknown at the start was last looked up.
    let mut looked_up: HashMap<String, Instant> = HashMap::new();
    while !tx.is_closed() {
        let channel = view.borrow_and_update().0.clone();
        // A conversation opened after the start is not in the list yet.
        if let Some(id) = channel.as_deref().filter(|id| id.starts_with('D'))
            && !peers.contains_key(id)
            && looked_up.get(id).is_none_or(|at| at.elapsed() >= RETRY)
        {
            looked_up.insert(id.to_string(), Instant::now());
            if let Ok(body) = api.get("conversations.info", &[("channel", id)]).await
                && let Some(user) = body["channel"]["user"].as_str()
            {
                peers.insert(id.to_string(), user.to_string());
            }
        }
        let open = channel
            .and_then(|id| peers.get(&id).cloned())
            .filter(|user| *user != me);
        let stale = |user: &str, asked: &HashMap<String, Instant>| {
            asked.get(user).is_none_or(|at| at.elapsed() >= DND_EVERY)
        };
        let now = chrono::Utc::now().timestamp();
        let answer = if let Some(user) = open.as_deref().filter(|u| stale(u, &asked)) {
            asked.insert(user.to_string(), Instant::now());
            Some(api.get("dnd.info", &[("user", user)]).await.map(|body| {
                vec![(user.to_string(), snooze::snoozed(&body, now))]
            }))
        } else {
            let batch: Vec<String> = visible
                .borrow_and_update()
                .peers
                .iter()
                .filter(|u| Some(u.as_str()) != open.as_deref() && stale(u, &asked))
                .take(50)
                .cloned()
                .collect();
            if batch.is_empty() {
                None
            } else {
                asked.extend(batch.iter().map(|u| (u.clone(), Instant::now())));
                let users = batch.join(",");
                Some(
                    api.get("dnd.teamInfo", &[("users", &users)])
                        .await
                        .map(|body| team_paused(&body, now)),
                )
            }
        };
        let called = answer.is_some();
        match answer {
            Some(Ok(states)) => {
                if tx.send(BackendUpdate::DmPaused(states)).await.is_err() {
                    return;
                }
            }
            // Cosmetic: never worth an error on screen.
            Some(Err(e)) => tracing::warn!(error = %e, "do-not-disturb state unavailable"),
            None => {}
        }
        if called {
            tokio::time::sleep(DND_GAP).await;
            continue;
        }
        tokio::select! {
            changed = view.changed() => if changed.is_err() { return },
            changed = visible.changed() => if changed.is_err() { return },
            _ = tokio::time::sleep(Duration::from_secs(10)) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_then_one_call_per_period() {
        let start = Instant::now();
        let mut pace = Pace {
            tokens: BURST,
            refilled: start,
        };
        for _ in 0..BURST {
            assert!(pace.take(start).is_zero());
        }
        assert_eq!(pace.take(start), PREVIEW_EVERY);
        assert!(pace.take(start + PREVIEW_EVERY).is_zero());
        assert!(!pace.take(start + PREVIEW_EVERY).is_zero());
    }

    #[test]
    fn rows_are_fetched_once_until_a_newer_message() {
        let now = Instant::now();
        let wanted = vec![("D1".to_string(), 10.0), ("D2".to_string(), 0.0)];
        let mut done = HashMap::new();
        assert_eq!(due(&wanted, &done, now).unwrap().0, "D1");
        done.insert("D1".to_string(), Done { latest: 10.0, at: now, ok: true });
        assert_eq!(due(&wanted, &done, now).unwrap().0, "D2");
        done.insert("D2".to_string(), Done { latest: 0.0, at: now, ok: false });
        assert!(due(&wanted, &done, now).is_none());
        // A failure is tried again later, a success only for a new message.
        assert_eq!(due(&wanted, &done, now + RETRY).unwrap().0, "D2");
        let newer = vec![("D1".to_string(), 11.0)];
        assert_eq!(due(&newer, &done, now).unwrap().0, "D1");
    }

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
}
