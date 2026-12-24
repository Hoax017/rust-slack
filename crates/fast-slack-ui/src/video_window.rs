//! `--video <address>`: a small floating player, as a child of the app. It gets
//! no Slack token or cookie, and keeps no web data.

use fast_slack_core::video::embed_url;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::http::{HeaderMap, HeaderValue, header};
use wry::{NewWindowResponse, WebViewBuilder};

/// YouTube refuses to play without knowing who embeds it (error 153), and asks
/// web views to send their bundle identifier as the referrer.
const REFERER: &str = "https://com.fastslack.poc/";

static PLAYER: Mutex<Option<Child>> = Mutex::new(None);

/// Opens the player, in place of the one already open. False if it cannot.
pub fn open(embed: &str) -> bool {
    let child = std::env::current_exe().and_then(|exe| {
        bare(&exe)
            .args(["--video", embed])
            // Held open: its end tells the player that the app has quit.
            .stdin(Stdio::piped())
            .spawn()
    });
    let (Ok(child), Ok(mut player)) = (child, PLAYER.lock()) else {
        return false;
    };
    if let Some(mut old) = player.replace(child) {
        let _ = old.kill();
        let _ = old.wait();
    }
    true
}

/// A command without the app's environment, which can hold the Slack session.
pub(crate) fn bare(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    for name in ["HOME", "USER", "TMPDIR", "PATH", "LANG"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
}

/// Where the player may navigate, frames included.
fn stays(url: &str) -> bool {
    url.starts_with("about:")
        || [
            "https://www.youtube.com/",
            "https://www.youtube-nocookie.com/",
            "https://player.vimeo.com/",
        ]
        .iter()
        .any(|site| url.starts_with(site))
}

/// Shows the video until the window is closed or the app quits.
pub fn run(address: &str) -> ! {
    // Only an address that `embed_url` itself would have built.
    if embed_url(address).as_deref() != Some(address) {
        std::process::exit(2);
    }
    let event_loop = EventLoopBuilder::<()>::with_user_event().build();
    let parent = event_loop.create_proxy();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        let _ = parent.send_event(());
    });
    let window = WindowBuilder::new()
        .with_title("Vidéo")
        .with_inner_size(LogicalSize::new(560.0, 315.0))
        .with_always_on_top(true)
        .build(&event_loop)
        .expect("video window");
    let mut headers = HeaderMap::new();
    headers.insert(header::REFERER, HeaderValue::from_static(REFERER));
    let webview = WebViewBuilder::new()
        .with_url_and_headers(address, headers)
        .with_user_agent(crate::login::user_agent())
        .with_autoplay(true)
        .with_incognito(true)
        .with_navigation_handler(|url| stays(&url))
        // "Watch on YouTube" and the like belong in the browser.
        .with_new_window_req_handler(|url, _| {
            if url.starts_with("https://") {
                let _ = Command::new("open").arg(url).status();
            }
            NewWindowResponse::Deny
        })
        .build(&window)
        .expect("video web view");

    event_loop.run(move |event, _, control_flow| {
        let _ = &webview;
        *control_flow = match event {
            Event::UserEvent(())
            | Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => ControlFlow::Exit,
            _ => ControlFlow::Wait,
        };
    })
}

#[cfg(test)]
mod tests {
    use super::{bare, stays};

    #[test]
    fn the_player_does_not_inherit_the_environment() {
        // Cargo sets `CARGO_PKG_NAME` for tests.
        assert!(std::env::var_os("CARGO_PKG_NAME").is_some());
        let out = bare("/usr/bin/env").output().expect("env");
        let seen = String::from_utf8_lossy(&out.stdout);
        assert!(seen.lines().any(|l| l.starts_with("HOME=")));
        assert!(!seen.contains("CARGO_") && !seen.contains("SLACK_"));
    }

    #[test]
    fn the_player_stays_on_the_video_sites() {
        assert!(stays("https://www.youtube.com/embed/x"));
        assert!(stays("about:blank"));
        assert!(!stays("https://www.youtube.com.evil.test/"));
        assert!(!stays("slack://open"));
    }
}
