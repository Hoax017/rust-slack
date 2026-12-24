//! "Fichiers" beside a conversation: search, filters, previews and cards.
use crate::app::SlackApp;
use crate::components::mono_icon;
use crate::files_view::{date_label, type_color};
use crate::text_input::{SlackTextInput, TextInputEvent};
use chrono::{DateTime, Local};
use fast_slack_core::Action;
use fast_slack_core::file_hub::{FilesRequest, HubFile};
use gpui::{
    AnyElement, Context, Entity, FontWeight, ObjectFit, div, img, prelude::*, px, rgb,
};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Filter {
    #[default]
    All,
    Files,
    Media,
    Links,
}

#[derive(Default)]
pub struct ConvFiles {
    pub channel_id: String,
    /// `None` while Slack is asked.
    pub files: Option<Result<Vec<HubFile>, String>>,
    filter: Filter,
    input: Option<Entity<SlackTextInput>>,
}

fn is_media(f: &HubFile) -> bool {
    matches!(
        f.filetype.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "mp4" | "mov" | "webm"
    )
}

fn is_audio(f: &HubFile) -> bool {
    matches!(f.filetype.as_str(), "m4a" | "mp3" | "wav" | "aac" | "ogg")
}

/// Links written in a message, as (label, address).
fn links_in(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find("http") {
        let start = from + found;
        let rest = &text[start..];
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, ')' | '>' | '|' | '`'))
            .unwrap_or(rest.len());
        let url = rest[..end].trim_end_matches([',', '.', ';', ':']);
        from = start + end.max(4);
        if !(url.starts_with("https://") || url.starts_with("http://"))
            || url.starts_with("https://files.slack.com/")
        {
            continue;
        }
        let label = text[..start]
            .strip_suffix("](")
            .and_then(|before| before.rsplit_once('['))
            .map_or(url, |(_, label)| label);
        out.push((label.to_string(), url.to_string()));
    }
    out
}

impl SlackApp {
    pub fn load_conversation_files(&mut self, cx: &mut Context<Self>) {
        if self.conv_files.input.is_none() {
            let input = cx.new(|cx| SlackTextInput::new("Rechercher", false, cx));
            cx.subscribe(&input, |_, _, _: &TextInputEvent, cx| cx.notify())
                .detach();
            self.conv_files.input = Some(input);
        }
        let t = self.theme;
        if let Some(input) = &self.conv_files.input {
            input.update(cx, |i, cx| {
                i.set_colors(t.text_primary, t.text_muted, t.link_blue, cx)
            });
        }
        let channel_id = self.active_channel_id.clone();
        self.conv_files.channel_id = channel_id.clone();
        self.conv_files.files = None;
        self.conv_files.filter = Filter::All;
        self.act(Action::Files(FilesRequest::Conversation { channel_id }));
    }

    pub fn conversation_files(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let state = &self.conv_files;
        let filter = state.filter;
        let query = state
            .input
            .as_ref()
            .map_or_else(String::new, |i| i.read(cx).value().trim().to_lowercase());
        let wanted = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);
        let note = |text: String| {
            div()
                .py_2()
                .text_size(px(13.0))
                .text_color(t.text_muted)
                .child(text)
        };
        let chips = [
            (Filter::All, "Tous"),
            (Filter::Files, "Fichiers"),
            (Filter::Media, "Médias"),
            (Filter::Links, "Liens"),
        ]
        .map(|(value, label)| {
            let on = filter == value;
            div()
                .id(label)
                .px_3()
                .py_1()
                .rounded(px(6.0))
                .border_1()
                .border_color(if on { t.link_blue } else { t.border })
                .when(on, |d| d.bg(t.link_blue).text_color(rgb(0xFFFFFF)))
                .cursor_pointer()
                .text_size(px(13.0))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.conv_files.filter = value;
                    cx.notify();
                }))
        });

        let all: Vec<HubFile> = match &state.files {
            Some(Ok(files)) => files.iter().filter(|f| wanted(&f.name)).cloned().collect(),
            _ => Vec::new(),
        };
        let mut body: Vec<AnyElement> = Vec::new();
        match &state.files {
            None => body.push(note("Chargement…".into()).into_any_element()),
            Some(Err(e)) => body.push(note(format!("Fichiers : {e}")).into_any_element()),
            Some(Ok(_)) => {}
        }

        // Pictures, as tiles.
        let pictures: Vec<&HubFile> = all.iter().filter(|f| is_media(f)).collect();
        if matches!(filter, Filter::All | Filter::Media) && !pictures.is_empty() {
            let shown = if filter == Filter::All { 4 } else { pictures.len() };
            let tiles = pictures.iter().take(shown).enumerate().map(|(i, file)| {
                let open = (*file).clone();
                let tile = div()
                    .id(("conv-picture", i))
                    .size(px(176.0))
                    .rounded(px(8.0))
                    .overflow_hidden()
                    .border_1()
                    .border_color(t.border)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.open_file(open.clone(), cx)));
                match fast_slack_core::avatars::photo(&file.thumb) {
                    Some(path) => tile.child(img(path).size_full().object_fit(ObjectFit::Cover)),
                    None => tile.p_2().text_size(px(12.0)).child(file.name.clone()),
                }
            });
            body.push(
                div()
                    .flex()
                    .justify_between()
                    .text_size(px(13.0))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child("Photos et vidéos"),
                    )
                    .when(filter == Filter::All, |d| {
                        d.child(
                            div()
                                .id("conv-all-pictures")
                                .text_color(t.link_blue)
                                .cursor_pointer()
                                .child("Tout afficher")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.conv_files.filter = Filter::Media;
                                    cx.notify();
                                })),
                        )
                    })
                    .into_any_element(),
            );
            body.push(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(tiles)
                    .into_any_element(),
            );
        }

        let card = |id: (&'static str, usize), icon: gpui::Div, title: String, detail: String| {
            div()
                .id(id)
                .flex_none()
                .p_2()
                .flex()
                .items_center()
                .gap_3()
                .rounded(px(8.0))
                .border_1()
                .border_color(t.border)
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .child(icon)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::BOLD)
                                .child(title),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.0))
                                .text_color(t.text_muted)
                                .child(detail),
                        ),
                )
        };
        let square = |color: u32| {
            div()
                .flex_none()
                .size(px(40.0))
                .rounded(px(8.0))
                .bg(rgb(color))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xFFFFFF))
        };

        if matches!(filter, Filter::All | Filter::Files) {
            let today = Local::now().date_naive();
            for (i, file) in all.iter().filter(|f| !is_media(f)).enumerate() {
                let author = self
                    .users
                    .get(&file.user)
                    .map_or("quelqu'un", |u| u.name.as_str());
                let day = DateTime::from_timestamp(file.created, 0)
                    .map(|d| date_label(d.with_timezone(&Local).date_naive(), today))
                    .unwrap_or_default();
                let icon = if is_audio(file) {
                    square(0x1D9BD1).child("🔊")
                } else if file.is_canvas() {
                    square(type_color(file))
                        .child(mono_icon("icons/canvas.svg", 18.0, rgb(0xFFFFFF)))
                } else {
                    square(type_color(file)).child(
                        file.filetype
                            .chars()
                            .take(4)
                            .collect::<String>()
                            .to_uppercase(),
                    )
                };
                let title = if file.name.starts_with("audio_message") {
                    "Clip audio".to_string()
                } else {
                    file.name.clone()
                };
                let open = file.clone();
                body.push(
                    card(
                        ("conv-file", i),
                        icon,
                        title,
                        format!("Partagé par {author} · {day}"),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.open_file(open.clone(), cx)))
                    .into_any_element(),
                );
            }
        }

        if matches!(filter, Filter::All | Filter::Links) {
            // Only those of the messages loaded here.
            let mut seen = std::collections::HashSet::new();
            let links: Vec<(String, String)> = self
                .active_channel()
                .into_iter()
                .flat_map(|c| c.messages.iter().rev())
                .flat_map(|m| links_in(&m.text))
                .filter(|(label, url)| (wanted(label) || wanted(url)) && seen.insert(url.clone()))
                .take(50)
                .collect();
            for (i, (label, url)) in links.into_iter().enumerate() {
                let host = url.split('/').nth(2).unwrap_or("").to_string();
                let icon = square(0x5B5F66).child(mono_icon("icons/link.svg", 18.0, rgb(0xFFFFFF)));
                body.push(
                    card(("conv-link", i), icon, label, host)
                        .on_click(move |_, _, cx| cx.open_url(&url))
                        .into_any_element(),
                );
            }
        }
        if body.is_empty() {
            body.push(note("Rien ici".into()).into_any_element());
        }

        div()
            .id("conv-files")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(t.border)
                    .child(mono_icon("icons/search.svg", 15.0, t.text_muted))
                    .children(state.input.clone().map(|i| div().flex_1().child(i))),
            )
            .child(div().flex_none().flex().gap_2().children(chips))
            .children(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_read_with_their_label() {
        assert_eq!(
            links_in("vu [ici](https://a.fr/x) et https://b.fr, httpx"),
            vec![
                ("ici".to_string(), "https://a.fr/x".to_string()),
                ("https://b.fr".to_string(), "https://b.fr".to_string()),
            ]
        );
    }
}
