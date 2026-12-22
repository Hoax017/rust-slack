use crate::app::{RightPane, SlackApp};
use fast_slack_core::{ChannelKind, SlackMessage, reaction_emoji};
use gpui::{Context, Focusable, SharedString, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_message_stage(&self, cx: &mut Context<Self>) -> impl IntoElement {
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

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas_bg)
            .flex()
            .flex_col()
            // Channel / DM Header
            .child(
                div()
                    .h(px(48.0))
                    .flex_none()
                    .px_4()
                    .border_b_1()
                    .border_color(t.border_subtle)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child(match ch {
                                        Some(c) => match c.kind {
                                            ChannelKind::Public => format!("# {}", c.name),
                                            ChannelKind::Private => format!("🔒 {}", c.name),
                                            ChannelKind::Dm => c.name.clone(),
                                        },
                                        None => "Loading workspace…".into(),
                                    }),
                            )
                            .when_some(ch.filter(|c| !c.topic.is_empty()), |d, c| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_muted)
                                        .truncate()
                                        .child(format!("·  {}", c.topic)),
                                )
                            }),
                    )
                    // Header actions: Member count, Huddle button, Canvas button
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when_some(ch, |d, c| {
                                d.child(
                                    div()
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(t.border)
                                        .text_xs()
                                        .text_color(t.text_secondary)
                                        .child(format!("👥 {}", c.member_ids.len())),
                                )
                            })
                            .child(
                                div()
                                    .id("header-huddle-btn")
                                    .px_2p5()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(if in_this_huddle {
                                        t.huddle_card_border
                                    } else {
                                        t.border
                                    })
                                    .bg(if in_this_huddle {
                                        t.huddle_card_bg
                                    } else {
                                        t.surface_bg
                                    })
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(if in_this_huddle {
                                        rgb(0x86EFAC).into()
                                    } else {
                                        t.text_primary
                                    })
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_huddle_for_active_channel(cx);
                                    }))
                                    .child(if in_this_huddle {
                                        "🎧 In Huddle"
                                    } else {
                                        "🎧 Huddle"
                                    }),
                            )
                            .child(
                                div()
                                    .id("header-canvas-btn")
                                    .px_2p5()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(if self.right_pane == RightPane::Canvas {
                                        t.link_blue
                                    } else {
                                        t.border
                                    })
                                    .bg(if self.right_pane == RightPane::Canvas {
                                        t.reaction_active_bg
                                    } else {
                                        t.surface_bg
                                    })
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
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
                                    .child("📄 Canvas"),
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
                            .px_4()
                            .py_2()
                            .bg(t.huddle_card_bg)
                            .border_b_1()
                            .border_color(t.huddle_card_border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0xD1FAE5))
                                    .child(format!("🎧 Live Huddle active with {names}")),
                            )
                            .child(
                                div()
                                    .id("banner-join-huddle")
                                    .px_2p5()
                                    .py_0p5()
                                    .rounded_md()
                                    .bg(t.presence_green)
                                    .text_xs()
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
                        .px_4()
                        .py_1p5()
                        .bg(rgba(0xCD255333))
                        .text_xs()
                        .text_color(rgb(0xFCA5A5))
                        .child(err),
                )
            })
            // Scrollable Message Feed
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

                        // Channel intro header at top of feed
                        elements.push(
                            div()
                                .px_5()
                                .pt_2()
                                .pb_4()
                                .border_b_1()
                                .border_color(t.border_subtle)
                                .mb_2()
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child(match c.kind {
                                            ChannelKind::Public => format!("Welcome to #{}", c.name),
                                            ChannelKind::Private => {
                                                format!("🔒 Private group: {}", c.name)
                                            }
                                            ChannelKind::Dm => format!("Direct message with {}", c.name),
                                        }),
                                )
                                .child(
                                    div()
                                        .mt_1()
                                        .text_xs()
                                        .text_color(t.text_secondary)
                                        .child(if c.topic.is_empty() {
                                            "Real-time messages powered natively by Stream Chat WSS in pure Rust."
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

                        // During automated 120fps scroll stress benchmark, pad synthetic rows so
                        // Metal scrolls through a deep multi-screen timeline.
                        if self.bench_scroll_active {
                            for i in 0..80 {
                                elements.push(
                                    div()
                                        .px_5()
                                        .py_1p5()
                                        .text_sm()
                                        .text_color(t.text_secondary)
                                        .child(format!("Benchmark timeline row #{i} — 120Hz Metal scroll verification"))
                                        .into_any_element(),
                                );
                            }
                        }

                        d.children(elements)
                    }),
            )
            // Typing indicator strip
            .child(
                div()
                    .h(px(20.0))
                    .flex_none()
                    .px_5()
                    .flex()
                    .items_center()
                    .text_xs()
                    .text_color(t.text_muted)
                    .child(typing_label.unwrap_or_default()),
            )
            // Slack-faithful Message Composer Card
            .child(
                div()
                    .mx_4()
                    .mb_4()
                    .rounded_lg()
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .flex_col()
                    // Formatting toolbar
                    .child(
                        div()
                            .px_2p5()
                            .py_1p5()
                            .border_b_1()
                            .border_color(t.border_subtle)
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(self.fmt_btn("fmt-b", "B", "**", "**", cx))
                            .child(self.fmt_btn("fmt-i", "I", "_", "_", cx))
                            .child(self.fmt_btn("fmt-s", "S", "~~", "~~", cx))
                            .child(self.fmt_btn("fmt-code", "</>", "`", "`", cx))
                            .child(self.fmt_btn("fmt-list", "• List", "\n- ", "", cx)),
                    )
                    // Input field
                    .child(div().px_3().py_2().child(self.composer_input.clone()))
                    // Bottom bar (quick emoji + send button)
                    .child(
                        div()
                            .px_2p5()
                            .pb_2()
                            .pt_1()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(self.emoji_insert_btn("ins-rocket", "🚀", cx))
                                    .child(self.emoji_insert_btn("ins-thumbs", "👍", cx))
                                    .child(self.emoji_insert_btn("ins-fire", "🔥", cx))
                                    .child(self.emoji_insert_btn("ins-crab", "🦀", cx))
                                    .child(
                                        div()
                                            .ml_2()
                                            .text_xs()
                                            .text_color(t.text_muted)
                                            .child("Enter to send · Shift+Enter for newline"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("composer-send-btn")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(if composer_non_empty {
                                        t.send_green
                                    } else {
                                        t.border_subtle
                                    })
                                    .when(composer_non_empty, |d| {
                                        d.hover(|s| s.bg(t.send_green_hover))
                                    })
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(if composer_non_empty {
                                        rgb(0xFFFFFF).into()
                                    } else {
                                        t.text_muted
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let txt = this.composer_input.read(cx).value().trim().to_string();
                                        if !txt.is_empty() {
                                            this.composer_input.update(cx, |i, cx| i.clear(cx));
                                            this.send_channel_message(txt, cx);
                                        }
                                    }))
                                    .child("Send ➤"),
                            ),
                    ),
            )
    }

    fn fmt_btn(
        &self,
        id: &'static str,
        label: &'static str,
        prefix: &'static str,
        suffix: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .px_2()
            .py_0p5()
            .rounded_sm()
            .text_xs()
            .font_weight(gpui::FontWeight::SEMIBOLD)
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

    fn emoji_insert_btn(
        &self,
        id: &'static str,
        emoji: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .px_1p5()
            .py_0p5()
            .rounded_sm()
            .text_sm()
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.composer_input.update(cx, |inp, cx| {
                    inp.insert_str(emoji, cx);
                });
                let fh = this.composer_input.read(cx).focus_handle(cx);
                window.focus(&fh);
            }))
            .child(emoji)
    }

    fn render_date_divider(&self, label: &str) -> impl IntoElement {
        let t = self.theme;
        div()
            .my_2()
            .px_5()
            .flex()
            .items_center()
            .gap_3()
            .child(div().flex_1().h(px(1.0)).bg(t.border_subtle))
            .child(
                div()
                    .px_3()
                    .py_0p5()
                    .rounded_full()
                    .bg(t.canvas_bg)
                    .border_1()
                    .border_color(t.border)
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(t.text_secondary)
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

        div()
            .id(SharedString::from(format!("msg-{mid}")))
            .group("msg-row")
            .px_5()
            .py(if compact { px(3.0) } else { px(6.0) })
            .hover(|s| s.bg(t.surface_hover))
            .flex()
            .items_start()
            .gap_3()
            .when(msg.pending, |d| d.opacity(0.65))
            // Left column: 36x36 rounded avatar OR compact timestamp gutter
            .child(if compact {
                div()
                    .w(px(36.0))
                    .flex_none()
                    .pt(px(2.0))
                    .text_xs()
                    .text_color(t.text_muted)
                    .text_right()
                    .child(msg.display_time.clone())
                    .into_any_element()
            } else {
                div()
                    .size(px(36.0))
                    .flex_none()
                    .mt(px(2.0))
                    .rounded_md()
                    .bg(rgb(msg.author_color))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(0xFFFFFF))
                    .child(msg.author_initials.clone())
                    .into_any_element()
            })
            // Right column: author header, body, reactions, thread bar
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
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(t.text_primary)
                                                .child(msg.author_name.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(t.text_muted)
                                                .child(msg.display_time.clone()),
                                        ),
                                )
                                // Quick message actions (react / thread reply)
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(self.quick_react_btn(&mid, "thumbsup", "👍", cx))
                                        .child(self.quick_react_btn(&mid, "rocket", "🚀", cx))
                                        .child({
                                            let tid = mid.clone();
                                            div()
                                                .id(SharedString::from(format!("reply-btn-{tid}")))
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded_sm()
                                                .text_xs()
                                                .text_color(t.text_muted)
                                                .cursor_pointer()
                                                .hover(|s| s.bg(t.surface_bg).text_color(t.text_primary))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.open_thread(tid.clone(), cx);
                                                }))
                                                .child("💬 Reply")
                                        }),
                                ),
                        )
                    })
                    // Message body
                    .child(
                        div()
                            .text_sm()
                            .text_color(t.text_primary)
                            .child(msg.text.clone()),
                    )
                    // Emoji reaction pills
                    .when(!msg.reactions.is_empty(), |d| {
                        d.child(
                            div()
                                .mt_1()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1p5()
                                .children(msg.reactions.iter().map(|r| {
                                    let r_mid = mid.clone();
                                    let r_kind = r.kind.clone();
                                    let r_me = r.reacted_by_me;
                                    div()
                                        .id(SharedString::from(format!("react-{r_mid}-{r_kind}")))
                                        .px_2()
                                        .py_0p5()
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
                                        .text_xs()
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
                    // Thread reply preview bar
                    .when(msg.reply_count > 0, |d| {
                        let tid = mid.clone();
                        let count = msg.reply_count;
                        d.child(
                            div()
                                .id(SharedString::from(format!("thread-bar-{tid}")))
                                .mt_1()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .w(px(220.0))
                                .hover(|s| s.bg(t.surface_bg))
                                .flex()
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_thread(tid.clone(), cx);
                                }))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.link_blue)
                                        .child(if count == 1 {
                                            "1 reply".to_string()
                                        } else {
                                            format!("{count} replies")
                                        }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_muted)
                                        .child("View thread →"),
                                ),
                        )
                    }),
            )
    }

    fn quick_react_btn(
        &self,
        msg_id: &str,
        kind: &'static str,
        emoji: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let mid = msg_id.to_string();
        div()
            .id(SharedString::from(format!("qreact-{mid}-{kind}")))
            .px_1()
            .py_0p5()
            .rounded_sm()
            .text_xs()
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_bg))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_reaction(mid.clone(), kind.to_string(), false, cx);
            }))
            .child(emoji)
    }
}
