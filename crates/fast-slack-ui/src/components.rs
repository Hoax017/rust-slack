use crate::assets::avatar_asset_for_user;
use gpui::{
    Div, ElementId, FontWeight, Hsla, ObjectFit, SharedString, Stateful, Svg, div, img,
    prelude::*, px, rgb, svg,
};

/// Monochrome embedded SVG icon helper.
pub fn mono_icon(path: &'static str, size_px: f32, color: impl Into<Hsla>) -> Svg {
    svg().path(path).size(px(size_px)).text_color(color.into())
}

/// Square rounded avatar or workspace badge with bold centered white initials.
pub fn avatar_badge(
    initials: impl Into<SharedString>,
    color_hex: u32,
    size_px: f32,
    radius_px: f32,
    font_px: f32,
) -> Div {
    div()
        .size(px(size_px))
        .rounded(px(radius_px))
        .bg(rgb(color_hex))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(font_px))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0xFFFFFF))
        .child(initials.into())
}

/// User avatar that renders a native GPU-accelerated photo when bundled,
/// falling back cleanly to [`avatar_badge`] initials otherwise.
/// Keeps outer container unclipped so presence dots can overlay the corner.
pub fn user_avatar(
    user_id: &str,
    initials: impl Into<SharedString>,
    color_hex: u32,
    size_px: f32,
    radius_px: f32,
    font_px: f32,
) -> Div {
    let photo: Option<gpui::ImageSource> = fast_slack_core::avatars::photo(user_id)
        .map(Into::into)
        .or_else(|| avatar_asset_for_user(user_id).map(Into::into));
    if let Some(source) = photo {
        div()
            .size(px(size_px))
            .rounded(px(radius_px))
            .bg(rgb(color_hex))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .size_full()
                    .rounded(px(radius_px))
                    .overflow_hidden()
                    .child(
                        img(source)
                            .size_full()
                            .rounded(px(radius_px))
                            .object_fit(ObjectFit::Cover),
                    ),
            )
    } else {
        avatar_badge(initials, color_hex, size_px, radius_px, font_px)
    }
}

/// Square rounded monochrome icon button with hover background.
pub fn icon_btn(
    id: impl Into<ElementId>,
    icon_path: &'static str,
    btn_px: f32,
    icon_px: f32,
    radius_px: f32,
    icon_color: impl Into<Hsla>,
    hover_bg: impl Into<Hsla>,
) -> Stateful<Div> {
    let hover_bg = hover_bg.into();
    div()
        .id(id)
        .size(px(btn_px))
        .rounded(px(radius_px))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .child(mono_icon(icon_path, icon_px, icon_color))
}

/// Subtle 1px × 16px vertical hairline divider used in toolbars and split buttons.
pub fn v_divider(color: impl Into<Hsla>) -> Div {
    div().w(px(1.0)).h(px(16.0)).bg(color.into())
}

/// Slack's "notifications paused" mark: an open ring (a green dot when active)
/// with a "Z" in its opening, cut out of the avatar's corner. `bg` is what lies
/// behind the avatar.
pub fn paused_badge(
    online: bool,
    green: impl Into<Hsla>,
    muted: impl Into<Hsla>,
    bg: impl Into<Hsla>,
) -> Div {
    let (green, muted, bg) = (green.into(), muted.into(), bg.into());
    let cut = || div().absolute().bg(bg);
    let layer = |path: &'static str, color: Hsla| {
        mono_icon(path, 16.0, color).absolute().left_0().top_0()
    };
    let mark = div()
        .size(px(16.0))
        .child(cut().left_0().bottom_0().size(px(13.0)).rounded_full())
        .child(cut().right_0().top_0().size(px(8.0)).rounded(px(3.0)));
    let mark = if online {
        mark.child(layer("icons/presence-paused-dot.svg", green))
    } else {
        mark
    };
    mark.child(layer("icons/presence-paused.svg", muted))
}
