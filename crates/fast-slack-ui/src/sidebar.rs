use crate::app::{NavTab, RightPane, SlackApp};
use fast_slack_core::{BackendCommand, ChannelKind, SlackChannel};
use gpui::{Context, Focusable, SharedString, div, prelude::*, px, rgb, rgba, svg};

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
        // Real Slack IA4 groups Public (#) and Private (lock) channels together under "Channels"
        let channels_list: Vec<&SlackChannel> = ws_channels
            .iter()
            .copied()
            .filter(|c| matches!(c.kind, ChannelKind::Public | ChannelKind::Private))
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
        let channel_rows: Vec<_> = if !show_only_dms && self.channels_open {
            channels_list
                .iter()
                .map(|c| self.channel_row("ch", c, cx).into_any_element())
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
            .w(px(260.0)) // Exact Slack IA4 sidebar default width
            .h_full()
            .flex_none()
            .bg(t.sidebar_bg)
            .border_r_1()
            .border_color(t.sidebar_border)
            .flex()
            .flex_col()
            .justify_between()
            // Top workspace title bar (49px, 18px Bold title + Filter & Compose SVG buttons)
            .child(
                div()
                    .h(px(49.0))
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
                            .gap_1()
                            .px_1p5()
                            .py_1()
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.sidebar_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.workspace_menu_open = !this.workspace_menu_open;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.sidebar_text_active)
                                    .child(ws.name.clone()),
                            )
                            .child(
                                svg()
                                    .path("icons/chevron-down.svg")
                                    .size(px(14.0))
                                    .text_color(t.sidebar_text_muted),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .id("sidebar-filter-btn")
                                    .size(px(30.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.sidebar_hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.quick_switcher_open = true;
                                        let fh = this.switcher_input.read(cx).focus_handle(cx);
                                        window.focus(&fh);
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/filter.svg")
                                            .size(px(16.0))
                                            .text_color(t.sidebar_text),
                                    ),
                            )
                            .child(
                                div()
                                    .id("sidebar-compose-btn")
                                    .size(px(30.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.sidebar_hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.quick_switcher_open = true;
                                        let fh = this.switcher_input.read(cx).focus_handle(cx);
                                        window.focus(&fh);
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/compose.svg")
                                            .size(px(16.0))
                                            .text_color(t.sidebar_text),
                                    ),
                            ),
                    ),
            )
            // Scrollable channel / DM list with Slack's crisp 28px row density
            .child(
                div()
                    .id("sidebar-scroll-area")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_scroll)
                    .py_2()
                    .flex()
                    .flex_col()
                    // Quick links
                    .when(!show_only_dms, |d| {
                        d.child(self.sidebar_quick_link(
                            "ql-threads",
                            "icons/reply.svg",
                            "Threads",
                            cx,
                            |this, cx| {
                                if let Some(ch) = this.active_channel()
                                    && let Some(msg) = ch.messages.iter().find(|m| m.reply_count > 0)
                                {
                                    let mid = msg.id.clone();
                                    this.open_thread(mid, cx);
                                }
                            },
                        ))
                        .child(self.sidebar_quick_link(
                            "ql-huddles",
                            "icons/headphones.svg",
                            "Huddles",
                            cx,
                            |this, cx| {
                                this.toggle_huddle_for_active_channel(cx);
                            },
                        ))
                        .child(self.sidebar_quick_link(
                            "ql-canvases",
                            "icons/canvas.svg",
                            "Canvases",
                            cx,
                            |this, cx| {
                                this.right_pane = if this.right_pane == RightPane::Canvas {
                                    RightPane::None
                                } else {
                                    RightPane::Canvas
                                };
                                cx.notify();
                            },
                        ))
                        .child(div().h(px(10.0)))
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
                        .child(div().h(px(10.0)))
                    })
                    // Channels (public # + private lock unified like modern Slack)
                    .when(!show_only_dms, |d| {
                        d.child(self.section_header(
                            "sec-channels",
                            "Channels",
                            self.channels_open,
                            cx,
                            |this| this.channels_open = !this.channels_open,
                        ))
                        .children(channel_rows)
                        .when(self.channels_open, |d| {
                            d.child(
                                div()
                                    .id("add-channels-row")
                                    .mx_2()
                                    .px_2p5()
                                    .h(px(28.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.sidebar_hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.quick_switcher_open = true;
                                        let fh = this.switcher_input.read(cx).focus_handle(cx);
                                        window.focus(&fh);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .size(px(18.0))
                                            .rounded(px(4.0))
                                            .bg(rgba(0xFFFFFF12))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/plus.svg")
                                                    .size(px(12.0))
                                                    .text_color(t.sidebar_text_muted),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .text_color(t.sidebar_text_muted)
                                            .child("Add channels"),
                                    ),
                            )
                        })
                        .child(div().h(px(10.0)))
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
            // Pinned bottom Slack Huddle Mini-Bar (sleek dark surface with monochrome icon controls)
            .when_some(self.active_huddle.clone(), |d, huddle| {
                d.child(self.render_sidebar_huddle_bar(huddle, cx))
            })
    }

    fn sidebar_quick_link(
        &self,
        id: &'static str,
        icon_path: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut SlackApp, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .mx_2()
            .px_2p5()
            .h(px(28.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(15.0))
            .text_color(t.sidebar_text)
            .cursor_pointer()
            .hover(|s| s.bg(t.sidebar_hover))
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(
                svg()
                    .path(icon_path)
                    .size(px(16.0))
                    .text_color(t.sidebar_text_muted),
            )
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
            .mx_2()
            .px_2()
            .h(px(28.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .gap_1p5()
            .text_size(px(14.0))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(t.sidebar_text_muted)
            .cursor_pointer()
            .hover(|s| s.bg(t.sidebar_hover).text_color(t.sidebar_text))
            .on_click(cx.listener(move |this, _, _, cx| {
                toggle(this);
                cx.notify();
            }))
            .child(
                svg()
                    .path(if open {
                        "icons/chevron-down.svg"
                    } else {
                        "icons/chevron-right.svg"
                    })
                    .size(px(13.0))
                    .text_color(t.sidebar_text_muted),
            )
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
        // Slack shows red count pill on DMs/mentions; regular channels use bold white text only
        let show_red_pill = has_unread && ch.kind == ChannelKind::Dm;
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
            .mx_2()
            .px_2p5()
            .h(px(28.0))
            .rounded(px(6.0))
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
                        ChannelKind::Public => svg()
                            .path("icons/hash.svg")
                            .size(px(15.0))
                            .text_color(if is_active || has_unread {
                                t.sidebar_text_active
                            } else {
                                t.sidebar_text_muted
                            })
                            .into_any_element(),
                        ChannelKind::Private => svg()
                            .path("icons/lock.svg")
                            .size(px(14.0))
                            .text_color(if is_active || has_unread {
                                t.sidebar_text_active
                            } else {
                                t.sidebar_text_muted
                            })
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
                                .rounded(px(4.0))
                                .bg(rgb(color))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.0))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .child(initials)
                                .child(if online {
                                    // Solid green presence dot
                                    div()
                                        .absolute()
                                        .right(px(-2.0))
                                        .bottom(px(-2.0))
                                        .size(px(8.0))
                                        .rounded_full()
                                        .bg(t.presence_green)
                                        .border_1()
                                        .border_color(if is_active {
                                            t.sidebar_active
                                        } else {
                                            t.sidebar_bg
                                        })
                                } else {
                                    // Authentic Slack hollow presence ring for offline/away
                                    div()
                                        .absolute()
                                        .right(px(-2.0))
                                        .bottom(px(-2.0))
                                        .size(px(8.0))
                                        .rounded_full()
                                        .bg(if is_active {
                                            t.sidebar_active
                                        } else {
                                            t.sidebar_bg
                                        })
                                        .border_1()
                                        .border_color(t.sidebar_text_muted)
                                })
                                .into_any_element()
                        }
                    })
                    .child(
                        div()
                            .text_size(px(15.0))
                            .truncate()
                            .font_weight(if has_unread {
                                gpui::FontWeight::BOLD
                            } else if is_active {
                                gpui::FontWeight::MEDIUM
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
                    .gap_1p5()
                    .when(has_huddle, |d| {
                        d.child(
                            svg()
                                .path("icons/headphones.svg")
                                .size(px(14.0))
                                .text_color(t.presence_green),
                        )
                    })
                    .when(show_red_pill, |d| {
                        d.child(
                            div()
                                .h(px(18.0))
                                .px(px(6.0))
                                .rounded_full()
                                .bg(t.mention_red)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.0))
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
            .rounded(px(8.0))
            .bg(t.huddle_card_bg)
            .border_1()
            .border_color(t.huddle_card_border)
            .flex()
            .flex_col()
            .gap_2p5()
            .child(
                div()
                    .id("huddle-open-stage")
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.right_pane = RightPane::Huddle;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .size(px(28.0))
                                    .rounded(px(6.0))
                                    .bg(rgba(0x2BAC762E))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path("icons/headphones.svg")
                                            .size(px(15.0))
                                            .text_color(t.presence_green),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(rgb(0xFFFFFF))
                                            .child(ch_name),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(t.presence_green)
                                            .child(format!(
                                                "{} in huddle · {}",
                                                huddle.participants.len(),
                                                if speaking { "Speaking" } else { "Stream SFU" }
                                            )),
                                    ),
                            ),
                    ),
            )
            // Compact circular monochrome icon buttons matching real Slack huddle footer
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .child(self.huddle_icon_btn(
                        "mini-mic",
                        if huddle.mic_muted {
                            "icons/mic-off.svg"
                        } else {
                            "icons/mic.svg"
                        },
                        huddle.mic_muted,
                        false,
                        cx,
                        BackendCommand::ToggleHuddleMic,
                    ))
                    .child(self.huddle_icon_btn(
                        "mini-deaf",
                        if huddle.deafened {
                            "icons/volume-off.svg"
                        } else {
                            "icons/volume.svg"
                        },
                        huddle.deafened,
                        false,
                        cx,
                        BackendCommand::ToggleHuddleDeafen,
                    ))
                    .child(self.huddle_icon_btn(
                        "mini-cam",
                        "icons/video.svg",
                        huddle.camera_enabled,
                        false,
                        cx,
                        BackendCommand::ToggleHuddleCamera,
                    ))
                    .child(self.huddle_icon_btn(
                        "huddle-leave-mini",
                        "icons/phone-off.svg",
                        false,
                        true,
                        cx,
                        BackendCommand::LeaveHuddle,
                    )),
            )
    }

    fn huddle_icon_btn(
        &self,
        id: &'static str,
        icon_path: &'static str,
        active: bool,
        danger: bool,
        cx: &mut Context<Self>,
        cmd: BackendCommand,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex_1()
            .h(px(32.0))
            .rounded(px(6.0))
            .bg(if danger {
                rgb(0xCD2553).into()
            } else if active {
                rgba(0xFFFFFF2E)
            } else {
                rgba(0xFFFFFF12)
            })
            .hover(|s| {
                s.bg(if danger {
                    rgb(0xE01E5A).into()
                } else {
                    rgba(0xFFFFFF24)
                })
            })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, _| {
                this.backend.send(cmd.clone());
            }))
            .child(svg().path(icon_path).size(px(15.0)).text_color(rgb(0xFFFFFF)))
    }
}
