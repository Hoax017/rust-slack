//! The cards of unfurled links, under a message.
use crate::app::SlackApp;
use fast_slack_core::{LinkPreview, avatars};
use gpui::{Context, FontWeight, ObjectFit, SharedString, div, img, prelude::*, px, rgb, rgba};

const CARD_W: f32 = 500.0;
/// The card's width without its padding and border.
const PICTURE_W: f32 = CARD_W - 26.0;
const PICTURE_MAX_H: f32 = 360.0;
const THUMB: f32 = 72.0;

fn picture_height(width: u32, height: u32) -> f32 {
    if width == 0 || height == 0 {
        return PICTURE_W * 9.0 / 16.0;
    }
    (PICTURE_W * height as f32 / width as f32).min(PICTURE_MAX_H)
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
        message_id: &str,
        previews: &[LinkPreview],
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Div> {
        previews
            .iter()
            .enumerate()
            .map(|(i, preview)| self.link_card(&format!("{message_id}-{i}"), preview, cx))
            .collect()
    }

    fn link_card(&self, key: &str, p: &LinkPreview, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme;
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
        if !p.service.is_empty() {
            words = words.child(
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
                    ),
            );
        }
        // A video is described by its picture.
        if !p.text.is_empty() && !p.video {
            words = words.child(
                div()
                    .w_full()
                    .line_clamp(4)
                    .text_size(px(14.0))
                    .text_color(t.text_primary)
                    .child(p.text.clone()),
            );
        }
        let small = (!p.large && !p.image.is_empty()).then(|| {
            let frame = div()
                .flex_none()
                .size(px(THUMB))
                .rounded(px(8.0))
                .overflow_hidden()
                .bg(t.surface_hover);
            filled(frame, &p.image)
        });
        let picture = (p.large && !p.image.is_empty()).then(|| self.link_picture(key, p, cx));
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
            .child(div().flex().items_start().gap_3().child(words).children(small))
            .children(picture)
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

#[cfg(test)]
mod tests {
    #[test]
    fn pictures_keep_their_shape_within_bounds() {
        assert_eq!(super::picture_height(16, 9), super::PICTURE_W * 9.0 / 16.0);
        assert_eq!(super::picture_height(100, 400), super::PICTURE_MAX_H);
        assert_eq!(super::picture_height(0, 0), super::PICTURE_W * 9.0 / 16.0);
    }
}
