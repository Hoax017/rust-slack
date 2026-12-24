//! Your own status, presence and notification pause. Writes only happen on a
//! click in the avatar menu.
use super::*;
use crate::own::{Dnd, OwnAction, OwnProfile, OwnUpdate, Presence};

const PRESENCE_EVERY: Duration = Duration::from_secs(60);

fn parse_profile(v: &Value) -> OwnProfile {
    let text = |key: &str| v[key].as_str().unwrap_or("").to_string();
    OwnProfile {
        real_name: text("real_name"),
        display_name: text("display_name"),
        title: text("title"),
        email: text("email"),
        phone: text("phone"),
        status_emoji: text("status_emoji").trim_matches(':').to_string(),
        // Slack escapes these three; sent back as is they would be twice.
        status_text: text("status_text")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    }
}

/// The `profile` field of `users.profile.set`.
fn status_body(emoji: &str, text: &str) -> Value {
    let emoji = match emoji {
        "" => String::new(),
        name => format!(":{name}:"),
    };
    // Slack refuses more than 100 characters.
    let text: String = text.chars().take(100).collect();
    json!({"status_emoji": emoji, "status_text": text, "status_expiration": 0})
}

fn parse_presence(v: &Value) -> Presence {
    Presence {
        away: v["presence"].as_str() != Some("active"),
        manual_away: v["manual_away"].as_bool() == Some(true),
    }
}

pub(super) fn dnd_state(body: &Value, now: i64) -> Dnd {
    let at = |key: &str| body[key].as_i64().unwrap_or(0);
    let on = |key: &str| body[key].as_bool() == Some(true);
    if on("snooze_enabled") {
        Dnd::Snoozed(at("snooze_endtime"))
    } else if on("dnd_enabled")
        && at("next_dnd_start_ts") <= now
        && now < at("next_dnd_end_ts")
    {
        Dnd::Quiet(at("next_dnd_end_ts"))
    } else {
        Dnd::Off
    }
}

/// Without a `user`, `users.getPresence` answers about yourself.
async fn presence(api: &Api) -> Result<OwnUpdate> {
    let body = api.get("users.getPresence", &[]).await?;
    let mut presence = parse_presence(&body);
    if !presence.manual_away && super::keep_active::announced_active().is_some() {
        presence.away = false;
    }
    Ok(OwnUpdate::Presence(presence))
}

async fn send_dnd(api: &Api, tx: &async_channel::Sender<BackendUpdate>) -> Result<()> {
    let body = api.get("dnd.info", &[]).await?;
    let state = dnd_state(&body, chrono::Utc::now().timestamp());
    let _ = tx.send(BackendUpdate::Snoozed(state != Dnd::Off)).await;
    let _ = tx.send(BackendUpdate::Own(OwnUpdate::Dnd(state))).await;
    Ok(())
}

pub(super) async fn watch(api: Arc<Api>, tx: async_channel::Sender<BackendUpdate>) {
    while !tx.is_closed() {
        match presence(&api).await {
            Ok(update) => {
                if tx.send(BackendUpdate::Own(update)).await.is_err() {
                    return;
                }
            }
            Err(e) => tracing::debug!(error = %e, "own presence unavailable"),
        }
        tokio::select! {
            _ = tokio::time::sleep(PRESENCE_EVERY) => {}
            _ = super::keep_active::CHANGED.notified() => {}
        }
    }
}

pub(super) async fn run(
    api: &Api,
    me: &str,
    tx: &async_channel::Sender<BackendUpdate>,
    action: OwnAction,
) -> Result<()> {
    match action {
        // Opening the menu: one refusal must not hide the rest, nor raise a
        // banner.
        OwnAction::Load => {
            match api.get("users.profile.get", &[]).await {
                Ok(body) => {
                    let profile = parse_profile(&body["profile"]);
                    let _ = tx.send(BackendUpdate::Own(OwnUpdate::Profile(profile))).await;
                }
                Err(e) => tracing::warn!(error = %e, "own profile unavailable"),
            }
            match presence(api).await {
                Ok(update) => {
                    let _ = tx.send(BackendUpdate::Own(update)).await;
                }
                Err(e) => tracing::warn!(error = %e, "own presence unavailable"),
            }
            if let Err(e) = send_dnd(api, tx).await {
                tracing::warn!(error = %e, "do-not-disturb state unavailable");
            }
        }
        OwnAction::SetStatus { emoji, text } => {
            let body = status_body(&emoji, &text);
            let update = match api
                .post_form("users.profile.set", &[("profile", body.to_string())])
                .await
            {
                Ok(_) => OwnUpdate::StatusSaved {
                    user_id: me.to_string(),
                    emoji: replace_emojis(body["status_emoji"].as_str().unwrap_or("")),
                    name: emoji,
                    text: body["status_text"].as_str().unwrap_or("").to_string(),
                },
                Err(e) => OwnUpdate::StatusFailed(format!("{e:#}")),
            };
            let _ = tx.send(BackendUpdate::Own(update)).await;
        }
        OwnAction::SetAway(away) => {
            let value = if away { "away" } else { "auto" };
            api.post_form("users.setPresence", &[("presence", value.into())])
                .await?;
            // Show what Slack says, not what was asked.
            let _ = tx.send(BackendUpdate::Own(presence(api).await?)).await;
        }
        OwnAction::Snooze(minutes) => {
            api.post_form("dnd.setSnooze", &[("num_minutes", minutes.to_string())])
                .await?;
            send_dnd(api, tx).await?;
        }
        OwnAction::Resume => {
            let body = api.get("dnd.info", &[]).await?;
            let method = match dnd_state(&body, chrono::Utc::now().timestamp()) {
                Dnd::Snoozed(_) => Some("dnd.endSnooze"),
                Dnd::Quiet(_) => Some("dnd.endDnd"),
                Dnd::Off => None,
            };
            if let Some(method) = method {
                api.post_form(method, &[]).await?;
            }
            send_dnd(api, tx).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_is_sent_with_colons_and_cut_at_100_characters() {
        let body = status_body("palm_tree", &"é".repeat(120));
        assert_eq!(body["status_emoji"], ":palm_tree:");
        assert_eq!(body["status_text"].as_str().unwrap().chars().count(), 100);
        assert_eq!(body["status_expiration"], 0);
        let cleared = status_body("", "");
        assert_eq!(cleared["status_emoji"], "");
        assert_eq!(cleared["status_text"], "");
    }

    #[test]
    fn manual_away_is_told_apart_from_inactivity() {
        let idle = parse_presence(&json!({"presence": "away", "manual_away": false}));
        assert!(idle.away && !idle.manual_away);
        let by_hand = parse_presence(&json!({"presence": "away", "manual_away": true}));
        assert!(by_hand.manual_away);
    }

    #[test]
    fn a_snooze_and_quiet_hours_are_told_apart() {
        let snooze = json!({"snooze_enabled": true, "snooze_endtime": 90});
        assert_eq!(dnd_state(&snooze, 50), Dnd::Snoozed(90));
        let hours = json!({"dnd_enabled": true, "next_dnd_start_ts": 40, "next_dnd_end_ts": 60});
        assert_eq!(dnd_state(&hours, 50), Dnd::Quiet(60));
        assert_eq!(dnd_state(&hours, 70), Dnd::Off);
    }
}
