//! Attached files: how they show in a message, and picking them before sending.
use crate::app::SlackApp;
use fast_slack_core::{Action, BackendCommand, FileAttachment};
use gpui::{Context, FontWeight, ObjectFit, SharedString, div, img, prelude::*, px, rgb};
use std::path::{Path, PathBuf};

const IMAGE_W: f32 = 300.0;
const IMAGE_H: f32 = 290.0;

/// The spinner of something on its way to Slack.
pub(crate) fn sending_label() -> gpui::Div {
    const FRAMES: [&str; 8] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧"];
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    div()
        .flex()
        .gap_1()
        .text_size(px(13.0))
        .text_color(rgb(0x1D9BD1))
        .child(FRAMES[(now / 100 % 8) as usize])
        .child("Envoi…")
}

fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["png", "jpg", "jpeg", "gif", "webp", "bmp"]
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    })
}

/// How a file that is still here, on disk, is described.
fn local_file(path: &Path) -> FileAttachment {
    let text = path.to_string_lossy().into_owned();
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    FileAttachment {
        name: path
            .file_name()
            .map_or_else(|| text.clone(), |n| n.to_string_lossy().into_owned()),
        kind: if extension.is_empty() {
            "Fichier".into()
        } else {
            extension.to_uppercase()
        },
        thumb: if is_image(path) { text.clone() } else { String::new() },
        download: text,
        ..Default::default()
    }
}

const VIDEO_W: f32 = 480.0;

/// Fits a picture in the preview box without enlarging it.
fn fit(width: u32, height: u32) -> (f32, f32) {
    if width == 0 || height == 0 {
        return (IMAGE_W, 200.0);
    }
    let (w, h) = (width as f32, height as f32);
    let scale = (IMAGE_W / w).min(IMAGE_H / h).min(1.0);
    (w * scale, h * scale)
}

impl SlackApp {
    /// The files of one message, as Slack stacks them.
    pub fn file_list(
        &self,
        message_id: &str,
        files: Vec<FileAttachment>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let t = self.theme;
        let several = files.len() > 1;
        let collapsed = several && self.collapsed_files.contains(message_id);
        let header = several.then(|| {
            let id = message_id.to_string();
            let downloads: Vec<(String, String)> = files
                .iter()
                .filter(|f| f.download.starts_with("http"))
                .map(|f| (f.name.clone(), f.download.clone()))
                .collect();
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(13.0))
                .text_color(t.text_muted)
                .child(
                    div()
                        .id(SharedString::from(format!("files-fold-{message_id}")))
                        .cursor_pointer()
                        .child(format!(
                            "{} pièces jointes {}",
                            files.len(),
                            if collapsed { "▸" } else { "▾" }
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.collapsed_files.remove(&id) {
                                this.collapsed_files.insert(id.clone());
                            }
                            cx.notify();
                        })),
                )
                .when(!downloads.is_empty(), |d| {
                    d.child("|").child(
                        div()
                            .id(SharedString::from(format!("files-all-{message_id}")))
                            .cursor_pointer()
                            .hover(|s| s.text_color(t.link_blue))
                            .child("⤓ Tout télécharger")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.act(Action::DownloadFiles {
                                    files: downloads.clone(),
                                });
                                this.schedule_note = Some("Téléchargement…".into());
                                cx.notify();
                            })),
                    )
                })
        });
        let shown = if collapsed { Vec::new() } else { files };
        let pictures: Vec<FileAttachment> = shown
            .iter()
            .filter(|f| crate::viewer::is_picture(f))
            .cloned()
            .collect();
        let mut rows = Vec::new();
        for (i, file) in shown.iter().enumerate() {
            let link = file.permalink.clone();
            let group = SharedString::from(format!("file-{message_id}-{i}"));
            let view = self
                .file_view(file)
                .relative()
                .group(group.clone())
                .when(crate::viewer::is_remote(file), |d| {
                    d.child(self.file_buttons(&group, message_id, file, cx))
                })
                .id(group);
            // A picture opens in the viewer, anything else in the browser.
            rows.push(if file.is_video() && file.download.starts_with("https://") {
                let (url, opened) = (file.download.clone(), file.clone());
                view.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remember_attachment(&opened);
                        this.pending_video = Some((url.clone(), !opened.thumb.is_empty()));
                        this.act(Action::Video { url: url.clone() });
                        this.schedule_note = Some("Chargement de la vidéo…".into());
                        cx.notify();
                    }))
            } else if crate::viewer::is_picture(file) {
                let (id, file, pictures) =
                    (message_id.to_string(), file.clone(), pictures.clone());
                view.cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.remember_attachment(&file);
                        this.open_viewer(&id, &pictures, &file, window, cx);
                    }))
            } else {
                let opened = file.clone();
                view.when(link.starts_with("https://"), |d| {
                    d.cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remember_attachment(&opened);
                            cx.open_url(&link)
                        }))
                })
            });
        }
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_1p5()
            .children(header)
            .children(rows)
    }

    /// A picture when there is a preview, a card otherwise.
    fn file_view(&self, file: &FileAttachment) -> gpui::Div {
        let t = self.theme;
        if file.thumb.is_empty() {
            return self.file_card(file);
        }
        let frame = div()
            .rounded(px(8.0))
            .overflow_hidden()
            .border_1()
            .border_color(t.border);
        // A file being sent is shown from disk.
        if file.thumb.starts_with('/') {
            return frame.child(
                img(PathBuf::from(&file.thumb))
                    .max_w(px(IMAGE_W))
                    .max_h(px(IMAGE_H))
                    .rounded(px(8.0)),
            );
        }
        // Videos get a large card, for their player to fit, as in Slack.
        let (w, h) = match file.is_video() {
            true => (VIDEO_W, VIDEO_W * 9.0 / 16.0),
            false => fit(file.width, file.height),
        };
        let fill = if file.is_video() { ObjectFit::Cover } else { ObjectFit::Contain };
        let badge = file.is_video().then(|| {
            let length = match file.seconds {
                0 => String::new(),
                s => format!("  {}:{:02}", s / 60, s % 60),
            };
            div()
                .absolute()
                .left(px(10.0))
                .bottom(px(10.0))
                .px_3()
                .py_1p5()
                .rounded(px(6.0))
                .bg(gpui::rgba(0x000000B3))
                .text_size(px(16.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xFFFFFF))
                .child(format!("▶{length}"))
        });
        // The room is kept while the preview downloads, so the feed stays put.
        let frame = frame.relative();
        let player = file.is_video().then(|| self.inline_anchor(&file.download)).flatten();
        frame.w(px(w.max(80.0))).h(px(h.max(44.0))).bg(t.surface_bg).children(player).when_some(
            fast_slack_core::avatars::photo(&file.thumb),
            |d, path| {
                d.child(
                    img(path)
                        .size_full()
                        .rounded(px(8.0))
                        .object_fit(fill),
                )
            },
        )
        // After the picture, which would otherwise hide it.
        .children(badge)
    }

    fn file_card(&self, file: &FileAttachment) -> gpui::Div {
        let t = self.theme;
        div()
            .w(px(410.0))
            .max_w_full()
            .p_2p5()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(14.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .child(
                div()
                    .flex_none()
                    .size(px(45.0))
                    .rounded(px(10.0))
                    .bg(t.surface_hover)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_secondary)
                    .child(file.badge()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(file.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(file.kind.clone()),
                    ),
            )
    }

    /// Files waiting above the composer for the open conversation.
    pub fn pending_here(&self) -> Vec<PathBuf> {
        self.pending_files
            .iter()
            .filter(|(channel, _)| *channel == self.active_channel_id)
            .map(|(_, path)| path.clone())
            .collect()
    }

    /// Enter must also send when there are only files.
    pub fn sync_submit_empty(&mut self, cx: &mut Context<Self>) {
        let waiting = !self.pending_here().is_empty();
        self.composer_input
            .update(cx, |input, _| input.submit_empty = waiting);
    }

    /// Picks files in the system dialog; they are sent with the message.
    pub fn attach_file(&mut self, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Joindre".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.add_pending(&channel_id, paths);
                this.sync_submit_empty(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn add_pending(&mut self, channel_id: &str, paths: Vec<PathBuf>) {
        for path in paths {
            let entry = (channel_id.to_string(), path);
            if !self.pending_files.contains(&entry) {
                self.pending_files.push(entry);
            }
        }
    }

    pub fn pending_tray(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let t = self.theme;
        let paths = self.pending_here();
        if paths.is_empty() {
            return None;
        }
        let mut items = Vec::new();
        for (i, path) in paths.into_iter().enumerate() {
            let file = local_file(&path);
            let poster = path.with_extension("jpg");
            let preview = if file.is_video() && poster.is_file() {
                div()
                    .size(px(64.0))
                    .relative()
                    .rounded(px(8.0))
                    .overflow_hidden()
                    .child(img(poster).size_full().rounded(px(8.0)).object_fit(ObjectFit::Cover))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(20.0))
                            .text_color(rgb(0xFFFFFF))
                            .child("▶"),
                    )
            } else if file.thumb.is_empty() {
                self.file_card(&file).w(px(260.0))
            } else {
                div()
                    .size(px(64.0))
                    .rounded(px(8.0))
                    .overflow_hidden()
                    .border_1()
                    .border_color(t.border)
                    .child(
                        img(path.clone())
                            .size_full()
                            .rounded(px(8.0))
                            .object_fit(ObjectFit::Cover),
                    )
            };
            let remove = div()
                .id(("pending-remove", i))
                .size(px(18.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(t.surface_hover)
                .text_size(px(11.0))
                .text_color(t.text_primary)
                .cursor_pointer()
                .child("✕")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.pending_files.retain(|(channel, p)| {
                        *channel != this.active_channel_id || *p != path
                    });
                    this.sync_submit_empty(cx);
                    cx.notify();
                }));
            items.push(div().flex().items_start().gap_0p5().child(preview).child(remove));
        }
        Some(div().mx_5().mb_1p5().flex().flex_wrap().gap_2().children(items))
    }

    /// Sends the waiting files with `text`, showing them at once.
    pub fn send_files(&mut self, text: String, cx: &mut Context<Self>) {
        self.leave_anchor(cx);
        let channel_id = self.active_channel_id.clone();
        let paths = self.pending_here();
        self.pending_files.retain(|(channel, _)| *channel != channel_id);
        self.sync_submit_empty(cx);
        // A command is not a comment: it goes on its own.
        let comment = if text.starts_with('/') {
            self.send_channel_message(text, cx);
            String::new()
        } else {
            text
        };
        let Some(first) = paths.first() else {
            return;
        };
        let mut lines: Vec<String> = paths.iter().map(|p| local_file(p).to_line()).collect();
        if !comment.is_empty() {
            lines.insert(0, comment.clone());
        }
        let mut message = self.make_optimistic_message(&channel_id, &lines.join("\n"), None);
        message.id = format!("upload:{}", first.to_string_lossy());
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.messages.push(message);
            self.uploads += 1;
            self.tick(cx);
        }
        self.feed_scroll.scroll_to_bottom();
        self.backend.send(BackendCommand::UploadFiles {
            channel_id,
            paths,
            comment,
        });
        cx.notify();
    }

    /// Puts back what Slack did not take.
    pub fn upload_failed(
        &mut self,
        channel_id: &str,
        paths: Vec<PathBuf>,
        comment: String,
        cx: &mut Context<Self>,
    ) {
        // A voice message has its own flow and is not picked back up.
        let voice = std::env::temp_dir().join("fast-slack-voice");
        let paths = paths.into_iter().filter(|p| !p.starts_with(&voice)).collect();
        self.add_pending(channel_id, paths);
        if !comment.is_empty()
            && channel_id == self.active_channel_id
            && self.composer_input.read(cx).value().is_empty()
        {
            self.composer_input
                .update(cx, |input, cx| input.insert_str(&comment, cx));
        }
        self.sync_submit_empty(cx);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn previews_are_fitted_without_being_enlarged() {
        assert_eq!(super::fit(100, 50), (100.0, 50.0));
        assert_eq!(super::fit(600, 300), (300.0, 150.0));
        assert_eq!(super::fit(290, 580), (145.0, 290.0));
    }
}
