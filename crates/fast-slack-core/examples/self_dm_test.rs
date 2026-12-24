//! Exercises the Slack backend against the real workspace, writing ONLY in the
//! DM with yourself, and deletes its own messages afterwards. Prints statuses,
//! never the content of other messages.
use fast_slack_core::slack_service::SlackConfig;
use fast_slack_core::{BackendCommand, BackendHandle, BackendUpdate, ChannelKind, SlackMessage, spawn_backend};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Run {
    backend: BackendHandle,
    errors: usize,
}

impl Run {
    /// Waits for the first update `pick` accepts; errors are printed on the way.
    fn wait<T>(&mut self, secs: u64, mut pick: impl FnMut(BackendUpdate) -> Option<T>) -> Option<T> {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            match self.backend.update_rx.try_recv() {
                Ok(BackendUpdate::Error(e)) => {
                    self.errors += 1;
                    println!("  ! {e}");
                }
                Ok(update) => {
                    if let Some(found) = pick(update) {
                        return Some(found);
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        None
    }

    fn history(&mut self, channel: &str, secs: u64, ok: impl Fn(&[SlackMessage]) -> bool) -> Option<Vec<SlackMessage>> {
        self.wait(secs, |u| match u {
            BackendUpdate::ChannelHistoryLoaded { channel_id, messages } if channel_id == channel && ok(&messages) => Some(messages),
            _ => None,
        })
    }

    fn post(&mut self, channel: &str, text: &str, parent: Option<String>) -> Option<String> {
        self.backend.send(BackendCommand::SendMessage { channel_id: channel.into(), text: text.into(), parent_id: parent });
        let wanted = text.to_string();
        self.wait(20, |u| match u {
            BackendUpdate::MessageReceived { message, .. } if message.text == wanted => Some(message.id),
            _ => None,
        })
    }
}

fn check(name: &str, ok: bool) {
    println!("{} {name}", if ok { "OK  " } else { "ECHEC" });
}

fn main() {
    if SlackConfig::from_env().is_none() {
        println!("Pas de session dans le Trousseau : connecte-toi dans l'app et choisis Enregistrer.");
        return;
    }
    let mut run = Run { backend: spawn_backend("me".into()), errors: 0 };
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();

    let mut me = String::new();
    let (mut emojis, mut commands, mut activity) = (0, 0, 0);
    let Some(channels) = run.wait(90, |u| match u {
        BackendUpdate::Connected { user_id, .. } => { me = user_id; None }
        BackendUpdate::SyncedState { channels, .. } => Some(channels),
        _ => None,
    }) else {
        return println!("ECHEC connexion");
    };
    let Some(dm) = channels.iter().find(|c| c.kind == ChannelKind::Dm && c.member_ids.len() == 1 && c.member_ids.contains(&me)).map(|c| c.id.clone()) else {
        return println!("ECHEC DM avec toi-meme introuvable");
    };
    check("connexion et DM avec toi-meme", true);
    run.wait(20, |u| {
        match u {
            BackendUpdate::CustomEmojis(n) => emojis = n.len(),
            BackendUpdate::SlashCommands(c) => commands = c.len(),
            BackendUpdate::DmActivity(a) => activity = a.len(),
            _ => {}
        }
        (emojis > 0 && commands > 0 && activity > 0).then_some(())
    });
    check(&format!("emojis custom ({emojis})"), emojis > 0);
    check(&format!("liste des commandes / ({commands})"), commands > 0);
    check(&format!("tri des DM ({activity} dates)"), activity > 0);

    run.backend.send(BackendCommand::SelectChannel { channel_id: dm.clone() });
    check("historique", run.history(&dm, 30, |_| true).is_some());

    let text = format!("test fast-slack {nonce} :tada:");
    // The echo keeps the typed text, so match on it.
    let sent = run.post(&dm, &text, None);
    check("envoi", sent.is_some());
    let mut mine: Vec<String> = sent.clone().into_iter().collect();

    if let Some(id) = &sent {
        run.backend.send(BackendCommand::ToggleReaction { channel_id: dm.clone(), message_id: id.clone(), reaction_type: "thumbsup".into(), currently_reacted: false });
        check("reaction ajoutee", run.history(&dm, 20, |m| m.iter().any(|x| &x.id == id && !x.reactions.is_empty())).is_some());
        run.backend.send(BackendCommand::ToggleReaction { channel_id: dm.clone(), message_id: id.clone(), reaction_type: "thumbsup".into(), currently_reacted: true });
        check("reaction retiree", run.history(&dm, 20, |m| m.iter().any(|x| &x.id == id && x.reactions.is_empty())).is_some());
        let reply = run.post(&dm, &format!("reponse {nonce}"), Some(id.clone()));
        check("reponse dans un fil", reply.is_some());
        // Replies first, so the parent goes away cleanly.
        mine.splice(0..0, reply);
    }

    let file = std::env::temp_dir().join(format!("fast-slack-test-{nonce}.txt"));
    std::fs::write(&file, "test").unwrap();
    let name = file.file_name().unwrap().to_string_lossy().into_owned();
    run.backend.send(BackendCommand::UploadFile { channel_id: dm.clone(), path: file.clone() });
    let shown = run.history(&dm, 40, |m| m.iter().any(|x| x.text.contains(&name)));
    check("envoi de fichier", shown.is_some());
    mine.extend(shown.into_iter().flatten().filter(|m| m.text.contains(&name)).map(|m| m.id));
    let _ = std::fs::remove_file(&file);

    std::thread::sleep(Duration::from_secs(10));
    run.backend.send(BackendCommand::SearchChannel { recent: true, channel_id: dm.clone(), query: nonce.to_string() });
    let hits = run.wait(20, |u| match u {
        BackendUpdate::SearchResults { hits, .. } => Some(hits.len()),
        _ => None,
    });
    check(&format!("recherche dans la conversation ({hits:?})"), hits.is_some_and(|n| n > 0));

    let later = format!("programme {nonce}");
    run.backend.send(BackendCommand::ScheduleMessage { channel_id: dm.clone(), text: later.clone(), post_at: nonce as i64 + 150 });
    let accepted = run.wait(20, |u| matches!(u, BackendUpdate::Scheduled(_)).then_some(())).is_some();
    check("programmation acceptee", accepted);
    if accepted {
        let arrived = run.history(&dm, 180, |m| m.iter().any(|x| x.text == later));
        check("message programme arrive", arrived.is_some());
        mine.extend(arrived.into_iter().flatten().filter(|m| m.text == later).map(|m| m.id));
    }

    let mut deleted = 0;
    for id in &mine {
        run.backend.send(BackendCommand::DeleteMessage { channel_id: dm.clone(), message_id: id.clone() });
        let gone = run.wait(20, |u| matches!(u, BackendUpdate::MessageDeleted { .. }).then_some(()));
        deleted += usize::from(gone.is_some());
    }
    check(&format!("suppression ({deleted}/{})", mine.len()), deleted == mine.len());
    println!("erreurs remontees : {}", run.errors);
}
