//! Drafts, scheduled and sent messages. The `drafts.*` methods are
//! undocumented and only served to browser sessions: requests mimic the web
//! client (form encoded).
use super::*;
use crate::outbox::{OutboxAction, OutboxDraft, OutboxUpdate, SentMessage};

type Tx = async_channel::Sender<BackendUpdate>;

const REFRESH: Duration = Duration::from_secs(30);
const PAGE: u32 = 40;

/// Keeps the scheduled messages fresh: they leave the list once sent.
pub(super) async fn watch(api: Arc<Api>, session: Arc<Session>, tx: Tx) {
    while !tx.is_closed() {
        refresh(&api, &session, &tx).await;
        tokio::time::sleep(REFRESH).await;
    }
}

/// Publishes the drafts. A failure here is only logged.
pub(super) async fn refresh(api: &Api, session: &Session, tx: &Tx) {
    if let Err(e) = publish(api, session, tx).await {
        tracing::warn!(error = %e, "drafts unavailable");
    }
}

async fn publish(api: &Api, session: &Session, tx: &Tx) -> Result<()> {
    let raw = list(api).await?;
    let drafts = raw.iter().filter_map(|d| draft(d, session)).collect();
    let _ = tx.send(update(OutboxUpdate::Drafts(drafts))).await;
    Ok(())
}

fn update(u: OutboxUpdate) -> BackendUpdate {
    BackendUpdate::Outbox(u)
}

/// The drafts still waiting, as Slack returns them.
async fn list(api: &Api) -> Result<Vec<Value>> {
    let body = api.get("drafts.list", &[("limit", "50")]).await?;
    Ok(body["drafts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["is_deleted"].as_bool() != Some(true) && d["is_sent"].as_bool() != Some(true))
        .cloned()
        .collect())
}

async fn find(api: &Api, id: &str) -> Result<Option<Value>> {
    Ok(list(api)
        .await?
        .into_iter()
        .find(|d| d["id"].as_str() == Some(id)))
}

fn draft(d: &Value, session: &Session) -> Option<OutboxDraft> {
    let destination = &d["destinations"][0];
    let has_files = d["file_ids"].as_array().is_some_and(|f| !f.is_empty());
    let mut preview = one_line(&preview_text(&d["blocks"], session));
    if preview.is_empty() && has_files {
        preview = "📎 Fichier joint".into();
    }
    Some(OutboxDraft {
        id: d["id"].as_str()?.to_string(),
        channel_id: destination["channel_id"].as_str().map(str::to_string),
        thread_ts: destination["thread_ts"].as_str().map(str::to_string),
        scheduled: d["date_scheduled"].as_i64().filter(|t| *t > 0),
        preview,
        editable: editable_text(&d["blocks"], session),
        has_files,
    })
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn preview_text(v: &Value, session: &Session) -> String {
    let mut out = String::new();
    walk(v, session, &mut out);
    out
}

fn walk(v: &Value, session: &Session, out: &mut String) {
    let field = |k: &str| v[k].as_str().unwrap_or("");
    match v {
        Value::Array(items) => items.iter().for_each(|i| walk(i, session, out)),
        Value::Object(_) => match field("type") {
            "text" => out.push_str(field("text")),
            "user" => {
                let id = field("user_id");
                out.push('@');
                out.push_str(session.users.get(id).map_or(id, |u| u.name.as_str()));
            }
            "link" => out.push_str(v["text"].as_str().unwrap_or_else(|| field("url"))),
            "emoji" => match emojis::get_by_shortcode(field("name")) {
                Some(e) => out.push_str(e.as_str()),
                None => out.push_str(&format!(":{}:", field("name"))),
            },
            // Named by the UI, which knows the conversations.
            "channel" => out.push_str(&format!("<#{}>", field("channel_id"))),
            "broadcast" => out.push_str(&format!("@{}", field("range"))),
            _ => {
                walk(&v["elements"], session, out);
                out.push(' ');
            }
        },
        _ => {}
    }
}

/// The composer text that rebuilds these blocks, if there is one.
fn editable_text(blocks: &Value, session: &Session) -> Option<String> {
    let styled = |v: &Value| v["style"].as_object().is_some_and(|s| !s.is_empty());
    let mut out = String::new();
    for block in blocks.as_array()? {
        if block["type"] != "rich_text" {
            return None;
        }
        for section in block["elements"].as_array()? {
            if section["type"] != "rich_text_section" {
                return None;
            }
            for e in section["elements"].as_array()? {
                if styled(e) {
                    return None;
                }
                match e["type"].as_str()? {
                    "text" => out.push_str(e["text"].as_str()?),
                    "user" => {
                        let id = e["user_id"].as_str()?;
                        let mention = format!("@{}", session.users.get(id)?.name);
                        // A shared name could not be linked back.
                        if link_mentions(&mention, &session.users) != format!("<@{id}>") {
                            return None;
                        }
                        out.push_str(&mention);
                    }
                    "link" => {
                        let url = e["url"].as_str()?;
                        match e["text"].as_str().filter(|t| *t != url) {
                            Some(label) => out.push_str(&format!("[{label}]({url})")),
                            None => out.push_str(url),
                        }
                    }
                    "emoji" => {
                        let name = e["name"].as_str()?;
                        emojis::get_by_shortcode(name)?;
                        out.push_str(&format!(":{name}:"));
                    }
                    _ => return None,
                }
            }
        }
    }
    Some(out)
}

fn unescape(t: &str) -> String {
    t.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// `rich_text` elements for an escaped text with `<@U…>` and `<url|label>`.
pub(super) fn elements(linked: &str) -> Vec<Value> {
    fn flush(plain: &mut String, out: &mut Vec<Value>) {
        if !plain.is_empty() {
            out.push(json!({"type": "text", "text": unescape(plain)}));
            plain.clear();
        }
    }
    let (mut out, mut plain) = (Vec::new(), String::new());
    let mut i = 0;
    while let Some(c) = linked[i..].chars().next() {
        let rest = &linked[i..];
        let mut found = None;
        if let Some(inner) = rest.strip_prefix('<').and_then(|r| r.split_once('>')).map(|(a, _)| a) {
            if let Some(user) = inner.strip_prefix('@') {
                found = Some((json!({"type": "user", "user_id": user}), inner.len() + 2));
            } else if inner.starts_with("http") {
                let element = match inner.split_once('|') {
                    Some((url, label)) => {
                        json!({"type": "link", "url": unescape(url), "text": unescape(label)})
                    }
                    None => json!({"type": "link", "url": unescape(inner)}),
                };
                found = Some((element, inner.len() + 2));
            }
        } else if (rest.starts_with("https://") || rest.starts_with("http://"))
            && linked[..i].chars().last().is_none_or(char::is_whitespace)
        {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let url = rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
            found = Some((json!({"type": "link", "url": unescape(url)}), url.len()));
        } else if let Some((name, _)) = rest.strip_prefix(':').and_then(|r| r.split_once(':'))
            && emojis::get_by_shortcode(name).is_some()
        {
            found = Some((json!({"type": "emoji", "name": name}), name.len() + 2));
        }
        match found {
            Some((element, used)) => {
                flush(&mut plain, &mut out);
                out.push(element);
                i += used;
            }
            None => {
                plain.push(c);
                i += c.len_utf8();
            }
        }
    }
    flush(&mut plain, &mut out);
    out
}

/// The version of the draft a change is based on: Slack refuses the change if
/// the draft moved on since. Seven decimals, as other clients of these
/// undocumented methods send it.
fn client_last_updated_ts(d: &Value) -> Result<String> {
    let ts = match &d["last_updated_ts"] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => bail!("drafts.list: pas de last_updated_ts sur ce brouillon"),
    };
    Ok(match ts.split_once('.') {
        Some((seconds, rest)) => format!("{seconds}.{rest:0<7}"),
        None => ts,
    })
}

/// Where a draft goes. Slack lists a direct message with both the people and
/// the conversation, then refuses to be told both.
fn destinations(d: &Value) -> String {
    let mut all = d["destinations"].as_array().cloned().unwrap_or_default();
    for one in all.iter_mut().filter_map(Value::as_object_mut) {
        if one.get("channel_id").is_some_and(|c| c.is_string()) {
            one.remove("user_ids");
        }
    }
    Value::Array(all).to_string()
}

/// `drafts.update` form: the whole draft, with new blocks or a new time.
fn update_fields(d: &Value, blocks: Value, post_at: i64) -> Result<Vec<(&'static str, String)>> {
    let array = |k: &str| match &d[k] {
        Value::Array(a) => Value::Array(a.clone()).to_string(),
        _ => "[]".into(),
    };
    Ok(vec![
        ("draft_id", d["id"].as_str().unwrap_or("").to_string()),
        ("client_msg_id", d["client_msg_id"].as_str().unwrap_or("").to_string()),
        ("blocks", blocks.to_string()),
        ("destinations", destinations(d)),
        ("file_ids", array("file_ids")),
        ("is_from_composer", d["is_from_composer"].as_bool().unwrap_or(true).to_string()),
        ("date_scheduled", post_at.to_string()),
        ("client_last_updated_ts", client_last_updated_ts(d)?),
    ])
}

/// Saves what is left unsent, as the web client does, one conversation after
/// the other.
pub(super) async fn keep(
    api: Arc<Api>,
    session: Arc<Session>,
    tx: Tx,
    mut unsent: tokio::sync::mpsc::UnboundedReceiver<(String, String)>,
) {
    while let Some((channel_id, text)) = unsent.recv().await {
        if let Err(e) = save(&api, &session, &channel_id, text.trim()).await {
            let _ = tx
                .send(BackendUpdate::Error(format!("Brouillon non enregistré : {e:#}")))
                .await;
            continue;
        }
        refresh(&api, &session, &tx).await;
    }
}

/// The one draft Slack keeps under a conversation's composer.
fn is_composer_draft(d: &Value, channel_id: &str) -> bool {
    let destination = &d["destinations"][0];
    destination["channel_id"].as_str() == Some(channel_id)
        && destination["thread_ts"].as_str().is_none()
        && d["date_scheduled"].as_i64().unwrap_or(0) == 0
}

async fn save(api: &Api, session: &Session, channel_id: &str, text: &str) -> Result<()> {
    let found = list(api).await?.into_iter().find(|d| is_composer_draft(d, channel_id));
    // Formatting or files this composer never showed: leave them alone.
    if found.as_ref().is_some_and(|d| {
        editable_text(&d["blocks"], session).is_none()
            || d["file_ids"].as_array().is_some_and(|f| !f.is_empty())
    }) {
        return Ok(());
    }
    if text.is_empty() {
        return match found {
            Some(d) => delete(api, d).await,
            None => Ok(()),
        };
    }
    let linked = rich_links(&link_mentions(&escape(text), &session.users));
    let mut body = scheduled_draft(channel_id, &linked, 0);
    match found {
        Some(d) => {
            let fields = update_fields(&d, body["blocks"].take(), 0)?;
            api.post_form("drafts.update", &fields).await?;
        }
        None => {
            if let Some(body) = body.as_object_mut() {
                body.remove("date_scheduled");
            }
            api.post("drafts.create", body).await?;
        }
    }
    Ok(())
}

/// Deletes a draft, retrying once on its latest version.
async fn delete(api: &Api, d: Value) -> Result<()> {
    let id = d["id"].as_str().unwrap_or("").to_string();
    let fields = |d: &Value| -> Result<[(&'static str, String); 2]> {
        Ok([
            ("draft_id", id.clone()),
            ("client_last_updated_ts", client_last_updated_ts(d)?),
        ])
    };
    if api.post_form("drafts.delete", &fields(&d)?).await.is_ok() {
        return Ok(());
    }
    let Some(latest) = find(api, &id).await? else {
        return Ok(());
    };
    api.post_form("drafts.delete", &fields(&latest)?).await?;
    Ok(())
}

const GONE: &str = "ce message n'est plus programmé (déjà envoyé ou supprimé)";

/// An error, and whether the message may have gone out.
type Failure = (String, bool);

async fn current(api: &Api, id: &str) -> std::result::Result<Value, Failure> {
    match find(api, id).await {
        Ok(Some(d)) => Ok(d),
        Ok(None) => Err((GONE.into(), false)),
        Err(e) => Err((format!("{e:#}"), false)),
    }
}

async fn change(api: &Api, session: &Session, action: &OutboxAction) -> std::result::Result<(), Failure> {
    let plain = |e: anyhow::Error| (format!("{e:#}"), false);
    match action {
        OutboxAction::Edit { id, text } => {
            let d = current(api, id).await?;
            let before = editable_text(&d["blocks"], session)
                .ok_or_else(|| ("mise en forme riche : modifie-le dans Slack".into(), false))?;
            if before.trim() == text.trim() {
                return Ok(());
            }
            let linked = rich_links(&link_mentions(&escape(text.trim()), &session.users));
            let blocks = json!([{"type": "rich_text", "elements": [
                {"type": "rich_text_section", "elements": elements(&linked)}
            ]}]);
            let at = d["date_scheduled"].as_i64().unwrap_or(0);
            let fields = update_fields(&d, blocks, at).map_err(plain)?;
            api.post_form("drafts.update", &fields).await.map_err(plain)?;
        }
        OutboxAction::Reschedule { id, post_at } => {
            let d = current(api, id).await?;
            let fields = update_fields(&d, d["blocks"].clone(), *post_at).map_err(plain)?;
            api.post_form("drafts.update", &fields).await.map_err(plain)?;
        }
        OutboxAction::Delete { id } => {
            // Already gone is what was asked for.
            if let Some(d) = find(api, id).await.map_err(plain)? {
                delete(api, d).await.map_err(plain)?;
            }
        }
        OutboxAction::SendNow { id } => send_now(api, session, id).await?,
        OutboxAction::Load | OutboxAction::Sent { .. } => {}
    }
    Ok(())
}

/// Posts the message, then takes it off the schedule.
async fn send_now(api: &Api, session: &Session, id: &str) -> std::result::Result<(), Failure> {
    let d = current(api, id).await?;
    let destination = &d["destinations"][0];
    let Some(channel) = destination["channel_id"].as_str() else {
        return Err(("pas de conversation : envoie-le depuis Slack".into(), false));
    };
    if d["file_ids"].as_array().is_some_and(|f| !f.is_empty()) {
        return Err(("il contient des fichiers : envoie-le depuis Slack".into(), false));
    }
    let now = chrono::Utc::now().timestamp();
    if d["date_scheduled"].as_i64().is_some_and(|at| at > 0 && at <= now + 5) {
        return Err(("Slack est déjà en train de l'envoyer".into(), true));
    }
    let mut fields = vec![
        ("channel", channel.to_string()),
        ("blocks", d["blocks"].to_string()),
        ("text", escape(&one_line(&preview_text(&d["blocks"], session)))),
    ];
    if let Some(ts) = destination["thread_ts"].as_str() {
        fields.push(("thread_ts", ts.to_string()));
        if destination["broadcast"].as_bool() == Some(true) {
            fields.push(("reply_broadcast", "true".into()));
        }
    }
    if let Some(client_msg_id) = d["client_msg_id"].as_str() {
        fields.push(("client_msg_id", client_msg_id.to_string()));
    }
    if let Err(e) = api.post_form("chat.postMessage", &fields).await {
        let message = format!("{e:#}");
        // Slack's own refusals carry the method name; anything else (network)
        // leaves the outcome unknown.
        return Err(if message.starts_with("chat.postMessage: ") {
            (message, false)
        } else {
            (
                format!(
                    "le message est peut-être parti, vérifie la conversation. Il reste \
                     programmé et pourrait partir une seconde fois : {message}"
                ),
                true,
            )
        });
    }
    delete(api, d).await.map_err(|e| {
        (
            format!(
                "message envoyé, mais il reste programmé et partirait une seconde fois : \
                 supprime-le de la liste ({e:#})"
            ),
            true,
        )
    })
}

pub(super) async fn run(api: &Arc<Api>, session: &Arc<Session>, tx: &Tx, action: OutboxAction) {
    match &action {
        OutboxAction::Load => {
            if let Err(e) = publish(api, session, tx).await {
                let _ = tx.send(update(OutboxUpdate::LoadFailed)).await;
                let _ = tx
                    .send(BackendUpdate::Error(format!("Brouillons indisponibles : {e:#}")))
                    .await;
            }
        }
        OutboxAction::Sent { page } => match sent(api, session, tx, *page).await {
            Ok(u) => {
                let _ = tx.send(update(u)).await;
            }
            Err(e) => {
                let _ = tx.send(update(OutboxUpdate::SentFailed)).await;
                let _ = tx
                    .send(BackendUpdate::Error(format!("Messages envoyés indisponibles : {e:#}")))
                    .await;
            }
        },
        OutboxAction::Edit { id, .. }
        | OutboxAction::Reschedule { id, .. }
        | OutboxAction::SendNow { id }
        | OutboxAction::Delete { id } => {
            let (ok, maybe_sent) = match change(api, session, &action).await {
                Ok(()) => (true, false),
                Err((message, maybe_sent)) => {
                    let _ = tx
                        .send(BackendUpdate::Error(format!("Message programmé : {message}")))
                        .await;
                    (false, maybe_sent)
                }
            };
            refresh(api, session, tx).await;
            let _ = tx
                .send(update(OutboxUpdate::Done { id: id.clone(), ok, maybe_sent }))
                .await;
        }
    }
}

/// `[label](url)`, as `decode_text` writes links, down to the label.
fn link_labels(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(mid) = rest.find("](http") {
        let link = rest[..mid].rfind('[').zip(rest[mid..].find(')'));
        match link {
            Some((open, end)) => {
                out.push_str(&rest[..open]);
                out.push_str(&rest[open + 1..mid]);
                rest = &rest[mid + end + 1..];
            }
            None => {
                out.push_str(&rest[..mid + 2]);
                rest = &rest[mid + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The thread a permalink points into: `…/p123?thread_ts=1.2`.
fn permalink_thread(permalink: &str) -> Option<&str> {
    permalink
        .split_once('?')?
        .1
        .split('&')
        .find_map(|p| p.strip_prefix("thread_ts="))
}

fn sent_message(m: &Value, session: &Session) -> Option<SentMessage> {
    let channel = &m["channel"];
    let channel_id = channel["id"].as_str()?;
    let flag = |k: &str| channel[k].as_bool() == Some(true);
    let message = parse_message(m, channel_id, session)?;
    let thread = m["thread_ts"]
        .as_str()
        .or_else(|| m["permalink"].as_str().and_then(permalink_thread));
    // Attached files show by name, and only when nothing was written.
    let lines = |files: bool| {
        message
            .text
            .lines()
            .filter(|l| {
                (l.starts_with(crate::model::FILE_MARK) || l.starts_with(crate::model::AUDIO_MARK))
                    == files
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut preview = one_line(&link_labels(&lines(false)));
    if preview.is_empty() {
        preview = one_line(&crate::model::plain_text(&lines(true)));
    }
    Some(SentMessage {
        channel_id: channel_id.to_string(),
        channel_name: channel["name"].as_str().unwrap_or("").to_string(),
        is_im: flag("is_im") || channel_id.starts_with('D'),
        private: flag("is_private") || flag("is_group"),
        in_thread: thread.is_some_and(|t| t != message.id),
        ts: message.id,
        preview,
    })
}

async fn sent(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &Tx,
    page: u32,
) -> Result<OutboxUpdate> {
    let (count, number) = (PAGE.to_string(), page.to_string());
    let body = api
        .get(
            "search.messages",
            &[
                ("query", "from:me"),
                ("sort", "timestamp"),
                ("sort_dir", "desc"),
                ("count", &count),
                ("page", &number),
            ],
        )
        .await?;
    let messages: Vec<SentMessage> = body["messages"]["matches"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| sent_message(m, session))
        .collect();
    request_emojis(api, session, tx, messages.iter().flat_map(|m| shortcodes(&m.preview)));
    let pages = body["messages"]["paging"]["pages"].as_u64().unwrap_or(0);
    Ok(OutboxUpdate::Sent {
        page,
        messages,
        more: u64::from(page) < pages,
    })
}

#[cfg(test)]
#[path = "outbox_tests.rs"]
mod tests;
