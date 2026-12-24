use crate::app::{NavTab, RightPane, SlackApp};
use crate::components::{icon_btn, mono_icon, user_avatar};
use crate::extras::section_icon;
use crate::sidebar_drag::{Dragged, Zone};
use fast_slack_core::{BackendCommand, ChannelKind, SlackChannel};
use fast_slack_huddle::HuddleSnapshot;
use std::collections::BTreeMap;
use gpui::{Context, FontWeight, MouseButton, SharedString, div, prelude::*, px, rgb, rgba};

/// A closed section still lists what is unread, and the open conversation.
fn shown(open: bool, unread_count: u32, active: bool) -> bool {
    open || unread_count > 0 || active
}

/// Favorites are only listed under Favorites, which the DMs tab does not show.
fn listed_below_favorites(starred: bool, sectioned: bool, dms_tab: bool) -> bool {
    dms_tab || (!starred && !sectioned)
}

impl SlackApp {
    pub fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ws = self.active_workspace();
        let ws_id = self.active_workspace_id.as_str();

        let ws_channels: Vec<&SlackChannel> = self
            .channels
            .iter()
            .filter(|c| c.workspace_id == ws_id)
            // Muted conversations are hidden unless they need attention.
            .filter(|c| {
                self.active_nav == NavTab::Dms
                    || c.mention_count > 0
                    || c.id == self.active_channel_id
                    || !self.notify_prefs.as_ref().is_some_and(|p| p.muted(&c.id))
            })
            .collect();

        let starred: Vec<&SlackChannel> = ws_channels.iter().copied().filter(|c| c.starred).collect();
        // Real Slack IA4 groups Public (#) and Private (lock) channels together under "Channels"
        let channels_list: Vec<&SlackChannel> = ws_channels
            .iter()
            .copied()
            .filter(|c| listed_below_favorites(c.starred, c.section.is_some(), false))
            .filter(|c| matches!(c.kind, ChannelKind::Public | ChannelKind::Private))
            .collect();
        // Channels keep their order; DMs follow, newest message first.
        let recency = |c: &&SlackChannel| {
            let latest = self.dm_latest.get(&c.id).copied().unwrap_or(0.0);
            (c.kind == ChannelKind::Dm, std::cmp::Reverse(latest.to_bits()))
        };
        let mut dms: Vec<&SlackChannel> = ws_channels
            .iter()
            .copied()
            .filter(|c| c.kind == ChannelKind::Dm)
            // The DMs tab lists every DM, sectioned or not.
            .filter(|c| {
                let dms_tab = self.active_nav == NavTab::Dms;
                listed_below_favorites(c.starred, c.section.is_some(), dms_tab)
            })
            .collect();

        dms.sort_by_key(recency);

        let show_only_dms = self.active_nav == NavTab::Dms;

        // While dragging, empty destinations are listed too.
        let dragging = self.dragging.is_some() && cx.has_active_drag();
        let mut sections: BTreeMap<(usize, String), Vec<&SlackChannel>> = BTreeMap::new();
        for c in ws_channels.iter().copied().filter(|c| !c.starred) {
            if let Some(section) = &c.section {
                sections.entry(section.clone()).or_default().push(c);
            }
        }
        if dragging {
            for s in self.sections.iter().filter(|s| !s.stars) {
                sections.entry((s.position, s.label.clone())).or_default();
            }
        }
        let mut section_rows = Vec::new();
        if !show_only_dms {
            for ((position, name), mut members) in sections {
                members.sort_by_key(recency);
                let open = !self.closed_sections.contains(&name);
                let mut block = Vec::new();
                let key = name.clone();
                let info = self
                    .sections
                    .iter()
                    .find(|s| !s.stars && s.position == position && s.label == name);
                // The label repeats a standard emoji that the icon already shows.
                let title = info.map_or_else(|| name.clone(), |s| s.name.clone());
                block.push(
                    self.section_header(
                        SharedString::from(format!("sec-custom-{position}")),
                        SharedString::from(title),
                        info.map(|s| section_icon(s, t.sidebar_text_muted)),
                        open,
                        cx,
                        move |this| {
                            if !this.closed_sections.remove(&key) {
                                this.closed_sections.insert(key.clone());
                            }
                        },
                    )
                    .into_any_element(),
                );
                for c in members {
                    if shown(open, c.unread_count, c.id == self.active_channel_id) {
                        block.push(self.channel_row("sec", c, cx).into_any_element());
                    }
                }
                let zone = info.map(|s| Zone::Section(s.clone()));
                let id = SharedString::from(format!("zone-{position}"));
                section_rows.push(self.drop_zone(id, zone, block, cx).into_any_element());
                section_rows.push(div().flex_none().h(px(16.0)).into_any_element());
            }
        }

        let rows = |ns: &'static str, list: &[&SlackChannel], open: bool, cx: &mut Context<Self>| {
            list.iter()
                .filter(|c| shown(open, c.unread_count, c.id == self.active_channel_id))
                .map(|c| self.channel_row(ns, c, cx).into_any_element())
                .collect::<Vec<_>>()
        };
        let starred_rows = if show_only_dms {
            Vec::new()
        } else {
            rows("star", &starred, self.starred_open, cx)
        };
        let channel_rows = if show_only_dms {
            Vec::new()
        } else {
            rows("ch", &channels_list, self.channels_open, cx)
        };
        let dm_rows = rows("dm", &dms, self.dms_open, cx);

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
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.sidebar_text_active)
                                    .child(ws.name.clone()),
                            )
                            .child(mono_icon("icons/chevron-down.svg", 14.0, t.sidebar_text_muted)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                icon_btn(
                                    "sidebar-filter-btn",
                                    "icons/filter.svg",
                                    30.0,
                                    16.0,
                                    6.0,
                                    t.sidebar_text,
                                    t.sidebar_hover,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_quick_switcher(window, cx);
                                })),
                            )
                            .child(
                                icon_btn(
                                    "sidebar-compose-btn",
                                    "icons/compose.svg",
                                    30.0,
                                    16.0,
                                    6.0,
                                    t.sidebar_text,
                                    t.sidebar_hover,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_quick_switcher(window, cx);
                                })),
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
                    // Inline "Find a conversation..." bar (matches Slack Desktop 4.53)
                    .when(!show_only_dms, |d| {
                        d.child(
                            div()
                                .id("sidebar-find-conv")
                                .mx_3()
                                .mt_1()
                                .mb_2p5()
                                .h(px(30.0))
                                .px_2p5()
                                .rounded(px(6.0))
                                .bg(rgba(0x00000028))
                                .border_1()
                                .border_color(rgba(0xFFFFFF1C))
                                .flex()
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .hover(|s| s.border_color(rgba(0xFFFFFF33)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_quick_switcher(window, cx);
                                }))
                                .child(mono_icon("icons/search.svg", 13.0, t.sidebar_text_muted))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(t.sidebar_text_muted)
                                        .child("Find a conversation…"),
                                ),
                        )
                        // Quick links (matching Slack Desktop 4.53 order + divider)
                        .child(self.sidebar_quick_link(
                            "ql-unreads",
                            "icons/unread.svg",
                            "Unread messages",
                            cx,
                            |this, cx| {
                                if let Some(ch) = this.channels.iter().find(|c| c.unread_count > 0) {
                                    let cid = ch.id.clone();
                                    this.select_channel(cid, cx);
                                }
                            },
                        ))
                        .child(self.sidebar_quick_link(
                            "ql-threads",
                            "icons/reply.svg",
                            "Fils de discussion",
                            cx,
                            |this, cx| this.open_threads(cx),
                        ))
                        .child(self.sidebar_quick_link(
                            "ql-huddles",
                            "icons/headphones.svg",
                            "Appels d'équipe",
                            cx,
                            |this, cx| {
                                this.threads.open = false;
                                this.open_calls(cx);
                            },
                        ))
                        .child(self.sidebar_quick_link(
                            "ql-drafts",
                            "icons/send-draft.svg",
                            "Drafts & sent",
                            cx,
                            |this, cx| {
                                this.open_outbox(crate::outbox::OutboxTab::Drafts, cx);
                            },
                        ))
                        .child(self.sidebar_quick_link(
                            "ql-canvases",
                            "icons/bookmark.svg",
                            "Saved",
                            cx,
                            |this, cx| {
                                this.open_view(crate::app::NavTab::Lists, cx);
                            },
                        ))
                        .child(self.sidebar_quick_link(
                            "ql-dirs",
                            "icons/directory.svg",
                            "Directories",
                            cx,
                            |this, cx| {
                                this.open_directory(cx);
                            },
                        ))
                        .child(div().my_2().h(px(1.0)).w_full().bg(t.sidebar_border))
                    })
                    // Starred section
                    .when(!show_only_dms && (!starred.is_empty() || dragging), |d| {
                        let header = self.section_header(
                            "sec-starred",
                            "Starred",
                            None,
                            self.starred_open,
                            cx,
                            |this| this.starred_open = !this.starred_open,
                        );
                        let mut block = vec![header.into_any_element()];
                        block.extend(starred_rows);
                        d.child(self.drop_zone("zone-starred", Some(Zone::Favorites), block, cx))
                            .child(div().flex_none().h(px(16.0)))
                    })
                    .children(section_rows)
                    // Channels (public # + private lock unified like modern Slack)
                    .when(!show_only_dms, |d| {
                        let header = self.section_header(
                            "sec-channels",
                            "Channels",
                            None,
                            self.channels_open,
                            cx,
                            |this| this.channels_open = !this.channels_open,
                        );
                        let mut block = vec![header.into_any_element()];
                        block.extend(channel_rows);
                        let zone = self
                            .drop_zone("zone-channels", Some(Zone::Channels), block, cx)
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
                                        this.open_quick_switcher(window, cx);
                                    }))
                                    .child(
                                        div()
                                            .size(px(18.0))
                                            .rounded(px(4.0))
                                            .bg(rgba(0xFFFFFF12))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(mono_icon(
                                                "icons/plus.svg",
                                                12.0,
                                                t.sidebar_text_muted,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .text_color(t.sidebar_text_muted)
                                            .child("Add channels"),
                                    ),
                            )
                        });
                        d.child(zone).child(div().flex_none().h(px(16.0)))
                    })
                    // Direct Messages
                    .child({
                        let header = self.section_header(
                            "sec-dms",
                            "Direct messages",
                            None,
                            self.dms_open,
                            cx,
                            |this| this.dms_open = !this.dms_open,
                        );
                        let mut block = vec![header.into_any_element()];
                        block.extend(dm_rows);
                        let zone = (!show_only_dms).then_some(Zone::Dms);
                        self.drop_zone("zone-dms", zone, block, cx)
                    }),
            )
            // Pinned bottom Slack Huddle Mini-Bar (sleek dark surface with monochrome icon controls)
            .when_some(self.active_huddle.as_ref(), |d, huddle| {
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
            .when(id == "ql-threads" && self.threads.open, |d| {
                d.bg(t.sidebar_active).text_color(t.sidebar_text_active)
            })
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(mono_icon(icon_path, 16.0, t.sidebar_text_muted))
            .child(label)
    }

    fn section_header(
        &self,
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        icon: Option<gpui::Div>,
        open: bool,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut SlackApp) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        let title: SharedString = title.into();
        div()
            .id(id.into())
            .flex_none()
            .mx_2()
            .px_2()
            .h(px(28.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .gap_1p5()
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.sidebar_text_muted)
            .cursor_pointer()
            .hover(|s| s.bg(t.sidebar_hover).text_color(t.sidebar_text))
            .on_click(cx.listener(move |this, _, _, cx| {
                toggle(this);
                cx.notify();
            }))
            .child(mono_icon(
                if open {
                    "icons/chevron-down.svg"
                } else {
                    "icons/chevron-right.svg"
                },
                13.0,
                t.sidebar_text_muted,
            ))
            .children(icon)
            .child(title)
    }

    fn channel_row(
        &self,
        ns: &'static str,
        ch: &SlackChannel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let is_active = !self.threads.open && ch.id == self.active_channel_id;
        // Focus mode: only what names you keeps its weight.
        let has_unread = ch.unread_count > 0
            && !is_active
            && (!self.focused() || ch.mention_count > 0);
        // Slack shows a red count on DMs and mentions; other unreads are only bold.
        let show_red_pill = ch.mention_count > 0 && !is_active;
        let has_huddle = !ch.active_huddle_users.is_empty()
            || self
                .active_huddle
                .as_ref()
                .is_some_and(|h| h.channel_id == ch.id);
        let cid = ch.id.clone();
        let menu_cid = ch.id.clone();
        let dragged = Dragged::of(ch, &self.sections);
        let ghost = self.drag_ghost(ch);
        let lifted = cx.has_active_drag() && self.dragging.as_deref() == Some(ch.id.as_str());
        let app = cx.weak_entity();

        let peer_profile = ch
            .dm_peer_id(&self.current_user_id)
            .and_then(|pid| self.users.get(pid));
        // Status emoji of the other person: text, or the image of a custom one.
        let status = peer_profile
            .filter(|_| ch.member_ids.len() <= 2)
            .map(|u| u.status_emoji.as_str())
            .filter(|e| !e.is_empty())
            .and_then(|e| {
                let slot = div().flex_none().text_size(px(14.0));
                if e.starts_with(':') {
                    let path = fast_slack_core::avatars::photo(e)?;
                    Some(slot.child(gpui::img(path).size(px(16.0))))
                } else {
                    Some(slot.child(e.to_string()))
                }
            });
        let icon_color = if is_active || has_unread {
            t.sidebar_text_active
        } else {
            t.sidebar_text_muted
        };

        div()
            .id(SharedString::from(format!("{ns}-{cid}")))
            .flex_none()
            .mx_2()
            .px_2p5()
            // Channels inside a custom section are indented under its title.
            .when(ns == "sec", |d| d.pl(px(26.0)))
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
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_context_menu(menu_cid.clone(), event.position, window, cx);
                }),
            )
            .when(lifted, |d| d.opacity(0.4))
            .on_drag(dragged, move |dragged, _, _, cx| {
                let _ = app.update(cx, |this, cx| {
                    this.dragging = Some(dragged.channel_id.clone());
                    cx.notify();
                });
                cx.new(|_| ghost.clone())
            })
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .pr_1p5()
                    .child(match ch.kind {
                        ChannelKind::Public => {
                            mono_icon("icons/hash.svg", 15.0, icon_color).into_any_element()
                        }
                        ChannelKind::Private => {
                            mono_icon("icons/lock.svg", 14.0, icon_color).into_any_element()
                        }
                        // Group DMs show how many other people are in them.
                        ChannelKind::Dm if ch.member_ids.len() > 2 => div()
                            .flex_none()
                            .size(px(20.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgba(0xFFFFFF26))
                            .text_size(px(11.0))
                            .text_color(t.sidebar_text_active)
                            .child((ch.member_ids.len() - 1).to_string())
                            .into_any_element(),
                        ChannelKind::Dm => {
                            let uid = peer_profile.map(|u| u.id.as_str()).unwrap_or("");
                            let color = peer_profile.map(|u| u.avatar_color).unwrap_or(0x1264A3);
                            let initials = peer_profile
                                .map(|u| u.initials.clone())
                                .unwrap_or_else(|| "DM".into());
                            let online = peer_profile.is_some_and(|u| u.online);
                            let row_bg = if is_active {
                                t.sidebar_active
                            } else {
                                t.sidebar_bg
                            };
                            // Slack's "z": their notifications are paused.
                            let paused = if uid == self.current_user_id {
                                self.snoozed
                            } else {
                                self.dms.paused.contains(uid)
                            };
                            user_avatar(uid, initials, color, 20.0, 4.0, 10.0)
                                .relative()
                                .child(
                                    div()
                                        .absolute()
                                        .right(px(-2.0))
                                        .bottom(px(-2.0))
                                        .size(px(if paused { 11.0 } else { 8.0 }))
                                        .when(paused, |d| {
                                            d.flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(8.0))
                                                .line_height(px(8.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if online {
                                                    rgb(0xFFFFFF).into()
                                                } else {
                                                    t.sidebar_text_active
                                                })
                                                .child(mono_icon(
                                                    "icons/z.svg",
                                                    7.0,
                                                    if online {
                                                        gpui::Hsla::from(rgb(0xFFFFFF))
                                                    } else {
                                                        t.sidebar_text_active.into()
                                                    },
                                                ))
                                        })
                                        .rounded_full()
                                        .bg(if online { t.presence_green } else { row_bg })
                                        .border_1()
                                        .border_color(if online {
                                            row_bg
                                        } else {
                                            t.sidebar_text_muted
                                        }),
                                )
                                .into_any_element()
                        }
                    })
                    .child(
                        div()
                            .when(status.is_none(), |d| d.flex_1())
                            .min_w_0()
                            .overflow_hidden()
                            .text_size(px(15.0))
                            .truncate()
                            .when(
                                ch.member_ids.len() <= 2
                                    && peer_profile.is_some_and(|u| u.deactivated),
                                |d| d.line_through(),
                            )
                            .font_weight(if has_unread {
                                FontWeight::BOLD
                            } else if is_active {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if is_active || has_unread {
                                t.sidebar_text_active
                            } else {
                                t.sidebar_text_muted
                            })
                            .child(ch.name.clone()),
                    )
                    .children(status),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .when(has_huddle, |d| {
                        d.child(mono_icon("icons/headphones.svg", 14.0, t.presence_green))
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
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .child(ch.mention_count.to_string()),
                        )
                    }),
            )
    }

    pub(crate) fn render_sidebar_huddle_bar(
        &self,
        huddle: &HuddleSnapshot,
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
                        this.calls.open = false;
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
                                    .child(mono_icon(
                                        "icons/headphones.svg",
                                        15.0,
                                        t.presence_green,
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::BOLD)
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
                rgb(0xCD2553)
            } else if active {
                rgba(0xFFFFFF2E)
            } else {
                rgba(0xFFFFFF12)
            })
            .hover(|s| {
                s.bg(if danger {
                    rgb(0xE01E5A)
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
            .child(mono_icon(icon_path, 15.0, rgb(0xFFFFFF)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_sections_keep_unread_and_open_conversations() {
        assert!(shown(true, 0, false));
        assert!(!shown(false, 0, false));
        assert!(shown(false, 1, false));
        assert!(shown(false, 0, true));
    }

    #[test]
    fn favorites_are_listed_once() {
        assert!(listed_below_favorites(false, false, false));
        assert!(!listed_below_favorites(true, false, false));
        assert!(!listed_below_favorites(false, true, false));
        assert!(listed_below_favorites(true, true, true));
    }
}
