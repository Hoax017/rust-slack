//! Link unfurls: reading them from a message, and fetching their pictures.

use super::{Session, decode_text, replace_emojis};
use crate::model::{LinkPreview, SlackMessage, UserProfile};
use crate::service::BackendUpdate;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

const MAX_IMAGE: usize = 5 * 1024 * 1024;
const MAX_TEXT: usize = 300;

/// The attachments that stand for a link; a bot's own attachments do not.
pub(super) fn link_previews(v: &Value, users: &HashMap<String, UserProfile>) -> Vec<LinkPreview> {
    v["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| link_preview(a, users))
        .collect()
}

pub(super) fn link_preview(a: &Value, users: &HashMap<String, UserProfile>) -> Option<LinkPreview> {
    let raw = |key: &str| a[key].as_str().unwrap_or("");
    let shown = |key: &str| replace_emojis(&decode_text(&unlink(raw(key)), users));
    let line = |key: &str| shown(key).split_whitespace().collect::<Vec<_>>().join(" ");
    let web = |s: &&str| s.starts_with("https://") || s.starts_with("http://");
    let unfurled = [raw("from_url"), raw("original_url"), raw("app_unfurl_url")].into_iter().find(web)?;
    let url = Some(raw("title_link")).filter(web).unwrap_or(unfurled);

    let video_html = raw("video_html");
    let video = !video_html.is_empty() || !raw("video_url").is_empty();
    let order = if video { ["thumb", "image"] } else { ["image", "thumb"] };
    let (image, kind) = order
        .into_iter()
        .find_map(|kind| {
            let image = raw(&format!("{kind}_url"));
            image.starts_with("https://").then(|| (image.to_string(), kind))
        })
        .unwrap_or_default();
    let large = video || kind == "image";
    let size = |key: &str| a[key].as_u64().unwrap_or(0) as u32;
    // A video's thumbnail may have black bars: its player's shape is the true one.
    let player = (size("video_html_width"), size("video_html_height"));
    let (width, height) = match player {
        (w, h) if video && w > 0 && h > 0 => (w, h),
        _ if video => (16, 9),
        _ => (
            size(&format!("{kind}_width")),
            size(&format!("{kind}_height")),
        ),
    };
    let embed = video
        .then(|| {
            let frame = video_html
                .split_once("src=\"")
                .and_then(|(_, rest)| rest.split_once('"'))
                .map(|(src, _)| src.replace("&amp;", "&"))
                .unwrap_or_default();
            [frame.as_str(), raw("video_url"), url]
                .into_iter()
                .find_map(crate::video::embed_url)
        })
        .flatten()
        .unwrap_or_default();

    let mut text = shown("text").trim().to_string();
    if let Some((cut, _)) = text.char_indices().nth(MAX_TEXT) {
        text.truncate(cut);
        text.push('…');
    }
    let mut title = line("title");
    let mut footer = line("footer");
    let mut footer_icon = raw("footer_icon").to_string();
    // Apps may describe their link in blocks instead.
    if title.is_empty() && text.is_empty() {
        let mut sections = Vec::new();
        for block in a["blocks"].as_array().into_iter().flatten() {
            match block["type"].as_str() {
                Some("section" | "header") => {
                    sections.extend(block["text"]["text"].as_str().map(|s| plain(s, users)));
                }
                Some("context") => {
                    let mut words = Vec::new();
                    for element in block["elements"].as_array().into_iter().flatten() {
                        if let Some(url) = element["image_url"].as_str() {
                            footer_icon = url.to_string();
                        } else if let Some(s) = element["text"].as_str() {
                            words.push(plain(s, users));
                        }
                    }
                    footer = words.join(" ");
                }
                _ => {}
            }
        }
        let mut sections = sections.into_iter();
        if let Some(first) = sections.next() {
            let mut lines = first.lines();
            title = lines.next().unwrap_or_default().to_string();
            text = lines.map(str::to_string).chain(sections).collect::<Vec<_>>().join("\n");
        }
    }
    let bar = a["is_app_unfurl"].as_bool() == Some(true)
        || (!footer.is_empty() && raw("service_name").is_empty());
    let color = u32::from_str_radix(raw("color").trim_start_matches('#'), 16).ok();
    if !footer_icon.starts_with("https://") {
        footer_icon.clear();
    }
    let fields: Vec<(String, String)> = a["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let part = |key: &str| {
                let shown = plain(f[key].as_str().unwrap_or(""), users);
                // A bare address comes between angle brackets.
                shown.trim_matches(['<', '>']).to_string()
            };
            let (name, value) = (part("title"), part("value"));
            (!name.is_empty() || !value.is_empty()).then_some((name, value))
        })
        .collect();
    let linked = Some(raw("title_link")).filter(web).is_some()
        || a["blocks"].as_array().is_some_and(|b| !b.is_empty());
    if title.is_empty() && text.is_empty() && image.is_empty() && fields.is_empty() {
        return None;
    }
    Some(LinkPreview {
        id: a["id"].as_u64().unwrap_or(0),
        url: url.to_string(),
        title,
        author: line("author_name"),
        service: line("service_name"),
        service_icon: Some(raw("service_icon"))
            .filter(|s| s.starts_with("https://"))
            .unwrap_or("")
            .to_string(),
        text,
        image,
        width,
        height,
        large,
        video,
        embed,
        bar,
        color,
        footer,
        footer_icon,
        linked,
        fields,
    })
}

/// The words of a block: labels of links, names of people, no bold marks.
fn plain(raw: &str, users: &HashMap<String, UserProfile>) -> String {
    replace_emojis(&decode_text(&unlink(raw), users))
        .replace('*', "")
        .trim()
        .to_string()
}

/// Keeps only the label of `<url|label>` links: a card's words are not clickable
/// one by one.
fn unlink(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('<') {
        let Some(len) = rest[start..].find('>') else {
            break;
        };
        let token = &rest[start..start + len + 1];
        let label = token[1..len]
            .split_once('|')
            .filter(|(target, _)| !target.starts_with(['@', '#', '!']))
            .map(|(_, label)| label);
        out.push_str(&rest[..start]);
        out.push_str(label.unwrap_or(token));
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    out
}

/// For third-party hosts: no token, no cookie, https down to the last redirect.
static ANONYMOUS: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .https_only(true)
        .referer(false)
        .redirect(reqwest::redirect::Policy::limited(3))
        .timeout(Duration::from_secs(15))
        .build()
        .ok()
});

/// The largest of the PNG pictures an icon file holds: it is a list of them.
fn png_of_icon(bytes: &[u8]) -> Option<&[u8]> {
    if !bytes.starts_with(&[0, 0, 1, 0]) {
        return None;
    }
    let count = usize::from(u16::from_le_bytes([*bytes.get(4)?, *bytes.get(5)?]));
    let number = |at: usize| {
        let four = bytes.get(at..at + 4)?.try_into().ok()?;
        usize::try_from(u32::from_le_bytes(four)).ok()
    };
    (0..count)
        .filter_map(|i| {
            // Each entry is 16 bytes and ends with its size and place.
            let entry = 6 + 16 * i;
            let (size, at) = (number(entry + 8)?, number(entry + 12)?);
            bytes.get(at..at.checked_add(size)?)
        })
        .filter(|picture| picture.starts_with(b"\x89PNG"))
        .max_by_key(|picture| picture.len())
}

/// The file extension of the pictures that are accepted.
fn extension(content_type: &str) -> Option<&'static str> {
    match content_type.split(';').next()?.trim() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/x-icon" | "image/vnd.microsoft.icon" => Some("ico"),
        _ => None,
    }
}

async fn fetch_image(url: &str) -> Option<PathBuf> {
    let response = ANONYMOUS.as_ref()?.get(url).send().await.ok()?;
    let mut response = response.error_for_status().ok()?;
    let content_type = response.headers().get(reqwest::header::CONTENT_TYPE)?;
    let extension = extension(content_type.to_str().ok()?)?;
    if response.content_length().is_some_and(|n| n > MAX_IMAGE as u64) {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_IMAGE {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let (bytes, extension) = match extension {
        "ico" => (png_of_icon(&bytes)?.to_vec(), "png"),
        other => (bytes, other),
    };
    let folder = std::env::temp_dir().join("fast-slack-previews");
    let mut hash = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(url, &mut hash);
    let path = folder.join(format!("{:x}.{extension}", std::hash::Hasher::finish(&hash)));
    tokio::fs::create_dir_all(&folder).await.ok()?;
    tokio::fs::write(&path, &bytes).await.ok()?;
    Some(path)
}

/// Downloads, once each and in the background, the pictures of the cards.
pub(super) fn load_images(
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
            .flat_map(|m| &m.previews)
            .flat_map(|p| [&p.image, &p.service_icon, &p.footer_icon])
            .filter(|url| !url.is_empty() && requested.insert((*url).clone()))
            .cloned()
            .collect()
    };
    if wanted.is_empty() {
        return;
    }
    let tx = tx.clone();
    tokio::spawn(async move {
        for batch in wanted.chunks(6) {
            let mut downloads = tokio::task::JoinSet::new();
            for url in batch.iter().cloned() {
                downloads.spawn(async move {
                    match fetch_image(&url).await {
                        Some(path) => crate::avatars::register(&url, path),
                        None => tracing::warn!("a link preview picture is unavailable"),
                    }
                });
            }
            while downloads.join_next().await.is_some() {}
            let _ = tx.send(BackendUpdate::AvatarsLoaded).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(a: Value) -> Vec<LinkPreview> {
        link_previews(&json!({ "attachments": [a] }), &HashMap::new())
    }

    #[test]
    fn a_youtube_unfurl_is_a_video_card() {
        let cards = read(json!({
            "from_url": "https://youtu.be/dQw4w9WgXcQ",
            "title_link": "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "title": "Tom &amp; Jerry", "author_name": "Chaîne", "service_name": "YouTube",
            "service_icon": "https://a.slack-edge.com/youtube.png",
            "thumb_url": "https://i.ytimg.com/vi/x/hqdefault.jpg",
            "thumb_width": 480, "thumb_height": 360,
            "video_html": "<iframe width=\"400\" src=\"https://www.youtube.com/embed/dQw4w9WgXcQ?feature=oembed&amp;autoplay=1\"></iframe>",
            "video_html_width": 400, "video_html_height": 225,
        }));
        let card = &cards[0];
        assert_eq!(card.title, "Tom & Jerry");
        assert_eq!(card.author, "Chaîne");
        assert_eq!(card.service, "YouTube");
        assert_eq!(card.url, "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
        assert_eq!((card.width, card.height), (400, 225));
        assert!(card.video && card.large);
        assert!(card.embed.starts_with("https://www.youtube.com/embed/dQw4w9WgXcQ?"));
    }

    #[test]
    fn a_website_has_a_small_picture_beside_its_text() {
        let cards = read(json!({
            "from_url": "https://a.test/x", "title": "Un site", "text": "a &lt; b",
            "thumb_url": "https://a.test/i.png", "thumb_width": 80, "thumb_height": 80,
        }));
        let card = &cards[0];
        assert_eq!(card.text, "a < b");
        assert_eq!(card.image, "https://a.test/i.png");
        assert_eq!((card.width, card.height), (80, 80));
        assert!(!card.large && !card.video && card.embed.is_empty());
    }

    #[test]
    fn unsafe_addresses_and_bot_attachments_are_left_out() {
        assert!(read(json!({"title": "Build", "text": "ok", "fallback": "ok"})).is_empty());
        assert!(read(json!({"from_url": "file:///x", "title": "x"})).is_empty());
        assert!(read(json!({"from_url": "https://a.test", "fallback": "x"})).is_empty());
        let cards = read(json!({
            "from_url": "https://a.test", "title": "x", "title_link": "javascript:alert(1)",
            "image_url": "http://a.test/i.png", "service_icon": "file:///i.png",
        }));
        assert_eq!(cards[0].url, "https://a.test");
        assert!(cards[0].image.is_empty() && cards[0].service_icon.is_empty());
    }

    #[test]
    fn links_in_a_description_show_as_their_label() {
        let cards = read(json!({
            "from_url": "https://a.test", "title": "<https://a.test|Titre>",
            "text": "voir <https://a.test/x|la doc> et <https://b.test>",
            "image_url": "http://a.test/i.png", "thumb_url": "https://a.test/t.png",
        }));
        assert_eq!(cards[0].title, "Titre");
        assert_eq!(cards[0].text, "voir la doc et https://b.test");
        // The refused wide picture does not stretch the thumbnail.
        assert!(!cards[0].large);
    }

    #[test]
    fn an_app_describes_its_link_in_blocks_or_fields() {
        let blocks = read(json!({
            "app_unfurl_url": "https://n.test/p", "is_app_unfurl": true, "color": "E8E7E3",
            "blocks": [
                {"type": "section", "text": {"text": "📱 *<https://n.test/p|SMS de rappel>*\nProjets liés"}},
                {"type": "context", "elements": [
                    {"type": "image", "image_url": "https://n.test/n.png"},
                    {"type": "mrkdwn", "text": "Created by Ana | 22 sept."}]},
            ],
        }));
        let card = &blocks[0];
        assert_eq!(card.title, "📱 SMS de rappel");
        assert_eq!(card.text, "Projets liés");
        assert_eq!(card.footer, "Created by Ana | 22 sept.");
        assert_eq!(card.footer_icon, "https://n.test/n.png");
        assert!(card.bar);
        assert_eq!(card.color, Some(0xE8E7E3));
        let fields = read(json!({"from_url": "https://n.test", "title": "T", "footer": "F"}));
        assert!(fields[0].bar);
    }

    #[test]
    fn an_app_may_add_named_values() {
        let cards = read(json!({
            "app_unfurl_url": "https://g.test/r", "is_app_unfurl": true, "title": "a/b",
            "fields": [{"title": "Website", "value": "<https://a.test>", "short": true},
                       {"title": "Stars", "value": "12", "short": true}],
        }));
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(cards[0].fields, [pair("Website", "https://a.test"), pair("Stars", "12")]);
        assert!(cards[0].bar && !cards[0].linked);
    }

    #[test]
    fn the_largest_png_of_an_icon_is_taken() {
        let pictures: [&[u8]; 2] = [b"\x89PNGa", b"\x89PNGbigger"];
        let mut icon = vec![0, 0, 1, 0, 2, 0];
        let mut at = 6 + 16 * 2;
        for p in pictures {
            icon.extend([0; 8]);
            icon.extend((p.len() as u32).to_le_bytes());
            icon.extend((at as u32).to_le_bytes());
            at += p.len();
        }
        icon.extend(pictures.concat());
        assert_eq!(png_of_icon(&icon), Some(pictures[1]));
        assert_eq!(png_of_icon(b"\x89PNG"), None);
        assert_eq!(png_of_icon(&[0, 0, 1, 0, 9, 0]), None);
    }

    #[test]
    fn only_raster_pictures_are_kept() {
        assert_eq!(extension("image/jpeg; charset=x"), Some("jpg"));
        assert_eq!(extension("image/svg+xml"), None);
        assert_eq!(extension("text/html"), None);
    }

    #[test]
    fn edits_are_flagged_and_the_text_is_left_alone() {
        let session = Session::default();
        let message = |edited: bool| {
            let mut v = json!({"ts": "1.0", "user": "U1", "text": "<https://a.test>",
                "attachments": [{"from_url": "https://a.test", "title": "x"}]});
            if edited {
                v["edited"] = json!({"user": "U1", "ts": "2.0"});
            }
            super::super::parse_message(&v, "C1", &session).unwrap()
        };
        let edited = message(true);
        assert!(edited.edited);
        assert_eq!(edited.text, "https://a.test");
        assert_eq!(edited.previews.len(), 1);
        assert!(!message(false).edited);
    }
}
