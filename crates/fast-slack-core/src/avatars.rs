//! Downloaded profile photos and custom emojis (keyed `:name:`), shared between the backend and the renderer.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, RwLock};

static PHOTOS: LazyLock<RwLock<HashMap<String, PathBuf>>> = LazyLock::new(Default::default);

pub fn photo(user_id: &str) -> Option<PathBuf> {
    PHOTOS.read().ok()?.get(user_id).cloned()
}

pub(crate) fn register(user_id: &str, path: PathBuf) {
    if let Ok(mut map) = PHOTOS.write() {
        map.insert(user_id.to_string(), path);
    }
}

/// Returns the cached file for `url`, downloading it first if needed. No Slack
/// credentials are attached to the request.
pub(crate) async fn fetch(http: &reqwest::Client, user_id: &str, url: &str) -> Option<PathBuf> {
    // The key becomes part of a file name: no separators or dots.
    if !user_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | ':'))
    {
        return None;
    }
    let dir = PathBuf::from(std::env::var_os("HOME")?).join("Library/Caches/fast-slack-poc/avatars");
    // The URL changes with the photo, so it is part of the file name.
    let version = url.bytes().fold(0u64, |h, b| h.wrapping_mul(31).wrapping_add(b.into()));
    let ext = if url.ends_with(".png") {
        "png"
    } else if url.ends_with(".gif") {
        "gif"
    } else {
        "jpg"
    };
    let path = dir.join(format!("{user_id}-{version:x}.{ext}"));
    if !path.exists() {
        let bytes = http.get(url).send().await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&path, &bytes).ok()?;
    }
    Some(path)
}
