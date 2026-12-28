//! The secondary buttons: side lists, stars, notifications, saved items,
//! bookmarks, editing. Several of these methods are only served to browser
//! sessions and are undocumented.
use super::*;
use super::outbox;
use crate::service::{Action, ChannelPref, NotifyPrefs, PanelKind, PanelRow, PanelTarget};

pub(super) async fn run(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    action: Action,
) {
    let result: Result<Option<BackendUpdate>> = async {
        Ok(match action {
            // Sends its own reply, errors included.
            Action::Calls { channel_ids } => {
                super::calls::load(api, tx, channel_ids).await;
                None
            }
            Action::Threads(action) => {
                threads::run(api, session, tx, action).await;
                None
            }
            Action::Saved(action) => {
                saved::run(api, session, tx, action).await;
                None
            }
            Action::RefreshActivity => {
                super::activity::wake();
                None
            }
            Action::Panel { kind, channel_id } => Some(BackendUpdate::Panel {
                rows: panel(api, session, kind, &channel_id).await?,
                kind,
            }),
            Action::Outbox(action) => {
                outbox::run(api, session, tx, action).await;
                None
            }
            Action::Directory(request) => {
                super::directory::run(api, session, tx, request).await;
                None
            }
            Action::Files(request) => {
                super::file_hub::run(api, session, tx, request).await;
                None
            }
            Action::Canvas { channel_id } => {
                let info = api
                    .get("conversations.info", &[("channel", &channel_id)])
                    .await?;
                match info["channel"]["properties"]["canvas"]["file_id"].as_str() {
                    Some(file) => {
                        let file = api.get("files.info", &[("file", file)]).await?;
                        file["file"]["permalink"]
                            .as_str()
                            .map(|u| BackendUpdate::OpenUrl(u.to_string()))
                    }
                    None => Some(BackendUpdate::Notice(
                        "Pas encore de canvas dans cette conversation".into(),
                    )),
                }
            }
            Action::Star {
                channel_id,
                starred,
            } => {
                set_star(api, &channel_id, starred).await?;
                None
            }
            Action::Notify {
                channel_id,
                name: pref,
                value,
                label,
                unmute,
            } => {
                let body = |name: &str, value: &str| {
                    json!({
                        "channel_id": channel_id, "name": name, "value": value,
                        "global": false,
                    })
                };
                // One after the other: the level first, then the sound.
                api.post("users.prefs.setNotifications", body(pref, value)).await?;
                if unmute {
                    api.post("users.prefs.setNotifications", body("muted", "false"))
                        .await?;
                }
                let notice = BackendUpdate::Notice(format!("Notifications : {label}"));
                let _ = tx.send(notice).await;
                notify_prefs(api).await
            }
            Action::Prefs => notify_prefs(api).await,
            Action::Leave { channel_id } => {
                api.post("conversations.leave", json!({ "channel": channel_id }))
                    .await?;
                Some(BackendUpdate::ChannelRemoved { channel_id })
            }
            Action::Close { channel_id } => {
                api.post("conversations.close", json!({ "channel": channel_id }))
                    .await?;
                Some(BackendUpdate::ChannelRemoved { channel_id })
            }
            Action::Save {
                channel_id,
                message_id,
            } => {
                let body = json!({"item_type": "message", "item_id": channel_id, "ts": message_id});
                // The same button takes it off the list. `saved.add` succeeds
                // twice, so look first.
                let list = api.get("saved.list", &[("limit", "50")]).await?;
                let saved = list["saved_items"].as_array().into_iter().flatten().any(|i| {
                    i["item_id"].as_str() == Some(channel_id.as_str())
                        && i["ts"].as_str() == Some(message_id.as_str())
                });
                let (method, done) = if saved {
                    ("saved.delete", "Retiré de « Plus tard »")
                } else {
                    ("saved.add", "Enregistré pour plus tard")
                };
                api.post(method, body).await?;
                Some(BackendUpdate::Notice(done.into()))
            }
            Action::Edit {
                channel_id,
                message_id,
                text,
            } => {
                let text = rich_links(&link_mentions(&escape(&text), &session.users));
                // `chat.update` escapes `<url|label>` unless told not to.
                let body = json!({
                    "channel": channel_id, "ts": message_id, "text": text, "parse": "none",
                });
                api.post("chat.update", body).await?;
                Some(BackendUpdate::Notice("Message modifié".into()))
            }
            Action::Bookmark { channel_id, url } => {
                let title = url.split("://").nth(1).unwrap_or(&url);
                let body = json!({
                    "channel_id": channel_id, "type": "link", "link": url,
                    "title": title.chars().take(60).collect::<String>(),
                });
                api.post("bookmarks.add", body).await?;
                Some(BackendUpdate::Notice("Lien ajouté aux signets".into()))
            }
            Action::Unbookmark { channel_id, url } => {
                let list = api
                    .get("bookmarks.list", &[("channel_id", &channel_id)])
                    .await?;
                let found = list["bookmarks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|b| b["link"].as_str() == Some(url.as_str()))
                    .and_then(|b| b["id"].as_str());
                match found {
                    Some(id) => {
                        let body = json!({"channel_id": channel_id, "bookmark_id": id});
                        api.post("bookmarks.remove", body).await?;
                        Some(BackendUpdate::Notice("Signet retiré".into()))
                    }
                    None => Some(BackendUpdate::Notice("Ce lien n'est pas en signet".into())),
                }
            }
            // Served by `moves`, one at a time.
            Action::Move { .. } | Action::NewSection { .. } => None,
            Action::Own(action) => {
                profile::run(api, &session.me, tx, action).await?;
                None
            }
            Action::DownloadFiles { files } => {
                let home = std::env::var_os("HOME").context("dossier personnel introuvable")?;
                let dir = std::path::PathBuf::from(home).join("Downloads");
                let mut saved = 0;
                for (name, url) in &files {
                    let html = name.ends_with(".html") || name.ends_with(".htm");
                    match fetch_private(api, url, html).await {
                        Ok(bytes) => {
                            crate::own::record_download(&save_new(&dir, name, &bytes)?);
                            saved += 1;
                        }
                        Err(e) => tracing::warn!(error = %e, "download failed"),
                    }
                }
                Some(if saved == files.len() {
                    BackendUpdate::Notice(format!("{saved} fichier(s) dans Téléchargements"))
                } else {
                    BackendUpdate::Error(format!(
                        "Téléchargement : {saved} fichier(s) sur {}",
                        files.len()
                    ))
                })
            }
            Action::Image { url } => {
                let path = cache_private(api, &url, "fast-slack-images", "png")
                    .await
                    .inspect_err(|e| tracing::warn!(error = %e, "image download failed"))
                    .ok();
                Some(BackendUpdate::ImageReady { url, path })
            }
            Action::RevealDownload { name, url } => {
                let home = std::env::var_os("HOME").context("dossier personnel introuvable")?;
                let dir = std::path::PathBuf::from(home).join("Downloads");
                let html = name.ends_with(".html") || name.ends_with(".htm");
                let bytes = fetch_private(api, &url, html).await?;
                let path = save_new(&dir, &name, &bytes)?;
                crate::own::record_download(&path);
                Some(BackendUpdate::Downloaded { path })
            }
            Action::Video { url } => Some(BackendUpdate::VideoReady {
                path: cache_private(api, &url, "fast-slack-video", "mp4").await?,
                url,
            }),
            Action::Audio { url } => Some(BackendUpdate::AudioReady {
                path: cache_private(api, &url, "fast-slack-audio", "m4a").await?,
                url,
            }),
            Action::CreateChannel { name, private } => {
                let body = api
                    .post(
                        "conversations.create",
                        json!({ "name": name, "is_private": private }),
                    )
                    .await?;
                parse_channel(&body["channel"], &session.me, &session.users)
                    .map(|c| BackendUpdate::OpenChannel(Box::new(c)))
            }
            Action::RemovePreview { channel_id, message_id, attachment } => {
                // It refuses a JSON body.
                let fields = [("channel", channel_id), ("ts", message_id), ("attachment", attachment.to_string())];
                api.post_form("chat.deleteAttachment", &fields).await?;
                None
            }
            Action::OpenDm { user_id } => {
                let body = api
                    .post("conversations.open", json!({ "users": user_id }))
                    .await?;
                let channel = json!({
                    "id": body["channel"]["id"], "is_im": true, "user": user_id,
                });
                parse_channel(&channel, &session.me, &session.users)
                    .map(|c| BackendUpdate::OpenChannel(Box::new(c)))
            }
        })
    }
    .await;
    let update = match result {
        Ok(Some(update)) => update,
        Ok(None) => return,
        Err(e) => BackendUpdate::Error(format!("{e:#}")),
    };
    let _ = tx.send(update).await;
}

/// Only served to session tokens: without them nothing is shown as current.
async fn notify_prefs(api: &Arc<Api>) -> Option<BackendUpdate> {
    match api.get("users.prefs.get", &[]).await {
        Ok(body) => parse_prefs(&body).map(BackendUpdate::NotifyPrefs),
        Err(e) => {
            tracing::warn!(error = %e, "notification preferences unavailable");
            None
        }
    }
}

/// `all_notifications_prefs` is JSON inside a string; `muted_channels` is the
/// older comma-separated list.
fn parse_prefs(body: &Value) -> Option<NotifyPrefs> {
    let prefs = body.get("prefs")?.as_object()?;
    let all: Value = prefs
        .get("all_notifications_prefs")
        .and_then(Value::as_str)
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    let mut out = NotifyPrefs {
        global: all["global"]["global_desktop"].as_str().map(str::to_string),
        channels: Default::default(),
    };
    for (id, pref) in all["channels"].as_object().into_iter().flatten() {
        out.channels.insert(
            id.clone(),
            ChannelPref {
                level: pref["desktop"].as_str().map(str::to_string),
                muted: pref["muted"].as_bool() == Some(true) || pref["muted"] == "true",
            },
        );
    }
    let listed = prefs.get("muted_channels").and_then(Value::as_str);
    for id in listed.unwrap_or("").split(',').filter(|id| !id.is_empty()) {
        // An explicit `muted` wins over the older list.
        if all["channels"][id].get("muted").is_none() {
            out.channels.entry(id.to_string()).or_default().muted = true;
        }
    }
    Some(out)
}

#[cfg(test)]
mod prefs_tests {
    use super::*;
    use crate::service::NotifyLevel;

    #[test]
    fn reads_levels_and_mutes() {
        let all = json!({
            "global": {"global_desktop": "mentions_dms"},
            "channels": {
                "C1": {"desktop": "everything"},
                "C2": {"desktop": "default", "muted": true},
                "C3": {"desktop": "default"},
                "C4": {"desktop": "nothing"},
                "C6": {"muted": false},
            },
        });
        let body = json!({"prefs": {
            "all_notifications_prefs": all.to_string(), "muted_channels": "C5,C6",
        }});
        let prefs = parse_prefs(&body).unwrap();
        assert_eq!(prefs.level("C1"), Some(NotifyLevel::All));
        assert_eq!(prefs.level("C2"), Some(NotifyLevel::Muted));
        assert_eq!(prefs.level("C3"), Some(NotifyLevel::Mentions));
        assert_eq!(prefs.level("C4"), None);
        assert_eq!(prefs.level("C5"), Some(NotifyLevel::Muted));
        assert!(!prefs.muted("C6"));
        assert_eq!(prefs.level("other"), Some(NotifyLevel::Mentions));
    }

    #[test]
    fn unknown_shapes_tell_nothing() {
        assert!(parse_prefs(&json!({"ok": true})).is_none());
        let prefs = parse_prefs(&json!({"prefs": {}})).unwrap();
        assert_eq!(prefs.level("C1"), None);
    }
}

/// Adding a favorite twice, or removing a missing one, is not a failure.
async fn set_star(api: &Arc<Api>, channel_id: &str, starred: bool) -> Result<()> {
    let method = if starred { "stars.add" } else { "stars.remove" };
    match api.post(method, json!({ "channel": channel_id })).await {
        Err(e) if !["already_starred", "not_starred"].iter().any(|c| format!("{e:#}").contains(c)) => {
            Err(e)
        }
        _ => Ok(()),
    }
}

/// Runs the moves in order, and answers each with exactly one of `Moved`,
/// `Filed` or `MoveFailed`.
pub(super) async fn moves(
    api: Arc<Api>,
    tx: async_channel::Sender<BackendUpdate>,
    mut queue: tokio::sync::mpsc::UnboundedReceiver<Action>,
) {
    // The section each conversation was last filed in: the listing is partial.
    let mut filed: HashMap<String, String> = HashMap::new();
    while let Some(action) = queue.recv().await {
        let mut star_done = false;
        let (channel_id, result) = match action {
            Action::Move {
                channel_id,
                from,
                to,
                star,
            } => {
                let result = async {
                    if let Some(star) = star {
                        set_star(&api, &channel_id, star).await?;
                        star_done = true;
                    }
                    let last = filed.get(&channel_id).cloned();
                    file_in(&api, &channel_id, [from, last], to.clone()).await?;
                    match to {
                        Some(to) => filed.insert(channel_id.clone(), to),
                        None => filed.remove(&channel_id),
                    };
                    Ok::<_, anyhow::Error>(BackendUpdate::Moved {
                        channel_id: channel_id.clone(),
                    })
                }
                .await;
                (channel_id, result)
            }
            Action::NewSection {
                name,
                channel_id,
                from,
                unstar,
            } => {
                let result = async {
                    let body = api
                        .post("users.channelSections.create", json!({ "name": name }))
                        .await?;
                    let section_id = body["channel_section_id"]
                        .as_str()
                        .context("section créée sans identifiant")?
                        .to_string();
                    let filing = async {
                        if unstar {
                            set_star(&api, &channel_id, false).await?;
                            star_done = true;
                        }
                        let last = filed.get(&channel_id).cloned();
                        file_in(&api, &channel_id, [from, last], Some(section_id.clone())).await
                    }
                    .await;
                    // The section exists from now on, filed or not: list it.
                    match load_sections(&api).await {
                        Ok(found) => {
                            let _ = tx.send(BackendUpdate::Sections(section_infos(&found))).await;
                        }
                        Err(e) => tracing::warn!(error = %e, "sidebar sections unavailable"),
                    }
                    filing?;
                    filed.insert(channel_id.clone(), section_id.clone());
                    Ok::<_, anyhow::Error>(BackendUpdate::Filed {
                        channel_id: channel_id.clone(),
                        section_id,
                    })
                }
                .await;
                (channel_id, result)
            }
            _ => continue,
        };
        match result {
            Ok(update) => {
                let _ = tx.send(update).await;
            }
            Err(e) => {
                let _ = tx
                    .send(BackendUpdate::MoveFailed {
                        channel_id,
                        star_done,
                    })
                    .await;
                let _ = tx.send(BackendUpdate::Error(format!("{e:#}"))).await;
            }
        }
    }
}

/// Puts a conversation in `to` and takes it out of every other custom section
/// it is or may be in.
async fn file_in(
    api: &Arc<Api>,
    channel_id: &str,
    hints: [Option<String>; 2],
    to: Option<String>,
) -> Result<()> {
    let mut out: Vec<String> = hints.into_iter().flatten().collect();
    // Session tokens only; without the listing, the hints have to do.
    if api.cfg.cookie.is_some() {
        match load_sections(api).await {
            Ok(found) => out.extend(found.iter().filter_map(|s| {
                let listed = s["channel_ids_page"]["channel_ids"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|i| i.as_str() == Some(channel_id)));
                (listed && s["type"].as_str() == Some("standard"))
                    .then(|| s["channel_section_id"].as_str().map(str::to_string))
                    .flatten()
            })),
            Err(e) => tracing::warn!(error = %e, "sidebar sections unavailable"),
        }
    }
    out.sort();
    out.dedup();
    out.retain(|id| Some(id) != to.as_ref());
    if to.is_none() && out.is_empty() {
        return Ok(());
    }
    let list = |sections: Vec<String>| -> String {
        Value::Array(
            sections
                .into_iter()
                .map(|id| json!({"channel_section_id": id, "channel_ids": [channel_id]}))
                .collect(),
        )
        .to_string()
    };
    let fields = [
        ("insert", list(to.into_iter().collect())),
        ("remove", list(out)),
    ];
    api.post_form("users.channelSections.channels.bulkUpdate", &fields)
        .await?;
    Ok(())
}

async fn panel(
    api: &Arc<Api>,
    session: &Arc<Session>,
    kind: PanelKind,
    channel_id: &str,
) -> Result<Vec<PanelRow>> {
    let name = |id: &str| {
        session
            .users
            .get(id)
            .map_or_else(|| id.to_string(), |u| u.name.clone())
    };
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut rows = Vec::new();
    match kind {
        PanelKind::Files => {
            let body = api
                .get("files.list", &[("channel", channel_id), ("count", "50")])
                .await?;
            for f in list(&body["files"]) {
                rows.push(PanelRow {
                    title: f["name"].as_str().unwrap_or("fichier").to_string(),
                    detail: name(f["user"].as_str().unwrap_or("")),
                    target: f["permalink"].as_str().map(|u| PanelTarget::Url(u.into())),
                });
            }
        }
        PanelKind::Bookmarks => {
            let body = api
                .get("bookmarks.list", &[("channel_id", channel_id)])
                .await?;
            for b in list(&body["bookmarks"]) {
                let link = b["link"].as_str().unwrap_or("");
                rows.push(PanelRow {
                    title: b["title"].as_str().unwrap_or(link).to_string(),
                    detail: link.to_string(),
                    target: Some(PanelTarget::Url(link.into())),
                });
            }
        }
        PanelKind::Saved => {
            let body = api.get("saved.list", &[("limit", "20")]).await?;
            for item in list(&body["saved_items"]) {
                let (Some(channel), Some(ts)) = (item["item_id"].as_str(), item["ts"].as_str())
                else {
                    continue;
                };
                // A saved thread reply is not in the history: keep the link only.
                let found = api
                    .get(
                        "conversations.history",
                        &[
                            ("channel", channel),
                            ("latest", ts),
                            ("oldest", ts),
                            ("inclusive", "true"),
                            ("limit", "1"),
                        ],
                    )
                    .await
                    .ok()
                    .and_then(|b| parse_message(&b["messages"][0], channel, session));
                rows.push(PanelRow {
                    title: found
                        .as_ref()
                        .map_or_else(|| "Message dans un fil".into(), |m| crate::model::plain_text(&m.text)),
                    detail: found.map_or_else(String::new, |m| {
                        format!("{} · {} {}", m.author_name, m.date_label, m.display_time)
                    }),
                    target: Some(PanelTarget::Channel(channel.into())),
                });
            }
        }
        PanelKind::Drafts => {
            let body = api.get("drafts.list", &[("limit", "50")]).await?;
            for d in list(&body["drafts"]) {
                if d["is_deleted"].as_bool() == Some(true) || d["is_sent"].as_bool() == Some(true) {
                    continue;
                }
                let mut text = String::new();
                collect_text(&d["blocks"], &mut text);
                let channel = d["destinations"][0]["channel_id"].as_str();
                let detail = match d["date_scheduled"].as_i64().filter(|t| *t > 0) {
                    Some(at) => DateTime::from_timestamp(at, 0).map_or_else(String::new, |t| {
                        let local = t.with_timezone(&chrono::Local);
                        format!("Programmé le {}", local.format("%d/%m à %H:%M"))
                    }),
                    None => "Brouillon".into(),
                };
                rows.push(PanelRow {
                    title: text,
                    detail,
                    target: channel.map(|c| PanelTarget::Channel(c.into())),
                });
            }
        }
    }
    Ok(rows)
}

/// The plain text of a `rich_text` block tree.
fn collect_text(v: &Value, out: &mut String) {
    match v {
        Value::Array(items) => items.iter().for_each(|i| collect_text(i, out)),
        Value::Object(map) => {
            if let Some(t) = map.get("text").and_then(Value::as_str) {
                out.push_str(t);
            }
            if let Some(elements) = map.get("elements") {
                collect_text(elements, out);
            }
        }
        _ => {}
    }
}
