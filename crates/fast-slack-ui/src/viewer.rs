//! What can be done with an attached file: the buttons over it, their menu, the
//! picture viewer, and the share and information dialogs.
use crate::app::SlackApp;
use crate::components::{mono_icon, user_avatar};
use crate::quick_switcher::channel_matches_query;
use crate::text_input::{SlackTextInput, TextInputEvent};
use chrono::{DateTime, Local, TimeZone};
use fast_slack_core::{Action, BackendCommand, ChannelKind, FileAttachment, SlackMessage};
use gpui::{
    AnyElement, ClipboardItem, Context, Entity, FocusHandle, Focusable, FontWeight, ImageSource,
    MouseButton, Pixels, Point, RenderImage, SharedString, Window, anchored, div, img, prelude::*,
    px, rgb, rgba,
};
use image::{DynamicImage, Frame, ImageDecoder, RgbaImage};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 4.0;
/// Odd, so that the middle step is exactly 100 %.
const ZOOM_STEPS: usize = 25;
const BAR: f32 = 56.0;

/// A file and the message it came with.
#[derive(Clone)]
pub struct FileRef {
    channel_id: String,
    message_id: String,
    file: FileAttachment,
    author_id: String,
    author_name: String,
    author_initials: String,
    author_color: u32,
    sent_at: Option<DateTime<Local>>,
}

/// The picture as it is on screen.
struct Shown {
    url: String,
    turns: u8,
    width: u32,
    height: u32,
    image: Arc<RenderImage>,
    /// A GIF that is not turned is drawn from disk, to keep it moving.
    animated: Option<PathBuf>,
}

struct Viewer {
    /// The pictures of one message.
    items: Vec<FileRef>,
    index: usize,
    zoom: f32,
    /// Quarter turns, clockwise.
    turns: u8,
    shown: Option<Shown>,
}

enum Fetch {
    Loading,
    Ready(PathBuf),
    Failed,
}

struct Share {
    target: FileRef,
    /// (conversation, its label), waiting to be confirmed.
    chosen: Option<(String, String)>,
}

pub struct FileUi {
    viewer: Option<Viewer>,
    menu: Option<(FileRef, Point<Pixels>)>,
    info: Option<FileRef>,
    share: Option<Share>,
    fetched: HashMap<String, Fetch>,
    /// The picture to copy once it has arrived.
    copy_url: Option<String>,
    focus: FocusHandle,
    restore: Option<FocusHandle>,
    share_input: Entity<SlackTextInput>,
}

impl FileUi {
    pub fn new(cx: &mut Context<SlackApp>) -> Self {
        let share_input = cx.new(|cx| SlackTextInput::new("Chercher une conversation…", false, cx));
        cx.subscribe(&share_input, |this: &mut SlackApp, _, ev: &TextInputEvent, cx| {
            // Enter never shares: only the confirmation button does.
            if matches!(ev, TextInputEvent::Escape) {
                this.files_ui.share = None;
            }
            cx.notify();
        })
        .detach();
        Self {
            viewer: None,
            menu: None,
            info: None,
            share: None,
            fetched: HashMap::new(),
            copy_url: None,
            focus: cx.focus_handle(),
            restore: None,
            share_input,
        }
    }

    fn is_open(&self) -> bool {
        self.viewer.is_some() || self.menu.is_some() || self.info.is_some() || self.share.is_some()
    }
}

/// A file already on Slack, as opposed to one being sent from disk.
pub(crate) fn is_remote(file: &FileAttachment) -> bool {
    file.download.starts_with("http")
}

/// Whether the viewer can show it.
pub(crate) fn is_picture(file: &FileAttachment) -> bool {
    is_remote(file)
        && file.name.rsplit_once('.').is_some_and(|(_, extension)| {
            ["png", "jpg", "jpeg", "gif", "webp", "bmp"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

fn web_link(file: &FileAttachment) -> Option<String> {
    file.permalink.starts_with("https://").then(|| file.permalink.clone())
}

fn clamp_zoom(zoom: f32) -> f32 {
    zoom.clamp(MIN_ZOOM, MAX_ZOOM)
}

/// The zoom of one step of the slider; the scale is logarithmic.
fn zoom_at(step: usize) -> f32 {
    let t = step.min(ZOOM_STEPS - 1) as f32 / (ZOOM_STEPS - 1) as f32;
    clamp_zoom(MIN_ZOOM * (MAX_ZOOM / MIN_ZOOM).powf(t))
}

/// The neighbour of picture `index`, stopping at both ends.
fn neighbour(index: usize, len: usize, forward: bool) -> usize {
    if forward {
        (index + 1).min(len.saturating_sub(1))
    } else {
        index.saturating_sub(1)
    }
}

/// The size at 100 %: fitted in the stage, never enlarged.
fn fitted(width: u32, height: u32, stage_w: f32, stage_h: f32) -> (f32, f32) {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (stage_w / w).min(stage_h / h).min(1.0);
    (w * scale, h * scale)
}

fn turned(picture: DynamicImage, turns: u8) -> RgbaImage {
    match turns % 4 {
        1 => picture.rotate90(),
        2 => picture.rotate180(),
        3 => picture.rotate270(),
        _ => picture,
    }
    .into_rgba8()
}

/// Decodes a picture the way up its camera meant it.
fn open_picture(path: &Path) -> Option<DynamicImage> {
    let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
    Some(picture)
}

/// Decodes and turns a picture, in the channel order GPUI draws.
fn render_pixels(path: &Path, turns: u8) -> Option<RgbaImage> {
    let mut pixels = turned(open_picture(path)?, turns);
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(pixels)
}

fn png_bytes(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    open_picture(path)?.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}

fn relative_date(sent: DateTime<Local>, now: DateTime<Local>) -> String {
    let time = sent.format("%H:%M");
    match (now.date_naive() - sent.date_naive()).num_days() {
        ..=0 => format!("Aujourd’hui à {time}"),
        1 => format!("Hier à {time}"),
        days @ 2..=6 => format!("Il y a {days} jours"),
        _ => sent.format("%d/%m/%Y").to_string(),
    }
}

fn size_label(bytes: u64) -> String {
    let tenth = |unit: f64| format!("{:.1}", bytes as f64 / unit).replace('.', ",");
    match bytes {
        0 => "Inconnue".into(),
        1..1_000 => format!("{bytes} o"),
        1_000..1_000_000 => format!("{} Ko", (bytes + 500) / 1_000),
        1_000_000..1_000_000_000 => format!("{} Mo", tenth(1e6)),
        _ => format!("{} Go", tenth(1e9)),
    }
}

/// The time of a message: its ISO date, or else its Slack timestamp.
fn sent_at(message: &SlackMessage) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(&message.timestamp_iso)
        .ok()
        .map(|d| d.with_timezone(&Local))
        .or_else(|| {
            let seconds = message.id.split('.').next()?.parse().ok()?;
            Local.timestamp_opt(seconds, 0).single()
        })
}

/// A dark button with a text glyph.
fn glyph_button(id: &'static str, glyph: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(30.0))
        .flex_none()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(16.0))
        .text_color(rgb(0xFFFFFF))
        .hover(|s| s.bg(rgba(0xFFFFFF26)))
        .child(glyph)
}

impl SlackApp {
    fn file_ref(&self, message_id: &str, file: FileAttachment) -> Option<FileRef> {
        let channel = self.active_channel()?;
        let message = channel
            .messages
            .iter()
            .chain(channel.threads.values().flatten())
            .find(|m| m.id == message_id)?;
        Some(FileRef {
            channel_id: channel.id.clone(),
            message_id: message.id.clone(),
            file,
            author_id: message.user_id.clone(),
            author_name: message.author_name.clone(),
            author_initials: message.author_initials.clone(),
            author_color: message.author_color,
            sent_at: sent_at(message),
        })
    }

    /// Keeps the keyboard on whatever is on top, and gives it back after.
    fn files_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.files_ui.is_open() {
            let previous = self.files_ui.restore.take();
            window.focus(previous.as_ref().unwrap_or(&self.focus_handle));
        } else {
            if self.files_ui.restore.is_none() {
                self.files_ui.restore = window.focused(cx);
            }
            let searching = self
                .files_ui
                .share
                .as_ref()
                .is_some_and(|s| s.chosen.is_none());
            if searching && self.files_ui.menu.is_none() {
                let input = self.files_ui.share_input.read(cx).focus_handle(cx);
                window.focus(&input);
            } else {
                window.focus(&self.files_ui.focus);
            }
        }
        cx.notify();
    }

    /// The two buttons shown when the pointer is over a file.
    pub(crate) fn file_buttons(
        &self,
        group: &SharedString,
        message_id: &str,
        file: &FileAttachment,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let t = self.theme;
        let button = |name: &str| {
            div()
                .id(SharedString::from(format!("{group}-{name}")))
                .size(px(28.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .cursor_pointer()
                .text_size(px(15.0))
                .text_color(t.text_primary)
                .hover(|s| s.bg(t.surface_hover))
        };
        let download = (file.name.clone(), file.download.clone());
        let (id, file) = (message_id.to_string(), file.clone());
        div()
            .absolute()
            .top(px(6.0))
            .right(px(6.0))
            .flex()
            .gap_0p5()
            .p_0p5()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .invisible()
            .group_hover(group.clone(), |s| s.visible())
            .child(button("download").child("⤓").on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.download_file(download.clone(), cx);
                },
            )))
            .child(
                button("more")
                    .child(mono_icon("icons/more-vert.svg", 16.0, t.text_primary))
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        cx.stop_propagation();
                        if let Some(target) = this.file_ref(&id, file.clone()) {
                            this.files_ui.menu = Some((target, event.position()));
                            this.files_focus(window, cx);
                        }
                    })),
            )
    }

    /// The viewer covers the feed, where errors are shown.
    pub(crate) fn files_error(&mut self, error: &str) {
        if self.files_ui.viewer.is_some() {
            self.schedule_note = Some(error.to_string());
        }
    }

    fn download_file(&mut self,file: (String, String), cx: &mut Context<Self>) {
        self.act(Action::DownloadFiles { files: vec![file] });
        self.schedule_note = Some("Téléchargement…".into());
        cx.notify();
    }

    /// Opens the viewer on `file`, among the pictures of its message.
    pub(crate) fn open_viewer(
        &mut self,
        message_id: &str,
        pictures: &[FileAttachment],
        file: &FileAttachment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items: Vec<FileRef> = pictures
            .iter()
            .filter_map(|f| self.file_ref(message_id, f.clone()))
            .collect();
        let Some(index) = items.iter().position(|i| i.file == *file) else {
            return;
        };
        // What failed before is worth another try.
        self.files_ui.fetched.retain(|_, f| !matches!(f, Fetch::Failed));
        self.schedule_note = None;
        self.files_ui.viewer = Some(Viewer {
            items,
            index,
            zoom: 1.0,
            turns: 0,
            shown: None,
        });
        self.files_focus(window, cx);
        self.load_picture(cx);
    }

    fn fetch_picture(&mut self, url: &str) {
        if matches!(self.files_ui.fetched.get(url), None | Some(Fetch::Failed)) {
            self.files_ui.fetched.insert(url.to_string(), Fetch::Loading);
            self.act(Action::Image { url: url.to_string() });
        }
    }

    pub(crate) fn picture_ready(
        &mut self,
        url: String,
        path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.files_ui.copy_url.as_deref() == Some(url.as_str()) {
            self.files_ui.copy_url = None;
            match &path {
                Some(path) => self.copy_picture(path.clone(), cx),
                None => self.schedule_note = Some("Copie de l’image impossible".into()),
            }
        }
        let state = path.map_or(Fetch::Failed, Fetch::Ready);
        self.files_ui.fetched.insert(url.clone(), state);
        // Only the awaited picture: a failure must not be asked for again.
        let wanted = self
            .files_ui
            .viewer
            .as_ref()
            .is_some_and(|v| v.items[v.index].file.download == url);
        if wanted && matches!(self.files_ui.fetched.get(&url), Some(Fetch::Ready(_))) {
            self.load_picture(cx);
        }
        cx.notify();
    }

    /// Makes what the viewer shows match its picture and its rotation,
    /// decoding away from the interface thread.
    fn load_picture(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = &self.files_ui.viewer else {
            return;
        };
        let (url, turns) = (viewer.items[viewer.index].file.download.clone(), viewer.turns);
        if viewer.shown.as_ref().is_some_and(|s| s.url == url && s.turns == turns) {
            return;
        }
        let path = match self.files_ui.fetched.get(&url) {
            Some(Fetch::Ready(path)) => path.clone(),
            _ => return self.fetch_picture(&url),
        };
        cx.spawn(async move |this, cx| {
            let source = path.clone();
            let pixels = cx
                .background_executor()
                .spawn(async move { render_pixels(&source, turns) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(viewer) = &mut this.files_ui.viewer else {
                    return;
                };
                // The viewer may have moved on meanwhile.
                if viewer.items[viewer.index].file.download != url || viewer.turns != turns {
                    return;
                }
                let Some(pixels) = pixels else {
                    this.files_ui.fetched.insert(url, Fetch::Failed);
                    cx.notify();
                    return;
                };
                let (width, height) = pixels.dimensions();
                let gif = turns == 0 && url.to_ascii_lowercase().ends_with(".gif");
                let old = viewer.shown.replace(Shown {
                    url,
                    turns,
                    width,
                    height,
                    image: Arc::new(RenderImage::new(vec![Frame::new(pixels)])),
                    animated: gif.then_some(path),
                });
                if let Some(old) = old {
                    cx.drop_image(old.image, None);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_picture(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let bytes = cx
                .background_executor()
                .spawn(async move { png_bytes(&path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.schedule_note = Some(match bytes {
                    Some(bytes) => {
                        let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes);
                        cx.write_to_clipboard(ClipboardItem::new_image(&image));
                        "Image copiée".into()
                    }
                    None => "Copie de l’image impossible".into(),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(shown) = self.files_ui.viewer.take().and_then(|v| v.shown) {
            cx.drop_image(shown.image, Some(window));
        }
        self.files_focus(window, cx);
    }

    /// Closes what is on top.
    fn close_top(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ui = &mut self.files_ui;
        if ui.menu.take().is_some() || ui.info.take().is_some() || ui.share.take().is_some() {
            self.files_focus(window, cx);
        } else {
            self.close_viewer(window, cx);
        }
    }

    fn step_viewer(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.files_ui.viewer else {
            return;
        };
        let index = neighbour(viewer.index, viewer.items.len(), forward);
        if index == viewer.index {
            return;
        }
        viewer.index = index;
        viewer.zoom = 1.0;
        viewer.turns = 0;
        self.load_picture(cx);
        cx.notify();
    }

    fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        if let Some(viewer) = &mut self.files_ui.viewer {
            viewer.zoom = clamp_zoom(zoom);
            cx.notify();
        }
    }

    /// The keys of the overlays. `true` when the key stops here.
    pub(crate) fn files_key(
        &mut self,
        key: &str,
        command: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.files_ui.is_open() {
            return false;
        }
        if command {
            // Nothing opens or changes underneath.
            return matches!(key, "k" | "1" | "2" | "[" | "]");
        }
        match key {
            "escape" => self.close_top(window, cx),
            "left" | "right"
                if self.files_ui.menu.is_none()
                    && self.files_ui.info.is_none()
                    && self.files_ui.share.is_none() =>
            {
                self.step_viewer(key == "right", cx);
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn file_overlays(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Deferred> {
        let ui = &self.files_ui;
        ui.is_open().then(|| {
            gpui::deferred(
                div()
                    .track_focus(&ui.focus)
                    // Before the search field, which would keep the key and
                    // leave the focus on a field that is gone.
                    .capture_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                        if e.keystroke.key == "escape" {
                            cx.stop_propagation();
                            this.close_top(window, cx);
                        }
                    }))
                    .absolute()
                    .inset_0()
                    .children(ui.viewer.as_ref().map(|v| self.viewer_view(v, window, cx)))
                    .children(ui.share.as_ref().map(|s| self.share_dialog(s, cx)))
                    .children(ui.info.as_ref().map(|i| self.info_dialog(i, cx)))
                    .children(ui.menu.as_ref().map(|(f, at)| self.file_menu(f, *at, cx))),
            )
        })
    }

    fn viewer_view(
        &self,
        viewer: &Viewer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let item = &viewer.items[viewer.index];
        let size = window.viewport_size();
        let (stage_w, stage_h) = (
            f32::from(size.width).max(100.0),
            (f32::from(size.height) - 2.0 * BAR).max(100.0),
        );
        let when = item
            .sent_at
            .map_or_else(String::new, |d| relative_date(d, Local::now()));

        let header = div()
            .h(px(BAR))
            .flex_none()
            // Clear of the window's traffic lights.
            .pl(px(86.0))
            .pr_3()
            .flex()
            .items_center()
            .gap_2()
            .child(user_avatar(
                &item.author_id,
                item.author_initials.clone(),
                item.author_color,
                32.0,
                6.0,
                12.0,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .text_color(rgb(0xFFFFFF))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::BOLD)
                            .child(item.author_name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(rgba(0xFFFFFFAA))
                            .child(format!("{when} – {}", item.file.name)),
                    ),
            )
            .child(
                glyph_button("viewer-close", "✕")
                    .on_click(cx.listener(|this, _, window, cx| this.close_viewer(window, cx))),
            );

        let url = &item.file.download;
        let shown = viewer.shown.as_ref().filter(|s| s.url == *url);
        let message = |text: &'static str| {
            div()
                .w(px(stage_w))
                .h(px(stage_h))
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgba(0xFFFFFFAA))
                .child(text)
                .into_any_element()
        };
        let picture = match (shown, self.files_ui.fetched.get(url)) {
            (_, Some(Fetch::Failed)) => message("Image indisponible"),
            (None, _) => message("Chargement…"),
            (Some(shown), _) => {
                let (w, h) = fitted(shown.width, shown.height, stage_w - 96.0, stage_h - 16.0);
                let (w, h) = (w * viewer.zoom, h * viewer.zoom);
                let source: ImageSource = match &shown.animated {
                    Some(path) => path.clone().into(),
                    None => shown.image.clone().into(),
                };
                // At least the stage, so a small picture is centred and a
                // large one can be scrolled to its edges.
                div()
                    .flex_none()
                    .w(px(w.max(stage_w)))
                    .h(px(h.max(stage_h)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .id("viewer-picture")
                            .flex_none()
                            .w(px(w))
                            .h(px(h))
                            .on_click(|_, _, cx| cx.stop_propagation())
                            .child(img(source).id("viewer-image").size_full()),
                    )
                    .into_any_element()
            }
        };
        let stage = div()
            .id("viewer-stage")
            .flex_none()
            .w(px(stage_w))
            .h(px(stage_h))
            .overflow_scroll()
            .on_click(cx.listener(|this, _, window, cx| this.close_viewer(window, cx)))
            .child(picture);

        let step = |name: &'static str, glyph: &'static str, forward: bool| {
            glyph_button(name, glyph)
                .bg(rgba(0x000000AA))
                .absolute()
                .top(px(BAR + stage_h / 2.0 - 15.0))
                // The stage underneath closes the viewer on a click.
                .occlude()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.step_viewer(forward, cx);
                }))
        };
        let previous = (viewer.index > 0).then(|| step("viewer-previous", "‹", false).left(px(8.0)));
        let next = (viewer.index + 1 < viewer.items.len())
            .then(|| step("viewer-next", "›", true).right(px(8.0)));

        let zoom = viewer.zoom;
        let slider = div().flex().items_center().children((0..ZOOM_STEPS).map(|i| {
            div()
                .id(("viewer-zoom", i))
                .w(px(5.0))
                .h(px(24.0))
                .flex()
                .items_center()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.set_zoom(zoom_at(i), cx)),
                )
                .on_mouse_move(cx.listener(move |this, e: &gpui::MouseMoveEvent, _, cx| {
                    if e.dragging() {
                        this.set_zoom(zoom_at(i), cx);
                    }
                }))
                .child(div().w_full().h(px(4.0)).bg(if zoom_at(i) <= zoom * 1.001 {
                    rgba(0xFFFFFFFF)
                } else {
                    rgba(0xFFFFFF44)
                }))
        }));

        let download = (item.file.name.clone(), item.file.download.clone());
        let target = item.clone();
        let footer = div()
            .h(px(BAR))
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .child(glyph_button("viewer-rotate", "⟳").on_click(cx.listener(|this, _, _, cx| {
                if let Some(viewer) = &mut this.files_ui.viewer {
                    viewer.turns = (viewer.turns + 1) % 4;
                    this.load_picture(cx);
                    cx.notify();
                }
            })))
            .child(
                glyph_button("viewer-zoom-out", "−")
                    .on_click(cx.listener(move |this, _, _, cx| this.set_zoom(zoom / 1.25, cx))),
            )
            .child(slider)
            .child(
                glyph_button("viewer-zoom-in", "+")
                    .on_click(cx.listener(move |this, _, _, cx| this.set_zoom(zoom * 1.25, cx))),
            )
            .child(
                div()
                    .w(px(46.0))
                    .text_size(px(12.0))
                    .text_color(rgba(0xFFFFFFAA))
                    .child(format!("{:.0} %", zoom * 100.0)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(rgba(0xFFFFFFAA))
                    .child(self.schedule_note.clone().unwrap_or_default()),
            )
            .child(glyph_button("viewer-download", "⤓").on_click(cx.listener(
                move |this, _, _, cx| this.download_file(download.clone(), cx),
            )))
            .children(web_link(&item.file).map(|link| {
                glyph_button("viewer-open", "↗")
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&link)))
            }))
            .child(glyph_button("viewer-more", "⋯").on_click(cx.listener(
                move |this, event: &gpui::ClickEvent, window, cx| {
                    this.files_ui.menu = Some((target.clone(), event.position()));
                    this.files_focus(window, cx);
                },
            )));

        div()
            .id("viewer")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x000000E6))
            .flex()
            .flex_col()
            .child(header)
            .child(stage)
            .child(footer)
            .children(previous)
            .children(next)
            .into_any_element()
    }

    fn file_menu(&self, target: &FileRef, at: Point<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let row = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .child(label)
        };
        let separator = || div().my_1().h(px(1.0)).bg(t.border);
        let link = web_link(&target.file);
        let save = (target.channel_id.clone(), target.message_id.clone());
        let reveal = (target.file.name.clone(), target.file.download.clone());
        let picture = is_picture(&target.file).then(|| target.file.download.clone());
        let (to_share, to_describe) = (target.clone(), target.clone());

        let menu = div()
            .id("file-menu")
            .occlude()
            .w(px(280.0))
            .py_1()
            .flex()
            .flex_col()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .text_size(px(14.0))
            .text_color(t.text_primary)
            // A press inside must not reach the layer that closes the menu.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                row("menu-save", "Ajouter aux éléments enregistrés").on_click(cx.listener(
                    move |this, _, window, cx| {
                        let (channel_id, message_id) = save.clone();
                        this.act(Action::Save {
                            channel_id,
                            message_id,
                        });
                        this.close_top(window, cx);
                    },
                )),
            )
            .when(link.is_some(), |d| {
                d.child(row("menu-share", "Partager le fichier…").on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.files_ui.menu = None;
                        this.files_ui
                            .share_input
                            .update(cx, |input, cx| input.clear(cx));
                        this.files_ui.share = Some(Share {
                            target: to_share.clone(),
                            chosen: None,
                        });
                        this.files_focus(window, cx);
                    },
                )))
            })
            .when_some(link.clone(), |d, link| {
                d.child(row("menu-link", "Copier le lien").on_click(cx.listener(
                    move |this, _, window, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                        this.schedule_note = Some("Lien copié".into());
                        this.close_top(window, cx);
                    },
                )))
            })
            .when_some(picture, |d, url| {
                d.child(row("menu-copy", "Copier l’image").on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.close_top(window, cx);
                        match this.files_ui.fetched.get(&url) {
                            Some(Fetch::Ready(path)) => {
                                let path = path.clone();
                                this.copy_picture(path, cx);
                            }
                            _ => {
                                this.files_ui.copy_url = Some(url.clone());
                                this.schedule_note = Some("Copie de l’image…".into());
                                this.fetch_picture(&url);
                            }
                        }
                    },
                )))
            })
            .child(separator())
            .child(
                div()
                    .px_3()
                    .py_0p5()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .child("Ouvrir dans"),
            )
            .when_some(link, |d, link| {
                d.child(row("menu-browser", "Navigateur").on_click(cx.listener(
                    move |this, _, window, cx| {
                        cx.open_url(&link);
                        this.close_top(window, cx);
                    },
                )))
            })
            .child(row("menu-finder", "Finder (après téléchargement)").on_click(cx.listener(
                move |this, _, window, cx| {
                    let (name, url) = reveal.clone();
                    this.act(Action::RevealDownload { name, url });
                    this.schedule_note = Some("Téléchargement…".into());
                    this.close_top(window, cx);
                },
            )))
            .child(separator())
            .child(row("menu-info", "Consulter les informations").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.files_ui.menu = None;
                    this.files_ui.info = Some(to_describe.clone());
                    this.files_focus(window, cx);
                },
            )));

        div()
            .id("file-menu-layer")
            .occlude()
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_top(window, cx)),
            )
            .child(
                anchored()
                    .position(at)
                    .snap_to_window_with_margin(px(8.0))
                    .child(menu),
            )
            .into_any_element()
    }

    /// The dimmed layer and the box of a dialog.
    fn dialog(&self, id: &'static str, body: gpui::Div, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        div()
            .id(id)
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(96.0))
            .on_click(cx.listener(|this, _, window, cx| this.close_top(window, cx)))
            .child(
                body.id("file-dialog")
                    .w(px(480.0))
                    .max_w_full()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .rounded(px(10.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .text_size(px(14.0))
                    .text_color(t.text_primary)
                    .on_click(|_, _, cx| cx.stop_propagation()),
            )
            .into_any_element()
    }

    fn info_dialog(&self, target: &FileRef, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let date = target.sent_at.map_or_else(
            || "Inconnue".into(),
            |d| d.format("%d/%m/%Y à %H:%M").to_string(),
        );
        let rows = [
            ("Nom", target.file.name.clone()),
            ("Type", target.file.kind.clone()),
            ("Taille", size_label(target.file.size)),
            ("Auteur", target.author_name.clone()),
            ("Date", date),
        ];
        let body = div()
            .child(div().font_weight(FontWeight::BOLD).child("Informations"))
            .children(rows.map(|(label, value)| {
                div()
                    .flex()
                    .gap_3()
                    .child(div().w(px(70.0)).flex_none().text_color(t.text_muted).child(label))
                    .child(div().flex_1().min_w_0().child(value))
            }));
        self.dialog("file-info", body, cx)
    }

    fn share_dialog(&self, share: &Share, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let name = &share.target.file.name;
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .rounded(px(6.0))
                .border_1()
                .border_color(t.border)
                .cursor_pointer()
                .child(label)
        };
        let body = match &share.chosen {
            Some((channel_id, label)) => {
                let (channel_id, label) = (channel_id.clone(), label.clone());
                let link = share.target.file.permalink.clone();
                div()
                    .child(format!("Partager « {name} » dans {label} ?"))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child("Le lien du fichier sera envoyé en votre nom."),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(button("share-cancel", "Annuler").on_click(cx.listener(
                                |this, _, window, cx| this.close_top(window, cx),
                            )))
                            .child(
                                button("share-confirm", "Partager")
                                    .bg(t.send_green)
                                    .text_color(rgb(0xFFFFFF))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        // The dialog goes first: one click, one message.
                                        if this.files_ui.share.take().is_none() {
                                            return;
                                        }
                                        this.backend.send(BackendCommand::SendMessage {
                                            channel_id: channel_id.clone(),
                                            text: link.clone(),
                                            parent_id: None,
                                        });
                                        this.schedule_note =
                                            Some(format!("Envoi du lien dans {label}…"));
                                        this.files_focus(window, cx);
                                    })),
                            ),
                    )
            }
            None => {
                let query = self.files_ui.share_input.read(cx).value().trim().to_lowercase();
                let rows: Vec<_> = self
                    .channels
                    .iter()
                    .filter(|c| channel_matches_query(c, &query))
                    .take(50)
                    .map(|c| {
                        let label = match c.kind {
                            ChannelKind::Public => format!("#{}", c.name),
                            ChannelKind::Private => format!("🔒 {}", c.name),
                            ChannelKind::Dm => c.name.clone(),
                        };
                        let chosen = (c.id.clone(), label.clone());
                        div()
                            .id(SharedString::from(format!("share-to-{}", c.id)))
                            .flex_none()
                            .px_2()
                            .py_1()
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .child(label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(share) = &mut this.files_ui.share {
                                    share.chosen = Some(chosen.clone());
                                    this.files_focus(window, cx);
                                }
                            }))
                    })
                    .collect();
                div()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(format!("Partager « {name} »")),
                    )
                    .child(self.files_ui.share_input.clone())
                    .child(
                        div()
                            .id("share-list")
                            .max_h(px(280.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .children(rows),
                    )
            }
        };
        self.dialog("file-share", body, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, download: &str) -> FileAttachment {
        FileAttachment {
            name: name.into(),
            download: download.into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_remote_pictures_open_the_viewer() {
        let url = "https://files.slack.com/x";
        assert!(is_picture(&file("a.PNG", url)));
        assert!(!is_picture(&file("a.pdf", url)));
        assert!(!is_picture(&file("a.png", "/tmp/a.png")));
    }

    #[test]
    fn zoom_stays_in_range_with_100_percent_in_the_middle() {
        assert_eq!(clamp_zoom(9.0), MAX_ZOOM);
        assert_eq!(clamp_zoom(0.0), MIN_ZOOM);
        assert!((zoom_at(0) - MIN_ZOOM).abs() < 1e-4);
        assert!((zoom_at(ZOOM_STEPS / 2) - 1.0).abs() < 1e-4);
        assert!((zoom_at(99) - MAX_ZOOM).abs() < 1e-3);
    }

    #[test]
    fn arrows_stop_at_both_ends() {
        assert_eq!(neighbour(0, 3, false), 0);
        assert_eq!(neighbour(0, 3, true), 1);
        assert_eq!(neighbour(2, 3, true), 2);
    }

    #[test]
    fn a_quarter_turn_swaps_the_sides_and_goes_clockwise() {
        let mut picture = RgbaImage::new(2, 1);
        picture.put_pixel(0, 0, image::Rgba([1, 0, 0, 255]));
        let out = turned(DynamicImage::ImageRgba8(picture), 1);
        assert_eq!(out.dimensions(), (1, 2));
        assert_eq!(out.get_pixel(0, 0).0, [1, 0, 0, 255]);
    }

    #[test]
    fn dates_and_sizes_read_in_french() {
        let at = |d, h| Local.with_ymd_and_hms(2026, 3, d, h, 5, 0).unwrap();
        assert_eq!(relative_date(at(10, 9), at(10, 20)), "Aujourd’hui à 09:05");
        assert_eq!(relative_date(at(9, 23), at(10, 1)), "Hier à 23:05");
        assert_eq!(relative_date(at(7, 9), at(10, 9)), "Il y a 3 jours");
        assert_eq!(relative_date(at(1, 9), at(10, 9)), "01/03/2026");
        assert_eq!(size_label(0), "Inconnue");
        assert_eq!(size_label(44_200), "44 Ko");
        assert_eq!(size_label(1_250_000), "1,2 Mo");
    }

    #[test]
    fn the_size_is_kept_and_older_lines_still_read() {
        let mut full = file("a.png", "https://files.slack.com/a.png");
        full.size = 12;
        assert_eq!(FileAttachment::from_line(&full.to_line()), Some(full.clone()));
        let line = full.to_line();
        // Before the size and the length were written.
        let mut parts = line.rsplitn(3, '\u{1F}');
        let old = parts.nth(2).unwrap();
        assert_eq!(FileAttachment::from_line(old).map(|f| f.size), Some(0));
    }
}
