use crate::app::{RightPane, SlackApp};
use fast_slack_core::{ChannelKind, SlackMessage, reaction_emoji};
use gpui::{AnyElement, Context, Focusable, SharedString, Window, div, prelude::*, px, rgb, rgba, svg};

impl SlackApp {
    pub fn render_message_stage(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ch = self.active_channel();
        let in_this_huddle = self
            .active_huddle
            .as_ref()
            .is_some_and(|h| h.channel_id == self.active_channel_id);

        let typing_label = self
            .typing_users
            .get(&self.active_channel_id)
            .filter(|set| !set.is_empty())
            .map(|set| {
                let names: Vec<String> = set
                    .iter()
                    .map(|uid| {
                        self.users
                            .get(uid)
                            .map(|u| u.name.clone())
                            .unwrap_or_else(|| uid.clone())
                    })
                    .collect();
                if names.len() == 1 {
                    format!("{} is typing…", names[0])
                } else {
                    format!("{} are typing…", names.join(", "))
                }
            });

        let composer_non_empty = !self.composer_input.read(cx).value().trim().is_empty();
        let composer_focused = self.composer_input.read(cx).focus_handle(cx).is_focused(window);
        let canvas_tab_active = self.right_pane == RightPane::Canvas;

        // Overlapping member avatar stack (up to 3 members)
        let member_avatars: Vec<(String, u32)> = ch
            .map(|c| {
                c.member_ids
                    .iter()
                    .take(3)
                    .map(|id| {
                        self.users
                            .get(id)
                            .map(|u| (u.initials.clone(), u.avatar_color))
                            .unwrap_or_else(|| (id.chars().take(2).collect::<String>().to_uppercase(), 0x1264A3))
                    })
                    .collect()
            })
            .unwrap_or_default();

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas_bg)
            .flex()
            .flex_col()
            // 1. Channel / DM Header (49px, Slack IA4 layout)
            .child(
                div()
                    .h(px(49.0))
                    .flex_none()
                    .px_5()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(match ch {
                                Some(c) => match c.kind {
                                    ChannelKind::Public => svg()
                                        .path("icons/hash.svg")
                                        .size(px(17.0))
                                        .text_color(t.text_primary)
                                        .into_any_element(),
                                    ChannelKind::Private => svg()
                                        .path("icons/lock.svg")
                                        .size(px(16.0))
                                        .text_color(t.text_primary)
                                        .into_any_element(),
                                    ChannelKind::Dm => {
                                        let peer = c
                                            .dm_peer_id(&self.current_user_id)
                                            .and_then(|pid| self.users.get(pid));
                                        let col = peer.map(|u| u.avatar_color).unwrap_or(0x1264A3);
                                        let init = peer
                                            .map(|u| u.initials.clone())
                                            .unwrap_or_else(|| "DM".into());
                                        div()
                                            .size(px(24.0))
                                            .rounded(px(5.0))
                                            .bg(rgb(col))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(10.0))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(rgb(0xFFFFFF))
                                            .child(init)
                                            .into_any_element()
                                    }
                                },
                                None => div().into_any_element(),
                            })
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child(match ch {
                                        Some(c) => c.name.clone(),
                                        None => "Loading…".into(),
                                    }),
                            )
                            .when_some(ch, |d, c| {
                                d.child(
                                    svg()
                                        .path(if c.starred {
                                            "icons/star-filled.svg"
                                        } else {
                                            "icons/star.svg"
                                        })
                                        .size(px(14.0))
                                        .text_color(if c.starred {
                                            rgb(0xECB22E).into()
                                        } else {
                                            t.text_muted
                                        }),
                                )
                            })
                            .when_some(ch.filter(|c| !c.topic.is_empty()), |d, c| {
                                d.child(
                                    div()
                                        .ml_1()
                                        .text_size(px(13.0))
                                        .text_color(t.text_muted)
                                        .truncate()
                                        .child(c.topic.clone()),
                                )
                            }),
                    )
                    // Right: Overlapping member avatar stack + Split [Huddle | ▾] pill + More icon
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when_some(ch, |d, c| {
                                d.child(
                                    div()
                                        .h(px(28.0))
                                        .px_2()
                                        .rounded(px(6.0))
                                        .border_1()
                                        .border_color(t.border)
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .children(member_avatars.into_iter().enumerate().map(
                                                    |(idx, (init, col))| {
                                                        div()
                                                            .when(idx > 0, |x| x.ml(px(-5.0)))
                                                            .size(px(20.0))
                                                            .rounded(px(4.0))
                                                            .bg(rgb(col))
                                                            .border_1()
                                                            .border_color(t.canvas_bg)
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .text_size(px(9.0))
                                                            .font_weight(gpui::FontWeight::BOLD)
                                                            .text_color(rgb(0xFFFFFF))
                                                            .child(init)
                                                    },
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(t.text_secondary)
                                                .child(c.member_ids.len().to_string()),
                                        ),
                                )
                            })
                            // Split Huddle pill: [🎧 Huddle | ▾]
                            .child(
                                div()
                                    .id("header-huddle-btn")
                                    .h(px(28.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(if in_this_huddle {
                                        t.presence_green
                                    } else {
                                        t.border
                                    })
                                    .bg(if in_this_huddle {
                                        rgba(0x2BAC7624)
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_huddle_for_active_channel(cx);
                                    }))
                                    .child(
                                        div()
                                            .px_2()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                svg()
                                                    .path("icons/headphones.svg")
                                                    .size(px(15.0))
                                                    .text_color(if in_this_huddle {
                                                        t.presence_green
                                                    } else {
                                                        t.text_secondary
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(if in_this_huddle {
                                                        t.presence_green
                                                    } else {
                                                        t.text_primary
                                                    })
                                                    .child(if in_this_huddle {
                                                        "Live"
                                                    } else {
                                                        "Huddle"
                                                    }),
                                            ),
                                    )
                                    .child(div().w(px(1.0)).h(px(16.0)).bg(t.border))
                                    .child(
                                        div()
                                            .px_1p5()
                                            .flex()
                                            .items_center()
                                            .child(
                                                svg()
                                                    .path("icons/chevron-down.svg")
                                                    .size(px(12.0))
                                                    .text_color(t.text_secondary),
                                            ),
                                    ),
                            )
                            // Compact More ⋮ button
                            .child(
                                div()
                                    .id("header-more-btn")
                                    .size(px(28.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.right_pane = if this.right_pane == RightPane::Canvas {
                                            RightPane::None
                                        } else {
                                            RightPane::Canvas
                                        };
                                        cx.notify();
                                    }))
                                    .child(
                                        svg()
                                            .path("icons/more-vert.svg")
                                            .size(px(16.0))
                                            .text_color(t.text_secondary),
                                    ),
                            ),
                    ),
            )
            // 2. Signature Slack IA4 36px Channel Tabs / Bookmarks Bar (Messages | Canvas | Files | +)
            .child(
                div()
                    .h(px(36.0))
                    .flex_none()
                    .px_5()
                    .border_b_1()
                    .border_color(t.border_subtle)
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(self.channel_tab_item(
                        "tab-messages",
                        "icons/dms.svg",
                        "Messages",
                        !canvas_tab_active,
                        cx,
                        |this, cx| {
                            if this.right_pane == RightPane::Canvas {
                                this.right_pane = RightPane::None;
                                cx.notify();
                            }
                        },
                    ))
                    .child(self.channel_tab_item(
                        "tab-canvas",
                        "icons/canvas.svg",
                        "Canvas",
                        canvas_tab_active,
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
                    .child(self.channel_tab_item(
                        "tab-files",
                        "icons/files.svg",
                        "Files",
                        false,
                        cx,
                        |_this, _cx| {},
                    ))
                    .child(
                        div()
                            .id("tab-add")
                            .size(px(24.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .child(
                                svg()
                                    .path("icons/plus.svg")
                                    .size(px(14.0))
                                    .text_color(t.text_muted),
                            ),
                    ),
            )
            // Optional active-huddle banner when peer started a huddle in this channel
            .when_some(
                ch.filter(|c| !c.active_huddle_users.is_empty() && !in_this_huddle),
                |d, c| {
                    let names = c.active_huddle_users.join(", ");
                    d.child(
                        div()
                            .px_5()
                            .py_2()
                            .bg(rgba(0x2BAC761E))
                            .border_b_1()
                            .border_color(rgba(0x2BAC7655))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        svg()
                                            .path("icons/headphones.svg")
                                            .size(px(15.0))
                                            .text_color(t.presence_green),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(t.text_primary)
                                            .child(format!("Live Huddle active with {names}")),
                                    ),
                            )
                            .child(
                                div()
                                    .id("banner-join-huddle")
                                    .px_3()
                                    .py_1()
                                    .rounded(px(6.0))
                                    .bg(t.presence_green)
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_huddle_for_active_channel(cx);
                                    }))
                                    .child("Join Huddle"),
                            ),
                    )
                },
            )
            // Optional error banner
            .when_some(self.status_error.clone(), |d, err| {
                d.child(
                    div()
                        .px_5()
                        .py_1p5()
                        .bg(rgba(0xCD255333))
                        .text_size(px(12.0))
                        .text_color(rgb(0xFCA5A5))
                        .child(err),
                )
            })
            // 3. Scrollable Message Feed
            .child(
                div()
                    .id("message-feed-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.feed_scroll)
                    .py_3()
                    .flex()
                    .flex_col()
                    .when_some(ch, |d, c| {
                        let mut prev_date = String::new();
                        let mut prev_author = String::new();
                        let mut elements = Vec::with_capacity(c.messages.len() + 2);

                        // Channel intro hero at top of feed
                        elements.push(
                            div()
                                .px_5()
                                .pt_3()
                                .pb_4()
                                .child(
                                    div()
                                        .text_size(px(22.0))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child(match c.kind {
                                            ChannelKind::Public => format!("# {}", c.name),
                                            ChannelKind::Private => format!("Private group: {}", c.name),
                                            ChannelKind::Dm => c.name.clone(),
                                        }),
                                )
                                .child(
                                    div()
                                        .mt_1()
                                        .text_size(px(14.0))
                                        .text_color(t.text_secondary)
                                        .child(if c.topic.is_empty() {
                                            "This is the very beginning of your direct message history — powered live by Stream Chat WSS."
                                                .to_string()
                                        } else {
                                            c.topic.clone()
                                        }),
                                )
                                .into_any_element(),
                        );

                        for msg in &c.messages {
                            if msg.date_label != prev_date {
                                prev_date = msg.date_label.clone();
                                prev_author.clear();
                                elements.push(self.render_date_divider(&prev_date).into_any_element());
                            }
                            let compact = msg.user_id == prev_author;
                            prev_author = msg.user_id.clone();
                            elements.push(self.render_message_row(msg, compact, cx).into_any_element());
                        }

                        if self.bench_scroll_active {
                            for i in 0..80 {
                                elements.push(
                                    div()
                                        .px_5()
                                        .py_1p5()
                                        .text_size(px(15.0))
                                        .text_color(t.text_secondary)
                                        .child(format!("Benchmark timeline row #{i} — 120Hz Metal scroll verification"))
                                        .into_any_element(),
                                );
                            }
                        }

                        d.children(elements)
                    }),
            )
            // 4. Typing indicator strip
            .child(
                div()
                    .h(px(20.0))
                    .flex_none()
                    .px_5()
                    .flex()
                    .items_center()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .child(typing_label.unwrap_or_default()),
            )
            // 5. Slack-Exact Message Composer Card (aligned flush with px_5 messages)
            .child(
                div()
                    .mx_5()
                    .mb_2()
                    .rounded(px(8.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(if composer_focused {
                        t.composer_border_focused
                    } else {
                        t.composer_border
                    })
                    .flex()
                    .flex_col()
                    // Grouped Formatting Toolbar (h=34px, no heavy divider line, subtle 1px vertical hairlines)
                    .child(
                        div()
                            .h(px(34.0))
                            .px_2()
                            .flex()
                            .items_center()
                            .gap_0p5()
                            .child(self.fmt_text_btn("fmt-b", "B", "**", "**", true, cx))
                            .child(self.fmt_text_btn("fmt-i", "I", "_", "_", false, cx))
                            .child(self.fmt_text_btn("fmt-s", "S", "~~", "~~", false, cx))
                            .child(div().mx_1().w(px(1.0)).h(px(16.0)).bg(t.border_subtle))
                            .child(self.fmt_svg_btn("fmt-link", "icons/link.svg", "[", "](https://)", cx))
                            .child(self.fmt_svg_btn("fmt-list", "icons/list.svg", "\n- ", "", cx))
                            .child(div().mx_1().w(px(1.0)).h(px(16.0)).bg(t.border_subtle))
                            .child(self.fmt_svg_btn("fmt-code", "icons/code.svg", "`", "`", cx)),
                    )
                    // Input field (min_h 40px, 15px Slack body size)
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .min_h(px(40.0))
                            .flex()
                            .items_center()
                            .child(self.composer_input.clone()),
                    )
                    // Bottom Monochrome Icon Toolbar + Slack Split Send Button ([paper-plane | ▾])
                    .child(
                        div()
                            .h(px(38.0))
                            .px_2()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    // Circular + attach icon
                                    .child(
                                        div()
                                            .id("comp-plus")
                                            .size(px(26.0))
                                            .rounded_full()
                                            .bg(rgba(0xFFFFFF12))
                                            .hover(|s| s.bg(t.surface_hover))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .child(
                                                svg()
                                                    .path("icons/plus.svg")
                                                    .size(px(14.0))
                                                    .text_color(t.text_secondary),
                                            ),
                                    )
                                    .child(self.composer_icon_btn("comp-smile", "icons/smile.svg", " 🚀", cx))
                                    .child(self.composer_icon_btn("comp-at", "icons/at.svg", "@", cx))
                                    .child(div().mx_0p5().w(px(1.0)).h(px(16.0)).bg(t.border_subtle))
                                    .child(self.composer_icon_btn("comp-video", "icons/video.svg", "", cx))
                                    .child(self.composer_icon_btn("comp-mic", "icons/mic.svg", "", cx))
                                    .child(div().mx_0p5().w(px(1.0)).h(px(16.0)).bg(t.border_subtle))
                                    .child(self.composer_icon_btn("comp-slash", "icons/slash.svg", "/", cx)),
                            )
                            // Slack Split Send Button: transparent when empty, #007A5A green when active!
                            .child(
                                div()
                                    .id("composer-send-btn")
                                    .h(px(28.0))
                                    .rounded(px(4.0))
                                    .bg(if composer_non_empty {
                                        t.send_green
                                    } else {
                                        rgba(0x00000000).into()
                                    })
                                    .when(composer_non_empty, |d| {
                                        d.hover(|s| s.bg(t.send_green_hover))
                                    })
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let txt = this.composer_input.read(cx).value().trim().to_string();
                                        if !txt.is_empty() {
                                            this.composer_input.update(cx, |i, cx| i.clear(cx));
                                            this.send_channel_message(txt, cx);
                                        }
                                    }))
                                    .child(
                                        div()
                                            .w(px(32.0))
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/send.svg")
                                                    .size(px(15.0))
                                                    .text_color(if composer_non_empty {
                                                        rgb(0xFFFFFF).into()
                                                    } else {
                                                        t.text_muted
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div().w(px(1.0)).h(px(16.0)).bg(if composer_non_empty {
                                            rgba(0xFFFFFF33)
                                        } else {
                                            rgba(0xFFFFFF14)
                                        }),
                                    )
                                    .child(
                                        div()
                                            .w(px(22.0))
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/chevron-down.svg")
                                                    .size(px(12.0))
                                                    .text_color(if composer_non_empty {
                                                        rgb(0xFFFFFF).into()
                                                    } else {
                                                        t.text_muted
                                                    }),
                                            ),
                                    ),
                            ),
                    ),
            )
            // Subtle bottom hint only when actively typing (exact Slack behavior)
            .child(
                div()
                    .h(px(18.0))
                    .flex_none()
                    .px_5()
                    .pb_1()
                    .flex()
                    .justify_end()
                    .text_size(px(11.0))
                    .text_color(t.text_muted)
                    .when(composer_non_empty, |d| {
                        d.child("Return to send · Shift+Return for new line")
                    }),
            )
    }

    fn channel_tab_item(
        &self,
        id: &'static str,
        icon_path: &'static str,
        label: &'static str,
        active: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut SlackApp, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .h_full()
            .px_1()
            .flex()
            .items_center()
            .gap_1p5()
            .border_b_2()
            .border_color(if active {
                t.link_blue
            } else {
                rgba(0x00000000).into()
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(
                svg()
                    .path(icon_path)
                    .size(px(14.0))
                    .text_color(if active { t.text_primary } else { t.text_muted }),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(if active {
                        gpui::FontWeight::SEMIBOLD
                    } else {
                        gpui::FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        t.text_primary
                    } else {
                        t.text_secondary
                    })
                    .child(label),
            )
    }

    fn fmt_text_btn(
        &self,
        id: &'static str,
        label: &'static str,
        prefix: &'static str,
        suffix: &'static str,
        bold: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .size(px(26.0))
            .rounded(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.0))
            .font_weight(if bold {
                gpui::FontWeight::BOLD
            } else {
                gpui::FontWeight::MEDIUM
            })
            .text_color(t.text_secondary)
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover).text_color(t.text_primary))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.composer_input.update(cx, |inp, cx| {
                    inp.wrap_selection(prefix, suffix, cx);
                });
                let fh = this.composer_input.read(cx).focus_handle(cx);
                window.focus(&fh);
            }))
            .child(label)
    }

    fn fmt_svg_btn(
        &self,
        id: &'static str,
        icon_path: &'static str,
        prefix: &'static str,
        suffix: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .size(px(26.0))
            .rounded(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.composer_input.update(cx, |inp, cx| {
                    inp.wrap_selection(prefix, suffix, cx);
                });
                let fh = this.composer_input.read(cx).focus_handle(cx);
                window.focus(&fh);
            }))
            .child(svg().path(icon_path).size(px(14.0)).text_color(t.text_secondary))
    }

    fn composer_icon_btn(
        &self,
        id: &'static str,
        icon_path: &'static str,
        insert_text: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .size(px(28.0))
            .rounded(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                if !insert_text.is_empty() {
                    this.composer_input.update(cx, |inp, cx| {
                        inp.insert_str(insert_text, cx);
                    });
                    let fh = this.composer_input.read(cx).focus_handle(cx);
                    window.focus(&fh);
                }
            }))
            .child(svg().path(icon_path).size(px(15.0)).text_color(t.text_secondary))
    }

    /// Flush Slack date divider (1px line meets the 28px pill with zero gap).
    fn render_date_divider(&self, label: &str) -> impl IntoElement {
        let t = self.theme;
        div()
            .my_2p5()
            .w_full()
            .flex()
            .items_center()
            .child(div().flex_1().h(px(1.0)).bg(t.border_subtle))
            .child(
                div()
                    .h(px(28.0))
                    .px_4()
                    .rounded_full()
                    .bg(t.canvas_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .text_size(px(13.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(t.text_primary)
                    .child(label.to_string()),
            )
            .child(div().flex_1().h(px(1.0)).bg(t.border_subtle))
    }

    pub fn render_message_row(
        &self,
        msg: &SlackMessage,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let mid = msg.id.clone();
        let short_time = msg
            .display_time
            .split_whitespace()
            .next()
            .unwrap_or(&msg.display_time)
            .to_string();

        div()
            .id(SharedString::from(format!("msg-{mid}")))
            .group("msg-row")
            .relative()
            .px_5()
            .py(if compact { px(3.0) } else { px(7.0) })
            .hover(|s| s.bg(t.row_hover))
            .flex()
            .items_start()
            .gap_2p5()
            .when(msg.pending, |d| d.opacity(0.65))
            // Left gutter: 36x36 rounded(8px) avatar OR hover-only compact timestamp
            .child(if compact {
                div()
                    .w(px(36.0))
                    .flex_none()
                    .pt(px(4.0))
                    .text_size(px(11.0))
                    .text_color(t.text_muted)
                    .text_right()
                    .opacity(0.0)
                    .group_hover("msg-row", |s| s.opacity(1.0))
                    .child(short_time)
                    .into_any_element()
            } else {
                div()
                    .size(px(36.0))
                    .flex_none()
                    .mt(px(2.0))
                    .rounded(px(8.0))
                    .bg(rgb(msg.author_color))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(0xFFFFFF))
                    .child(msg.author_initials.clone())
                    .into_any_element()
            })
            // Right column: author header, formatted markdown body, reactions, thread reply bar
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .when(!compact, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child(msg.author_name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.text_muted)
                                        .child(msg.display_time.clone()),
                                ),
                        )
                    })
                    // Inline Markdown formatted body (bold, italic, inline code pills, mentions)
                    .child(self.render_markdown_body(&msg.text))
                    // Emoji reaction pills
                    .when(!msg.reactions.is_empty(), |d| {
                        d.child(
                            div()
                                .mt_1()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1()
                                .children(msg.reactions.iter().map(|r| {
                                    let r_mid = mid.clone();
                                    let r_kind = r.kind.clone();
                                    let r_me = r.reacted_by_me;
                                    div()
                                        .id(SharedString::from(format!("react-{r_mid}-{r_kind}")))
                                        .h(px(24.0))
                                        .px_2()
                                        .rounded_full()
                                        .bg(if r_me {
                                            t.reaction_active_bg
                                        } else {
                                            t.reaction_bg
                                        })
                                        .border_1()
                                        .border_color(if r_me {
                                            t.reaction_active_border
                                        } else {
                                            t.border_subtle
                                        })
                                        .flex()
                                        .items_center()
                                        .text_size(px(12.0))
                                        .text_color(t.text_primary)
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_reaction(
                                                r_mid.clone(),
                                                r_kind.clone(),
                                                r_me,
                                                cx,
                                            );
                                        }))
                                        .child(format!("{} {}", reaction_emoji(&r.kind), r.count))
                                })),
                        )
                    })
                    // Rich Slack Thread Reply Preview Bar (avatar + N replies + chevron)
                    .when(msg.reply_count > 0, |d| {
                        let tid = mid.clone();
                        let count = msg.reply_count;
                        d.child(
                            div()
                                .id(SharedString::from(format!("thread-bar-{tid}")))
                                .mt_1()
                                .px_2()
                                .py_1()
                                .max_w(px(520.0))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(rgba(0x00000000))
                                .hover(|s| s.bg(t.canvas_bg).border_color(t.border_subtle))
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_thread(tid.clone(), cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .size(px(24.0))
                                                .rounded(px(4.0))
                                                .bg(rgb(msg.author_color))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(10.0))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(rgb(0xFFFFFF))
                                                .child(msg.author_initials.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(t.link_blue)
                                                .child(if count == 1 {
                                                    "1 reply".to_string()
                                                } else {
                                                    format!("{count} replies")
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(t.text_muted)
                                                .child("View thread"),
                                        ),
                                )
                                .child(
                                    svg()
                                        .path("icons/chevron-right.svg")
                                        .size(px(14.0))
                                        .text_color(t.text_muted),
                                ),
                        )
                    }),
            )
            // Floating Hover-Only Slack Message Action Bar (works on BOTH full and compact rows!)
            .child(
                div()
                    .absolute()
                    .top(px(-14.0))
                    .right(px(16.0))
                    .h(px(34.0))
                    .px_1()
                    .rounded(px(8.0))
                    .bg(t.canvas_bg)
                    .border_1()
                    .border_color(t.border)
                    .shadow_md()
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .opacity(0.0)
                    .group_hover("msg-row", |s| s.opacity(1.0))
                    .child(self.hover_react_btn(&mid, "check", "✅", cx))
                    .child(self.hover_react_btn(&mid, "eyes", "👀", cx))
                    .child(self.hover_react_btn(&mid, "rocket", "🚀", cx))
                    .child(self.hover_icon_btn(&mid, "smile", "icons/smile.svg", cx, |this, mid, cx| {
                        this.toggle_reaction(mid, "thumbsup".into(), false, cx);
                    }))
                    .child(self.hover_icon_btn(&mid, "reply", "icons/reply.svg", cx, |this, mid, cx| {
                        this.open_thread(mid, cx);
                    }))
                    .child(self.hover_icon_btn(&mid, "save", "icons/bookmark.svg", cx, |_this, _mid, _cx| {})),
            )
    }

    fn hover_react_btn(
        &self,
        msg_id: &str,
        kind: &'static str,
        emoji: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let mid = msg_id.to_string();
        div()
            .id(SharedString::from(format!("hreact-{mid}-{kind}")))
            .size(px(28.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(14.0))
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_reaction(mid.clone(), kind.to_string(), false, cx);
            }))
            .child(emoji)
    }

    fn hover_icon_btn(
        &self,
        msg_id: &str,
        tag: &'static str,
        icon_path: &'static str,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut SlackApp, String, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        let mid = msg_id.to_string();
        div()
            .id(SharedString::from(format!("hact-{mid}-{tag}")))
            .size(px(28.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                on_click(this, mid.clone(), cx);
            }))
            .child(svg().path(icon_path).size(px(15.0)).text_color(t.text_secondary))
    }

    /// Lightweight zero-bloat inline Slack Markdown renderer:
    /// `**bold**`, `` `inline code` `` (coral bordered pill), `@mention`/`#channel` blue pills, and multiline lists.
    fn render_markdown_body(&self, text: &str) -> impl IntoElement {
        let t = self.theme;
        div()
            .flex()
            .flex_col()
            .gap_0p5()
            .children(text.lines().map(|line| {
                let spans = parse_inline_spans(line);
                div()
                    .flex()
                    .flex_wrap()
                    .items_baseline()
                    .text_size(px(15.0))
                    .line_height(px(22.0))
                    .text_color(t.text_primary)
                    .children(spans.into_iter().map(|span| -> AnyElement {
                        match span {
                            MdSpan::Text(s) => div().child(s).into_any_element(),
                            MdSpan::Bold(s) => div()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(t.text_primary)
                                .child(s)
                                .into_any_element(),
                            MdSpan::Code(s) => div()
                                .mx(px(2.0))
                                .px(px(5.0))
                                .py(px(0.5))
                                .rounded(px(3.0))
                                .bg(t.code_bg)
                                .border_1()
                                .border_color(t.code_border)
                                .text_size(px(13.0))
                                .text_color(t.code_fg)
                                .child(s)
                                .into_any_element(),
                            MdSpan::Mention(s) => div()
                                .mx(px(1.0))
                                .px(px(4.0))
                                .rounded(px(4.0))
                                .bg(t.mention_pill_bg)
                                .text_color(t.link_blue)
                                .child(s)
                                .into_any_element(),
                        }
                    }))
            }))
    }
}

enum MdSpan {
    Text(String),
    Bold(String),
    Code(String),
    Mention(String),
}

fn parse_inline_spans(line: &str) -> Vec<MdSpan> {
    let mut out = Vec::new();
    let mut rest = line;

    while !rest.is_empty() {
        // Find earliest markdown delimiter (`**` or `` ` ``)
        let next_bold = rest.find("**");
        let next_code = rest.find('`');

        let earliest = match (next_bold, next_code) {
            (Some(b), Some(c)) => {
                if b <= c {
                    Some((b, true))
                } else {
                    Some((c, false))
                }
            }
            (Some(b), None) => Some((b, true)),
            (None, Some(c)) => Some((c, false)),
            (None, None) => None,
        };

        let Some((idx, is_bold)) = earliest else {
            push_text_with_mentions(rest, &mut out);
            break;
        };

        if idx > 0 {
            push_text_with_mentions(&rest[..idx], &mut out);
        }

        if is_bold {
            let after = &rest[idx + 2..];
            if let Some(end) = after.find("**") {
                out.push(MdSpan::Bold(after[..end].to_string()));
                rest = &after[end + 2..];
            } else {
                push_text_with_mentions(&rest[idx..], &mut out);
                break;
            }
        } else {
            let after = &rest[idx + 1..];
            if let Some(end) = after.find('`') {
                out.push(MdSpan::Code(after[..end].to_string()));
                rest = &after[end + 1..];
            } else {
                push_text_with_mentions(&rest[idx..], &mut out);
                break;
            }
        }
    }

    if out.is_empty() {
        out.push(MdSpan::Text(String::new()));
    }
    out
}

fn push_text_with_mentions(chunk: &str, out: &mut Vec<MdSpan>) {
    let mut buf = String::new();
    let mut chars = chunk.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if (ch == '@' || ch == '#')
            && (i == 0 || chunk[..i].ends_with(|c: char| c.is_whitespace()))
        {
            let mut end = i + ch.len_utf8();
            while let Some(&(j, c2)) = chars.peek() {
                if c2.is_alphanumeric() || c2 == '-' || c2 == '_' {
                    end = j + c2.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            if end > i + 1 {
                if !buf.is_empty() {
                    out.push(MdSpan::Text(std::mem::take(&mut buf)));
                }
                out.push(MdSpan::Mention(chunk[i..end].to_string()));
                continue;
            }
        }
        buf.push(ch);
    }
    if !buf.is_empty() {
        out.push(MdSpan::Text(buf));
    }
}
