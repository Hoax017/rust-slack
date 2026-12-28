//! The cards of unfurled links, under a message.
use crate::app::SlackApp;
use crate::text_input::links_in;
use std::time::Duration;
use crate::theme::SlackTheme;
use fast_slack_core::{Action, BackendCommand, LinkPreview, SlackMessage, avatars};
use gpui::{Context, Render, Window, FontWeight, ObjectFit, SharedString, div, img, prelude::*, px, rgb, rgba};

const CARD_W: f32 = 500.0;
/// The card's width without its padding and border.
const PICTURE_W: f32 = CARD_W - 26.0;
const PICTURE_MAX_H: f32 = 360.0;
/// A card with a picture on its side.
const WIDE_W: f32 = 700.0;
const SIDE: f32 = 108.0;
const CUT: f32 = 12.0;

fn picture_height(width: u32, height: u32) -> f32 {
    if width == 0 || height == 0 {
        return PICTURE_W * 9.0 / 16.0;
    }
    (PICTURE_W * height as f32 / width as f32).min(PICTURE_MAX_H)
}

/// Wide with a bar or a picture on its side, else the usual width.
fn card_width(p: &LinkPreview) -> f32 {
    let aside = !p.video && !p.large && !p.image.is_empty();
    if aside || (p.bar && !p.video) { WIDE_W } else { CARD_W }
}

/// A picture filling `frame`, once downloaded; the room is kept meanwhile.
fn filled(frame: gpui::Div, url: &str) -> gpui::Div {
    frame.when_some(avatars::photo(url), |d, path| {
        d.child(img(path).size_full().rounded(px(8.0)).object_fit(ObjectFit::Cover))
    })
}

/// A round or square dark button drawn over a picture.
fn over_picture(size: f32, text: f32, glyph: &'static str) -> gpui::Div {
    div()
        .size(px(size))
        .bg(rgba(0x000000B3))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(text))
        .text_color(rgb(0xFFFFFF))
        .child(glyph)
}

impl SlackApp {
    pub fn link_cards(
        &self,
        key: &str,
        message: &SlackMessage,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Div> {
        let own = message.user_id == self.current_user_id && !message.pending;
        message
            .previews
            .iter()
            .enumerate()
            .map(|(i, preview)| {
                let key = format!("{key}-{i}");
                let group = SharedString::from(format!("preview-{key}"));
                let card = self.link_card(&key, preview, cx);
                let hover = (preview.id > 0 && !preview.video)
                    .then(|| CardTip { preview: preview.clone(), theme: self.theme });
                let card = div()
                    .id(SharedString::from(format!("link-hover-{key}")))
                    .child(card)
                    .when_some(hover, |d, tip| {
                        d.tooltip(move |_, cx| {
                            let tip = tip.clone();
                            cx.new(|_| tip).into()
                        })
                    });
                let close = (own && preview.id > 0)
                    .then(|| self.remove_button(&key, group.clone(), message, preview.id, cx));
                div()
                    .group(group)
                    .relative()
                    .w(px(card_width(preview)))
                    .max_w_full()
                    .child(card)
                    .children(close)
            })
            .collect()
    }

    /// The addresses written in the composer.
    fn draft_links(&self, cx: &mut Context<Self>) -> Vec<String> {
        let value = self.composer_input.read(cx).value().to_string();
        let mut seen = Vec::new();
        for range in links_in(&value) {
            let url = value[range].to_string();
            if !seen.contains(&url) {
                seen.push(url);
            }
        }
        seen
    }

    /// Asks Slack for the previews of the links written, once typing pauses.
    pub fn ask_draft_previews(&mut self, cx: &mut Context<Self>) {
        // A link erased and written again gets its preview back.
        let written = self.draft_links(cx);
        self.refused_previews.retain(|u| written.contains(u));
        if self.draft_links(cx).iter().all(|u| self.draft_previews.contains_key(u)) {
            return;
        }
        let typed = self.composer_input.read(cx).value().to_string();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            this.update(cx, |this, cx| {
                if this.composer_input.read(cx).value() != typed {
                    return;
                }
                for url in this.draft_links(cx) {
                    if !this.draft_previews.contains_key(&url) {
                        this.draft_previews.insert(url.clone(), None);
                        let channel_id = this.active_channel_id.clone();
                        this.backend.send(BackendCommand::UnfurlLink { channel_id, url });
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Says, before a message leaves, which previews were closed.
    pub fn refuse_previews(&mut self, channel_id: &str, text: &str) {
        let links: Vec<&str> = links_in(text).into_iter().map(|r| &text[r]).collect();
        let urls: Vec<String> = links
            .iter()
            .filter(|u| self.refused_previews.contains(**u))
            .map(|u| u.to_string())
            .collect();
        self.refused_previews.clear();
        if !urls.is_empty() {
            let all = links.iter().all(|l| urls.iter().any(|u| u == l));
            let channel_id = channel_id.to_string();
            self.backend.send(BackendCommand::NoPreview { channel_id, urls, all });
        }
    }

    /// Under what is being written, how its links will show.
    pub fn draft_cards(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let t = self.theme;
        let cards: Vec<_> = self
            .draft_links(cx)
            .into_iter()
            .filter(|url| !self.refused_previews.contains(url))
            .filter_map(|url| Some((self.draft_previews.get(&url)?.clone()?, url)))
            .enumerate()
            .map(|(i, (p, url))| {
                let close = div()
                    .id(("draft-close", i))
                    .absolute()
                    .top(px(-8.0))
                    .right(px(-8.0))
                    .size(px(20.0))
                    .rounded_full()
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(t.text_primary)
                    .cursor_pointer()
                    .child("✕")
                    .tooltip(move |_, cx| {
                        let tip = RemoveTip { theme: t, label: "Supprimer l'aperçu du lien" };
                        cx.new(|_| tip).into()
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.refused_previews.insert(url.clone());
                        cx.notify();
                    }));
                let line = |text: String| div().w_full().truncate().text_size(px(13.0)).child(text);
                let (first, second) = if p.service.is_empty() {
                    (p.title, p.text)
                } else {
                    (p.service, p.title)
                };
                div()
                    .relative()
                    .w(px(260.0))
                    .px_3()
                    .py_2()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(t.border)
                    .child(line(first).font_weight(FontWeight::BOLD).text_color(t.text_primary))
                    .child(line(second).font_weight(FontWeight::BOLD).text_color(t.link_blue))
                    .child(close)
            })
            .collect();
        (!cards.is_empty()).then(|| div().px_3().pt_2().pb_1().flex().flex_wrap().gap_3().children(cards))
    }

    /// The cross over a card's corner, shown when the card is under the mouse.
    fn remove_button(
        &self,
        key: &str,
        group: SharedString,
        message: &SlackMessage,
        attachment: u64,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let t = self.theme;
        let (channel_id, message_id) = (message.channel_id.clone(), message.id.clone());
        div()
            .id(SharedString::from(format!("link-remove-{key}")))
            .absolute()
            .top_0()
            .right(px(-8.0))
            .size(px(20.0))
            .rounded_full()
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .text_color(t.text_primary)
            .cursor_pointer()
            .invisible()
            .group_hover(group, |s| s.visible())
            .child("✕")
            .tooltip(move |_, cx| {
                let tip = RemoveTip { theme: t, label: "Supprimer l'aperçu" };
                cx.new(|_| tip).into()
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.remove_preview(&channel_id, &message_id, attachment, cx);
            }))
    }

    fn remove_preview(
        &mut self,
        channel_id: &str,
        message_id: &str,
        attachment: u64,
        cx: &mut Context<Self>,
    ) {
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            let replies = ch.threads.values_mut().flatten();
            for message in ch.messages.iter_mut().chain(replies).filter(|m| m.id == message_id) {
                message.previews.retain(|p| p.id != attachment);
            }
        }
        self.act(Action::RemovePreview {
            channel_id: channel_id.to_string(),
            message_id: message_id.to_string(),
            attachment,
        });
        cx.notify();
    }

    fn link_card(&self, key: &str, p: &LinkPreview, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme;
        if p.bar && !p.video {
            return self.app_card(key, p, cx);
        }
        let link = p.url.clone();
        let line = |text: &str, size: f32| {
            div().w_full().truncate().text_size(px(size)).child(text.to_string())
        };
        let mut words = div()
            .id(SharedString::from(format!("link-card-{key}")))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_0p5()
            .cursor_pointer()
            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&link)));
        if !p.title.is_empty() {
            words = words.child(
                line(&p.title, 15.0)
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_primary),
            );
        }
        if !p.author.is_empty() {
            words = words.child(line(&p.author, 13.0).text_color(t.text_secondary));
        }
        let service = (!p.service.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .when_some(avatars::photo(&p.service_icon), |d, path| {
                    d.child(img(path).size(px(14.0)).rounded(px(3.0)))
                })
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(p.service.clone()),
                )
        });
        let (above, below) = if p.video { (service, None) } else { (None, service) };
        words = words.children(above);
        // A video is described by its picture.
        if !p.text.is_empty() && !p.video {
            words = words.child(
                div()
                    .w_full()
                    // Beside a picture the card does not grow.
                    .line_clamp(if !p.large && !p.image.is_empty() { 2 } else { 4 })
                    .text_size(px(if !p.large && !p.image.is_empty() { 13.0 } else { 14.0 }))
                    .text_color(t.text_primary)
                    .child(p.text.clone()),
            );
        }
        words = words.children(below);
        let small = !p.large && !p.image.is_empty();
        let picture = (p.large && !p.image.is_empty()).then(|| self.link_picture(key, p, cx));
        // A small picture fills the card's right side, as high as the card.
        if small && picture.is_none() {
            let thumb = avatars::photo(&p.image).map(|path| {
                // Both sides given: else the picture takes its own shape and spills.
                img(path)
                    .w(px(SIDE - 1.0))
                    .h(px(SIDE - 2.0))
                    .rounded_tr(px(11.0))
                    .rounded_br(px(11.0))
                    .object_fit(ObjectFit::Cover)
            });
            return div()
                .mt_1()
                .w(px(WIDE_W))
                .max_w_full()
                .h(px(SIDE))
                .flex()
                .rounded(px(12.0))
                .bg(t.surface_bg)
                .border_1()
                .border_color(t.border)
                .child(words.p_3().justify_center().line_height(px(18.0)).overflow_hidden())
                .child(
                    div()
                        .flex_none()
                        .w(px(SIDE))
                        .rounded_tr(px(11.0))
                        .rounded_br(px(11.0))
                        .bg(t.surface_hover)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .relative()
                        .children(thumb)
                        // Nothing clips to a curve here: paint the page's colour
                        // back over the picture's corners. The card's border is
                        // drawn after, on top.
                        .child(
                            div()
                                .absolute()
                                .top(px(-CUT))
                                .bottom(px(-CUT))
                                .right(px(-CUT))
                                // Out of sight: the left corners stay square.
                                .left(px(-3.0 * CUT))
                                .border(px(CUT))
                                .border_color(t.canvas_bg)
                                .rounded(px(CUT + 11.0)),
                        ),
                );
        }
        div()
            .mt_1()
            .w(px(CARD_W))
            .max_w_full()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(px(12.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .child(words)
            .children(picture)
    }

    /// An app's words beside a bar: title, a few lines, who and when.
    fn app_card(&self, key: &str, p: &LinkPreview, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme;
        let link = p.url.clone();
        let bar = p.color.map_or(t.border, |c| rgb(c).into());
        let words = div()
            .id(SharedString::from(format!("link-card-{key}")))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_0p5()
            .cursor_pointer()
            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&link)))
            .when(!p.title.is_empty(), |d| {
                d.child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if p.linked { t.link_blue } else { t.text_primary })
                        .child(p.title.clone()),
                )
            })
            .when(!p.author.is_empty(), |d| {
                d.child(div().text_size(px(13.0)).text_color(t.text_secondary).child(p.author.clone()))
            })
            .when(!p.text.is_empty(), |d| {
                d.child(div().w_full().line_clamp(4).text_color(t.text_primary).child(p.text.clone()))
            })
            .when(!p.fields.is_empty(), |d| {
                d.child(div().flex().flex_wrap().gap_y_1().children(p.fields.iter().enumerate().map(
                    |(i, (name, value))| {
                        let shown = div().w_full().truncate().child(value.clone());
                        let shown = if value.starts_with("https://") {
                            let url = value.clone();
                            shown
                                .text_color(t.link_blue)
                                .id(SharedString::from(format!("field-{key}-{i}")))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.open_url(&url)
                                }))
                                .into_any_element()
                        } else {
                            shown.into_any_element()
                        };
                        div()
                            .w(px(WIDE_W / 2.0 - 12.0))
                            .min_w_0()
                            .child(div().font_weight(FontWeight::BOLD).child(name.clone()))
                            .child(shown)
                    },
                )))
            })
            .when(!p.footer.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .when_some(avatars::photo(&p.footer_icon), |d, path| {
                            d.child(img(path).size(px(16.0)).rounded(px(3.0)))
                        })
                        .child(p.footer.clone()),
                )
            });
        let has_image = !p.image.is_empty();
        let picture = (has_image && p.large)
            .then(|| div().w(px(PICTURE_W)).child(self.link_picture(key, p, cx)));
        let thumb = (has_image && !p.large).then(|| {
            let frame = div()
                .flex_none()
                .size(px(72.0))
                .rounded(px(8.0))
                .overflow_hidden()
                .bg(t.surface_hover);
            frame.when_some(avatars::photo(&p.image), |d, path| {
                d.child(img(path).w(px(72.0)).h(px(72.0)).object_fit(ObjectFit::Cover))
            })
        });
        div()
            .mt_1()
            .w(px(WIDE_W))
            .max_w_full()
            .flex()
            .gap_3()
            .child(div().flex_none().w(px(4.0)).rounded_full().bg(bar))
            .child(div().flex_1().min_w_0().flex().flex_col().gap_1().child(words).children(picture))
            .children(thumb)
    }

    /// The wide picture; a video's plays in the floating window.
    fn link_picture(&self, key: &str, p: &LinkPreview, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = self.theme;
        let (link, embed, outside) = (p.url.clone(), p.embed.clone(), p.url.clone());
        let frame = div()
            .relative()
            .w_full()
            .h(px(picture_height(p.width, p.height)))
            .rounded(px(8.0))
            .overflow_hidden()
            .bg(t.surface_hover);
        let buttons = p.video.then(|| {
            let play = div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(over_picture(56.0, 22.0, "▶").rounded_full());
            let open = over_picture(28.0, 16.0, "↗")
                .rounded(px(6.0))
                .id(SharedString::from(format!("link-outside-{key}")))
                .absolute()
                .top_2()
                .right_2()
                .on_click(cx.listener(move |_, _, _, cx| {
                    // Not also the player underneath.
                    cx.stop_propagation();
                    cx.open_url(&outside);
                }));
            [play.into_any_element(), open.into_any_element()]
        });
        let player_key = key.to_string();
        filled(frame, &p.image)
            .children(buttons.into_iter().flatten())
            .children(self.inline_anchor(key))
            .id(SharedString::from(format!("link-picture-{key}")))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                // Only an address that `embed_url` itself would have built.
                if fast_slack_core::video::embed_url(&embed).as_deref() == Some(embed.as_str()) {
                    let source = crate::inline_player::Source::Embed(embed.clone());
                    this.play_inline(player_key.clone(), source, cx);
                } else {
                    cx.open_url(&link);
                }
            }))
    }
}

/// The larger look at a card under the mouse.
#[derive(Clone)]
struct CardTip {
    preview: LinkPreview,
    theme: SlackTheme,
}

impl Render for CardTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (p, t) = (&self.preview, self.theme);
        let width = 340.0;
        let height = if p.width == 0 || p.height == 0 {
            190.0
        } else {
            (width * p.height as f32 / p.width as f32).min(240.0)
        };
        let picture = avatars::photo(&p.image).map(|path| {
            img(path).w(px(width)).h(px(height)).object_fit(ObjectFit::Cover)
        });
        let from = if p.service.is_empty() { &p.footer } else { &p.service };
        let icon = if p.service.is_empty() { &p.footer_icon } else { &p.service_icon };
        div()
            .w(px(width + 2.0))
            .flex()
            .flex_col()
            .rounded(px(8.0))
            .overflow_hidden()
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .text_color(t.text_primary)
            .child(
                div()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().font_weight(FontWeight::BOLD).line_clamp(2).child(p.title.clone()))
                    .when(!p.text.is_empty(), |d| {
                        d.child(div().text_size(px(13.0)).line_clamp(3).child(p.text.clone()))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .when_some(avatars::photo(icon), |d, path| {
                                d.child(img(path).size(px(14.0)).rounded(px(3.0)))
                            })
                            .child(from.clone()),
                    ),
            )
            .children(picture)
    }
}

struct RemoveTip {
    theme: SlackTheme,
    label: &'static str,
}

impl Render for RemoveTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        div()
            .px_3()
            .py_2()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .text_size(px(13.0))
            .font_weight(FontWeight::BOLD)
            .text_color(t.text_primary)
            .child(self.label)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pictures_keep_their_shape_within_bounds() {
        assert_eq!(super::picture_height(16, 9), super::PICTURE_W * 9.0 / 16.0);
        assert_eq!(super::picture_height(100, 400), super::PICTURE_MAX_H);
        assert_eq!(super::picture_height(0, 0), super::PICTURE_W * 9.0 / 16.0);
    }
}
