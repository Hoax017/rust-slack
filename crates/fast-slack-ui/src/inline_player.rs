//! A video played where it is in the conversation: a web view laid over its
//! card. It gets no Slack token or cookie, and keeps no web data.

use crate::app::SlackApp;
use gpui::{AnyElement, Context, Window, canvas, prelude::*};
use std::borrow::Cow;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{HeaderMap, HeaderValue, Response, header};
use wry::{NewWindowResponse, Rect, WebView, WebViewBuilder};

const PLAYER: &str = include_str!("play.html");

#[derive(Clone)]
pub enum Source {
    /// A video downloaded from a message.
    File(PathBuf),
    /// A player page, as `embed_url` builds them.
    Embed(String),
}

#[derive(Default)]
pub struct Inline {
    /// What should be playing: its card's key and the conversation it is in.
    wanted: Option<(String, String, Source)>,
    /// The web view, and the key it was made for.
    view: Option<(String, WebView)>,
    /// Whether the card was wholly on screen in this frame.
    seen: bool,
    building: bool,
    asked: Option<async_channel::Sender<String>>,
}

/// `asked` receives what the player's own buttons want of the app.
fn build(source: Source, asked: async_channel::Sender<String>, window: &Window) -> wry::Result<WebView> {
    let builder = WebViewBuilder::new()
        .with_visible(false)
        .with_autoplay(true)
        .with_incognito(true);
    match source {
        Source::File(file) => builder
            .with_custom_protocol("fastslack".into(), move |_, request| {
                let (kind, body) = if request.uri().path() == "/video" {
                    ("video/mp4", std::fs::read(&file).unwrap_or_default())
                } else {
                    ("text/html; charset=utf-8", PLAYER.as_bytes().to_vec())
                };
                let mut response = Response::new(Cow::Owned(body));
                response
                    .headers_mut()
                    .insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
                response
            })
            .with_url("fastslack://localhost/play.html?inline")
            .with_ipc_handler(move |request| {
                let _ = asked.try_send(request.into_body());
            })
            .with_navigation_handler(|url| url.starts_with("fastslack://"))
            .build_as_child(window),
        Source::Embed(address) => {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::REFERER,
                HeaderValue::from_static(crate::video_window::REFERER),
            );
            builder
                .with_url_and_headers(address, headers)
                .with_user_agent(crate::login::user_agent())
                .with_navigation_handler(|url| crate::video_window::stays(&url))
                // "Watch on YouTube" and the like belong in the browser.
                .with_new_window_req_handler(|url, _| {
                    if url.starts_with("https://") {
                        let _ = std::process::Command::new("open").arg(url).status();
                    }
                    NewWindowResponse::Deny
                })
                .build_as_child(window)
        }
    }
}

/// Hides a player that is out of sight, and silences it.
fn hide(view: &WebView) {
    let _ = view.evaluate_script("document.querySelector('video')?.pause()");
    let _ = view.set_visible(false);
    let _ = view.focus_parent();
}

impl SlackApp {
    pub fn play_inline(&mut self, key: String, source: Source, cx: &mut Context<Self>) {
        let mut state = self.inline.borrow_mut();
        state.wanted = Some((key, self.active_channel_id.clone(), source));
        state.view = None;
        let (sender, asked) = async_channel::bounded(1);
        state.asked = Some(sender);
        drop(state);
        // Ends when the player is replaced: its sender goes with it.
        cx.spawn(async move |this, cx| {
            if let Ok(what) = asked.recv().await {
                let _ = this.update(cx, |this, cx| this.stop_inline(&what, cx));
            }
        })
        .detach();
        cx.notify();
    }

    fn stop_inline(&mut self, what: &str, cx: &mut Context<Self>) {
        let mut inline = self.inline.borrow_mut();
        let file = match inline.wanted.take() {
            Some((_, _, Source::File(file))) => Some(file),
            _ => None,
        };
        if let Some((_, view)) = inline.view.take() {
            let _ = view.focus_parent();
        }
        inline.asked = None;
        drop(inline);
        // "Agrandir": the same video, in its own window.
        if what == "window"
            && let Some(file) = file
        {
            self.play_video(&file);
        }
        cx.notify();
    }

    /// Put inside a card: the player follows it while it is this one's turn.
    pub fn inline_anchor(&self, key: &str) -> Option<AnyElement> {
        let source = match &self.inline.borrow().wanted {
            Some((wanted, _, source)) if wanted == key => source.clone(),
            _ => return None,
        };
        let state: Rc<RefCell<Inline>> = self.inline.clone();
        let key = key.to_string();
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let shown = window.content_mask().bounds;
                    let whole = bounds.intersect(&shown) == bounds;
                    let mut inline = state.borrow_mut();
                    match &inline.view {
                        Some((made, view)) if *made == key => {
                            let _ = view.set_bounds(Rect {
                                position: LogicalPosition::new(
                                    f32::from(bounds.origin.x) as f64,
                                    f32::from(bounds.origin.y) as f64,
                                )
                                .into(),
                                size: LogicalSize::new(
                                    f32::from(bounds.size.width) as f64,
                                    f32::from(bounds.size.height) as f64,
                                )
                                .into(),
                            });
                            if whole {
                                let _ = view.set_visible(true);
                                inline.seen = true;
                            }
                        }
                        // Made after this frame: not while GPUI is drawing.
                        _ if !inline.building => {
                            inline.building = true;
                            let (state, key, source) = (state.clone(), key.clone(), source.clone());
                            let Some(asked) = inline.asked.clone() else { return };
                            window.on_next_frame(move |window, _| {
                                let made = build(source, asked, window);
                                let mut inline = state.borrow_mut();
                                inline.building = false;
                                match made {
                                    Ok(view) => inline.view = Some((key, view)),
                                    Err(e) => {
                                        eprintln!("player unavailable: {e}");
                                        inline.wanted = None;
                                    }
                                }
                                window.refresh();
                            });
                        }
                        _ => {}
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }

    /// Call before the cards are drawn.
    pub fn inline_begin(&mut self) {
        let mut inline = self.inline.borrow_mut();
        inline.seen = false;
        // Another conversation: the player goes.
        if inline
            .wanted
            .as_ref()
            .is_some_and(|(_, channel, _)| *channel != self.active_channel_id)
        {
            if let Some((_, view)) = inline.view.take() {
                let _ = view.focus_parent();
            }
            inline.wanted = None;
        }
    }

    /// Drawn last: hides the player its card did not ask for, or that would
    /// sit above a menu (a web view is always on top).
    pub fn inline_end(&self) -> AnyElement {
        let state = self.inline.clone();
        let covered = self.quick_switcher_open
            || self.profile_menu_open
            || self.workspace_menu_open
            || self.create.open
            || self.schedule_modal.is_some()
            || self.mcp_help.is_some()
            || self.date_menu.open.is_some()
            || self.focus_mode.panel_open;
        canvas(
            |_, _, _| (),
            move |_, _, _, _| {
                let inline = state.borrow();
                if let Some((_, view)) = &inline.view
                    && (covered || !inline.seen)
                {
                    hide(view);
                }
            },
        )
        .absolute()
        .into_any_element()
    }
}
