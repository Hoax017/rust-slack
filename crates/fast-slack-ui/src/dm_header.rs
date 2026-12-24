//! What stands before the name in a direct message header.
use crate::app::SlackApp;
use crate::components::user_avatar;
use fast_slack_core::SlackChannel;
use gpui::{Div, FontWeight, div, prelude::*, px};

impl SlackApp {
    /// The person's avatar with their presence, or for a group how many others
    /// are in it, as in the sidebar.
    pub fn dm_header_avatar(&self, channel: &SlackChannel) -> Div {
        let t = self.theme;
        if channel.member_ids.len() > 2 {
            return div()
                .flex_none()
                .size(px(28.0))
                .rounded(px(6.0))
                .bg(t.surface_hover)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .font_weight(FontWeight::BOLD)
                .text_color(t.text_secondary)
                .child((channel.member_ids.len() - 1).to_string());
        }
        let me = self.current_user_id.as_str();
        let own = self.is_self_dm(&channel.id);
        let id = if own {
            me
        } else {
            channel.dm_peer_id(me).unwrap_or(me)
        };
        let peer = self.users.get(id);
        let online = peer.is_some_and(|u| u.online);
        // Only our own snooze is known.
        let snoozed = (own && self.snoozed)
            || channel
                .dm_peer_id(&self.current_user_id)
                .is_some_and(|peer| self.dms.paused.contains(peer));
        let dot = div()
            .absolute()
            .right(px(-3.0))
            .bottom(px(-3.0))
            .size(px(11.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .map(|d| {
                if snoozed {
                    d.bg(t.canvas_bg)
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if online { t.presence_green } else { t.text_muted })
                        .child(crate::components::mono_icon(
                            "icons/z.svg",
                            8.0,
                            if online { t.presence_green } else { t.text_muted },
                        ))
                } else if online {
                    d.bg(t.presence_green).border_2().border_color(t.canvas_bg)
                } else {
                    d.bg(t.canvas_bg).border_2().border_color(t.text_muted)
                }
            });
        user_avatar(
            id,
            peer.map_or_else(|| "DM".to_string(), |u| u.initials.clone()),
            peer.map_or(0x1264A3, |u| u.avatar_color),
            28.0,
            6.0,
            11.0,
        )
        .flex_none()
        .relative()
        .child(dot)
    }
}
