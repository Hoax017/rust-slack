use gpui::Focusable as _;
use crate::app::{RightPane, SlackApp};
use crate::components::{icon_btn, mono_icon, user_avatar};
use crate::markdown::render_markdown_body;
use fast_slack_core::{ChannelKind, SlackChannel, SlackMessage, reaction_emoji};
use gpui::{Context, FontWeight, ObjectFit, SharedString, Window, div, img, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_message_stage(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
                let names: Vec<&str> = set
                    .iter()
                    .map(|uid| {
                        self.users
                            .get(uid)
                            .map(|u| u.name.as_str())
                            .unwrap_or(uid.as_str())
                    })
                    .collect();
                if names.len() == 1 {
                    format!("{} is typing…", names[0])
                } else {
                    format!("{} are typing…", names.join(", "))
                }
            });

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas_bg)
            .flex()
            .flex_col()
            // 1. Channel / DM Header (49px, Slack IA4 layout)
            .child(self.render_channel_header(ch, in_this_huddle, window.viewport_size().height, cx))
            // 2. Signature Slack IA4 36px Channel Tabs / Bookmarks Bar
            .child(self.render_channel_tabs(cx))
            // Optional active-huddle banner when peer started a huddle in this channel
            .when_some(
                ch.filter(|c| !c.active_huddle_users.is_empty() && !in_this_huddle),
                |d, c| d.child(self.render_huddle_banner(c, cx)),
            )
            // Optional error banner
            .when_some(self.status_error.as_deref(), |d, err| {
                d.child(
                    div()
                        .px_5()
                        .py_1p5()
                        .bg(rgba(0xCD255333))
                        .text_size(px(12.0))
                        .text_color(rgb(0xFCA5A5))
                        .child(err.to_string()),
                )
            })
            .children(self.anchor_bar(cx))
            // 3. Scrollable Message Feed
            .child(self.render_feed_scroll(ch, cx))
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
            .children(self.dm_paused_band())
            // 5. Slack-Exact Message Composer Card + bottom hint
            .child(self.render_composer(window, cx))
    }

    fn render_channel_header(
        &self,
        ch: Option<&SlackChannel>,
        in_this_huddle: bool,
        window_height: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let member_avatars: Vec<(String, String, u32)> = ch
            .map(|c| {
                c.member_ids
                    .iter()
                    .take(3)
                    .map(|id| {
                        self.users
                            .get(id)
                            .map(|u| (id.clone(), u.initials.clone(), u.avatar_color))
                            .unwrap_or_else(|| {
                                (
                                    id.clone(),
                                    id.chars().take(2).collect::<String>().to_uppercase(),
                                    0x1264A3,
                                )
                            })
                    })
                    .collect()
            })
            .unwrap_or_default();

        div()
            .relative()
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
                    // Where the conversation is filed, left of its name.
                    .when_some(ch, |d, c| d.child(self.section_button(c, cx)))
                    .child(match ch {
                        Some(c) => match c.kind {
                            ChannelKind::Public => {
                                mono_icon("icons/hash.svg", 16.0, t.text_primary).into_any_element()
                            }
                            ChannelKind::Private => {
                                mono_icon("icons/lock.svg", 15.0, t.text_primary).into_any_element()
                            }
                            ChannelKind::Dm => self.dm_header_avatar(c).into_any_element(),
                        },
                        None => div().into_any_element(),
                    })
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(match ch {
                                Some(c) => c.name.clone(),
                                None => "Loading…".into(),
                            }),
                    )
                    .when_some(
                        ch.filter(|c| !c.topic.is_empty() && c.kind != ChannelKind::Dm),
                        |d, c| {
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
            // Right: Clean borderless Slack 4.53 actions (overlapping avatars+count, 🎧 ▾, 🔔 ▾, 🔍, ⋮)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when_some(ch, |d, c| {
                        d.child(
                            div()
                                .h(px(28.0))
                                .px_1p5()
                                .rounded(px(6.0))
                                .hover(|s| s.bg(t.surface_hover))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .child(div().flex().items_center().children(
                                    member_avatars.into_iter().enumerate().map(
                                        |(idx, (uid, init, col))| {
                                            user_avatar(&uid, init, col, 22.0, 5.0, 9.0)
                                                .when(idx > 0, |x| x.ml(px(-4.0)))
                                                .border_1()
                                                .border_color(t.canvas_bg)
                                        },
                                    ),
                                ))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text_secondary)
                                        .child(c.member_ids.len().to_string()),
                                ),
                        )
                    })
                    // Clean borderless Huddle [🎧 ▾] button (green tint when live)
                    .when(!ch.is_some_and(|c| self.is_self_dm(&c.id)), |d| {
                        d.child(
                            div()
                                .id("header-huddle-btn")
                                .h(px(28.0))
                                .px_2()
                                .rounded(px(6.0))
                                .bg(if in_this_huddle {
                                    rgba(0x2BAC7624)
                                } else {
                                    rgba(0x00000000)
                                })
                                .flex()
                                .items_center()
                                .gap_1()
                                .cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_huddle_for_active_channel(cx);
                                }))
                                .child(mono_icon(
                                    "icons/headphones.svg",
                                    16.0,
                                    if in_this_huddle {
                                        t.presence_green
                                    } else {
                                        t.text_secondary
                                    },
                                ))
                                .child(mono_icon(
                                    "icons/chevron-down.svg",
                                    11.0,
                                    if in_this_huddle {
                                        t.presence_green
                                    } else {
                                        t.text_muted
                                    },
                                )),
                        )
                    })
                    .child(
                        icon_btn(
                            "header-bell-btn",
                            "icons/bell.svg",
                            28.0,
                            16.0,
                            6.0,
                            t.text_secondary,
                            t.surface_hover,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.bell_menu_open = !this.bell_menu_open;
                            cx.notify();
                        })),
                    )
                    .child(
                        icon_btn(
                            "header-search-btn",
                            "icons/search.svg",
                            28.0,
                            15.0,
                            6.0,
                            t.text_secondary,
                            t.surface_hover,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_quick_switcher(window, cx);
                        })),
                    )
                    .child(
                        icon_btn(
                            "header-more-btn",
                            "icons/more-vert.svg",
                            28.0,
                            16.0,
                            6.0,
                            t.text_secondary,
                            t.surface_hover,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.channel_menu_open = !this.channel_menu_open;
                            cx.notify();
                        })),
                    )
                    .when(self.bell_menu_open, |d| {
                        d.child(gpui::deferred(self.bell_menu(cx)))
                    })
                    .when(self.channel_menu_open, |d| {
                        d.child(gpui::deferred(self.render_channel_menu(cx)))
                    }),
            )
            // Anchored to the header itself, under the star, and never taller
            // than what is left of the window (top bar, border and header).
            .when(self.section_menu_open, |d| {
                let max_height = (window_height - px(100.0)).min(px(520.0)).max(px(120.0));
                d.child(gpui::deferred(self.section_menu(max_height, cx)))
            })
    }

    fn render_channel_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let starred = self.active_channel().is_some_and(|c| c.starred);
        let item = move |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_3()
                .py_1p5()
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .text_size(px(14.0))
                .text_color(t.text_primary)
                .child(label)
        };
        div()
            .id("channel-menu")
            .occlude()
            .absolute()
            .top(px(44.0))
            .right(px(12.0))
            .w(px(250.0))
            .py_1()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .flex()
            .flex_col()
            .child(
                item(
                    "menu-star",
                    if starred { "Retirer des favoris" } else { "Ajouter aux favoris" },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.channel_menu_open = false;
                    this.toggle_active_channel_star(cx);
                })),
            )
            .child(item("menu-move", "Déplacer vers…").on_click(cx.listener(
                |this, _, _, cx| {
                    this.channel_menu_open = false;
                    this.section_menu_open = false;
                    this.toggle_section_menu(cx);
                },
            )))
            .child(item("menu-search", "Rechercher dans la conversation").on_click(cx.listener(
                |this, _, window, cx| {
                    this.channel_menu_open = false;
                    this.open_quick_switcher(window, cx);
                },
            )))
            .child(item("menu-link", "Copier le lien").on_click(cx.listener(
                |this, _, _, cx| {
                    this.channel_menu_open = false;
                    this.copy_channel_link(cx);
                    cx.notify();
                },
            )))
    }

    fn render_channel_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let canvas_tab_active = self.right_pane == RightPane::Canvas;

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
                "icons/dms-filled.svg",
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
                    this.toggle_canvas_pane(cx);
                },
            ))
            .child(self.channel_tab_item(
                "tab-files",
                "icons/files.svg",
                "Files and links",
                false,
                cx,
                |this, cx| {
                    this.open_panel(fast_slack_core::PanelKind::Files, cx);
                },
            ))
            .child(
                icon_btn(
                    "tab-add",
                    "icons/plus.svg",
                    24.0,
                    14.0,
                    4.0,
                    t.text_muted,
                    t.surface_hover,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.add_menu_open = !this.add_menu_open;
                    cx.notify();
                })),
            )
            .relative()
            .when(self.add_menu_open, |d| {
                d.child(gpui::deferred(self.add_menu(cx)))
            })
    }

    fn render_huddle_banner(
        &self,
        ch: &SlackChannel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let names = ch.active_huddle_users.join(", ");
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
                    .child(mono_icon("icons/headphones.svg", 15.0, t.presence_green))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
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
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xFFFFFF))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_huddle_for_active_channel(cx);
                    }))
                    .child("Join Huddle"),
            )
    }

    fn render_feed_scroll(
        &self,
        ch: Option<&SlackChannel>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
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
                let mut prev_date: &str = "";
                let mut prev_author: &str = "";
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
                                .font_weight(FontWeight::BOLD)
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
                                    "This is the very beginning of your direct message history."
                                        .to_string()
                                } else {
                                    c.topic.clone()
                                }),
                        )
                        .into_any_element(),
                );

                for msg in &c.messages {
                    if msg.date_label.as_str() != prev_date {
                        prev_date = msg.date_label.as_str();
                        prev_author = "";
                        elements.push(self.render_date_divider(prev_date, cx).into_any_element());
                    }
                    let compact = msg.user_id.as_str() == prev_author;
                    prev_author = msg.user_id.as_str();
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
                                .child(format!(
                                    "Benchmark timeline row #{i} — 120Hz Metal scroll verification"
                                ))
                                .into_any_element(),
                        );
                    }
                }

                d.children(elements)
            })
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
                t.text_primary
            } else {
                rgba(0x00000000).into()
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(mono_icon(
                icon_path,
                14.0,
                if active { t.text_primary } else { t.text_muted },
            ))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        t.text_primary
                    } else {
                        t.text_secondary
                    })
                    .child(label),
            )
    }

    /// Flush Slack date divider with chevron (`Today ▾`), exact match to Slack 4.53.
    fn render_date_divider(&self, label: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let day = label.to_string();
        let menu = (self.date_menu.open.as_deref() == Some(label)).then(|| {
            gpui::deferred(
                div()
                    .absolute()
                    .top(px(32.0))
                    .left_0()
                    .child(self.date_menu_body(cx)),
            )
        });
        div()
            .my_2p5()
            .w_full()
            .flex()
            .items_center()
            .child(div().flex_1().h(px(1.0)).bg(t.border_subtle))
            .child(
                div()
                    .id(gpui::SharedString::from(format!("date-{label}")))
                    .relative()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.date_menu = Default::default();
                        this.date_menu.open = Some(day.clone());
                        cx.notify();
                    }))
                    .children(menu)
                    .h(px(28.0))
                    .px_3p5()
                    .rounded_full()
                    .bg(t.canvas_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_primary)
                    .child(label.to_string())
                    .child(mono_icon("icons/chevron-down.svg", 11.0, t.text_muted)),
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
        let reacted = |kind: &str| {
            msg.reactions
                .iter()
                .any(|r| r.kind == kind && r.reacted_by_me)
        };

        div()
            .id(SharedString::from(format!("msg-{mid}")))
            // Message text cannot be selected: a right click copies it whole.
            .on_mouse_down(gpui::MouseButton::Right, {
                let text = fast_slack_core::plain_text(&msg.text);
                move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()))
            })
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
                    // `invisible`, not transparent: a hidden bar must not take clicks.
                    .invisible()
                    .group_hover("msg-row", |s| s.visible())
                    .child(short_time)
                    .into_any_element()
            } else {
                user_avatar(
                    &msg.user_id,
                    msg.author_initials.clone(),
                    msg.author_color,
                    36.0,
                    8.0,
                    13.0,
                )
                .flex_none()
                .mt(px(2.0))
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
                                        .font_weight(FontWeight::BOLD)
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
                    .child({
                        if let Some(meta) = msg.text.strip_prefix("[huddle]") {
                            let details = meta.trim().to_string();
                            div()
                                .mt_1()
                                .max_w(px(380.0))
                                .px_3()
                                .py_2p5()
                                .rounded(px(10.0))
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .gap_2p5()
                                .child(
                                    div()
                                        .size(px(34.0))
                                        .flex_none()
                                        .rounded(px(8.0))
                                        .bg(rgba(0x2BAC7624))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(mono_icon(
                                            "icons/headphones.svg",
                                            17.0,
                                            t.presence_green,
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text_primary)
                                                .child("A huddle happened"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(t.text_muted)
                                                .child(details),
                                        ),
                                )
                                .into_any_element()
                        } else if msg.text.contains("[image:bench_trace.png]") {
                            let clean_text = msg
                                .text
                                .replace("[image:bench_trace.png]", "")
                                .trim()
                                .to_string();
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .when(!clean_text.is_empty(), |d| {
                                    d.child(render_markdown_body(&format!("feed:{}", msg.id), &clean_text, t, cx))
                                })
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.text_muted)
                                        .child("m4_pro_memory_trace.png  (44 KB) ▾"),
                                )
                                .child(
                                    div()
                                        .w(px(360.0))
                                        .h(px(199.0))
                                        .rounded(px(8.0))
                                        .overflow_hidden()
                                        .border_1()
                                        .border_color(t.border)
                                        .bg(rgb(0x161922))
                                        .child(
                                            img("attachments/bench_trace.png")
                                                .size_full()
                                                .rounded(px(8.0))
                                                .object_fit(ObjectFit::Contain),
                                        ),
                                )
                                .into_any_element()
                        } else if msg
                            .text
                            .contains([fast_slack_core::AUDIO_MARK, fast_slack_core::FILE_MARK])
                        {
                            let (clips, text): (Vec<&str>, Vec<&str>) = msg
                                .text
                                .lines()
                                .partition(|l| l.starts_with(fast_slack_core::AUDIO_MARK));
                            let (files, text): (Vec<&str>, Vec<&str>) = text
                                .into_iter()
                                .partition(|l| l.starts_with(fast_slack_core::FILE_MARK));
                            let files: Vec<_> = files
                                .into_iter()
                                .filter_map(fast_slack_core::FileAttachment::from_line)
                                .collect();
                            let sending = msg.pending && msg.id.starts_with("upload:") && !files.is_empty();
                            div()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .when(!text.is_empty(), |d| {
                                    d.child(render_markdown_body(&format!("feed:{}", msg.id), &text.join("\n"), t, cx))
                                })
                                .children(
                                    clips
                                        .into_iter()
                                        .filter_map(fast_slack_core::AudioClip::from_line)
                                        .map(|clip| self.clip_card(clip, cx)),
                                )
                                .when(!files.is_empty(), |d| {
                                    d.child(self.file_list(&msg.id, files, cx))
                                })
                                .when(sending, |d| d.child(crate::files::sending_label()))
                                .into_any_element()
                        } else {
                            render_markdown_body(&format!("feed:{}", msg.id), &msg.text, t, cx).into_any_element()
                        }
                    })
                    .when(msg.edited, |d| {
                        d.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(t.text_muted)
                                .child("(modifié)"),
                        )
                    })
                    .children(self.link_cards(&msg.id, &msg.previews, cx))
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
                                        .map(|d| {
                                            let key = format!(":{}:", r.kind);
                                            match fast_slack_core::avatars::photo(&key) {
                                                Some(path) => d
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .child(gpui::img(path).size(px(16.0)))
                                                    .child(r.count.to_string()),
                                                None => d.child(format!(
                                                    "{} {}",
                                                    reaction_emoji(&r.kind),
                                                    r.count
                                                )),
                                            }
                                        })
                                })),
                        )
                    })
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
                                        .child(user_avatar(
                                            &msg.user_id,
                                            msg.author_initials.clone(),
                                            msg.author_color,
                                            24.0,
                                            4.0,
                                            10.0,
                                        ))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::BOLD)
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
                                .child(mono_icon("icons/chevron-right.svg", 14.0, t.text_muted)),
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
                    // `invisible`, not transparent: a hidden bar must not take clicks.
                    .invisible()
                    .group_hover("msg-row", |s| s.visible())
                    .child(self.hover_react_btn(&mid, "white_check_mark", "✅", reacted("white_check_mark"), cx))
                    .child(self.hover_react_btn(&mid, "eyes", "👀", reacted("eyes"), cx))
                    .child(self.hover_react_btn(&mid, "rocket", "🚀", reacted("rocket"), cx))
                    .child({
                        let id = mid.clone();
                        icon_btn(
                            SharedString::from(format!("hact-{mid}-smile")),
                            "icons/smile.svg",
                            28.0,
                            15.0,
                            6.0,
                            t.text_secondary,
                            t.surface_hover,
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_emoji_picker(Some(id.clone()), window, cx);
                        }))
                    })
                    .child(self.hover_icon_btn(
                        &mid,
                        "reply",
                        "icons/reply.svg",
                        cx,
                        |this, mid, cx| {
                            this.open_thread(mid, cx);
                        },
                    ))
                    .child({
                        let id = mid.clone();
                        icon_btn(
                            SharedString::from(format!("hact-{mid}-save")),
                            "icons/bookmark.svg",
                            28.0,
                            15.0,
                            6.0,
                            t.text_secondary,
                            t.surface_hover,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let channel_id = this.active_channel_id.clone();
                            this.act(fast_slack_core::Action::Save {
                                channel_id,
                                message_id: id.clone(),
                            });
                            cx.notify();
                        }))
                    })
                    .when(msg.user_id == self.current_user_id && !msg.pending, |bar| {
                        let (id, text) = (mid.clone(), msg.text.clone());
                        bar.child(
                            div()
                                .id(SharedString::from(format!("hact-{mid}-edit")))
                                .size(px(28.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover))
                                .child(mono_icon("icons/pencil.svg", 15.0, t.text_secondary))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.start_editing(id.clone(), &text, cx);
                                    let focus = this.composer_input.read(cx).focus_handle(cx);
                                    gpui::Window::focus(window, &focus);
                                })),
                        )
                    })
                    // Your own messages can be deleted.
                    .when(msg.user_id == self.current_user_id && !msg.pending, |bar| {
                        let id = mid.clone();
                        bar.child(
                            icon_btn(
                                SharedString::from(format!("hact-{mid}-delete")),
                                "icons/trash.svg",
                                28.0,
                                15.0,
                                6.0,
                                t.text_secondary,
                                t.surface_hover,
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.delete_message(id.clone(), window, cx);
                            })),
                        )
                    }),
            )
    }

    fn hover_react_btn(
        &self,
        msg_id: &str,
        kind: &'static str,
        emoji: &'static str,
        currently_reacted: bool,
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
                this.toggle_reaction(mid.clone(), kind.to_string(), currently_reacted, cx);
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
        icon_btn(
            SharedString::from(format!("hact-{mid}-{tag}")),
            icon_path,
            28.0,
            15.0,
            6.0,
            t.text_secondary,
            t.surface_hover,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            on_click(this, mid.clone(), cx);
        }))
    }
}
