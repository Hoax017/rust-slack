//! Tries the secondary actions against the real workspace, writing only in the
//! DM with yourself and undoing it. Prints statuses and counts, never content.
use fast_slack_core::slack_service::SlackConfig;
use fast_slack_core::{Action, BackendCommand as Cmd, BackendHandle, BackendUpdate as Up, ChannelKind, PanelKind, PanelTarget, spawn_backend};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn wait<T>(b: &BackendHandle, secs: u64, mut pick: impl FnMut(&Up) -> Option<T>) -> Result<T, String> {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        match b.update_rx.try_recv() {
            Ok(Up::Error(e)) => return Err(e),
            Ok(u) => {
                if let Some(found) = pick(&u) {
                    return Ok(found);
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    Err("pas de reponse".into())
}

fn report<T: std::fmt::Display>(name: &str, r: Result<T, String>) {
    match r {
        Ok(v) => println!("OK    {name} {v}"),
        Err(e) => println!("ECHEC {name}: {e}"),
    }
}

fn notice(b: &BackendHandle, action: Action) -> Result<String, String> {
    b.send(Cmd::Action(action));
    wait(b, 20, |u| match u {
        Up::Notice(n) => Some(n.clone()),
        _ => None,
    })
}

fn panel(b: &BackendHandle, kind: PanelKind, channel: &str) -> Result<Vec<String>, String> {
    b.send(Cmd::Action(Action::Panel { kind, channel_id: channel.into() }));
    wait(b, 60, |u| match u {
        Up::Panel { kind: k, rows } if *k == kind => Some(
            rows.iter()
                .map(|r| match &r.target {
                    Some(PanelTarget::Url(u)) => u.clone(),
                    _ => r.title.clone(),
                })
                .collect(),
        ),
        _ => None,
    })
}

/// A call that answers nothing on success: any error shows within the delay.
fn silent(b: &BackendHandle, action: Action) -> Result<&'static str, String> {
    b.send(Cmd::Action(action));
    match wait::<()>(b, 6, |_| None) {
        Err(e) if e == "pas de reponse" => Ok(""),
        Err(e) => Err(e),
        Ok(()) => Ok(""),
    }
}

fn main() {
    if SlackConfig::from_env().is_none() {
        return println!("Pas de session dans le Trousseau.");
    }
    let b = spawn_backend("me".into());
    let mut me = String::new();
    let Ok(channels) = wait(&b, 90, |u| match u {
        Up::Connected { user_id, .. } => {
            me = user_id.clone();
            None
        }
        Up::SyncedState { channels, .. } => Some(channels.clone()),
        _ => None,
    }) else {
        return println!("ECHEC connexion");
    };
    let Some(dm) = channels.iter().find(|c| c.kind == ChannelKind::Dm && c.member_ids.len() == 1 && c.member_ids.contains(&me)) else {
        return println!("ECHEC DM avec toi-meme introuvable");
    };
    let (id, starred) = (dm.id.clone(), dm.starred);
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();

    let text = format!("test boutons {nonce}");
    b.send(Cmd::SendMessage { channel_id: id.clone(), text: text.clone(), parent_id: None });
    let sent = wait(&b, 20, |u| match u {
        Up::MessageReceived { message, .. } if message.text == text => Some(message.id.clone()),
        _ => None,
    });
    let Ok(mid) = sent else {
        return println!("ECHEC envoi");
    };
    b.send(Cmd::SelectChannel { channel_id: id.clone() });

    let edited = format!("test modifie {nonce} [lien](https://example.com)");
    let r = notice(&b, Action::Edit { channel_id: id.clone(), message_id: mid.clone(), text: edited.clone() });
    report("modifier", r.and_then(|_| wait(&b, 20, |u| match u {
        Up::ChannelHistoryLoaded { messages, .. } => messages.iter().find(|m| m.id == mid && m.text.contains("modifie")).map(|m| format!("relu: {}", m.text)),
        _ => None,
    })));

    let save = || Action::Save { channel_id: id.clone(), message_id: mid.clone() };
    report("enregistrer", notice(&b, save()));
    report("liste Plus tard", panel(&b, PanelKind::Saved, &id).map(|r| format!("({} lignes, le mien: {})", r.len(), r.iter().any(|t| t.contains(&nonce.to_string())))));
    report("retirer de Plus tard", notice(&b, save()));

    report("liste Fichiers", panel(&b, PanelKind::Files, &id).map(|r| format!("({})", r.len())));
    report("liste Brouillons", panel(&b, PanelKind::Drafts, &id).map(|r| format!("({} lignes, {} sans texte)", r.len(), r.iter().filter(|t| t.is_empty()).count())));

    let url = format!("https://example.com/{nonce}");
    report("ajouter signet", notice(&b, Action::Bookmark { channel_id: id.clone(), url: url.clone() }));
    report("liste Signets", panel(&b, PanelKind::Bookmarks, &id).map(|r| format!("(le mien: {})", r.contains(&url))));
    report("retirer signet", notice(&b, Action::Unbookmark { channel_id: id.clone(), url }));

    report("etoile", silent(&b, Action::Star { channel_id: id.clone(), starred: !starred }));
    report("etoile remise", silent(&b, Action::Star { channel_id: id.clone(), starred }));

    let notify = |name, value| Action::Notify { channel_id: id.clone(), name, value, label: "x", unmute: false };
    report("sourdine", notice(&b, notify("muted", "true")));
    report("son reactive", notice(&b, notify("muted", "false")));
    report("notifications: tous", notice(&b, notify("desktop", "everything")));

    b.send(Cmd::Action(Action::Canvas { channel_id: id.clone() }));
    report("canvas", wait(&b, 20, |u| match u {
        Up::OpenUrl(_) => Some("(adresse trouvee)".to_string()),
        Up::Notice(n) => Some(format!("({n})")),
        _ => None,
    }));

    b.send(Cmd::DeleteMessage { channel_id: id.clone(), message_id: mid.clone() });
    report("menage", wait(&b, 20, |u| matches!(u, Up::MessageDeleted { .. }).then_some("")));
}
