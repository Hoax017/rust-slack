//! Scratch program for trying things on the real workspace. Writes only in the
//! DM with yourself and prints statuses, never message contents.
use fast_slack_core::slack_service::SlackConfig;
use fast_slack_core::{BackendCommand as Cmd, BackendUpdate as Up, ChannelKind, spawn_backend};
use std::time::{Duration, Instant};

fn main() {
    if SlackConfig::from_env().is_none() {
        return println!("Pas de session.");
    }
    let b = spawn_backend("me".into());
    let (mut me, mut dm) = (String::new(), None);
    let end = Instant::now() + Duration::from_secs(120);
    while Instant::now() < end && dm.is_none() {
        match b.update_rx.try_recv() {
            Ok(Up::Connected { user_id, .. }) => me = user_id,
            Ok(Up::SyncedState { channels, .. }) => {
                dm = channels.into_iter().find(|c| c.kind == ChannelKind::Dm && c.member_ids.len() == 1 && c.member_ids.contains(&me));
            }
            Ok(Up::Error(e)) => return println!("! {e}"),
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let Some(dm) = dm else {
        return println!("ECHEC DM introuvable");
    };
    // Two files and a comment, as one message; then delete exactly that one.
    let folder = std::env::temp_dir().join("fast-slack-probe");
    std::fs::create_dir_all(&folder).unwrap();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let comment = format!("fast-slack essai fichiers {stamp}");
    let png = folder.join(format!("essai-{stamp}.png"));
    std::fs::copy("/System/Library/CoreServices/CoreTypes.bundle/Contents/Resources/GenericDocumentIcon.icns", folder.join("i.icns")).unwrap();
    assert!(std::process::Command::new("sips").args(["-s", "format", "png", "-z", "64", "64"]).arg(folder.join("i.icns")).arg("--out").arg(&png).output().unwrap().status.success());
    let txt = folder.join(format!("essai-{stamp}.txt"));
    std::fs::write(&txt, "essai").unwrap();
    b.send(Cmd::UploadFiles { channel_id: dm.id.clone(), paths: vec![png, txt], comment: comment.clone() });
    let end = Instant::now() + Duration::from_secs(90);
    let mut deleting = false;
    let mut next = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        if !deleting && Instant::now() > next {
            b.send(Cmd::SelectChannel { channel_id: dm.id.clone() });
            next = Instant::now() + Duration::from_secs(8);
        }
        match b.update_rx.try_recv() {
            Ok(Up::ChannelHistoryLoaded { channel_id, messages }) if channel_id == dm.id && !deleting => {
                if let Some(m) = messages.iter().find(|m| m.text.lines().next() == Some(comment.as_str())) {
                    println!("message relu: {} lignes de pieces jointes", m.text.lines().count() - 1);
                    b.send(Cmd::DeleteMessage { channel_id: dm.id.clone(), message_id: m.id.clone() });
                    deleting = true;
                }
            }
            Ok(Up::MessageDeleted { .. }) if deleting => return println!("message d'essai supprime"),
            Ok(Up::Error(e)) => println!("! {e}"),
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    println!("ECHEC (suppression demandee: {deleting})");
}
