//! End-to-end test against a tiny local mock of the Slack Web API.

use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;
use std::time::Instant;

fn mock() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen = log.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let seen = seen.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.unwrap());
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let path = line.split(' ').nth(1).unwrap_or("").to_string();
                    let mut len = 0;
                    let mut auth = false;
                    let mut cookie = false;
                    loop {
                        let mut h = String::new();
                        reader.read_line(&mut h).unwrap();
                        let h = h.to_lowercase();
                        if h.trim().is_empty() {
                            break;
                        }
                        if let Some(v) = h.strip_prefix("content-length:") {
                            len = v.trim().parse().unwrap();
                        }
                        auth |= h.trim() == "authorization: bearer test-token";
                        cookie |= h.trim() == "cookie: d=xoxd-a%2fb%2bc%3d";
                    }
                    let mut body = vec![0; len];
                    reader.read_exact(&mut body).unwrap();
                    seen.lock()
                        .unwrap()
                        .push(format!("{path} {}", String::from_utf8_lossy(&body)));
                    let method = path.trim_start_matches('/').split('?').next().unwrap();
                    // One filter of one method is refused.
                    let method = if path.contains("filter=completed") { "" } else { method };
                    let reply = if !auth || !cookie {
                        json!({"ok": false, "error": "invalid_auth"})
                    } else {
                        respond(method)
                    }
                    .to_string();
                    write!(
                        reader.get_mut(),
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{reply}",
                        reply.len()
                    )
                    .unwrap();
                }
            });
        }
    });
    (base, log)
}

fn respond(method: &str) -> Value {
    match method {
        "conversations.create" => json!({"ok": true, "channel": {"id": "G9", "name": "projet-x", "is_private": true}}),
        "auth.test" => json!({"ok": true, "user_id": "U1", "team": "Acme", "url": "https://acme.slack.com/"}),
        "users.list" => json!({"ok": true, "members": [
            {"id": "U1", "name": "me", "profile": {"display_name": "Me"}},
            {"id": "U2", "name": "ana", "profile": {"display_name": "Ana"}},
        ]}),
        "users.conversations" => json!({"ok": true, "channels": [
            {"id": "C1", "name": "general"},
            {"id": "D1", "is_im": true, "user": "U2"},
        ]}),
        "users.channelSections.list" => json!({"ok": true, "cursor": "", "channel_sections": [
            {"channel_section_id": "S2", "name": "Projets", "emoji": "rocket", "type": "standard",
             "next_channel_section_id": "", "channel_ids_page": {"channel_ids": ["D1"], "count": 1}},
            {"channel_section_id": "S1", "name": "", "type": "stars",
             "next_channel_section_id": "S2", "channel_ids_page": {"channel_ids": ["C1"], "count": 1}},
        ]}),
        "conversations.history" => json!({"ok": true, "messages": [
            {"ts": "1700000100.000200", "user": "U2", "text": "newest <@U1> a &lt; b"},
            {"ts": "1700000000.000100", "user": "U2", "text": "oldest", "reply_count": 1,
             "thread_ts": "1700000000.000100",
             "reactions": [{"name": "+1", "count": 1, "users": ["U1"]}]},
        ]}),
        "conversations.replies" => json!({"ok": true, "messages": [
            {"ts": "1700000000.000100", "user": "U2", "text": "oldest"},
            {"ts": "1700000050.000000", "user": "U1", "text": "reply",
             "thread_ts": "1700000000.000100"},
        ]}),
        "chat.postMessage" => json!({"ok": true, "message":
            {"ts": "1700000200.000000", "user": "U1", "text": "hi &lt;3"}}),
        "subscriptions.thread.getView" => json!({"ok": true, "has_more": true, "threads": [
            {"root_msg": {"channel": "C1", "ts": "1700000000.000100", "user": "U2", "text": "parent",
                          "reply_count": 4, "reply_users": ["U2", "U1"], "reply_users_count": 3,
                          "last_read": "1700000010.000000", "latest_reply": "1700000050.000000"},
             "latest_replies": [{"ts": "1700000040.000000", "user": "U2", "text": "a", "subtype": "thread_broadcast"}],
             "unread_replies": [{"ts": "1700000050.000000", "user": "U1", "text": "b"},
                                {"ts": "1700000040.000000", "user": "U2", "text": "a", "subtype": "thread_broadcast"}]},
        ]}),
        "subscriptions.thread.mark" => json!({"ok": true}),
        "client.counts" => json!({"ok": true,
            "channels": [{"id": "C1", "has_unreads": true, "mention_count": 0, "latest": "1700000100.000200"}],
            "ims": [{"id": "D1", "has_unreads": true, "mention_count": 2, "latest": "1700000100.000200"}]}),
        "conversations.mark" => json!({"ok": true}),
        "users.channelSections.create" => json!({"ok": true, "channel_section_id": "S9"}),
        "dnd.teamInfo" => json!({"ok": true, "users": {"U2": {"dnd_enabled": false}}}),
        "stars.remove" | "users.channelSections.channels.bulkUpdate" => json!({"ok": true}),
        "saved.delete" => json!({"ok": true}),
        "saved.list" => json!({"ok": true, "saved_items": [
            {"item_type": "message", "item_id": "C1", "ts": "1.2", "state": "in_progress"}]}),
        _ => json!({"ok": false, "error": "unknown_method"}),
    }
}

fn next<T>(h: &BackendHandle, mut pick: impl FnMut(BackendUpdate) -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        match h.update_rx.try_recv() {
            Ok(BackendUpdate::Error(e)) => panic!("backend error: {e}"),
            Ok(u) => {
                if let Some(v) = pick(u) {
                    return v;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    panic!("timed out");
}

#[test]
fn lists_reads_opens_thread_and_sends() {
    let (base_url, log) = mock();
    let h = spawn_slack_backend(SlackConfig {
        token: "test-token".into(),
        cookie: Some("xoxd-a/b+c=".into()),
        client_id: None,
        base_url,
    });

    let workspace = next(&h, |u| match u {
        BackendUpdate::WorkspaceLoaded { name, domain } => Some((name, domain)),
        _ => None,
    });
    assert_eq!(workspace, ("Acme".into(), "acme.slack.com".into()));

    let channels = next(&h, |u| match u {
        BackendUpdate::SyncedState { channels, .. } => Some(channels),
        _ => None,
    });
    let names: Vec<&str> = channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Ana", "general"]);
    assert_eq!(channels[0].section, Some((1, "🚀  Projets".into())));
    assert!(channels[1].starred && channels[1].section.is_none());

    h.send(BackendCommand::SelectChannel {
        channel_id: "C1".into(),
    });
    let messages = next(&h, |u| match u {
        BackendUpdate::ChannelHistoryLoaded { messages, .. } => Some(messages),
        _ => None,
    });
    assert_eq!(messages[0].text, "oldest");
    assert_eq!(messages[0].parent_id, None);
    assert!(messages[0].reactions[0].reacted_by_me);
    assert_eq!(messages[1].text, "newest @Me a < b");

    h.send(BackendCommand::LoadThread {
        channel_id: "C1".into(),
        parent_message_id: "1700000000.000100".into(),
    });
    let replies = next(&h, |u| match u {
        BackendUpdate::ThreadRepliesLoaded { replies, .. } => Some(replies),
        _ => None,
    });
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].text, "reply");

    h.send(BackendCommand::DmVisible {
        previews: vec![("D1".into(), 1700000100.0002)],
        peers: vec!["U2".into()],
    });
    let (mut preview, mut pauses) = (None, None);
    while preview.is_none() || pauses.is_none() {
        next(&h, |u| {
            match u {
                BackendUpdate::DmPreview { preview: p, .. } => preview = p,
                BackendUpdate::DmPaused(states) => pauses = Some(states),
                _ => return None,
            }
            Some(())
        });
    }
    let preview = preview.unwrap();
    assert_eq!((preview.user_id.as_str(), preview.ts), ("U2", 1700000100.0002));
    assert_eq!(pauses.unwrap(), [("U2".to_string(), false)]);
    {
        let log = log.lock().unwrap();
        let asked = |method: &str, arg: &str| {
            log.iter().any(|l| l.starts_with(method) && l.contains(arg))
        };
        assert!(asked("/conversations.history?channel=D1&limit=1", ""));
        assert!(asked("/dnd.teamInfo?", "users=U2"));
    }

    h.send(BackendCommand::SendMessage {
        channel_id: "C1".into(),
        text: "hi <3".into(),
        parent_id: None,
    });
    let sent = next(&h, |u| match u {
        BackendUpdate::MessageReceived { message, .. } => Some(message),
        _ => None,
    });
    assert_eq!(sent.text, "hi <3");
    assert!(
        log.lock()
            .unwrap()
            .iter()
            .any(|l| l.starts_with("/chat.postMessage") && l.contains("hi &lt;3"))
    );
}

#[test]
fn cookie_is_encoded_once() {
    assert_eq!(cookie_header("xoxd-a/b="), "d=xoxd-a%2Fb%3D");
    assert_eq!(cookie_header("d=xoxd-a%2Fb%3D;"), "d=xoxd-a%2Fb%3D");
}

#[test]
fn standard_emojis_are_replaced_outside_code_only() {
    assert_eq!(replace_emojis("a :rocket: `:rocket:` :lambda:"), "a 🚀 `:rocket:` :lambda:");
    assert_eq!(replace_emojis("10:30 :+1::skin-tone-2:"), "10:30 👍");
    assert_eq!(shortcodes("x :lambda: y :a_b:").collect::<Vec<_>>(), ["lambda", "a_b"]);
}

#[test]
fn group_dms_are_named_after_the_other_members() {
    let users: HashMap<String, UserProfile> = [("U1", "me.x", "Moi"), ("U2", "ana.b", "Ana")]
        .into_iter()
        .map(|(id, handle, name)| {
            let mut u = UserProfile::fallback(id);
            u.handle = handle.into();
            u.name = name.into();
            (id.to_string(), u)
        })
        .collect();
    let (name, ids) = group_name("mpdm-ana.b--me.x--bob-c-1", "U1", &users);
    assert_eq!(name, "Ana, bob-c");
    assert_eq!(ids, ["U2", "U1"]);
}

#[test]
fn mentions_are_linked_only_for_unambiguous_names() {
    let users: HashMap<String, UserProfile> = [("U1", "Ana"), ("U2", "Ana Maria"), ("U3", "Bo"), ("U4", "Bo")]
        .into_iter()
        .map(|(id, name)| {
            let mut u = UserProfile::fallback(id);
            u.name = name.into();
            (id.to_string(), u)
        })
        .collect();
    assert_eq!(link_mentions("@Ana Maria et @Ana, a@Ana @Bo @Anatole", &users), "<@U2> et <@U1>, a@Ana @Bo @Anatole");
}

#[test]
fn uploads_only_go_to_slack() {
    assert!(is_slack_upload_url("https://files.slack.com/upload/v1/x"));
    assert!(!is_slack_upload_url("https://files.slack.com.evil.test/x"));
    assert!(!is_slack_upload_url("http://files.slack.com/x"));
}

#[test]
fn dm_activity_reads_latest_timestamps() {
    let got = dm_activity(&serde_json::json!({"ims": [{"id": "D1", "latest": "10.5"}], "mpims": [{"id": "G1", "latest": "3"}]}));
    assert_eq!((got["D1"], got["G1"]), (10.5, 3.0));
}

#[test]
fn slash_commands_are_read_and_split() {
    let body = serde_json::json!({"commands": {"/away": {"name": "/away", "desc": "Absent"}}});
    assert_eq!(slash_commands(&body), [("/away".to_string(), "Absent".to_string())]);
    assert_eq!(split_command("/remind me demain"), Some(("/remind", "me demain")));
    assert_eq!(split_command("/usr/bin est là"), None);
    assert_eq!(split_command("salut /away"), None);
}

#[test]
fn leaving_the_favorites_files_the_conversation_and_refusals_are_reported() {
    let (base_url, log) = mock();
    let h = spawn_slack_backend(SlackConfig {
        token: "test-token".into(),
        cookie: Some("xoxd-a/b+c=".into()),
        client_id: None,
        base_url,
    });
    // Same section on both sides: Slack may have dropped it on starring.
    h.send(BackendCommand::Action(crate::service::Action::Move {
        channel_id: "D1".into(),
        from: Some("S2".into()),
        to: Some("S2".into()),
        star: Some(false),
    }));
    let deadline = Instant::now() + Duration::from_secs(10);
    let calls = loop {
        let calls: Vec<String> = log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with("/stars.remove") || l.contains("bulkUpdate"))
            .cloned()
            .collect();
        if calls.len() == 2 || Instant::now() > deadline {
            break calls;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(calls[0].starts_with("/stars.remove") && calls[0].contains("D1"), "{calls:?}");
    assert!(calls[1].contains("insert=") && calls[1].contains("S2"), "{calls:?}");
    assert!(calls[1].ends_with("remove=%5B%5D"), "{calls:?}");

    // `stars.add` is not mocked: the move must be undone on screen.
    h.send(BackendCommand::Action(crate::service::Action::Move {
        channel_id: "D1".into(),
        from: None,
        to: None,
        star: Some(true),
    }));
    let failed = next(&h, |u| match u {
        BackendUpdate::MoveFailed { channel_id, star_done } => Some((channel_id, star_done)),
        _ => None,
    });
    assert_eq!(failed, ("D1".to_string(), false));
}

#[test]
fn rapid_moves_run_in_order_and_leave_every_other_section() {
    let (base_url, log) = mock();
    let h = spawn_slack_backend(SlackConfig {
        token: "test-token".into(),
        cookie: Some("xoxd-a/b+c=".into()),
        client_id: None,
        base_url,
    });
    for to in ["S3", "S4"] {
        h.send(BackendCommand::Action(crate::service::Action::Move {
            channel_id: "D1".into(),
            from: None,
            to: Some(to.into()),
            star: Some(false),
        }));
    }
    for _ in 0..2 {
        next(&h, |u| matches!(u, BackendUpdate::Moved { .. }).then_some(()));
    }
    let calls: Vec<String> = log
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.contains("bulkUpdate"))
        .cloned()
        .collect();
    let [first, last] = &calls[..] else {
        panic!("{calls:?}");
    };
    let split = |call: &str| {
        let (insert, remove) = call.split_once("&remove=").unwrap();
        (insert.to_string(), remove.to_string())
    };
    assert!(split(first).0.contains("S3") && split(first).1.contains("S2"), "{first}");
    let (insert, remove) = split(last);
    assert!(insert.contains("S4"), "{last}");
    assert!(remove.contains("S2") && remove.contains("S3") && !remove.contains("S4"), "{last}");
}

#[test]
fn a_new_section_is_listed_before_the_conversation_is_filed_in_it() {
    let (base_url, log) = mock();
    let h = spawn_slack_backend(SlackConfig {
        token: "test-token".into(),
        cookie: Some("xoxd-a/b+c=".into()),
        client_id: None,
        base_url,
    });
    // The list sent at startup.
    next(&h, |u| matches!(u, BackendUpdate::Sections(_)).then_some(()));
    h.send(BackendCommand::Action(crate::service::Action::NewSection {
        name: "Neuve".into(),
        channel_id: "D1".into(),
        from: None,
        unstar: false,
    }));
    let listed = std::cell::Cell::new(false);
    let filed = next(&h, |u| match u {
        BackendUpdate::Sections(_) => {
            listed.set(true);
            None
        }
        BackendUpdate::Filed { section_id, .. } => Some(section_id),
        _ => None,
    });
    assert!(listed.get());
    assert_eq!(filed, "S9");
    let log = log.lock().unwrap();
    let call = log.iter().find(|l| l.contains("bulkUpdate")).unwrap();
    let (insert, remove) = call.split_once("&remove=").unwrap();
    assert!(insert.contains("S9") && remove.contains("S2"), "{call}");
}

#[test]
fn a_filed_conversation_follows_its_section_when_ranks_shift() {
    let section = |id: &str, position, label: &str| SectionInfo {
        id: id.into(),
        position,
        name: label.into(),
        label: label.into(),
        emoji: String::new(),
        stars: false,
    };
    let old = [section("A", 0, "Un")];
    let new = [section("B", 0, "Neuve"), section("A", 1, "Un")];
    let filed = (0, "Un".to_string());
    assert_eq!(crate::service::remap_section(&old, &new, &filed), Some((1, "Un".into())));
    assert_eq!(crate::service::remap_section(&old, &new, &(5, "Autre".into())), None);
}

#[test]
fn attached_files_are_encoded_and_never_shown_raw() {
    let v = json!({"files": [{
        "name": "a.png", "pretty_type": "PNG", "permalink": "https://x.slack.com/f",
        "url_private": "https://files.slack.com/a.png",
        "thumb_360": "https://files.slack.com/a_360.png", "thumb_360_w": 360, "thumb_360_h": 180,
    }]});
    // A typed mark cannot forge a file.
    let text = with_files(format!("salut{}", crate::model::FILE_MARK), &v);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "salut");
    let file = crate::model::FileAttachment::from_line(lines[1]).unwrap();
    assert_eq!((file.width, file.height), (360, 180));
    assert_eq!(file.download, "https://files.slack.com/a.png");
    assert_eq!(crate::model::plain_text(&text), "salut\n📎 a.png");
}

#[test]
fn credentials_only_go_to_the_file_host() {
    let base = "https://slack.com/api";
    assert!(is_private_file_url(base, "https://files.slack.com/files-tmb/x.png"));
    assert!(!is_private_file_url(base, "https://files.slack.com.evil.test/x"));
    assert!(!is_private_file_url(base, "http://files.slack.com/x"));
}

#[test]
fn a_download_never_replaces_a_file_nor_leaves_its_folder() {
    let dir = std::env::temp_dir().join(format!("fast-slack-test-{}", std::process::id()));
    let first = save_new(&dir, "a.txt", b"1").unwrap();
    let second = save_new(&dir, "a.txt", b"2").unwrap();
    let outside = save_new(&dir, "../../x", b"3").unwrap();
    assert_eq!(second.file_name().unwrap(), "a (1).txt");
    assert_eq!(std::fs::read(&first).unwrap(), b"1");
    assert_eq!(outside.parent(), Some(dir.as_path()));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unread_state_is_read_for_every_kind_of_conversation() {
    let got = unread_counts(&json!({
        "channels": [
            {"id": "C1", "has_unreads": true, "mention_count": 0, "latest": "10.5", "last_read": "9"},
            {"id": "C2", "has_unreads": true, "mention_count": 3, "latest": "11"},
            {"id": "C3", "has_unreads": false, "mention_count": 0},
        ],
        "mpims": [{"id": "G1", "has_unreads": true, "mention_count": 1, "latest": "12"}],
        "ims": [{"id": "D1", "has_unreads": true, "mention_count": 2, "latest": "13"}],
    }));
    let got: Vec<_> = got.iter().map(|c| (c.channel_id.as_str(), c.unread, c.mentions)).collect();
    assert_eq!(got, [("C1", 1, 0), ("C2", 3, 3), ("C3", 0, 0), ("G1", 1, 1), ("D1", 2, 2)]);
}

#[test]
fn a_stale_answer_does_not_undo_a_mark() {
    let marked = Marked::default();
    assert!(newly_marked(&marked, "C1", "10.000002"));
    assert!(!newly_marked(&marked, "C1", "10.000002"));
    assert!(!newly_marked(&marked, "C1", "9.000000"));
    assert!(!newly_marked(&marked, "C1", "local-1"));
    let count = |latest| Unread { channel_id: "C1".into(), unread: 1, mentions: 1, latest };
    let mut counts = [count(10.000002), count(11.0), count(0.0)];
    keep_read(&mut counts, &marked);
    assert_eq!((counts[0].unread, counts[0].mentions), (0, 0));
    assert_eq!((counts[1].unread, counts[1].mentions), (1, 1));
    assert_eq!((counts[2].unread, counts[2].mentions), (1, 1));
}

#[test]
fn status_emojis_are_read_from_profiles() {
    let status = |emoji: &str| {
        parse_user(&json!({"id": "U1", "profile": {"status_emoji": emoji}})).unwrap().status_emoji
    };
    assert_eq!(status(":palm_tree:"), "🌴");
    assert_eq!(status(":lambda:"), ":lambda:");
    assert_eq!(status(""), "");
}

#[test]
fn unreads_arrive_and_a_conversation_is_marked_once() {
    let (base_url, log) = mock();
    let h = spawn_slack_backend(SlackConfig {
        token: "test-token".into(),
        cookie: Some("xoxd-a/b+c=".into()),
        client_id: None,
        base_url,
    });
    let counts = next(&h, |u| match u {
        BackendUpdate::Unreads(counts) => Some(counts),
        _ => None,
    });
    assert_eq!(counts.len(), 2);
    for _ in 0..2 {
        h.send(BackendCommand::MarkRead {
            channel_id: "C1".into(),
            ts: "1700000100.000200".into(),
        });
    }
    let marks = || {
        let log = log.lock().unwrap();
        log.iter().filter(|l| l.starts_with("/conversations.mark")).cloned().collect::<Vec<_>>()
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while marks().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(200));
    let marks = marks();
    assert_eq!(marks.len(), 1, "{marks:?}");
    assert!(marks[0].contains("C1") && marks[0].contains("1700000100.000200"));
}

#[test]
fn a_new_channel_is_created_and_opened() {
    let (base_url, log) = mock();
    let h = spawn_slack_backend(SlackConfig {
        token: "test-token".into(),
        cookie: Some("xoxd-a/b+c=".into()),
        client_id: None,
        base_url,
    });
    next(&h, |u| matches!(u, BackendUpdate::SyncedState { .. }).then_some(()));
    h.send(BackendCommand::Action(crate::service::Action::CreateChannel {
        name: "projet-x".into(),
        private: true,
    }));
    let channel = next(&h, |u| match u {
        BackendUpdate::OpenChannel(c) => Some(c),
        _ => None,
    });
    assert_eq!((channel.id.as_str(), channel.name.as_str()), ("G9", "projet-x"));
    assert_eq!(channel.kind, ChannelKind::Private);
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("/conversations.create")
        && l.contains(r#""name":"projet-x""#)
        && l.contains(r#""is_private":true"#)));
}

#[test]
fn threads_are_listed_marked_and_answered() {
    use crate::service::Action;
    use crate::threads::{ThreadsAction, ThreadsUpdate};
    let (base_url, log) = mock();
    let h = spawn_slack_backend(SlackConfig {
        token: "test-token".into(),
        cookie: Some("xoxd-a/b+c=".into()),
        client_id: None,
        base_url,
    });
    let send = |a| h.send(BackendCommand::Action(Action::Threads(a)));
    let answer = || {
        next(&h, |u| match u {
            BackendUpdate::Threads(t) => Some(t),
            _ => None,
        })
    };
    send(ThreadsAction::Load { before: None, known: vec!["C1".into()] });
    let ThreadsUpdate::Loaded { threads, next: cursor, older } = answer() else {
        panic!("not loaded");
    };
    assert_eq!((cursor.as_deref(), older), (Some("1700000010.000000"), false));
    let t = &threads[0];
    let replies: Vec<(&str, bool)> = t.replies.iter().map(|r| (r.message.text.as_str(), r.broadcast)).collect();
    assert_eq!(replies, [("a", true), ("b", false)]);
    assert_eq!((t.reply_count, t.others, t.unread), (4, 1, true));
    assert_eq!(t.participants, ["U2", "U1"]);

    send(ThreadsAction::Expand { channel_id: "C1".into(), thread_ts: "1700000000.000100".into() });
    let ThreadsUpdate::Expanded { replies, .. } = answer() else {
        panic!("not expanded");
    };
    assert_eq!(replies.unwrap().len(), 1);

    send(ThreadsAction::Mark {
        channel_id: "C1".into(),
        thread_ts: "1700000000.000100".into(),
        ts: "1700000050.000000".into(),
    });
    send(ThreadsAction::Reply {
        channel_id: "C1".into(),
        thread_ts: "1700000000.000100".into(),
        text: "ok <3".into(),
        broadcast: true,
        pending_id: "p".into(),
    });
    let ThreadsUpdate::Replied { result, pending_id, .. } = answer() else {
        panic!("no reply");
    };
    assert_eq!(pending_id, "p");
    assert!(result.unwrap().broadcast);
    let deadline = Instant::now() + Duration::from_secs(10);
    let logged = |method: &str| log.lock().unwrap().iter().find(|l| l.starts_with(method)).cloned();
    while logged("/subscriptions.thread.mark").is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let mark = logged("/subscriptions.thread.mark").unwrap();
    for field in ["channel=C1", "thread_ts=1700000000.000100", "ts=1700000050.000000", "read=1"] {
        assert!(mark.contains(field), "{mark}");
    }
    let posted = logged("/chat.postMessage").unwrap();
    assert!(posted.contains(r#""reply_broadcast":true"#) && posted.contains("ok &lt;3"), "{posted}");
}

#[test]
fn threads_need_the_browser_session() {
    use crate::threads::{ThreadsAction, ThreadsUpdate};
    // Without the cookie the mock refuses everything, so call the action alone.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let api = Arc::new(Api {
        http: reqwest::Client::new(),
        cfg: SlackConfig {
            token: "test-token".into(),
            cookie: None,
            client_id: None,
            base_url: "http://127.0.0.1:9".into(),
        },
        oauth: Default::default(),
    });
    let (tx, rx) = async_channel::unbounded();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let load = ThreadsAction::Load { before: None, known: Vec::new() };
    rt.block_on(threads::run(&api, &Arc::new(Session::default()), &tx, load));
    let update = rx.try_recv().unwrap();
    assert!(matches!(update, BackendUpdate::Threads(ThreadsUpdate::LoadFailed(e)) if e.contains("session")));
}

#[test]
fn removing_a_saved_item_never_adds_it_back_and_old_messages_can_be_opened() {
    let (base_url, log) = mock();
    let h = spawn_slack_backend(SlackConfig {
        token: "test-token".into(),
        cookie: Some("xoxd-a/b+c=".into()),
        client_id: None,
        base_url,
    });
    h.send(BackendCommand::Action(crate::service::Action::Saved(
        crate::saved::SavedAction::Remove {
            key: ("C1".into(), "1700000000.000100".into()),
            seq: 1,
        },
    )));
    h.send(BackendCommand::SelectChannelAt {
        channel_id: "C1".into(),
        ts: "1600000000.000100".into(),
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    let calls = loop {
        let calls = log.lock().unwrap().clone();
        let has = |a: &str, b: &str| calls.iter().any(|l| l.starts_with(a) && l.contains(b));
        if has("/saved.list", "filter=completed")
            && has("/conversations.history", "latest=1600000000.000100")
            && has("/conversations.history", "oldest=1600000000.000100")
        {
            break calls;
        }
        assert!(Instant::now() < deadline, "{calls:?}");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(calls.iter().any(|l| l.starts_with("/saved.delete")), "{calls:?}");
    assert!(!calls.iter().any(|l| l.starts_with("/saved.add")), "{calls:?}");
}

#[test]
fn a_refused_completed_filter_keeps_the_items_in_progress() {
    let (base_url, _) = mock();
    let h = spawn_slack_backend(SlackConfig {
        token: "test-token".into(),
        cookie: Some("xoxd-a/b+c=".into()),
        client_id: None,
        base_url,
    });
    h.send(BackendCommand::Action(crate::service::Action::Saved(
        crate::saved::SavedAction::List { seq: 7 },
    )));
    let list = next(&h, |u| match u {
        BackendUpdate::Saved(crate::saved::SavedUpdate::List { seq: 7, result }) => Some(result),
        _ => None,
    })
    .unwrap();
    assert!(list.completed_error.is_some());
    assert_eq!(list.entries.len(), 1);
}

#[test]
fn external_conversations_fill_their_section_unless_filed() {
    let mut sections = vec![
        json!({"type": "standard", "channel_ids_page": {"channel_ids": ["C2"]}}),
        json!({"type": "slack_connect", "channel_ids_page": {"channel_ids": []}}),
    ];
    let conversations = [
        json!({"id": "C1", "is_ext_shared": true}),
        json!({"id": "C2", "is_ext_shared": true}),
        json!({"id": "C3", "is_ext_shared": false}),
    ];
    fill_connect(&mut sections, &conversations);
    assert_eq!(sections[1]["channel_ids_page"]["channel_ids"], json!(["C1"]));
}
