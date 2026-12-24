//! `--clip <file>`: a window that records a video clip with the camera and
//! writes it to the given file. It runs as a child of the app and gets no
//! Slack token or cookie.

use crate::app::SlackApp;
use gpui::Context;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;
use wry::http::{Response, header};

const PAGE: &str = include_str!("clip.html");
const PLAYER: &str = include_str!("play.html");

/// `--play <file>`: plays a video already downloaded, in its own window.
pub fn play(file: &Path) -> ! {
    let file = file.to_path_buf();
    let event_loop = EventLoopBuilder::<()>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Vidéo")
        .with_inner_size(LogicalSize::new(720.0, 500.0))
        .build(&event_loop)
        .expect("player window");
    let webview = WebViewBuilder::new()
        .with_custom_protocol("fastslack".into(), move |_, request| {
            let (kind, body) = if request.uri().path() == "/video" {
                ("video/mp4", std::fs::read(&file).unwrap_or_default())
            } else {
                ("text/html; charset=utf-8", PLAYER.as_bytes().to_vec())
            };
            let mut response = Response::new(Cow::Owned(body));
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, header::HeaderValue::from_static(kind));
            response
        })
        .with_url("fastslack://localhost/play.html")
        .with_autoplay(true)
        .with_incognito(true)
        .with_navigation_handler(|url| url.starts_with("fastslack://"))
        .build(&window)
        .expect("player web view");
    event_loop.run(move |event, _, control_flow| {
        let _ = &webview;
        *control_flow = match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => ControlFlow::Exit,
            _ => ControlFlow::Wait,
        };
    })
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in text.bytes().take_while(|b| *b != b'=') {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

/// Shows the recorder until a clip is kept or the window is closed.
pub fn run(target: &Path) -> ! {
    let target = target.to_path_buf();
    let event_loop = EventLoopBuilder::<()>::with_user_event().build();
    let done = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Clip vidéo")
        .with_inner_size(LogicalSize::new(720.0, 600.0))
        .with_always_on_top(true)
        .build(&event_loop)
        .expect("clip window");
    let webview = WebViewBuilder::new()
        .with_custom_protocol("fastslack".into(), |_, _| {
            let mut response = Response::new(Cow::Borrowed(PAGE.as_bytes()));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static("text/html; charset=utf-8"),
            );
            response
        })
        .with_url("fastslack://localhost/clip.html")
        .with_autoplay(true)
        .with_incognito(true)
        .with_navigation_handler(|url| url.starts_with("fastslack://"))
        .with_ipc_handler(move |request| {
            let Some((what, data)) = request.body().split_once(':') else {
                return;
            };
            let Some(bytes) = decode_base64(data).filter(|b| !b.is_empty()) else {
                return;
            };
            let path = match what {
                "poster" => Some(target.with_extension("jpg")),
                "save" => std::env::var_os("HOME")
                    .zip(target.file_name())
                    .map(|(home, name)| PathBuf::from(home).join("Downloads").join(name)),
                "keep" => Some(target.clone()),
                _ => None,
            };
            if let Some(path) = path
                && let Err(e) = std::fs::write(path, bytes)
            {
                eprintln!("clip: {e}");
            }
            if what == "keep" {
                let _ = done.send_event(());
            }
        })
        .build(&window)
        .expect("clip web view");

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

impl SlackApp {
    /// A video of a message has been downloaded: play it.
    pub fn play_video(&mut self, path: &Path) {
        let child = std::env::current_exe().and_then(|exe| {
            crate::video_window::bare(&exe).arg("--play").arg(path).spawn()
        });
        match child {
            // Waited on so that it does not linger once closed.
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(_) => self.status_error = Some("Impossible d'ouvrir le lecteur".into()),
        }
    }

    /// Opens the recorder; what is kept waits under the message being written.
    pub fn record_clip(&mut self, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        let name = format!(
            "Clip vidéo {}.mp4",
            chrono::Local::now().format("%Y-%m-%d %H.%M.%S")
        );
        let target: PathBuf = std::env::temp_dir().join(name);
        let child = std::env::current_exe().and_then(|exe| {
            crate::video_window::bare(&exe)
                .arg("--clip")
                .arg(&target)
                .spawn()
        });
        let Ok(mut child) = child else {
            self.status_error = Some("Impossible d'ouvrir la caméra".into());
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let _ = cx.background_executor().spawn(async move { child.wait() }).await;
            if !target.is_file() {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                this.add_pending(&channel_id, vec![target]);
                this.sync_submit_empty(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_is_decoded() {
        assert_eq!(super::decode_base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(super::decode_base64("%%"), None);
    }
}
