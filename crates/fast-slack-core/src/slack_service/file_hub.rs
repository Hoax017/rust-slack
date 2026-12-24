//! The "Fichiers" view: `files.list`, `search.files`, `stars.*`. Nothing here
//! deletes a file.
use super::*;
use crate::file_hub::{FilesRequest, FilesUpdate, HubFile};

const PAGE: &str = "50";
/// `stars.list` mixes messages and files: how many of its pages one request
/// may read while looking for files.
const STAR_PAGES: u32 = 5;

pub(super) async fn run(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    request: FilesRequest,
) {
    let (generation, result) = match request {
        FilesRequest::List {
            generation,
            page,
            user,
            types,
        } => {
            let number = page.to_string();
            let mut query = vec![("count", PAGE), ("page", number.as_str())];
            if let Some(user) = &user {
                query.push(("user", user.as_str()));
            }
            if let Some(types) = types {
                query.push(("types", types));
            }
            let result = api.get("files.list", &query).await.map(|body| {
                let files = parse_all(&body["files"]);
                (files, next_page(&body["paging"], page))
            });
            (generation, result)
        }
        FilesRequest::Search {
            generation,
            page,
            query,
            oldest_first,
        } => {
            let number = page.to_string();
            let direction = if oldest_first { "asc" } else { "desc" };
            let params = [
                ("query", query.as_str()),
                ("count", PAGE),
                ("page", number.as_str()),
                ("sort", "timestamp"),
                ("sort_dir", direction),
            ];
            let result = api.get("search.files", &params).await.map(|body| {
                let files = parse_all(&body["files"]["matches"]);
                (files, next_page(&body["files"]["paging"], page))
            });
            (generation, result)
        }
        FilesRequest::Starred { generation, page } => (generation, starred(api, page).await),
        FilesRequest::Conversation { channel_id } => {
            let query = [("channel", channel_id.as_str()), ("count", "100")];
            let found = api.get("files.list", &query).await.map(|body| {
                let mut files = parse_all(&body["files"]);
                // Larger previews: here they are shown as tiles.
                for (file, v) in files.iter_mut().zip(
                    body["files"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|v| parse(v).is_some()),
                ) {
                    if let Some(large) = v["thumb_360"].as_str().filter(|_| !file.thumb.is_empty()) {
                        file.thumb = large.to_string();
                    }
                }
                files
            });
            let thumbs: Vec<String> = found.iter().flatten().map(|f| f.thumb.clone()).collect();
            let files = found.map_err(|e| format!("{e:#}"));
            let update = FilesUpdate::Conversation { channel_id, files };
            let _ = tx.send(BackendUpdate::Files(update)).await;
            fetch_thumbs(api, session, tx, thumbs).await;
            return;
        }
        FilesRequest::Thumbs { urls } => {
            fetch_thumbs(api, session, tx, urls).await;
            return;
        }
        FilesRequest::SetStar { file_id, starred } => {
            if let Err(e) = set_file_star(api, &file_id, starred).await {
                let update = FilesUpdate::StarFailed {
                    file_id,
                    starred,
                    message: format!("{e:#}"),
                };
                let _ = tx.send(BackendUpdate::Files(update)).await;
            }
            return;
        }
    };
    match result {
        Ok((files, next)) => {
            let thumbs: Vec<String> = files.iter().map(|f| f.thumb.clone()).collect();
            let update = FilesUpdate::Loaded {
                generation,
                files,
                next,
            };
            let _ = tx.send(BackendUpdate::Files(update)).await;
            fetch_thumbs(api, session, tx, thumbs).await;
        }
        Err(e) => {
            let update = FilesUpdate::Failed {
                generation,
                message: format!("{e:#}"),
            };
            let _ = tx.send(BackendUpdate::Files(update)).await;
        }
    }
}

async fn starred(api: &Arc<Api>, first: u32) -> Result<(Vec<HubFile>, Option<u32>)> {
    let mut files = Vec::new();
    let mut page = first;
    for _ in 0..STAR_PAGES {
        let number = page.to_string();
        let body = api
            .get("stars.list", &[("count", "100"), ("page", &number)])
            .await?;
        files.extend(starred_files(&body["items"]));
        match next_page(&body["paging"], page) {
            Some(next) => page = next,
            None => return Ok((files, None)),
        }
    }
    Ok((files, Some(page)))
}

fn starred_files(items: &Value) -> Vec<HubFile> {
    items
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| i["type"].as_str() == Some("file"))
        .filter_map(|i| parse(&i["file"]))
        .map(|f| HubFile { starred: true, ..f })
        .collect()
}

/// Adding a star twice, or removing a missing one, is not a failure.
async fn set_file_star(api: &Arc<Api>, file_id: &str, starred: bool) -> Result<()> {
    let method = if starred { "stars.add" } else { "stars.remove" };
    match api
        .post_form(method, &[("file", file_id.to_string())])
        .await
    {
        Err(e)
            if !["already_starred", "not_starred"]
                .iter()
                .any(|c| format!("{e:#}").contains(c)) =>
        {
            Err(e)
        }
        _ => Ok(()),
    }
}

fn next_page(paging: &Value, current: u32) -> Option<u32> {
    let pages = paging["pages"].as_u64().unwrap_or(0);
    (u64::from(current) < pages).then_some(current + 1)
}

fn parse_all(files: &Value) -> Vec<HubFile> {
    files
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse)
        .collect()
}

fn parse(v: &Value) -> Option<HubFile> {
    let field = |key: &str| v[key].as_str().unwrap_or("").to_string();
    let id = v["id"].as_str()?.to_string();
    // A deleted file leaves a stub behind.
    if v["mode"].as_str() == Some("tombstone") {
        return None;
    }
    // Canvases and lists are named by their title.
    let name = ["title", "name"]
        .iter()
        .find_map(|k| v[*k].as_str().filter(|s| !s.trim().is_empty()))
        .unwrap_or("Sans titre")
        .to_string();
    let image = v["mimetype"]
        .as_str()
        .is_some_and(|m| m.starts_with("image/"));
    let thumb = if image {
        ["thumb_80", "thumb_160", "thumb_360"]
            .iter()
            .find_map(|k| v[*k].as_str())
            .unwrap_or("")
            .to_string()
    } else {
        String::new()
    };
    Some(HubFile {
        id,
        name,
        filetype: field("filetype"),
        kind: field("pretty_type"),
        user: field("user"),
        created: v["created"].as_i64().unwrap_or(0),
        permalink: field("permalink"),
        download: v["url_private_download"]
            .as_str()
            .map_or_else(|| field("url_private"), str::to_string),
        thumb,
        starred: v["is_starred"].as_bool() == Some(true),
    })
}

/// Downloads the previews not asked for yet, then has the view redrawn.
async fn fetch_thumbs(
    api: &Arc<Api>,
    session: &Arc<Session>,
    tx: &async_channel::Sender<BackendUpdate>,
    urls: Vec<String>,
) {
    let wanted: Vec<String> = {
        let Ok(mut requested) = session.photos_requested.lock() else {
            return;
        };
        urls.into_iter()
            .filter(|url| is_private_file_url(&api.cfg.base_url, url))
            .filter(|url| requested.insert(url.clone()))
            .collect()
    };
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_read_and_deleted_ones_skipped() {
        let found = parse_all(&json!([
            {"id": "F1", "name": "a.png", "title": "Photo", "mimetype": "image/png",
             "thumb_80": "https://files.slack.com/t.png", "user": "U1", "created": 5,
             "is_starred": true, "url_private": "https://files.slack.com/a.png"},
            {"id": "F2", "mode": "tombstone"},
            {"id": "F3", "name": "doc", "filetype": "quip", "url_private": "https://files.slack.com/d"},
        ]));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "Photo");
        assert_eq!(found[0].thumb, "https://files.slack.com/t.png");
        assert!(found[0].starred && found[0].downloadable());
        assert!(found[1].is_canvas() && !found[1].downloadable());
    }

    #[test]
    fn only_files_are_kept_among_stars() {
        let found = starred_files(&json!([
            {"type": "message", "message": {}},
            {"type": "file", "file": {"id": "F1", "name": "a"}},
        ]));
        assert_eq!(found.len(), 1);
        assert!(found[0].starred);
    }

    #[test]
    fn pages_stop_at_the_last_one() {
        assert_eq!(next_page(&json!({"pages": 3}), 2), Some(3));
        assert_eq!(next_page(&json!({"pages": 3}), 3), None);
        assert_eq!(next_page(&json!({}), 1), None);
    }
}
