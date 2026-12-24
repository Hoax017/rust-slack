use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;

const DRAFT: &str = r#"{"ok":true,"drafts":[{"id":"Dr1","client_msg_id":"abc","last_updated_ts":"1700.000100",
    "date_scheduled":4000000000,"file_ids":[],"destinations":[{"channel_id":"C1","thread_ts":"5.0"}],
    "blocks":[{"type":"rich_text","elements":[{"type":"rich_text_section","elements":[{"type":"text","text":"salut"}]}]}]}]}"#;

/// Answers each method with `reply(method)` and records `path body`.
fn mock(reply: fn(&str) -> String) -> (Api, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen = log.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut reader = BufReader::new(stream.unwrap());
            let seen = seen.clone();
            std::thread::spawn(move || {
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let path = line.split(' ').nth(1).unwrap_or("").to_string();
                    let mut len = 0;
                    loop {
                        let mut h = String::new();
                        reader.read_line(&mut h).unwrap();
                        if h.trim().is_empty() {
                            break;
                        }
                        if let Some(v) = h.to_lowercase().strip_prefix("content-length:") {
                            len = v.trim().parse().unwrap();
                        }
                    }
                    let mut body = vec![0; len];
                    reader.read_exact(&mut body).unwrap();
                    seen.lock()
                        .unwrap()
                        .push(format!("{path} {}", String::from_utf8_lossy(&body)));
                    let method = path.trim_start_matches('/').split('?').next().unwrap();
                    let reply = reply(method);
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
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let api = Api {
        http: reqwest::Client::new(),
        cfg: SlackConfig {
            token: "test-token".into(),
            cookie: None,
            client_id: None,
            base_url,
        },
        oauth: Default::default(),
    };
    (api, log)
}

fn session() -> Session {
    let mut ana = UserProfile::fallback("U2");
    ana.name = "Ana".into();
    Session {
        me: "U1".into(),
        users: [("U2".to_string(), ana)].into(),
        photos: Default::default(),
        photos_requested: Default::default(),
        custom_emojis: Default::default(),
    }
}

fn methods(log: &Mutex<Vec<String>>) -> Vec<String> {
    log.lock()
        .unwrap()
        .iter()
        .map(|l| l[1..l.find(['?', ' ']).unwrap()].to_string())
        .collect()
}

#[test]
fn links_mentions_and_emojis_survive_an_edit() {
    let text = "hé @Ana [doc](https://a.co/x?a=1&b=2) https://b.co. :smile: a<b";
    let session = session();
    let linked = rich_links(&link_mentions(&escape(text), &session.users));
    let built = elements(&linked);
    let kinds: Vec<&str> = built.iter().filter_map(|e| e["type"].as_str()).collect();
    assert_eq!(
        kinds,
        ["text", "user", "text", "link", "text", "link", "text", "emoji", "text"]
    );
    assert_eq!(built[3]["url"], "https://a.co/x?a=1&b=2");
    assert_eq!(built[5]["url"], "https://b.co");
    let blocks = json!([{"type": "rich_text", "elements": [
        {"type": "rich_text_section", "elements": built}
    ]}]);
    assert_eq!(editable_text(&blocks, &session).as_deref(), Some(text));
}

#[test]
fn rich_formatting_is_not_editable() {
    let blocks = json!([{"type": "rich_text", "elements": [{"type": "rich_text_list", "elements": []}]}]);
    assert_eq!(editable_text(&blocks, &session()), None);
    let bold = json!([{"type": "rich_text", "elements": [{"type": "rich_text_section", "elements":
        [{"type": "text", "text": "x", "style": {"bold": true}}]}]}]);
    assert_eq!(editable_text(&bold, &session()), None);
}

#[test]
fn thread_is_read_from_the_permalink() {
    let link = "https://a.slack.com/archives/C1/p2?thread_ts=1.000100&cid=C1";
    assert_eq!(permalink_thread(link), Some("1.000100"));
    assert_eq!(permalink_thread("https://a.slack.com/archives/C1/p2"), None);
}

#[tokio::test]
async fn send_now_posts_then_deletes() {
    let (api, log) = mock(|m| match m {
        "drafts.list" => DRAFT.into(),
        _ => r#"{"ok":true}"#.into(),
    });
    assert!(send_now(&api, &session(), "Dr1").await.is_ok());
    assert_eq!(methods(&log), ["drafts.list", "chat.postMessage", "drafts.delete"]);
    let log = log.lock().unwrap();
    assert!(log[1].contains("channel=C1") && log[1].contains("thread_ts=5.0"));
    assert!(log[2].contains("draft_id=Dr1") && log[2].contains("client_last_updated_ts=1700.0001000"));
}

#[tokio::test]
async fn a_failed_delete_after_sending_is_reported_and_sent_once() {
    let (api, log) = mock(|m| match m {
        "drafts.list" => DRAFT.into(),
        "drafts.delete" => r#"{"ok":false,"error":"nope"}"#.into(),
        _ => r#"{"ok":true}"#.into(),
    });
    let (message, maybe_sent) = send_now(&api, &session(), "Dr1").await.unwrap_err();
    assert!(maybe_sent && message.contains("seconde fois"));
    let posts = methods(&log).iter().filter(|m| *m == "chat.postMessage").count();
    assert_eq!(posts, 1);
}

#[tokio::test]
async fn a_refused_post_keeps_the_scheduled_message() {
    let (api, log) = mock(|m| match m {
        "drafts.list" => DRAFT.into(),
        _ => r#"{"ok":false,"error":"is_archived"}"#.into(),
    });
    let (_, maybe_sent) = send_now(&api, &session(), "Dr1").await.unwrap_err();
    assert!(!maybe_sent);
    assert!(!methods(&log).contains(&"drafts.delete".to_string()));
}

#[tokio::test]
async fn rescheduling_keeps_the_content() {
    let (api, log) = mock(|m| match m {
        "drafts.list" => DRAFT.into(),
        _ => r#"{"ok":true}"#.into(),
    });
    let action = OutboxAction::Reschedule { id: "Dr1".into(), post_at: 4100000000 };
    assert!(change(&api, &session(), &action).await.is_ok());
    let log = log.lock().unwrap();
    assert!(log[1].starts_with("/drafts.update "));
    for part in ["date_scheduled=4100000000", "salut", "thread_ts", "client_msg_id=abc"] {
        assert!(log[1].contains(part), "{part}");
    }
}

#[test]
fn a_sent_link_shows_its_label() {
    assert_eq!(link_labels("voir [la doc](https://a.co/x) et [x]"), "voir la doc et [x]");
}

#[test]
fn a_draft_without_a_version_is_refused_clearly() {
    let error = client_last_updated_ts(&json!({"id": "Dr1"})).unwrap_err();
    assert!(error.to_string().contains("last_updated_ts"));
}

async fn updates(reply: fn(&str) -> String, action: OutboxAction) -> Vec<BackendUpdate> {
    let (api, _) = mock(reply);
    let (tx, rx) = async_channel::unbounded();
    run(&Arc::new(api), &Arc::new(session()), &tx, action).await;
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[tokio::test]
async fn a_failed_edit_is_reported_as_failed() {
    let reply = |m: &str| match m {
        "drafts.list" => DRAFT.into(),
        _ => r#"{"ok":false,"error":"draft_update_conflict"}"#.into(),
    };
    let action = OutboxAction::Edit { id: "Dr1".into(), text: "autre".into() };
    let got = updates(reply, action).await;
    assert!(got.iter().any(|u| matches!(u, BackendUpdate::Error(_))));
    assert!(matches!(
        got.last(),
        Some(BackendUpdate::Outbox(OutboxUpdate::Done { ok: false, maybe_sent: false, .. }))
    ));
}

#[tokio::test]
async fn a_failed_load_ends_the_loading_state() {
    let reply = |_: &str| r#"{"ok":false,"error":"not_allowed_token_type"}"#.to_string();
    let got = updates(reply, OutboxAction::Load).await;
    assert!(matches!(got[0], BackendUpdate::Outbox(OutboxUpdate::LoadFailed)));
    assert!(matches!(got[1], BackendUpdate::Error(_)));
}
