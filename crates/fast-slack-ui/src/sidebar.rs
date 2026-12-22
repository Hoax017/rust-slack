use crate::app::{NavTab, RightPane, SlackApp};
use fast_slack_core::{BackendCommand, ChannelKind, SlackChannel};
use gpui::{Context, Focusable, SharedString, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ws = self.active_workspace();
        let ws_id = self.active_workspace_id.as_str();

        let ws_channels: Vec<&SlackChannel> = self
            .channels
            .iter()
            .filter(|c| c.workspace_id == ws_id)
            .collect();

        let starred: Vec<&SlackChannel> = ws_channels.iter().copied().filter(|c| c.starred).collect();
        let publics: Vec<&SlackChannel> = ws_channels
            .iter()
            .copied()
            .filter(|c| c.kind == ChannelKind::Public)
            .collect();
        let privates: Vec<&SlackChannel> = ws_channels
            .iter()
            .copied()
            .filter(|c| c.kind == ChannelKind::Private)
            .collect();
        let dms: Vec<&SlackChannel> = ws_channels
            .iter()
            .copied()
            .filter(|c| c.kind == ChannelKind::Dm)
            .collect();

        let show_only_dms = self.active_nav == NavTab::Dms;

        let starred_rows: Vec<_> = if !show_only_dms && self.starred_open {
            starred
                .iter()
                .map(|c| self.channel_row("star", c, cx).into_any_element())
                .collect()
        } else {
            Vec::new()
        };
        let public_rows: Vec<_> = if !show_only_dms && self.channels_open {
            publics
                .iter()
                .map(|c| self.channel_row("pub", c, cx).into_any_element())
                .collect()
        } else {
            Vec::new()
        };
        let private_rows: Vec<_> = if !show_only_dms && self.groups_open {
            privates
                .iter()
                .map(|c| self.channel_row("grp", c, cx).into_any_element())
                .collect()
        } else {
            Vec::new()
        };
        let dm_rows: Vec<_> = if self.dms_open {
            dms.iter()
                .map(|c| self.channel_row("dm", c, cx).into_any_element())
                .collect()
        } else {
            Vec::new()
        };

        div()
            .w(px(254.0))
            .h_full()
            .flex_none()
            .bg(t.sidebar_bg)
            .border_r_1()
            .border_color(t.sidebar_border)
            .flex()
            .flex_col()
            .justify_between()
            // Top workspace title bar
            .child(
                div()
                    .h(px(48.0))
                    .flex_none()
                    .px_3()
                    .border_b_1()
                    .border_color(t.sidebar_border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("sidebar-ws-title")
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .px_1p5()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.sidebar_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.workspace_menu_open = !this.workspace_menu_open;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.sidebar_text_active)
                                    .child(ws.name.clone()),
                            )
                            .child(div().text_xs().text_color(t.sidebar_text_muted).child("▾")),
                    )
                    .child(
                        div()
                            .id("sidebar-compose-btn")
                            .size(px(28.0))
                            .rounded_md()
                            .bg(rgba(0xFFFFFF12))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .text_color(t.sidebar_text_active)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.sidebar_hover))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.quick_switcher_open = true;
                                let fh = this.switcher_input.read(cx).focus_handle(cx);
                                window.focus(&fh);
                                cx.notify();
                            }))
                            .child("✎"),
                    ),
            )
            // Scrollable channel / group / DM list
            .child(
                div()
                    .id("sidebar-scroll-area")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_scroll)
                    .py_2()
                    .px_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    // Quick links
                    .when(!show_only_dms, |d| {
                        d.child(self.sidebar_quick_link("ql-threads", "💬", "Threads", cx, |this, cx| {
                            if let Some(ch) = this.active_channel()
                                && let Some(msg) = ch.messages.iter().find(|m| m.reply_count > 0)
                            {
                                let mid = msg.id.clone();
                                this.open_thread(mid, cx);
                            }
                        }))
                        .child(self.sidebar_quick_link("ql-huddles", "🎧", "Huddles", cx, |this, cx| {
                            this.toggle_huddle_for_active_channel(cx);
                        }))
                        .child(self.sidebar_quick_link("ql-canvases", "📄", "Canvases", cx, |this, cx| {
                            this.right_pane = if this.right_pane == RightPane::Canvas {
                                RightPane::None
                            } else {
                                RightPane::Canvas
                            };
                            cx.notify();
                        }))
                        .child(div().h(px(6.0)))
                    })
                    // Starred section
                    .when(!show_only_dms && !starred.is_empty(), |d| {
                        d.child(self.section_header(
                            "sec-starred",
                            "Starred",
                            self.starred_open,
                            cx,
                            |this| this.starred_open = !this.starred_open,
                        ))
                        .children(starred_rows)
                        .child(div().h(px(6.0)))
                    })
                    // Public Channels
                    .when(!show_only_dms, |d| {
                        d.child(self.section_header(
                            "sec-channels",
                            "Channels",
                            self.channels_open,
                            cx,
                            |this| this.channels_open = !this.channels_open,
                        ))
                        .children(public_rows)
                        .child(div().h(px(6.0)))
                    })
                    // Private Groups
                    .when(!show_only_dms && !privates.is_empty(), |d| {
                        d.child(self.section_header(
                            "sec-groups",
                            "Private Groups",
                            self.groups_open,
                            cx,
                            |this| this.groups_open = !this.groups_open,
                        ))
                        .children(private_rows)
                        .child(div().h(px(6.0)))
                    })
                    // Direct Messages
                    .child(self.section_header(
                        "sec-dms",
                        "Direct messages",
                        self.dms_open,
                        cx,
                        |this| this.dms_open = !this.dms_open,
                    ))
                    .children(dm_rows),
            )
            // Pinned bottom Slack Huddle Mini-Bar (when active!)
            .when_some(self.active_huddle.clone(), |d, huddle| {
                d.child(self.render_sidebar_huddle_bar(huddle, cx))
            })
    }

    fn sidebar_quick_link(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut SlackApp, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .px_2()
            .py_1()
            .rounded_md()
            .flex()
            .items_center()
            .gap_2()
            .text_sm()
            .text_color(t.sidebar_text)
            .cursor_pointer()
            .hover(|s| s.bg(t.sidebar_hover))
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(div().w(px(18.0)).text_center().child(icon))
            .child(label)
    }

    fn section_header(
        &self,
        id: &'static str,
        title: &'static str,
        open: bool,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut SlackApp) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .px_2()
            .py_1()
            .rounded_md()
            .flex()
            .items_center()
            .gap_1p5()
            .text_xs()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(t.sidebar_text_muted)
            .cursor_pointer()
            .hover(|s| s.bg(t.sidebar_hover).text_color(t.sidebar_text))
            .on_click(cx.listener(move |this, _, _, cx| {
                toggle(this);
                cx.notify();
            }))
            .child(if open { "▾" } else { "▸" })
            .child(title)
    }

    fn channel_row(
        &self,
        ns: &'static str,
        ch: &SlackChannel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let is_active = ch.id == self.active_channel_id;
        let has_unread = ch.unread_count > 0 && !is_active;
        let has_huddle = !ch.active_huddle_users.is_empty()
            || self
                .active_huddle
                .as_ref()
                .is_some_and(|h| h.channel_id == ch.id);
        let cid = ch.id.clone();

        let peer_profile = ch
            .dm_peer_id(&self.current_user_id)
            .and_then(|pid| self.users.get(pid));

        div()
            .id(SharedString::from(format!("{ns}-{cid}")))
            .px_2()
            .py_1()
            .rounded_md()
            .flex()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .bg(if is_active {
                t.sidebar_active
            } else {
                rgba(0x00000000).into()
            })
            .when(!is_active, |d| d.hover(|s| s.bg(t.sidebar_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_channel(cid.clone(), cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(match ch.kind {
                        ChannelKind::Public => div()
                            .w(px(18.0))
                            .text_center()
                            .text_sm()
                            .text_color(if is_active {
                                t.sidebar_text_active
                            } else {
                                t.sidebar_text_muted
                            })
                            .child("#")
                            .into_any_element(),
                        ChannelKind::Private => div()
                            .w(px(18.0))
                            .text_center()
                            .text_xs()
                            .text_color(if is_active {
                                t.sidebar_text_active
                            } else {
                                t.sidebar_text_muted
                            })
                            .child("🔒")
                            .into_any_element(),
                        ChannelKind::Dm => {
                            let color = peer_profile.map(|u| u.avatar_color).unwrap_or(0x1264A3);
                            let initials = peer_profile
                                .map(|u| u.initials.clone())
                                .unwrap_or_else(|| "DM".into());
                            let online = peer_profile.is_some_and(|u| u.online);
                            div()
                                .relative()
                                .size(px(20.0))
                                .rounded_sm()
                                .bg(rgb(color))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .child(initials)
                                .child(
                                    div()
                                        .absolute()
                                        .right(px(-2.0))
                                        .bottom(px(-2.0))
                                        .size(px(7.0))
                                        .rounded_full()
                                        .bg(if online {
                                            t.presence_green
                                        } else {
                                            t.text_muted
                                        })
                                        .border_1()
                                        .border_color(t.sidebar_bg),
                                )
                                .into_any_element()
                        }
                    })
                    .child(
                        div()
                            .text_sm()
                            .truncate()
                            .font_weight(if is_active || has_unread {
                                gpui::FontWeight::SEMIBOLD
                            } else {
                                gpui::FontWeight::NORMAL
                            })
                            .text_color(if is_active || has_unread {
                                t.sidebar_text_active
                            } else {
                                t.sidebar_text
                            })
                            .child(ch.name.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(has_huddle, |d| {
                        d.child(div().text_xs().text_color(t.presence_green).child("🎧"))
                    })
                    .when(has_unread, |d| {
                        d.child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_full()
                                .bg(t.mention_red)
                                .text_xs()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .child(ch.unread_count.to_string()),
                        )
                    }),
            )
    }

    fn render_sidebar_huddle_bar(
        &self,
        huddle: fast_slack_huddle::HuddleSnapshot,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let ch_name = self
            .channels
            .iter()
            .find(|c| c.id == huddle.channel_id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| huddle.channel_id.clone());
        let max_level = huddle
            .participants
            .iter()
            .map(|p| p.audio_level)
            .fold(0.0f32, f32::max);
        let speaking = max_level > 0.01;

        div()
            .m_2()
            .p_2p5()
            .rounded_lg()
            .bg(t.huddle_card_bg)
            .border_1()
            .border_color(t.huddle_card_border)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("huddle-open-stage")
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.right_pane = RightPane::Huddle;
                                cx.notify();
                            }))
                            .child(div().text_sm().child("🎧"))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(rgb(0xFFFFFF))
                                            .child(format!("Huddle · {ch_name}")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(0x86EFAC))
                                            .child(format!(
                                                "{} live · {}",
                                                huddle.participants.len(),
                                                if speaking { "Speaking" } else { "Stream SFU" }
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("huddle-leave-mini")
                            .px_2()
                            .py_0p5()
                            .rounded_md()
                            .bg(t.mention_red)
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(0xFFFFFF))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, _| {
                                this.backend.send(BackendCommand::LeaveHuddle);
                            }))
                            .child("Leave"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(self.huddle_mini_btn(
                        "mini-mic",
                        if huddle.mic_muted { "🔇 Muted" } else { "🎙 Mic" },
                        huddle.mic_muted,
                        cx,
                        BackendCommand::ToggleHuddleMic,
                    ))
                    .child(self.huddle_mini_btn(
                        "mini-deaf",
                        if huddle.deafened { "🔕 Deaf" } else { "🔊 Audio" },
                        huddle.deafened,
                        cx,
                        BackendCommand::ToggleHuddleDeafen,
                    ))
                    .child(self.huddle_mini_btn(
                        "mini-cam",
                        if huddle.camera_enabled { "📹 On" } else { "📷 Cam" },
                        huddle.camera_enabled,
                        cx,
                        BackendCommand::ToggleHuddleCamera,
                    )),
            )
    }

    fn huddle_mini_btn(
        &self,
        id: &'static str,
        label: &'static str,
        highlighted: bool,
        cx: &mut Context<Self>,
        cmd: BackendCommand,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex_1()
            .py_1()
            .rounded_md()
            .bg(if highlighted {
                rgba(0xFFFFFF2E)
            } else {
                rgba(0x00000038)
            })
            .hover(|s| s.bg(rgba(0xFFFFFF24)))
            .text_xs()
            .text_center()
            .text_color(rgb(0xFFFFFF))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, _| {
                this.backend.send(cmd.clone());
            }))
            .child(label)
    }
}
