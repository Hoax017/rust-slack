//! Voice messages: record, listen back, send; and play the ones received.

use crate::app::SlackApp;
use fast_slack_core::{Action, AudioClip, BackendCommand, ChannelKind};
use fast_slack_huddle::recorder::Recorder;
use gpui::{Context, SharedString, Stateful, div, prelude::*, px, rgb};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

const BLUE: u32 = 0x1D9BD1;
const BARS: usize = 32;

/// A recording not sent yet.
pub struct Draft {
    pub channel_id: String,
    pub path: PathBuf,
    pub wave: Vec<u8>,
    pub seconds: f32,
}

/// The clip being played, by `afplay`, or waiting to be downloaded.
pub struct Player {
    key: String,
    child: Option<Child>,
    started: Instant,
    seconds: f32,
}

impl Drop for Player {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn start_afplay(path: &Path) -> Option<Child> {
    Command::new("/usr/bin/afplay").arg(path).spawn().ok()
}

fn clock(seconds: f32) -> String {
    let s = seconds.round() as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Vertical bars, the first `played` of them highlighted.
fn bars(wave: &[u8], played: usize, rest: u32) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(2.0))
        .h(px(30.0))
        .children(wave.iter().enumerate().map(|(i, v)| {
            div()
                .w(px(3.0))
                .h(px(4.0 + f32::from(*v) * 0.26))
                .rounded_full()
                .bg(rgb(if i < played { BLUE } else { rest }))
        }))
}

fn percent(levels: Vec<f32>) -> Vec<u8> {
    levels.iter().map(|v| (v * 100.0) as u8).collect()
}

impl SlackApp {
    /// Slack has no huddle with yourself (`cannot_huddle_here`).
    pub fn is_self_dm(&self, channel_id: &str) -> bool {
        self.channels
            .iter()
            .find(|c| c.id == channel_id)
            .is_some_and(|c| {
                c.kind == ChannelKind::Dm
                    && c.dm_peer_id(&self.current_user_id) == Some(self.current_user_id.as_str())
            })
    }

    /// First click records, the second stops and shows the preview.
    pub fn toggle_voice_message(&mut self, cx: &mut Context<Self>) {
        let result = match self.recording.take() {
            None => {
                self.voice_draft = None;
                self.player = None;
                Recorder::start().map(|recorder| {
                    self.recording = Some((self.active_channel_id.clone(), recorder));
                    self.tick(cx);
                })
            }
            Some((channel_id, recorder)) => {
                let folder = std::env::temp_dir().join("fast-slack-voice");
                // The previous message has been sent by now.
                let _ = std::fs::remove_dir_all(&folder);
                let name = chrono::Local::now()
                    .format("Message vocal %Y-%m-%d %H.%M.%S")
                    .to_string();
                let (seconds, wave) = (recorder.seconds(), percent(recorder.outline(BARS)));
                recorder.finish(&folder, &name).map(|path| {
                    self.voice_draft = Some(Draft {
                        channel_id,
                        path,
                        wave,
                        seconds,
                    });
                })
            }
        };
        if let Err(e) = result {
            self.status_error = Some(format!("Message vocal : {e:#}"));
        }
        cx.notify();
    }

    pub fn send_voice_draft(&mut self, cx: &mut Context<Self>) {
        self.leave_anchor(cx);
        if let Some(draft) = self.voice_draft.take() {
            self.player = None;
            // Shown right away, with a spinner until Slack has it.
            let local = draft.path.to_string_lossy().into_owned();
            let clip = AudioClip {
                url: local.clone(),
                seconds: draft.seconds,
                wave: draft.wave.clone(),
                name: String::new(),
            };
            let mut message =
                self.make_optimistic_message(&draft.channel_id, &clip.to_line(), None);
            message.id = format!("upload:{local}");
            if let Some(ch) = self.channels.iter_mut().find(|c| c.id == draft.channel_id) {
                ch.messages.push(message);
                self.uploads += 1;
                self.tick(cx);
            }
            if draft.channel_id == self.active_channel_id {
                self.feed_scroll.scroll_to_bottom();
            }
            self.backend.send(BackendCommand::UploadFile {
                channel_id: draft.channel_id,
                path: draft.path,
            });
            cx.notify();
        }
    }

    pub fn upload_done(&mut self, path: &Path) {
        let id = format!("upload:{}", path.to_string_lossy());
        for ch in &mut self.channels {
            let before = ch.messages.len();
            ch.messages.retain(|m| m.id != id);
            self.uploads = self.uploads.saturating_sub(before - ch.messages.len());
        }
    }

    /// Redraws while recording, playing or sending, for the animations.
    pub(crate) fn tick(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.ticking, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let going = this.update(cx, |app, cx| {
                    let ended = app.player.as_mut().is_some_and(|p| {
                        p.child
                            .as_mut()
                            .is_some_and(|c| !matches!(c.try_wait(), Ok(None)))
                    });
                    if ended {
                        app.player = None;
                    }
                    app.ticking =
                        app.recording.is_some() || app.player.is_some() || app.uploads > 0;
                    cx.notify();
                    app.ticking
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Play or stop. `path` is `None` when the clip still has to be fetched.
    fn toggle_play(
        &mut self,
        key: String,
        path: Option<PathBuf>,
        seconds: f32,
        cx: &mut Context<Self>,
    ) {
        let same = self.player.as_ref().is_some_and(|p| p.key == key);
        self.player = None;
        if !same {
            match &path {
                Some(path) => {
                    self.player = Some(Player {
                        child: start_afplay(path),
                        key,
                        started: Instant::now(),
                        seconds,
                    });
                }
                None => {
                    self.player = Some(Player {
                        child: None,
                        key: key.clone(),
                        started: Instant::now(),
                        seconds,
                    });
                    self.act(Action::Audio { url: key });
                }
            }
            self.tick(cx);
        }
        cx.notify();
    }

    pub fn clip_downloaded(&mut self, url: String, path: &Path, cx: &mut Context<Self>) {
        // Ignored if the user has moved on meanwhile.
        if let Some(player) = &mut self.player
            && player.key == url
            && player.child.is_none()
        {
            player.child = start_afplay(path);
            player.started = Instant::now();
            cx.notify();
        }
    }

    fn audio_card(
        &self,
        key: String,
        path: Option<PathBuf>,
        wave: &[u8],
        seconds: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let t = self.theme;
        let player = self.player.as_ref().filter(|p| p.key == key);
        let loading = player.is_some_and(|p| p.child.is_none());
        let elapsed = player
            .filter(|p| p.child.is_some())
            .map(|p| p.started.elapsed().as_secs_f32().min(if p.seconds > 0.0 { p.seconds } else { f32::MAX }));
        let played = elapsed.map_or(0, |e| {
            (e / seconds.max(0.1) * wave.len() as f32).ceil() as usize
        });
        let label = if loading {
            "…".to_string()
        } else {
            clock(elapsed.unwrap_or(seconds))
        };
        div()
            .id(SharedString::from(format!("audio-{key}")))
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(px(12.0))
            .border_1()
            .border_color(t.border)
            .bg(t.surface_bg)
            .child(
                div()
                    .id(SharedString::from(format!("play-{key}")))
                    .size(px(34.0))
                    .flex_none()
                    .rounded_full()
                    .bg(rgb(BLUE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .text_color(rgb(0xFFFFFF))
                    .child(if player.is_some() { "■" } else { "▶" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_play(key.clone(), path.clone(), seconds, cx);
                    })),
            )
            .child(if wave.is_empty() {
                // An attached file has no waveform: a progress bar.
                let done = elapsed.map_or(0.0, |e| (e / seconds.max(0.1)).min(1.0));
                div()
                    .w(px(160.0))
                    .h(px(4.0))
                    .rounded_full()
                    .bg(rgb(0x6B6F76))
                    .child(div().h_full().w(px(160.0 * done)).rounded_full().bg(rgb(BLUE)))
            } else {
                bars(wave, played, 0x6B6F76)
            })
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(t.text_primary)
                    .child(label),
            )
    }

    /// A voice message received, in the conversation.
    pub fn clip_card(&self, clip: AudioClip, cx: &mut Context<Self>) -> gpui::Div {
        // A clip still being sent is played from its local file.
        let local = clip.url.starts_with('/').then(|| PathBuf::from(&clip.url));
        let sending = local.is_some();
        let t = self.theme;
        let name = clip.name.clone();
        let card = div()
            .flex()
            .items_center()
            .gap_2()
            .child(self.audio_card(clip.url, local, &clip.wave, clip.seconds, cx))
            .when(sending, |d| d.child(crate::files::sending_label()));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .when(!name.is_empty(), |d| {
                d.child(div().text_size(px(12.0)).text_color(t.text_muted).child(name))
            })
            .child(card)
    }

    pub fn draft_card(&self, draft: &Draft, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let elsewhere = self
            .channels
            .iter()
            .find(|c| c.id == draft.channel_id && c.id != self.active_channel_id)
            .map(|c| format!("pour {}", c.name));
        let key = draft.path.to_string_lossy().into_owned();
        div()
            .mx_5()
            .mb_1()
            .flex()
            .items_center()
            .gap_2()
            .child(self.audio_card(
                key,
                Some(draft.path.clone()),
                &draft.wave,
                draft.seconds,
                cx,
            ))
            .child(
                div()
                    .id("voice-discard")
                    .size(px(24.0))
                    .rounded_full()
                    .bg(t.surface_hover)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(t.text_primary)
                    .child("✕")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.voice_draft = None;
                        this.player = None;
                        cx.notify();
                    })),
            )
            .children(elsewhere.map(|e| div().text_size(px(12.0)).text_color(t.text_muted).child(e)))
    }

    /// The moving waveform shown while the microphone is on.
    pub fn recording_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let (seconds, mut wave) = self.recording.as_ref().map_or_else(
            || (0.0, Vec::new()),
            |(_, r)| (r.seconds(), percent(r.levels(BARS))),
        );
        // Flat dots ahead of the first sounds.
        while wave.len() < BARS {
            wave.insert(0, 0);
        }
        div().mx_5().mb_1().flex().child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py_2()
                .rounded(px(12.0))
                .border_1()
                .border_color(t.border)
                .bg(t.surface_bg)
                .child(bars(&wave, BARS, BLUE))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(t.text_primary)
                        .child(clock(seconds)),
                )
                .child(
                    div()
                        .id("voice-cancel")
                        .size(px(24.0))
                        .rounded_full()
                        .bg(t.surface_hover)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(t.text_primary)
                        .child("✕")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.recording = None;
                            cx.notify();
                        })),
                ),
        )
    }
}
