//! POC backend talking to the real Slack Web API, with either a user token or
//! the user's own browser session (`xoxc` token plus `d` cookie).
//! Polling only: no Socket Mode, canvas or typing. Unread state and mark-read
//! need the browser session.

mod actions;
mod directory;
mod calls;
mod dms;
mod file_hub;
mod activity;
mod huddle;
mod keep_active;
mod mcp;
mod saved;
mod profile;
mod snooze;
mod threads;
mod unfurl;
mod outbox;

use crate::model::*;
use crate::slack_oauth;
use crate::service::{SearchHit, BackendCommand, BackendHandle, BackendUpdate, Unread};
use crate::service::SectionInfo;
use anyhow::{Context, Result, anyhow, bail};
use chrono::DateTime;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

const DEFAULT_BASE: &str = "https://slack.com/api";
const POLL_EVERY: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct SlackConfig {
    pub token: String,
    /// Value of the `d` cookie. Required by `xoxc` session tokens.
    pub cookie: Option<String>,
    /// Set for "Sign in with Slack": the token then comes from the Keychain or
    /// the browser.
    pub client_id: Option<String>,
    pub base_url: String,
}

impl SlackConfig {
    /// `SLACK_XOXC` + `SLACK_XOXD`, or `SLACK_USER_TOKEN`, enable this backend.
    /// `SLACK_API_BASE` is for local testing only, so credentials can never be
    /// redirected to a remote host.
    pub fn from_env() -> Option<Self> {
        let var = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        // A client id is public; it can be baked in at build time for end users.
        let client_id = var("SLACK_CLIENT_ID")
            .or_else(|| option_env!("SLACK_CLIENT_ID").map(str::to_string))
            .filter(|v| !v.is_empty());
        let (token, cookie, client_id) = match (var("SLACK_XOXC"), var("SLACK_XOXD")) {
            (Some(token), Some(cookie)) => (token, Some(cookie), None),
            _ => match var("SLACK_USER_TOKEN") {
                Some(token) => (token, None, None),
                None => match crate::slack_session::load() {
                    Some(s) => (s.token, Some(s.cookie), None),
                    None => (String::new(), None, Some(client_id?)),
                },
            },
        };
        let base_url = std::env::var("SLACK_API_BASE")
            .ok()
            .filter(|b| b.starts_with("http://127.0.0.1:"))
            .unwrap_or_else(|| DEFAULT_BASE.to_string());
        Some(Self {
            token,
            cookie,
            client_id,
            base_url,
        })
    }
}

struct Api {
    http: reqwest::Client,
    cfg: SlackConfig,
    /// Present with "Sign in with Slack"; refreshed when about to expire.
    oauth: tokio::sync::Mutex<Option<slack_oauth::Tokens>>,
}

impl Api {
    async fn token(&self) -> Result<String> {
        let mut oauth = self.oauth.lock().await;
        let Some(tokens) = oauth.as_mut() else {
            return Ok(self.cfg.token.clone());
        };
        if tokens.needs_refresh() {
            *tokens = slack_oauth::refresh(&self.http, &self.cfg.base_url, tokens).await?;
            slack_oauth::save(tokens)?;
        }
        Ok(tokens.access_token.clone())
    }

    /// Reuses the Keychain session, or opens the browser to sign in.
    async fn sign_in(&self, tx: &async_channel::Sender<BackendUpdate>) -> Result<()> {
        let Some(client_id) = &self.cfg.client_id else {
            return Ok(());
        };
        let saved = match slack_oauth::load(client_id) {
            Some(t) if !t.needs_refresh() => Some(t),
            Some(t) => slack_oauth::refresh(&self.http, &self.cfg.base_url, &t)
                .await
                .ok(),
            None => None,
        };
        let tokens = match saved {
            Some(t) => t,
            None => {
                let _ = tx
                    .send(BackendUpdate::Error(
                        "Connecte-toi à Slack dans ton navigateur…".into(),
                    ))
                    .await;
                let listener =
                    std::net::TcpListener::bind(("127.0.0.1", slack_oauth::REDIRECT_PORT))
                        .context("sign-in port already in use")?;
                slack_oauth::login(&self.http, &self.cfg.base_url, client_id, listener, |url| {
                    if let Err(e) = std::process::Command::new("open").arg(url).status() {
                        tracing::error!(error = %e, "cannot open the browser; visit {url}");
                    }
                })
                .await?
            }
        };
        slack_oauth::save(&tokens)?;
        *self.oauth.lock().await = Some(tokens);
        Ok(())
    }

    async fn get(&self, method: &str, query: &[(&str, &str)]) -> Result<Value> {
        let url = format!("{}/{method}", self.cfg.base_url);
        self.run(method, self.http.get(url).query(query)).await
    }

    /// Form encoding, lists as JSON strings: what the web client sends, and
    /// the only thing some of its methods read.
    async fn post_form(&self, method: &str, fields: &[(&str, String)]) -> Result<Value> {
        let url = format!("{}/{method}", self.cfg.base_url);
        self.run(method, self.http.post(url).form(fields)).await
    }

    async fn post(&self, method: &str, body: Value) -> Result<Value> {
        let url = format!("{}/{method}", self.cfg.base_url);
        self.run(method, self.http.post(url).json(&body)).await
    }

    async fn run(&self, method: &str, req: reqwest::RequestBuilder) -> Result<Value> {
        let mut req = req.bearer_auth(self.token().await?);
        if let Some(cookie) = &self.cfg.cookie {
            let mut value = reqwest::header::HeaderValue::from_str(&cookie_header(cookie))
                .context("invalid d cookie")?;
            value.set_sensitive(true);
            req = req.header(reqwest::header::COOKIE, value);
        }
        for _ in 0..3 {
            let resp = req
                .try_clone()
                .context("request not cloneable")?
                .send()
                .await?;
            if resp.status().as_u16() == 429 {
                let wait = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(5);
                tokio::time::sleep(Duration::from_secs(wait)).await;
                continue;
            }
            let body: Value = resp.error_for_status()?.json().await?;
            if body["ok"].as_bool() != Some(true) {
                bail!(
                    "{method}: {}",
                    body["error"].as_str().unwrap_or("unknown error")
                );
            }
            return Ok(body);
        }
        Err(anyhow!("{method}: rate limited"))
    }

    /// Follows `response_metadata.next_cursor` and concatenates `body[key]`.
    async fn paged(&self, method: &str, key: &str, query: &[(&str, &str)]) -> Result<Vec<Value>> {
        let mut out = Vec::new();
        let mut cursor = String::new();
        loop {
            let mut q = query.to_vec();
            q.push(("limit", "200"));
            if !cursor.is_empty() {
                q.push(("cursor", cursor.as_str()));
            }
            let body = self.get(method, &q).await?;
            out.extend(body[key].as_array().cloned().unwrap_or_default());
            cursor = body["response_metadata"]["next_cursor"]
                .as_str()
                .unwrap_or("")
                .to_string();
            if cursor.is_empty() {
                return Ok(out);
            }
        }
    }
}

async fn load_sections(api: &Api) -> Result<Vec<Value>> {
    let mut sections: Vec<Value> = Vec::new();
    let mut cursor = String::new();
    for _ in 0..10 {
        let body = if cursor.is_empty() {
            json!({})
        } else {
            json!({ "cursor": cursor })
        };
        let body = api.post("users.channelSections.list", body).await?;
        let before = sections.len();
        for section in body["channel_sections"].as_array().into_iter().flatten() {
            if !sections
                .iter()
                .any(|s| s["channel_section_id"] == section["channel_section_id"])
            {
                sections.push(section.clone());
            }
        }
        cursor = body["cursor"].as_str().unwrap_or("").to_string();
        if cursor.is_empty() || sections.len() == before {
            break;
        }
    }
    Ok(sections)
}

/// Sections form a linked list through `next_channel_section_id`.
fn ordered(sections: &[Value]) -> Vec<&Value> {
    let id = |s: &Value| s["channel_section_id"].as_str().map(str::to_string);
    let by_id: HashMap<String, &Value> = sections
        .iter()
        .filter_map(|s| Some((id(s)?, s)))
        .collect();
    let referenced: HashSet<&str> = sections
        .iter()
        .filter_map(|s| s["next_channel_section_id"].as_str())
        .collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut next = sections
        .iter()
        .find(|s| id(s).is_some_and(|i| !referenced.contains(i.as_str())));
    while let Some(s) = next {
        let Some(i) = id(s) else { break };
        if !seen.insert(i) {
            break;
        }
        out.push(s);
        next = s["next_channel_section_id"]
            .as_str()
            .and_then(|n| by_id.get(n).copied());
    }
    // Keep anything the links did not reach.
    out.extend(
        sections
            .iter()
            .filter(|s| id(s).is_some_and(|i| !seen.contains(&i))),
    );
    out
}

/// The sections a conversation can be moved to, in sidebar order.
fn section_infos(sections: &[Value]) -> Vec<SectionInfo> {
    ordered(sections)
        .into_iter()
        .enumerate()
        .filter_map(|(position, s)| {
            let stars = s["type"].as_str() == Some("stars");
            let (name, emoji) = section_title(s);
            let shown = matches!(s["type"].as_str(), Some("standard" | CONNECT));
            if !stars && (!shown || name.is_empty()) {
                return None;
            }
            Some(SectionInfo {
                id: s["channel_section_id"].as_str()?.to_string(),
                position,
                name: if stars { "Favoris".into() } else { name.to_string() },
                label: section_label(emoji, name),
                emoji: emoji.to_string(),
                stars,
            })
        })
        .collect()
}

/// Workspace custom emojis are images and are left out of the title.
fn section_label(emoji: &str, name: &str) -> String {
    crate::shortcode::emoji_char(emoji)
        .map_or_else(|| name.to_string(), |e| format!("{e}  {name}"))
}

/// Slack sends its "external connections" section unnamed and empty.
const CONNECT: &str = "slack_connect";

/// What a section is called and its emoji.
fn section_title(section: &Value) -> (&str, &str) {
    match section["type"].as_str() {
        Some(CONNECT) => ("Connexions externes", "office"),
        _ => (
            section["name"].as_str().unwrap_or(""),
            section["emoji"].as_str().unwrap_or("").trim_matches(':'),
        ),
    }
}

/// Fills that section, as the official client does, with what is shared with
/// another organisation and filed nowhere else.
fn fill_connect(sections: &mut [Value], conversations: &[Value]) {
    let filed: HashSet<String> = sections
        .iter()
        .flat_map(|s| s["channel_ids_page"]["channel_ids"].as_array().into_iter().flatten())
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect();
    let shared: Vec<&str> = conversations
        .iter()
        .filter(|c| c["is_ext_shared"] == true)
        .filter_map(|c| c["id"].as_str())
        .filter(|id| !filed.contains(*id))
        .collect();
    for section in sections.iter_mut().filter(|s| s["type"] == CONNECT) {
        section["channel_ids_page"] = json!({"channel_ids": shared, "count": shared.len()});
    }
}

/// Marks the favorites `stars.list` knows of: the stars section can be partial.
async fn load_stars(api: &Api, channels: &mut [SlackChannel]) {
    match api.get("stars.list", &[("limit", "200")]).await {
        Ok(body) => {
            let starred: HashSet<&str> = body["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|i| matches!(i["type"].as_str(), Some("channel" | "group" | "im")))
                .filter_map(|i| i["channel"].as_str())
                .collect();
            for channel in channels.iter_mut() {
                channel.starred |= starred.contains(channel.id.as_str());
            }
        }
        Err(e) => tracing::warn!(error = %e, "favorites unavailable"),
    }
}

fn apply_sections(channels: &mut [SlackChannel], sections: &[Value]) {
    for (position, section) in ordered(sections).into_iter().enumerate() {
        let kind = section["type"].as_str().unwrap_or("");
        let ids: HashSet<&str> = section["channel_ids_page"]["channel_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let total = section["channel_ids_page"]["count"].as_u64().unwrap_or(0);
        // No names or ids in logs.
        tracing::info!(kind, listed = ids.len(), total, "sidebar section");
        let (name, emoji) = section_title(section);
        for channel in channels.iter_mut().filter(|c| ids.contains(c.id.as_str())) {
            if kind == "stars" {
                channel.starred = true;
            } else if !name.is_empty() {
                let label = section_label(emoji, name);
                channel.section = Some((position, label));
            }
        }
    }
}

/// Shape of the undocumented sidebar sections response: keys, types and array
/// lengths only, never names, ids or credentials.
pub async fn probe_sections(cfg: SlackConfig) -> Result<String> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let api = Api {
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()?,
        cfg,
        oauth: Default::default(),
    };
    let body = api.post("users.channelSections.list", json!({})).await?;
    Ok(shape(&body))
}

fn shape(v: &Value) -> String {
    match v {
        Value::Object(o) => {
            let fields: Vec<String> = o
                .iter()
                // Maps keyed by ids would leak them.
                .map(|(k, v)| {
                    let looks_like_id = k.len() > 8 && k.chars().any(|c| c.is_ascii_digit());
                    format!("{}: {}", if looks_like_id { "<id>" } else { k }, shape(v))
                })
                .collect();
            format!("{{{}}}", fields.join(", "))
        }
        Value::Array(a) => format!(
            "[{} x {}]",
            a.len(),
            a.first().map_or_else(|| "-".into(), shape)
        ),
        Value::String(_) => "str".into(),
        Value::Number(_) => "num".into(),
        Value::Bool(_) => "bool".into(),
        Value::Null => "null".into(),
    }
}

#[cfg_attr(test, derive(Default))]
struct Session {
    me: String,
    users: HashMap<String, UserProfile>,
    /// user id -> profile photo URL
    photos: HashMap<String, String>,
    photos_requested: std::sync::Mutex<HashSet<String>>,
    /// Workspace emoji name -> image URL or `alias:other`.
    custom_emojis: HashMap<String, String>,
}

impl Session {
    fn emoji_url(&self, name: &str) -> Option<&String> {
        let value = self.custom_emojis.get(name)?;
        match value.strip_prefix("alias:") {
            Some(target) => self.custom_emojis.get(target),
            None => Some(value),
        }
    }
}

/// Every `:name:` candidate of a text.
fn shortcodes(text: &str) -> impl Iterator<Item = &str> {
    let parts: Vec<&str> = text.split(':').collect();
    let inner = parts.len().saturating_sub(2);
    parts.into_iter().skip(1).take(inner).filter(|p| {
        !p.is_empty()
            && p.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '+'))
    })
}

/// Downloads what a batch of messages needs: author photos and custom emojis.
fn load_message_images(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    messages: &[SlackMessage],
) {
    load_photos(api, session, tx, messages.iter().map(|m| m.user_id.as_str()));
    let names = messages.iter().flat_map(|m| {
        shortcodes(&m.text).chain(m.reactions.iter().map(|r| r.kind.as_str()))
    });
    request_emojis(api, session, tx, names);
    load_thumbs(api, session, tx, messages);
    unfurl::load_images(session, tx, messages);
}

/// Downloads, once each and in the background, the previews of attached files.
fn load_thumbs(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    messages: &[SlackMessage],
) {
    let wanted: Vec<String> = {
        let Ok(mut requested) = session.photos_requested.lock() else {
            return;
        };
        messages
            .iter()
            .flat_map(|m| m.text.lines())
            .filter_map(crate::model::FileAttachment::from_line)
            .map(|f| f.thumb)
            .filter(|url| is_private_file_url(&api.cfg.base_url, url))
            .filter(|url| requested.insert(url.clone()))
            .collect()
    };
    if wanted.is_empty() {
        return;
    }
    let (api, tx) = (api.clone(), tx.clone());
    tokio::spawn(async move {
        for batch in wanted.chunks(6) {
            let mut downloads = tokio::task::JoinSet::new();
            for url in batch.iter().cloned() {
                let api = api.clone();
                downloads.spawn(async move {
                    match cache_private(&api, &url, "fast-slack-thumbs", "jpg").await {
                        Ok(path) => crate::avatars::register(&url, path),
                        Err(e) => tracing::warn!(error = %e, "preview unavailable"),
                    }
                });
            }
            while downloads.join_next().await.is_some() {}
            let _ = tx.send(BackendUpdate::AvatarsLoaded).await;
        }
    });
}

/// Where the token and cookie may be sent to fetch a file: Slack's file host
/// (or the local mock of the tests).
fn is_private_file_url(base_url: &str, url: &str) -> bool {
    url.starts_with("https://files.slack.com/")
        || (base_url.starts_with("http://127.0.0.1:") && url.starts_with(&format!("{base_url}/")))
}

/// The bytes of a private file. Credentials only go to Slack's file host.
async fn fetch_private(api: &Api, url: &str, page_expected: bool) -> Result<Vec<u8>> {
    anyhow::ensure!(
        is_private_file_url(&api.cfg.base_url, url),
        "adresse de fichier inattendue"
    );
    let mut request = api.http.get(url).bearer_auth(api.token().await?);
    if let Some(cookie) = &api.cfg.cookie {
        let mut value = reqwest::header::HeaderValue::from_str(&cookie_header(cookie))
            .context("invalid d cookie")?;
        value.set_sensitive(true);
        request = request.header(reqwest::header::COOKIE, value);
    }
    let response = request.send().await?.error_for_status()?;
    // A refusal comes as Slack's sign-in page.
    let page = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    anyhow::ensure!(page_expected || !page, "Slack a refusé le téléchargement");
    Ok(response.bytes().await?.to_vec())
}

/// Downloads a private file into a temporary folder, unless it is there.
async fn cache_private(
    api: &Api,
    url: &str,
    folder: &str,
    fallback: &str,
) -> Result<std::path::PathBuf> {
    let folder = std::env::temp_dir().join(folder);
    let mut hash = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(url, &mut hash);
    // The extension matters to players and image decoders.
    let extension = url
        .rsplit_once('.')
        .map(|(_, e)| e)
        .filter(|e| e.len() <= 4 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or(fallback);
    let path = folder.join(format!(
        "{:x}.{extension}",
        std::hash::Hasher::finish(&hash)
    ));
    if !path.exists() {
        let bytes = fetch_private(api, url, false).await?;
        tokio::fs::create_dir_all(&folder).await?;
        tokio::fs::write(&path, &bytes).await?;
    }
    Ok(path)
}

/// Writes `bytes` under `name` in `dir` without ever replacing a file:
/// "a.txt", then "a (1).txt"...
fn save_new(dir: &std::path::Path, name: &str, bytes: &[u8]) -> std::io::Result<std::path::PathBuf> {
    use std::io::Write;
    // The name comes from whoever shared the file: no folders, no hidden files.
    let name: String = name
        .chars()
        .map(|c| if c == '/' || c == ':' || c.is_control() { '_' } else { c })
        .collect();
    let name = name.trim_start_matches(['.', ' ']);
    let name = if name.is_empty() { "fichier" } else { name };
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, e)) if !stem.is_empty() && e.len() <= 16 => (stem, format!(".{e}")),
        _ => (name, String::new()),
    };
    let stem: String = stem.chars().take(60).collect();
    std::fs::create_dir_all(dir)?;
    for n in 0..1000 {
        let numbered = if n == 0 { String::new() } else { format!(" ({n})") };
        let path = dir.join(format!("{stem}{numbered}{extension}"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(bytes)?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Downloads, once each, the images of the custom emojis among `names`.
fn request_emojis<'a>(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    names: impl Iterator<Item = &'a str>,
) {
    let wanted = {
        let Ok(mut requested) = session.photos_requested.lock() else {
            return;
        };
        names
            .filter_map(|name| {
                let url = session.emoji_url(name)?;
                let key = format!(":{name}:");
                requested.insert(key.clone()).then(|| (key, url.clone()))
            })
            .collect()
    };
    download(api, tx, wanted);
}

/// Downloads, in the background, the photos of users about to be shown.
fn load_photos<'a>(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    ids: impl Iterator<Item = &'a str>,
) {
    let wanted: Vec<(String, String)> = {
        let Ok(mut requested) = session.photos_requested.lock() else {
            return;
        };
        ids.filter_map(|id| {
            let url = session.photos.get(id)?;
            requested
                .insert(id.to_string())
                .then(|| (id.to_string(), url.clone()))
        })
        .collect()
    };
    download(api, tx, wanted);
}

fn download(
    api: &Arc<Api>,
    tx: &async_channel::Sender<BackendUpdate>,
    wanted: Vec<(String, String)>,
) {
    if wanted.is_empty() {
        return;
    }
    let (api, tx) = (api.clone(), tx.clone());
    tokio::spawn(async move {
        // A few at a time, so the sidebar fills quickly.
        for batch in wanted.chunks(12) {
            let mut downloads = tokio::task::JoinSet::new();
            for (id, url) in batch.iter().cloned() {
                let safe = url.starts_with("https://")
                    || (api.cfg.base_url.starts_with("http://127.0.0.1:")
                        && url.starts_with(&api.cfg.base_url));
                if !safe {
                    continue;
                }
                let api = api.clone();
                downloads.spawn(async move {
                    match crate::avatars::fetch(&api.http, &id, &url).await {
                        Some(path) => {
                            crate::avatars::register(&id, path);
                            true
                        }
                        None => false,
                    }
                });
            }
            let mut failed = 0;
            while let Some(done) = downloads.join_next().await {
                failed += u32::from(!done.unwrap_or(false));
            }
            if failed > 0 {
                tracing::warn!(failed, "some images could not be downloaded");
            }
            let _ = tx.send(BackendUpdate::AvatarsLoaded).await;
        }
    });
}

pub fn spawn_slack_backend(cfg: SlackConfig) -> BackendHandle {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (update_tx, update_rx) = async_channel::unbounded();

    std::thread::Builder::new()
        .name("slack-backend".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("build tokio runtime");
            rt.block_on(async move {
                if let Err(e) = run(cfg, cmd_rx, update_tx.clone()).await {
                    let _ = update_tx
                        .send(BackendUpdate::Error(format!("Slack: {e:#}")))
                        .await;
                }
            });
        })
        .expect("spawn slack backend thread");

    BackendHandle { cmd_tx, update_rx }
}

async fn run(
    cfg: SlackConfig,
    mut cmd_rx: mpsc::UnboundedReceiver<BackendCommand>,
    tx: async_channel::Sender<BackendUpdate>,
) -> Result<()> {
    let api = Arc::new(Api {
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()?,
        cfg,
        oauth: Default::default(),
    });
    api.sign_in(&tx).await?;

    let auth = match api.get("auth.test", &[]).await {
        Err(e) if e.to_string().contains("invalid_auth") && std::env::var_os("SLACK_XOXC").is_none() => {
            // The saved session is dead: ask to sign in again next launch.
            let _ = crate::slack_session::delete();
            bail!("session expirée, relance l'application pour te reconnecter");
        }
        other => other?,
    };
    let me = auth["user_id"].as_str().context("no user_id")?.to_string();
    let _ = tx
        .send(BackendUpdate::Connected {
            user_id: me.clone(),
            connection_id: "polling".into(),
        })
        .await;
    if let Some(name) = auth["team"].as_str() {
        let domain = auth["url"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches("https://")
            .trim_end_matches('/');
        let _ = tx
            .send(BackendUpdate::WorkspaceLoaded {
                name: name.to_string(),
                domain: domain.to_string(),
            })
            .await;
    }

    // Before the lists are loaded: being shown active does not wait for them.
    tokio::spawn(keep_active::run(api.clone()));
    let members = api.paged("users.list", "members", &[]).await?;
    let mut photos: HashMap<String, String> = members
        .iter()
        .filter_map(|m| {
            Some((
                m["id"].as_str()?.to_string(),
                m["profile"]["image_72"].as_str()?.to_string(),
            ))
        })
        .collect();
    let mut users: HashMap<String, UserProfile> = members
        .iter()
        .filter_map(parse_user)
        .map(|u| (u.id.clone(), u))
        .collect();
    // Larger ones for the directory's cards, fetched only when shown.
    for member in &members {
        if let Some((id, url)) = member["id"].as_str().zip(member["profile"]["image_192"].as_str()) {
            photos.insert(format!("big:{id}"), url.to_string());
        }
    }
    let raw_channels = api
        .paged(
            "users.conversations",
            "channels",
            &[
                ("types", "public_channel,private_channel,mpim,im"),
                ("exclude_archived", "true"),
            ],
        )
        .await?;
    // Guests from other organisations and removed accounts are not in
    // `users.list`: ask for each of them.
    let missing: Vec<&str> = raw_channels
        .iter()
        .filter_map(|c| c["user"].as_str())
        .filter(|id| !users.contains_key(*id))
        .collect();
    for id in missing {
        let found = api.get("users.info", &[("user", id)]).await;
        if let Some(url) = found
            .as_ref()
            .ok()
            .and_then(|b| b["user"]["profile"]["image_72"].as_str())
        {
            photos.insert(id.to_string(), url.to_string());
        }
        let user = found
            .ok()
            .and_then(|b| parse_user(&b["user"]))
            .unwrap_or_else(|| {
                let mut user = UserProfile::fallback(id);
                user.name = "Compte désactivé".into();
                user.initials = "?".into();
                user.deactivated = true;
                user
            });
        users.insert(id.to_string(), user);
    }
    let mut channels: Vec<SlackChannel> = raw_channels
        .iter()
        .filter_map(|c| parse_channel(c, &me, &users))
        .collect();
    channels.sort_by_cached_key(|c| c.name.to_lowercase());
    // Sidebar sections only exist in the undocumented API used by session
    // tokens. A failure keeps the flat lists.
    let mut sections = Vec::new();
    if api.cfg.cookie.is_some() {
        load_stars(&api, &mut channels).await;
        match load_sections(&api).await {
            Ok(mut found) => {
                fill_connect(&mut found, &raw_channels);
                apply_sections(&mut channels, &found);
                sections = section_infos(&found);
            }
            Err(e) => tracing::warn!(error = %e, "sidebar sections unavailable"),
        }
        // A favorite is shown in the favorites only.
        for channel in channels.iter_mut().filter(|c| c.starred) {
            channel.section = None;
        }
    }
    // Needs `emoji:read`; without it custom emojis stay as `:name:`.
    let custom_emojis: HashMap<String, String> = match api.get("emoji.list", &[]).await {
        Ok(body) => body["emoji"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect(),
        Err(e) => {
            tracing::warn!(error = %e, "custom emojis unavailable");
            HashMap::new()
        }
    };
    let session = Arc::new(Session {
        custom_emojis,
        me,
        users,
        photos,
        photos_requested: Default::default(),
    });
    let _ = tx
        .send(BackendUpdate::SyncedState {
            users: session.users.clone(),
            channels: channels.clone(),
        })
        .await;
    request_emojis(&api, &session, &tx, sections.iter().map(|s| s.emoji.as_str()));
    let statuses = channels
        .iter()
        .filter_map(|c| session.users.get(c.dm_peer_id(&session.me)?))
        .flat_map(|u| shortcodes(&u.status_emoji));
    request_emojis(&api, &session, &tx, statuses);
    let _ = tx.send(BackendUpdate::Sections(sections)).await;
    let mut names: Vec<String> = session.custom_emojis.keys().cloned().collect();
    names.sort();
    let _ = tx.send(BackendUpdate::CustomEmojis(names)).await;
    // Undocumented, like `chat.command`: session tokens only.
    if api.cfg.cookie.is_some() {
        match api.post("commands.list", json!({})).await {
            Ok(body) => {
                let _ = tx
                    .send(BackendUpdate::SlashCommands(slash_commands(&body)))
                    .await;
            }
            Err(e) => tracing::warn!(error = %e, "slash commands unavailable"),
        }
    }
    let peers = channels
        .iter()
        .filter_map(|c| c.dm_peer_id(&session.me))
        .chain([session.me.as_str()]);
    // Counts only. Unknown peers (e.g. Slack Connect guests) have no photo URL.
    let dm_peers: Vec<&str> = channels.iter().filter_map(|c| c.dm_peer_id(&session.me)).collect();
    let without = dm_peers.iter().filter(|p| !session.photos.contains_key(**p)).count();
    tracing::info!(dms = dm_peers.len(), without_photo_url = without, "direct messages");
    load_photos(&api, &session, &tx, peers);

    // (open channel, open thread)
    let (view_tx, view_rx) = watch::channel((None::<String>, None::<String>, None::<String>));
    tokio::spawn(poll(api.clone(), session.clone(), view_rx, tx.clone()));

    // One-to-one peers, the ones filed in a sidebar section first.
    let mut direct: Vec<&SlackChannel> = channels
        .iter()
        .filter(|c| c.member_ids.len() <= 2 && c.dm_peer_id(&session.me).is_some())
        .collect();
    direct.sort_by_key(|c| c.section.is_none());
    let watched = direct
        .iter()
        .filter_map(|c| c.dm_peer_id(&session.me))
        .map(str::to_string)
        .collect();
    tokio::spawn(watch_presence(api.clone(), watched, tx.clone()));
    let marked = Marked::default();
    // `client.counts` is only served to session tokens.
    if api.cfg.cookie.is_some() {
        tokio::spawn(watch_counts(api.clone(), marked.clone(), tx.clone()));
    }

    tokio::spawn(snooze::watch(api.clone(), tx.clone()));
    // Drafts are only served to session tokens.
    if api.cfg.token.starts_with("xoxc") {
        tokio::spawn(outbox::watch(api.clone(), session.clone(), tx.clone()));
    }
    tokio::spawn(mcp::serve(api.clone(), session.clone(), channels.clone(), tx.clone()));
    let dm_rows = dms::start(&api, &session, &tx, &channels, view_tx.subscribe());
    tokio::spawn(snooze::watch_team(api.clone(), channels.clone(), session.me.clone(), tx.clone()));
    tokio::spawn(activity::watch(api.clone(), session.clone(), tx.clone()));
    tokio::spawn(profile::watch(api.clone(), tx.clone()));

    let (huddle_tx, huddle_rx) = mpsc::unbounded_channel();
    tokio::spawn(huddle::run(api.clone(), huddle_rx, tx.clone(), huddle::window));

    // One at a time, or two saves in a row would create two drafts.
    let (draft_tx, draft_rx) = tokio::sync::mpsc::unbounded_channel();
    if api.cfg.token.starts_with("xoxc") {
        tokio::spawn(outbox::keep(api.clone(), session.clone(), tx.clone(), draft_rx));
    }
    let (move_tx, move_rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(actions::moves(api.clone(), tx.clone(), move_rx));

    let mut unwanted: HashMap<String, (Vec<String>, bool)> = HashMap::new();
    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            BackendCommand::SelectChannel { channel_id } => {
                view_tx.send_replace((Some(channel_id), None, None));
            }
            BackendCommand::SelectChannelAt { channel_id, ts } => {
                view_tx.send_replace((Some(channel_id), None, Some(ts)));
            }
            // Only with a session token: the OAuth scopes cannot mark.
            BackendCommand::MarkRead { channel_id, ts } => {
                if api.cfg.cookie.is_some() && newly_marked(&marked, &channel_id, &ts) {
                    let (api, marked) = (api.clone(), marked.clone());
                    tokio::spawn(async move {
                        let body = json!({"channel": channel_id, "ts": ts});
                        if let Err(e) = api.post("conversations.mark", body).await {
                            tracing::warn!(error = %e, "mark as read failed");
                            // Try again at the next refresh.
                            if let Ok(mut marked) = marked.lock() {
                                marked.remove(&channel_id);
                            }
                        }
                    });
                }
            }
            BackendCommand::LoadThread {
                channel_id,
                parent_message_id,
            } => {
                // A thread opens over the same window of messages.
                let anchor = {
                    let view = view_tx.borrow();
                    view.2.clone().filter(|_| view.0.as_ref() == Some(&channel_id))
                };
                view_tx.send_replace((Some(channel_id), Some(parent_message_id), anchor));
            }
            BackendCommand::SaveDraft { channel_id, text } => {
                // Nobody listens without a browser session: kept by the app only.
                let _ = draft_tx.send((channel_id, text));
            }
            BackendCommand::NoPreview { channel_id, urls, all } => {
                unwanted.insert(channel_id, (urls, all));
            }
            BackendCommand::UnfurlLink { channel_id, url } => {
                let (api, session, tx) = (api.clone(), session.clone(), tx.clone());
                tokio::spawn(async move {
                    let fields = [("url", url.clone()), ("channel", channel_id)];
                    let preview = match api.post_form("chat.unfurlLink", &fields).await {
                        Ok(body) => body["attachments"]
                            .as_object()
                            .and_then(|all| all.values().next())
                            .and_then(|a| unfurl::link_preview(a, &session.users))
                            .map(Box::new),
                        Err(e) => {
                            tracing::debug!(error = %e, "no preview for a link");
                            None
                        }
                    };
                    let _ = tx.send(BackendUpdate::LinkUnfurled { url, preview }).await;
                });
            }
            BackendCommand::SendMessage {
                channel_id,
                text,
                parent_id,
            } => {
                let without = parent_id.is_none().then(|| unwanted.remove(&channel_id)).flatten();
                let (api, session, tx) = (api.clone(), session.clone(), tx.clone());
                tokio::spawn(async move {
                    if let Err(e) = send(&api, &session, &tx, channel_id, text, parent_id, without).await {
                        let _ = tx
                            .send(BackendUpdate::Error(format!("Send failed: {e:#}")))
                            .await;
                    }
                });
            }
            BackendCommand::UploadFile { channel_id, path } => {
                let (api, session, tx) = (api.clone(), session.clone(), tx.clone());
                tokio::spawn(async move {
                    match upload(&api, &channel_id, &path).await {
                        Ok(file_id) => {
                            show_upload(&api, &session, &tx, &channel_id, &file_id).await;
                        }
                        Err(e) => {
                            let _ = tx
                                .send(BackendUpdate::Error(format!("Upload failed: {e:#}")))
                                .await;
                        }
                    }
                    let _ = tx.send(BackendUpdate::UploadDone { path }).await;
                });
            }
            BackendCommand::UploadFiles {
                channel_id,
                paths,
                comment,
            } => {
                let (api, session, tx) = (api.clone(), session.clone(), tx.clone());
                tokio::spawn(async move {
                    share(&api, &session, &tx, channel_id, paths, comment).await
                });
            }
            BackendCommand::ScheduleMessage {
                channel_id,
                text,
                post_at,
            } => {
                let (api, session, tx) = (api.clone(), session.clone(), tx.clone());
                tokio::spawn(async move {
                    let linked = rich_links(&link_mentions(&escape(&text), &session.users));
                    // A browser session may not call `chat.scheduleMessage`: it
                    // schedules a draft, as the web client does.
                    let (method, body) = if api.cfg.token.starts_with("xoxc") {
                        ("drafts.create", scheduled_draft(&channel_id, &linked, post_at))
                    } else {
                        let body = json!({"channel": channel_id, "text": linked, "post_at": post_at});
                        ("chat.scheduleMessage", body)
                    };
                    let update = match api.post(method, body).await {
                        Ok(_) => BackendUpdate::Scheduled(post_at),
                        Err(e) => BackendUpdate::Error(format!("Schedule failed: {e:#}")),
                    };
                    let scheduled = matches!(update, BackendUpdate::Scheduled(_));
                    let _ = tx.send(update).await;
                    if scheduled && api.cfg.token.starts_with("xoxc") {
                        outbox::refresh(&api, &session, &tx).await;
                    }
                });
            }
            BackendCommand::SearchChannel { channel_id, query, recent } => {
                let scope = channels
                    .iter()
                    .find(|c| c.id == channel_id)
                    .map(|c| match c.dm_peer_id(&session.me) {
                        Some(peer) if c.member_ids.len() <= 2 => format!("in:<@{peer}>"),
                        _ => format!("in:<#{channel_id}>"),
                    })
                    .unwrap_or_default();
                let (api, session, tx) = (api.clone(), session.clone(), tx.clone());
                tokio::spawn(async move {
                    let full = format!("{scope} {query}");
                    let found = api
                        .get(
                            "search.messages",
                            &[
                                ("query", &full),
                                ("sort", if recent { "timestamp" } else { "score" }),
                                ("count", "50"),
                            ],
                        )
                        .await;
                    let update = match found {
                        Ok(body) => {
                            let mut hits = search_hits(&body, &channel_id, &session);
                            fill_transcripts(&api, &body, &mut hits).await;
                            BackendUpdate::SearchResults { hits, channel_id, query }
                        }
                        Err(e) => BackendUpdate::Error(format!("Search failed: {e:#}")),
                    };
                    let _ = tx.send(update).await;
                });
            }
            // Moves go one at a time, in the order they were clicked.
            BackendCommand::Action(
                action @ (crate::service::Action::Move { .. }
                | crate::service::Action::NewSection { .. }),
            ) => {
                let _ = move_tx.send(action);
            }
            BackendCommand::Action(action) => {
                let (api, session, tx) = (api.clone(), session.clone(), tx.clone());
                tokio::spawn(async move { actions::run(&api, &session, &tx, action).await });
            }
            BackendCommand::DmVisible { previews, peers } => {
                dm_rows.send_replace(dms::Visible { previews, peers });
            }
            BackendCommand::LoadPresence { ids } => {
                let (api, tx) = (api.clone(), tx.clone());
                tokio::spawn(async move {
                    for user_id in ids {
                        send_presence(&api, user_id, &tx).await;
                    }
                });
            }
            BackendCommand::LoadFaces { ids } => {
                load_photos(&api, &session, &tx, ids.iter().map(String::as_str));
            }
            BackendCommand::LoadEmojis { names } => {
                request_emojis(&api, &session, &tx, names.iter().map(String::as_str));
            }
            BackendCommand::DeleteMessage {
                channel_id,
                message_id,
            } => {
                let (api, tx) = (api.clone(), tx.clone());
                tokio::spawn(async move {
                    let body = json!({ "channel": channel_id, "ts": message_id });
                    let update = match api.post("chat.delete", body).await {
                        Ok(_) => BackendUpdate::MessageDeleted {
                            channel_id,
                            message_id,
                        },
                        Err(e) => BackendUpdate::Error(format!("Delete failed: {e:#}")),
                    };
                    let _ = tx.send(update).await;
                });
            }
            BackendCommand::ToggleReaction {
                channel_id,
                message_id,
                reaction_type,
                currently_reacted,
            } => {
                let (api, tx) = (api.clone(), tx.clone());
                tokio::spawn(async move {
                    let method = if currently_reacted {
                        "reactions.remove"
                    } else {
                        "reactions.add"
                    };
                    let body = json!({
                        "channel": channel_id,
                        "timestamp": message_id,
                        "name": slack_emoji_name(&reaction_type),
                    });
                    if let Err(e) = api.post(method, body).await {
                        let _ = tx
                            .send(BackendUpdate::Error(format!("Reaction failed: {e:#}")))
                            .await;
                    }
                });
            }
            cmd @ (BackendCommand::StartOrJoinHuddle { .. }
            | BackendCommand::LeaveHuddle
            | BackendCommand::ToggleHuddleMic
            | BackendCommand::ToggleHuddleDeafen
            | BackendCommand::ToggleHuddleCamera) => {
                let _ = huddle_tx.send(cmd);
            }
            // The demo profile switcher cannot change who the token belongs to:
            // restore the real identity.
            BackendCommand::Connect { .. } => {
                let _ = tx
                    .send(BackendUpdate::Connected {
                        user_id: session.me.clone(),
                        connection_id: "polling".into(),
                    })
                    .await;
                let _ = tx
                    .send(BackendUpdate::SyncedState {
                        users: session.users.clone(),
                        channels: channels.clone(),
                    })
                    .await;
            }
            // No-ops on purpose.
            BackendCommand::SendTyping { .. }
            | BackendCommand::UpdateCanvas { .. } => {}
        }
    }
    Ok(())
}

/// `users.getPresence` allows about 50 calls a minute.
const PRESENCE_EVERY: Duration = Duration::from_millis(1300);
const PRESENCE_ROUND_PAUSE: Duration = Duration::from_secs(30);

/// Asks Slack who is online, one person at a time, over and over.
async fn watch_presence(
    api: Arc<Api>,
    users: Vec<String>,
    tx: async_channel::Sender<BackendUpdate>,
) {
    while !users.is_empty() && !tx.is_closed() {
        for user_id in &users {
            if !send_presence(&api, user_id.clone(), &tx).await {
                return;
            }
            tokio::time::sleep(PRESENCE_EVERY).await;
        }
        tokio::time::sleep(PRESENCE_ROUND_PAUSE).await;
    }
}

/// False once nobody listens.
async fn send_presence(
    api: &Api,
    user_id: String,
    tx: &async_channel::Sender<BackendUpdate>,
) -> bool {
    match api.get("users.getPresence", &[("user", &user_id)]).await {
        Ok(body) => {
            let online = body["presence"].as_str() == Some("active")
                || keep_active::announced_active().as_ref() == Some(&user_id);
            tx.send(BackendUpdate::PresenceChanged { user_id, online }).await.is_ok()
        }
        Err(e) => {
            tracing::debug!(error = %e, "presence unavailable");
            true
        }
    }
}

/// Single task that loads the open channel on selection, then refreshes it.
async fn poll(
    api: Arc<Api>,
    session: Arc<Session>,
    mut view: watch::Receiver<(Option<String>, Option<String>, Option<String>)>,
    tx: async_channel::Sender<BackendUpdate>,
) {
    loop {
        let (channel, thread, anchor) = view.borrow_and_update().clone();
        if let Some(channel_id) = channel
            && let Err(e) = refresh(&api, &session, &tx, channel_id, thread, anchor).await
        {
            let _ = tx
                .send(BackendUpdate::Error(format!("Refresh failed: {e:#}")))
                .await;
        }
        tokio::select! {
            changed = view.changed() => if changed.is_err() { break },
            _ = tokio::time::sleep(POLL_EVERY) => {}
        }
    }
}

async fn refresh(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    channel_id: String,
    thread: Option<String>,
    anchor: Option<String>,
) -> Result<()> {
    let raw = match &anchor {
        Some(ts) => saved::around(api, &channel_id, ts).await?,
        None => {
            let body = api
                .get(
                    "conversations.history",
                    &[("channel", &channel_id), ("limit", "50")],
                )
                .await?;
            // Slack returns newest first.
            body["messages"].as_array().into_iter().flatten().rev().cloned().collect()
        }
    };
    let messages: Vec<SlackMessage> = raw
        .iter()
        .filter_map(|m| parse_message(m, &channel_id, session))
        .collect();
    load_message_images(api, session, tx, &messages);
    // A window back in time is not the history: it says which jump it is for.
    let update = match anchor {
        Some(ts) => BackendUpdate::Saved(crate::saved::SavedUpdate::Around {
            key: (channel_id.clone(), ts),
            messages,
        }),
        None => BackendUpdate::ChannelHistoryLoaded {
            channel_id: channel_id.clone(),
            messages,
        },
    };
    let _ = tx.send(update).await;

    if let Some(parent_id) = thread {
        let body = api
            .get(
                "conversations.replies",
                &[
                    ("channel", &channel_id),
                    ("ts", &parent_id),
                    ("limit", "100"),
                ],
            )
            .await?;
        let replies: Vec<SlackMessage> = body["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["ts"].as_str() != Some(parent_id.as_str()))
            .filter_map(|m| parse_message(m, &channel_id, session))
            .collect();
        load_message_images(api, session, tx, &replies);
        let _ = tx
            .send(BackendUpdate::ThreadRepliesLoaded {
                channel_id,
                parent_id,
                replies,
            })
            .await;
    }
    Ok(())
}

const COUNTS_EVERY: Duration = Duration::from_secs(15);
const MAX_UPLOAD: u64 = 100 * 1024 * 1024;

fn dm_activity(body: &Value) -> HashMap<String, f64> {
    ["ims", "mpims"]
        .iter()
        .flat_map(|key| body[*key].as_array().into_iter().flatten())
        .filter_map(|c| {
            Some((c["id"].as_str()?.to_string(), c["latest"].as_str()?.parse().ok()?))
        })
        .collect()
}

/// The last message marked as read in each conversation.
type Marked = Arc<std::sync::Mutex<HashMap<String, String>>>;

/// Records `ts`, unless the conversation is already marked that far.
fn newly_marked(marked: &Marked, channel_id: &str, ts: &str) -> bool {
    let Ok(mut marked) = marked.lock() else {
        return false;
    };
    let time = |t: &str| t.parse::<f64>().ok();
    let Some(new) = time(ts) else { return false };
    if marked.get(channel_id).and_then(|old| time(old)).is_some_and(|old| old >= new) {
        return false;
    }
    marked.insert(channel_id.to_string(), ts.to_string());
    true
}

fn unread_counts(body: &Value) -> Vec<Unread> {
    ["channels", "mpims", "ims"]
        .iter()
        .flat_map(|key| body[*key].as_array().into_iter().flatten())
        .filter_map(|c| {
            let mentions = c["mention_count"].as_u64().unwrap_or(0) as u32;
            Some(Unread {
                channel_id: c["id"].as_str()?.to_string(),
                unread: mentions.max(u32::from(c["has_unreads"].as_bool() == Some(true))),
                mentions,
                latest: c["latest"].as_str().and_then(|t| t.parse().ok()).unwrap_or(0.0),
            })
        })
        .collect()
}

/// An answer can predate a mark: what was marked stays read.
fn keep_read(counts: &mut [Unread], marked: &Marked) {
    let Ok(marked) = marked.lock() else { return };
    for c in counts {
        let seen = marked.get(&c.channel_id).and_then(|t| t.parse::<f64>().ok());
        // Without a time of last message there is nothing to compare.
        if c.latest > 0.0 && seen.is_some_and(|seen| c.latest <= seen) {
            (c.unread, c.mentions) = (0, 0);
        }
    }
}

/// `client.counts` covers every conversation in one call: asked over and over,
/// it keeps the ones that are not open up to date.
async fn watch_counts(api: Arc<Api>, marked: Marked, tx: async_channel::Sender<BackendUpdate>) {
    while !tx.is_closed() {
        match api.post("client.counts", json!({})).await {
            Ok(body) => {
                let mut counts = unread_counts(&body);
                keep_read(&mut counts, &marked);
                for update in [
                    BackendUpdate::DmActivity(dm_activity(&body)),
                    BackendUpdate::Unreads(counts),
                ] {
                    if tx.send(update).await.is_err() {
                        return;
                    }
                }
            }
            Err(e) => tracing::warn!(error = %e, "unread counts unavailable"),
        }
        tokio::time::sleep(COUNTS_EVERY).await;
    }
}

/// Slack's three-step upload: ask for an URL, send the bytes, share the file.
/// Slack lists a file a few seconds after the upload: look for it often
/// instead of waiting for the next regular refresh.
async fn show_upload(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    channel_id: &str,
    file_id: &str,
) {
    for _ in 0..30 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let Ok(body) = api
            .get(
                "conversations.history",
                &[("channel", channel_id), ("limit", "50")],
            )
            .await
        else {
            continue;
        };
        let listed = body["messages"].as_array().is_some_and(|all| {
            all.iter()
                .flat_map(|m| m["files"].as_array().into_iter().flatten())
                .any(|f| f["id"].as_str() == Some(file_id))
        });
        if listed {
            let _ = refresh(api, session, tx, channel_id.to_string(), None, None).await;
            return;
        }
    }
}

/// Sends the bytes of every file, then shares those that made it as one
/// message.
async fn share(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    channel_id: String,
    paths: Vec<std::path::PathBuf>,
    comment: String,
) {
    let comment_sent = (!comment.is_empty())
        .then(|| rich_links(&link_mentions(&escape(&comment), &session.users)));
    let (mut files, mut sent, mut failed) = (Vec::new(), Vec::new(), Vec::new());
    for path in &paths {
        match reserve(api, path).await {
            Ok(file) => {
                files.push(file);
                sent.push(path.clone());
            }
            Err(e) => {
                let _ = tx
                    .send(BackendUpdate::Error(format!("Upload failed: {e:#}")))
                    .await;
                failed.push(path.clone());
            }
        }
    }
    let mut shared = None;
    if let Some((id, _)) = files.first().cloned() {
        match complete(api, &channel_id, &files, comment_sent.as_deref()).await {
            Ok(()) => shared = Some(id),
            Err(e) => {
                let _ = tx
                    .send(BackendUpdate::Error(format!("Upload failed: {e:#}")))
                    .await;
                failed.append(&mut sent);
            }
        }
    }
    if !failed.is_empty() {
        let _ = tx
            .send(BackendUpdate::UploadFailed {
                channel_id: channel_id.clone(),
                paths: failed,
                comment: if shared.is_some() { String::new() } else { comment },
            })
            .await;
    }
    if let Some(id) = shared {
        show_upload(api, session, tx, &channel_id, &id).await;
    }
    for path in paths {
        let _ = tx.send(BackendUpdate::UploadDone { path }).await;
    }
}

/// Returns the id of the new file.
async fn upload(api: &Api, channel_id: &str, path: &std::path::Path) -> Result<String> {
    let file = reserve(api, path).await?;
    complete(api, channel_id, std::slice::from_ref(&file), None).await?;
    Ok(file.0)
}

/// The first two steps: returns the (id, name) of a file still to be shared.
async fn reserve(api: &Api, path: &std::path::Path) -> Result<(String, String)> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .context("unreadable file name")?;
    let size = tokio::fs::metadata(path).await?.len();
    anyhow::ensure!(size > 0 && size <= MAX_UPLOAD, "file is empty or over 100 MB");
    let bytes = tokio::fs::read(path).await?;
    let length = bytes.len().to_string();
    let mut fields = vec![("filename", name.to_string()), ("length", length)];
    // Makes Slack show a player with a waveform instead of a file.
    if name.starts_with("Message vocal") {
        fields.push(("subtype", "slack_audio".to_string()));
    }
    let ticket = api
        .post_form("files.getUploadURLExternal", &fields)
        .await?;
    let url = ticket["upload_url"].as_str().context("no upload URL")?;
    anyhow::ensure!(is_slack_upload_url(url), "unexpected upload host");
    // The URL carries its own authorisation: no token or cookie here.
    api.http
        .post(url)
        .body(bytes)
        .send()
        .await?
        .error_for_status()?;
    let id = ticket["file_id"].as_str().context("no file id")?;
    Ok((id.to_string(), name.to_string()))
}

async fn complete(
    api: &Api,
    channel_id: &str,
    files: &[(String, String)],
    comment: Option<&str>,
) -> Result<()> {
    let files: Vec<Value> = files
        .iter()
        .map(|(id, title)| json!({ "id": id, "title": title }))
        .collect();
    let mut body = json!({ "files": files, "channel_id": channel_id });
    if let Some(comment) = comment {
        body["initial_comment"] = json!(comment);
    }
    api.post("files.completeUploadExternal", body).await?;
    Ok(())
}

fn is_slack_upload_url(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|rest| rest.split('/').next())
        .is_some_and(|host| host == "files.slack.com")
}

/// Turns `@Display Name` into a real mention, for names borne by one person.
fn link_mentions(text: &str, users: &HashMap<String, UserProfile>) -> String {
    let mut by_name: HashMap<&str, Vec<&str>> = HashMap::new();
    for user in users.values().filter(|u| !u.deactivated) {
        by_name.entry(&user.name).or_default().push(&user.id);
    }
    let mut names: Vec<(&str, &str)> = by_name
        .into_iter()
        .filter_map(|(name, ids)| (ids.len() == 1).then(|| (name, ids[0])))
        .collect();
    // Longest first, so "Ana Maria" wins over "Ana".
    names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let starts_word = out.chars().last().is_none_or(char::is_whitespace);
        let found = names.iter().find(|(name, _)| {
            starts_word
                && after
                    .strip_prefix(*name)
                    .is_some_and(|tail| !tail.starts_with(char::is_alphanumeric))
        });
        match found {
            Some((name, id)) => {
                out.push_str(&format!("<@{id}>"));
                rest = &after[name.len()..];
            }
            None => {
                out.push('@');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Reads `commands.list`, whose commands come keyed by name or as a list.
fn slash_commands(body: &Value) -> Vec<(String, String)> {
    let entries: Vec<&Value> = match &body["commands"] {
        Value::Object(map) => map.values().collect(),
        Value::Array(list) => list.iter().collect(),
        _ => Vec::new(),
    };
    let mut commands: Vec<(String, String)> = entries
        .into_iter()
        .filter_map(|c| {
            let name = c["name"].as_str().filter(|n| n.starts_with('/'))?;
            Some((name.to_string(), c["desc"].as_str().unwrap_or("").to_string()))
        })
        .collect();
    commands.sort();
    commands
}

/// Splits `/name the rest` into the command and its arguments.
fn split_command(text: &str) -> Option<(&str, &str)> {
    let (command, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let name = command.strip_prefix('/')?;
    // A path such as `/usr/bin` is an ordinary message.
    (!name.is_empty() && !name.contains('/')).then_some((command, rest.trim()))
}

/// `drafts.create` body for a message to be sent at `post_at`.
fn scheduled_draft(channel_id: &str, linked: &str, post_at: i64) -> Value {
    let elements = outbox::elements(linked);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let id = format!("{nanos:032x}");
    let client_msg_id = format!(
        "{}-{}-4{}-8{}-{}",
        &id[24..32], &id[20..24], &id[17..20], &id[13..16], &id[20..32]
    );
    json!({
        "client_msg_id": client_msg_id,
        "destinations": [{"channel_id": channel_id}],
        "blocks": [{"type": "rich_text", "elements": [{"type": "rich_text_section", "elements": elements}]}],
        "file_ids": [],
        "is_from_composer": true,
        "date_scheduled": post_at,
    })
}

/// Search does not say what is said in a voice message: ask for each.
async fn fill_transcripts(api: &Api, body: &Value, hits: &mut [SearchHit]) {
    let silent = hits
        .iter_mut()
        .filter(|h| h.clip.is_some() && h.transcript.is_none())
        .take(10);
    for hit in silent {
        let file = body["messages"]["matches"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|m| m["ts"].as_str() == Some(&hit.ts))
            .and_then(|m| m["files"][0]["id"].as_str());
        let Some(file) = file else { continue };
        if let Ok(info) = api.get("files.info", &[("file", file)]).await {
            hit.transcript = info["file"]["transcription"]["preview"]["content"]
                .as_str()
                .map(str::to_string);
        }
    }
}

/// Matches of `search.messages` that belong to the asked conversation.
fn search_hits(body: &Value, channel_id: &str, session: &Session) -> Vec<SearchHit> {
    body["messages"]["matches"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| channel_id.is_empty() || m["channel"]["id"].as_str() == Some(channel_id))
        .filter_map(|m| {
            let found_in = m["channel"]["id"].as_str().unwrap_or(channel_id);
            let message = parse_message(m, found_in, session)?;
            // Only the permalink says which thread a reply belongs to.
            let parent = m["permalink"]
                .as_str()
                .and_then(|link| link.split_once("thread_ts="))
                .map(|(_, rest)| rest.split('&').next().unwrap_or(rest).to_string());
            let marks = [crate::model::AUDIO_MARK, crate::model::FILE_MARK];
            let text: Vec<&str> = message.text.lines().filter(|l| !l.starts_with(marks)).collect();
            Some(SearchHit {
                channel_id: found_in.to_string(),
                channel_name: m["channel"]["name"].as_str().unwrap_or_default().to_string(),
                clip: message.text.lines().find_map(crate::model::AudioClip::from_line),
                transcript: m["files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find_map(|f| f["transcription"]["preview"]["content"].as_str())
                    .map(str::to_string),
                author: message.author_name,
                user_id: message.user_id,
                text: crate::model::plain_text(&text.join("\n")),
                ts: m["ts"].as_str()?.to_string(),
                parent,
            })
        })
        .collect()
}

/// Slack has no way to refuse one preview of several when posting: take it off
/// once it is there.
async fn refuse_cards(api: &Api, channel_id: String, ts: String, mut urls: Vec<String>) {
    let bare = |url: &str| url.trim_end_matches('/').to_string();
    for _ in 0..5 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let query = [("channel", &*channel_id), ("latest", &*ts), ("inclusive", "true"), ("limit", "1")];
        let Ok(body) = api.get("conversations.history", &query).await else {
            continue;
        };
        for card in body["messages"][0]["attachments"].as_array().into_iter().flatten() {
            // A redirected link is kept as written under `original_url`.
            let written = ["from_url", "original_url"].map(|k| card[k].as_str().map(bare));
            let Some(found) = urls.iter().position(|u| written.iter().flatten().any(|w| *w == bare(u))) else {
                continue;
            };
            let id = card["id"].as_u64().unwrap_or(0).to_string();
            let fields = [("channel", channel_id.clone()), ("ts", ts.clone()), ("attachment", id)];
            if let Err(e) = api.post_form("chat.deleteAttachment", &fields).await {
                tracing::warn!(error = %e, "a refused preview stayed");
            }
            urls.remove(found);
        }
        if urls.is_empty() {
            return;
        }
    }
}

async fn send(
    api: &Arc<Api>,
    session: &Session,
    tx: &async_channel::Sender<BackendUpdate>,
    channel_id: String,
    text: String,
    parent_id: Option<String>,
    without: Option<(Vec<String>, bool)>,
) -> Result<()> {
    // Commands run on Slack; whatever they post shows up with the next refresh.
    if parent_id.is_none() && let Some((command, args)) = split_command(&text) {
        api.post(
            "chat.command",
            json!({ "channel": channel_id, "command": command, "text": args }),
        )
        .await?;
        return Ok(());
    }
    let mut body = json!({ "channel": channel_id, "text": rich_links(&link_mentions(&escape(&text), &session.users)) });
    if let Some(parent) = &parent_id {
        body["thread_ts"] = json!(parent);
    }
    if without.as_ref().is_some_and(|w| w.1) {
        body["unfurl_links"] = json!(false);
        body["unfurl_media"] = json!(false);
    }
    let resp = api.post("chat.postMessage", body).await?;
    if let Some((urls, false)) = without
        && let Some(ts) = resp["ts"].as_str()
    {
        let (api, channel_id, ts) = (api.clone(), channel_id.clone(), ts.to_string());
        tokio::spawn(async move { refuse_cards(&api, channel_id, ts, urls).await });
    }
    let mut message = parse_message(&resp["message"], &channel_id, session)
        .context("no message in response")?;
    // Keep the typed text so the UI can replace its optimistic copy.
    message.text = text;
    message.user_id = session.me.clone();
    let _ = tx
        .send(BackendUpdate::MessageReceived {
            channel_id,
            message,
        })
        .await;
    Ok(())
}

fn parse_user(v: &Value) -> Option<UserProfile> {
    let id = v["id"].as_str()?;
    let first = |keys: &[&Value]| {
        keys.iter()
            .filter_map(|k| k.as_str())
            .find(|s| !s.is_empty())
            .map(str::to_string)
    };
    let p = &v["profile"];
    let name = first(&[&p["display_name"], &p["real_name"], &v["name"]])
        .unwrap_or_else(|| id.to_string());
    let mut user = UserProfile::fallback(id);
    user.initials = compute_initials(&name);
    user.handle = first(&[&v["name"]]).unwrap_or_else(|| id.to_string());
    user.title = first(&[&p["title"]]).unwrap_or_default();
    user.status_text = first(&[&p["status_text"]]).unwrap_or_default();
    // A custom emoji stays `:name:`: it is an image.
    user.status_emoji = replace_emojis(&first(&[&p["status_emoji"]]).unwrap_or_default());
    user.real_name = first(&[&p["real_name"], &v["real_name"]]).unwrap_or_default();
    user.name = name;
    user.deactivated = v["deleted"].as_bool() == Some(true);
    user.bot = v["is_bot"].as_bool() == Some(true) || id == "USLACKBOT";
    user.team = v["team_id"].as_str().unwrap_or_default().to_string();
    Some(user)
}

/// Slack names group DMs `mpdm-handle1--handle2--handle3-1`: returns the other
/// members' display names, and the ids of those known.
fn group_name<'a>(
    raw: &str,
    me: &str,
    users: &'a HashMap<String, UserProfile>,
) -> (String, Vec<&'a str>) {
    let body = raw.strip_prefix("mpdm-").unwrap_or(raw);
    let body = match body.rsplit_once('-') {
        Some((head, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => head,
        _ => body,
    };
    let by_handle: HashMap<&str, &UserProfile> =
        users.values().map(|u| (u.handle.as_str(), u)).collect();
    let mut names = Vec::new();
    let mut ids = Vec::new();
    for handle in body.split("--") {
        match by_handle.get(handle) {
            Some(user) => {
                ids.push(user.id.as_str());
                if user.id != me {
                    names.push(user.name.clone());
                }
            }
            None => names.push(handle.to_string()),
        }
    }
    (names.join(", "), ids)
}

fn parse_channel(
    v: &Value,
    me: &str,
    users: &HashMap<String, UserProfile>,
) -> Option<SlackChannel> {
    let id = v["id"].as_str()?.to_string();
    let is_im = v["is_im"].as_bool() == Some(true);
    let is_mpim = v["is_mpim"].as_bool() == Some(true);
    let kind = if is_im || is_mpim {
        ChannelKind::Dm
    } else if v["is_private"].as_bool() == Some(true) {
        ChannelKind::Private
    } else {
        ChannelKind::Public
    };
    let peer = v["user"].as_str();
    let raw_name = v["name"].as_str().unwrap_or(&id);
    let mut member_ids: HashSet<&str> = [Some(me), peer].into_iter().flatten().collect();
    let name = match peer {
        Some(u) if is_im => users.get(u).map_or_else(|| u.to_string(), |p| p.name.clone()),
        _ if is_mpim => {
            let (name, ids) = group_name(raw_name, me, users);
            member_ids.extend(ids);
            name
        }
        _ => raw_name.to_string(),
    };
    Some(SlackChannel {
        cid: id.clone(),
        channel_type: "slack".into(),
        kind,
        // The UI only shows channels of its default workspace.
        workspace_id: "stream-hq".into(),
        topic: v["topic"]["value"].as_str().unwrap_or("").to_string(),
        starred: false,
        section: None,
        unread_count: 0,
        mention_count: 0,
        member_ids: member_ids.into_iter().map(str::to_string).collect(),
        messages: Vec::new(),
        threads: HashMap::new(),
        canvas: CanvasDoc {
            title: format!("{name} Canvas"),
            blocks: Vec::new(),
        },
        active_huddle_users: Vec::new(),
        name,
        id,
    })
}

fn audio_clip(file: &Value) -> Option<crate::model::AudioClip> {
    let samples: Vec<u64> = file["audio_wave_samples"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .collect();
    Some(crate::model::AudioClip {
        url: file["url_private"].as_str()?.to_string(),
        seconds: file["duration_ms"].as_f64().unwrap_or(0.0) as f32 / 1000.0,
        // Slack gives a hundred values; thirty bars are drawn.
        wave: samples.iter().step_by(3).map(|v| (*v).min(100) as u8).collect(),
        name: if file["subtype"].as_str() == Some("slack_audio") {
            String::new()
        } else {
            file["name"].as_str().unwrap_or("Audio").to_string()
        },
    })
}

fn file_attachment(file: &Value) -> Option<crate::model::FileAttachment> {
    let field = |key: &str| file[key].as_str().unwrap_or("").to_string();
    let name = file["name"].as_str()?.to_string();
    // The preview and the keys holding its size.
    let thumb = [
        ("thumb_480", "thumb_480_w", "thumb_480_h"),
        ("thumb_360", "thumb_360_w", "thumb_360_h"),
        ("thumb_video", "thumb_video_w", "thumb_video_h"),
        ("thumb_pdf", "thumb_pdf_w", "thumb_pdf_h"),
    ]
    .into_iter()
    .find_map(|(url, w, h)| Some((file[url].as_str()?.to_string(), w, h)));
    let (thumb, width, height) = thumb.map_or_else(Default::default, |(url, w, h)| {
        let size = |key: &str| file[key].as_u64().unwrap_or(0) as u32;
        (url, size(w), size(h))
    });
    let download = file["url_private_download"]
        .as_str()
        .map_or_else(|| field("url_private"), str::to_string);
    Some(crate::model::FileAttachment {
        name,
        kind: match field("pretty_type").as_str() {
            "Binary" => "Binaire".into(),
            "" => "Fichier".into(),
            other => other.into(),
        },
        permalink: field("permalink"),
        download,
        thumb,
        width,
        height,
        size: file["size"].as_u64().unwrap_or(0),
        seconds: (file["duration_ms"].as_u64().unwrap_or(0) / 1000) as u32,
    })
}

/// Appends a line for each attached file to a message's text.
fn with_files(text: String, v: &Value) -> String {
    // Only Slack's own file list may produce the encoded lines.
    let mut text = text.replace([crate::model::AUDIO_MARK, crate::model::FILE_MARK], "");
    for file in v["files"].as_array().into_iter().flatten() {
        let audio = file["mimetype"]
            .as_str()
            .is_some_and(|m| m.starts_with("audio/"));
        let voice = file["subtype"].as_str() == Some("slack_audio");
        let clip = (voice || audio).then(|| audio_clip(file)).flatten();
        let line = match (clip, file_attachment(file)) {
            (Some(clip), _) => clip.to_line(),
            (None, Some(file)) => file.to_line(),
            (None, None) => continue,
        };
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&line);
    }
    text
}

fn parse_message(v: &Value, channel_id: &str, session: &Session) -> Option<SlackMessage> {
    let ts = v["ts"].as_str()?;
    let user_id = v["user"]
        .as_str()
        .or_else(|| v["bot_id"].as_str())
        .unwrap_or("unknown")
        .to_string();
    let author = session.users.get(&user_id).cloned().unwrap_or_else(|| {
        let mut p = UserProfile::fallback(&user_id);
        if let Some(n) = v["username"]
            .as_str()
            .or_else(|| v["bot_profile"]["name"].as_str())
        {
            p.name = n.to_string();
            p.initials = compute_initials(n);
        }
        p
    });
    let secs: i64 = ts.split('.').next()?.parse().ok()?;
    let timestamp_iso = DateTime::from_timestamp(secs, 0)?.to_rfc3339();
    let (display_time, date_label) = format_timestamp(&timestamp_iso);
    let reactions = v["reactions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(MessageReaction {
                kind: r["name"].as_str()?.to_string(),
                count: r["count"].as_u64()? as u32,
                reacted_by_me: r["users"]
                    .as_array()
                    .is_some_and(|u| u.iter().any(|x| x.as_str() == Some(session.me.as_str()))),
            })
        })
        .collect();
    Some(SlackMessage {
        id: ts.to_string(),
        channel_id: channel_id.to_string(),
        user_id,
        author_name: author.name,
        author_initials: author.initials,
        author_color: author.avatar_color,
        text: with_files(
            replace_emojis(&decode_text(v["text"].as_str().unwrap_or(""), &session.users)),
            v,
        ),
        timestamp_iso,
        display_time,
        date_label,
        parent_id: v["thread_ts"]
            .as_str()
            .filter(|t| *t != ts)
            .map(str::to_string),
        reply_count: v["reply_count"].as_u64().unwrap_or(0) as u32,
        reactions,
        pending: false,
        previews: unfurl::link_previews(v, &session.users),
        edited: v["edited"].is_object(),
    })
}

/// `[label](url)` as typed in the composer, in Slack's `<url|label>` form.
fn rich_links(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let tail = &rest[open + 1..];
        let link = tail.find("](").and_then(|mid| {
            let after = &tail[mid + 2..];
            let end = after.find(')')?;
            let url = &after[..end];
            url.starts_with("http")
                .then(|| (&tail[..mid], url, open + 1 + mid + 2 + end + 1))
        });
        match link {
            Some((label, url, used)) => {
                out.push_str(&rest[..open]);
                out.push_str(&format!("<{url}|{label}>"));
                rest = &rest[used..];
            }
            None => {
                out.push_str(&rest[..open + 1]);
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Turns Slack's `<...>` markup and HTML entities into readable text.
fn decode_text(raw: &str, users: &HashMap<String, UserProfile>) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('<') {
        let Some(len) = rest[start..].find('>') else {
            break;
        };
        out.push_str(&rest[..start]);
        let inner = &rest[start + 1..start + len];
        let (target, label) = match inner.split_once('|') {
            Some((t, l)) => (t, Some(l)),
            None => (inner, None),
        };
        if let Some(id) = target.strip_prefix('@') {
            out.push('@');
            out.push_str(users.get(id).map_or(label.unwrap_or(id), |u| u.name.as_str()));
        } else if let Some(id) = target.strip_prefix('#') {
            out.push('#');
            out.push_str(label.unwrap_or(id));
        } else if let Some(cmd) = target.strip_prefix('!') {
            out.push_str(label.unwrap_or(&format!("@{cmd}")));
        } else {
            match label {
                Some(l) if l != target && target.starts_with("http") => {
                    out.push_str(&format!("[{l}]({target})"));
                }
                _ => out.push_str(label.unwrap_or(target)),
            }
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Browser tools show the cookie either URL-encoded or decoded; Slack expects
/// the encoded form. A leading `d=` is accepted.
fn cookie_header(raw: &str) -> String {
    let value = raw.strip_prefix("d=").unwrap_or(raw).trim_end_matches(';');
    if value.contains('%') {
        return format!("d={value}");
    }
    let encoded: String = value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("d={encoded}")
}

/// Turns standard `:shortcodes:` into emoji characters, leaving inline code and
/// unknown (custom) names untouched.
fn replace_emojis(text: &str) -> String {
    let replace = |part: &str| {
        let mut out = String::new();
        let mut rest = part;
        while let Some(start) = rest.find(':') {
            let after = &rest[start + 1..];
            let hit = after.find(':').and_then(|end| {
                let name = &after[..end];
                // Skin tones modify the previous emoji; drop them.
                if name.starts_with("skin-tone-") {
                    return Some(("", end));
                }
                crate::shortcode::emoji_char(name).map(|e| (e, end))
            });
            out.push_str(&rest[..start]);
            match hit {
                Some((emoji, end)) => {
                    out.push_str(emoji);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push(':');
                    rest = after;
                }
            }
        }
        out.push_str(rest);
        out
    };
    // Odd segments are inside backticks.
    text.split('`')
        .enumerate()
        .map(|(i, part)| {
            if i % 2 == 0 {
                replace(part)
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("`")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn slack_emoji_name(kind: &str) -> &str {
    match kind {
        "check" => "white_check_mark",
        "laugh" => "joy",
        other => other,
    }
}

#[cfg(test)]
#[path = "slack_service_tests.rs"]
mod tests;
