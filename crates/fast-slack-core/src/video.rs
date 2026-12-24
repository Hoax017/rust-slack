//! Which videos the in-app player may show.

use url::Url;

/// The player page of a YouTube or Vimeo video, rebuilt from its identifier so
/// that nothing else of the given address is ever loaded.
pub fn embed_url(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() {
        return None;
    }
    let path: Vec<&str> = url.path_segments()?.collect();
    let query = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    let youtube = |id: &str| {
        let valid = (6..=20).contains(&id.len())
            && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        valid.then(|| format!("https://www.youtube.com/embed/{id}?autoplay=1&playsinline=1"))
    };
    let number = |s: &str| !s.is_empty() && s.len() <= 20 && s.chars().all(|c| c.is_ascii_digit());
    // Unlisted Vimeo videos need their `h` key.
    let vimeo = |id: &str, key: Option<String>| {
        let key = key
            .filter(|h| h.len() <= 32 && h.chars().all(|c| c.is_ascii_alphanumeric()))
            .map(|h| format!("&h={h}"))
            .unwrap_or_default();
        number(id).then(|| format!("https://player.vimeo.com/video/{id}?autoplay=1{key}"))
    };
    match (url.host_str()?, path.as_slice()) {
        ("youtu.be", [id, ..]) => youtube(id),
        ("youtube.com" | "www.youtube.com" | "m.youtube.com" | "www.youtube-nocookie.com", _) => {
            match path.as_slice() {
                ["watch"] => youtube(&query("v")?),
                ["embed" | "shorts" | "live", id, ..] => youtube(id),
                _ => None,
            }
        }
        ("player.vimeo.com", ["video", id]) => vimeo(id, query("h")),
        ("vimeo.com" | "www.vimeo.com", [id]) => vimeo(id, query("h")),
        ("vimeo.com" | "www.vimeo.com", [id, key]) => vimeo(id, Some(key.to_string())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::embed_url;

    #[test]
    fn only_youtube_and_vimeo_over_https_are_played() {
        let youtube = "https://www.youtube.com/embed/dQw4w9WgXcQ?autoplay=1&playsinline=1";
        for address in [
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=3",
            "https://www.youtube.com/embed/dQw4w9WgXcQ?feature=oembed",
            "https://youtube.com/shorts/dQw4w9WgXcQ",
            youtube,
        ] {
            assert_eq!(embed_url(address).as_deref(), Some(youtube), "{address}");
        }
        let vimeo = "https://player.vimeo.com/video/123?autoplay=1&h=ab12";
        assert_eq!(embed_url("https://vimeo.com/123/ab12").as_deref(), Some(vimeo));
        assert_eq!(embed_url(vimeo).as_deref(), Some(vimeo));
        for address in [
            "http://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com.evil.test/watch?v=dQw4w9WgXcQ",
            "https://evil.test/embed/dQw4w9WgXcQ",
            "https://user@www.youtube.com/embed/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/a\"><script>",
            "https://www.youtube.com/redirect?q=https://evil.test",
            "file:///etc/passwd",
        ] {
            assert_eq!(embed_url(address), None, "{address}");
        }
    }
}
