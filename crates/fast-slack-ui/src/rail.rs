use crate::app::{NavTab, RightPane, SlackApp};
use gpui::{Context, Focusable, SharedString, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ws = self.active_workspace();
        let me = self.current_user_profile();
        let total_dm_unreads: u32 = self
            .channels
            .iter()
            .filter(|c| c.kind == fast_slack_core::ChannelKind::Dm)
            .map(|c| c.unread_count)
            .sum();

        div()
            .w(px(68.0))
            .h_full()
            .flex_none()
            .bg(t.rail_bg)
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .py_2()
            // Top: Workspace Switcher badge + Primary App Switcher icons
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    // Workspace Switcher Icon
                    .child(
                        div()
                            .id("workspace-switcher-btn")
                            .size(px(38.0))
                            .rounded_lg()
                            .bg(rgb(ws.accent_hex))
                            .border_2()
                            .border_color(if self.workspace_menu_open {
                                rgb(0xFFFFFF)
                            } else {
                                rgb(0xFFFFFF)
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(0xFFFFFF))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.workspace_menu_open = !this.workspace_menu_open;
                                this.profile_menu_open = false;
                                cx.notify();
                            }))
                            .child(ws.short_name.clone()),
                    )
                    // Nav items (Home, DMs, Activity, Canvases)
                    .child(self.rail_nav_item("rail-home", "⌂", "Home", NavTab::Home, 0, cx))
                    .child(self.rail_nav_item(
                        "rail-dms",
                        "💬",
                        "DMs",
                        NavTab::Dms,
                        total_dm_unreads,
                        cx,
                    ))
                    .child(self.rail_nav_item(
                        "rail-activity",
                        "🔔",
                        "Activity",
                        NavTab::Activity,
                        0,
                        cx,
                    ))
                    .child(self.rail_nav_item(
                        "rail-canvases",
                        "📄",
                        "Canvas",
                        NavTab::Canvases,
                        0,
                        cx,
                    )),
            )
            // Bottom: Add button + User Profile avatar with live green presence dot
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .pb_1()
                    .child(
                        div()
                            .id("rail-add-btn")
                            .size(px(34.0))
                            .rounded_full()
                            .bg(rgba(0xFFFFFF18))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_base()
                            .text_color(t.rail_text)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.quick_switcher_open = true;
                                let fh = this.switcher_input.read(cx).focus_handle(cx);
                                window.focus(&fh);
                                cx.notify();
                            }))
                            .child("+"),
                    )
                    .child(
                        div()
                            .id("rail-user-avatar")
                            .relative()
                            .size(px(36.0))
                            .rounded_lg()
                            .bg(rgb(me.avatar_color))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(0xFFFFFF))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.profile_menu_open = !this.profile_menu_open;
                                this.workspace_menu_open = false;
                                cx.notify();
                            }))
                            .child(me.initials.clone())
                            .child(
                                div()
                                    .absolute()
                                    .right(px(-2.0))
                                    .bottom(px(-2.0))
                                    .size(px(11.0))
                                    .rounded_full()
                                    .bg(t.presence_green)
                                    .border_2()
                                    .border_color(t.rail_bg),
                            ),
                    ),
            )
    }

    fn rail_nav_item(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        tab: NavTab,
        badge: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.active_nav == tab;
        let t = self.theme;

        div()
            .id(id)
            .flex()
            .flex_col()
            .items_center()
            .gap_0p5()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.active_nav = tab;
                if tab == NavTab::Canvases {
                    this.right_pane = RightPane::Canvas;
                }
                cx.notify();
            }))
            .child(
                div()
                    .relative()
                    .size(px(36.0))
                    .rounded_lg()
                    .bg(if active {
                        t.rail_active_bg
                    } else {
                        rgba(0x00000000).into()
                    })
                    .hover(|s| s.bg(t.rail_hover_bg))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_base()
                    .text_color(t.rail_text)
                    .child(icon)
                    .when(badge > 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(-3.0))
                                .right(px(-4.0))
                                .px_1()
                                .rounded_full()
                                .bg(t.mention_red)
                                .text_xs()
                                .text_color(rgb(0xFFFFFF))
                                .child(badge.to_string()),
                        )
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(if active {
                        t.rail_text
                    } else {
                        t.rail_text_muted
                    })
                    .child(label),
            )
    }

    pub fn render_workspace_popover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let active_id = self.active_workspace_id.clone();

        div()
            .id("workspace-popover-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.workspace_menu_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("workspace-popover")
                    .absolute()
                    .left(px(72.0))
                    .top(px(46.0))
                    .w(px(270.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .rounded_lg()
                    .shadow_lg()
                    .py_2()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px_3()
                            .pb_2()
                            .border_b_1()
                            .border_color(t.border_subtle)
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(t.text_muted)
                            .child("SWITCH WORKSPACE"),
                    )
                    .children(self.workspaces.iter().enumerate().map(|(ix, ws)| {
                        let wid = ws.id.clone();
                        let selected = wid == active_id;
                        let count = self
                            .channels
                            .iter()
                            .filter(|c| c.workspace_id == wid)
                            .count();
                        div()
                            .id(SharedString::from(format!("ws-opt-{wid}")))
                            .px_3()
                            .py_2()
                            .flex()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_workspace(wid.clone(), cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2p5()
                                    .child(
                                        div()
                                            .size(px(30.0))
                                            .rounded_md()
                                            .bg(rgb(ws.accent_hex))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(rgb(0xFFFFFF))
                                            .child(ws.short_name.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(t.text_primary)
                                                    .child(ws.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(t.text_muted)
                                                    .child(format!("{} · {} channels", ws.domain, count)),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if selected {
                                        t.presence_green
                                    } else {
                                        t.text_muted
                                    })
                                    .child(if selected {
                                        "✓".to_string()
                                    } else {
                                        format!("⌘{}", ix + 1)
                                    }),
                            )
                    })),
            )
    }

    pub fn render_profile_popover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let me = self.current_user_profile();
        let active_uid = self.current_user_id.clone();

        div()
            .id("profile-popover-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.profile_menu_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("profile-popover")
                    .absolute()
                    .left(px(72.0))
                    .bottom(px(14.0))
                    .w(px(260.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .rounded_lg()
                    .shadow_lg()
                    .py_2()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px_3()
                            .pb_2()
                            .border_b_1()
                            .border_color(t.border_subtle)
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(
                                div()
                                    .size(px(34.0))
                                    .rounded_md()
                                    .bg(rgb(me.avatar_color))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .child(me.initials.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(t.text_primary)
                                            .child(me.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(t.text_muted)
                                            .child(format!("{} {}", me.status_emoji, me.status_text)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .px_3()
                            .pt_2()
                            .pb_1()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(t.text_muted)
                            .child("SWITCH DEMO CLIENT PROFILE"),
                    )
                    .children([("alice", "Alice Chen", "Staff Systems Engineer"), ("bob", "Bob Martinez", "Principal Designer")].into_iter().map(
                        |(uid, name, role)| {
                            let uid_s = uid.to_string();
                            let selected = uid == active_uid;
                            div()
                                .id(SharedString::from(format!("prof-switch-{uid}")))
                                .px_3()
                                .py_1p5()
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.switch_profile(uid_s.clone(), cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_sm().text_color(t.text_primary).child(name))
                                        .child(div().text_xs().text_color(t.text_muted).child(role)),
                                )
                                .when(selected, |d| {
                                    d.child(div().text_xs().text_color(t.presence_green).child("Active"))
                                })
                        },
                    )),
            )
    }
}
