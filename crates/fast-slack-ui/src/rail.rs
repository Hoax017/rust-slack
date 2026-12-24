use crate::app::{NavTab, SlackApp};
use crate::main_view::has_unread;
use crate::components::{avatar_badge, mono_icon, user_avatar};
use gpui::{Context, FontWeight, SharedString, div, prelude::*, px, rgb, rgba};

/// What a rail icon carries in its corner.
#[derive(Clone, Copy, PartialEq)]
enum Mark {
    None,
    Dot,
    Count(u32),
}

impl SlackApp {
    pub fn render_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ws = self.active_workspace();
        let me = self.current_user_profile();
        let badge = self.activity_badge();
        let unread = has_unread(&self.channels);

        div()
            .w(px(70.0)) // Exact Slack IA4 p-tab_rail width
            .h_full()
            .flex_none()
            .bg(t.rail_bg)
            .flex()
            .flex_col()
            .items_center()
            .pt_1()
            .pb_3()
            // Top: workspace tile and views; scrolls on a short window
            .child(
                div()
                    .id("rail-views")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2p5()
                    .child(
                        avatar_badge(ws.short_name.clone(), ws.accent_hex, 36.0, 8.0, 14.0)
                            .id("workspace-switcher-btn")
                            .flex_none()
                            .when(self.workspace_menu_open, |d| {
                                d.border_2().border_color(rgb(0xFFFFFF))
                            })
                            .when(!self.workspace_menu_open, |d| {
                                d.border_1().border_color(rgba(0xFFFFFF28))
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.workspace_menu_open = !this.workspace_menu_open;
                                this.profile_menu_open = false;
                                cx.notify();
                            })),
                    )
                    .child(self.rail_item(
                        "rail-slackbot",
                        "icons/rail/slackbot.svg",
                        "Slackbot",
                        false,
                        Mark::None,
                        |this, cx| this.open_slackbot(cx),
                        cx,
                    ))
                    .child(self.rail_view(
                        "rail-home",
                        "icons/rail/home.svg",
                        "Accueil",
                        NavTab::Home,
                        if unread { Mark::Dot } else { Mark::None },
                        cx,
                    ))
                    .child(self.rail_view(
                        "rail-dms",
                        "icons/rail/dms.svg",
                        "Messages directs",
                        NavTab::Dms,
                        Mark::None,
                        cx,
                    ))
                    .child(self.rail_view(
                        "rail-activity",
                        "icons/rail/activity.svg",
                        "Activité",
                        NavTab::Activity,
                        if badge > 0 { Mark::Count(badge) } else { Mark::None },
                        cx,
                    ))
                    .child(self.rail_view(
                        "rail-files",
                        "icons/rail/files.svg",
                        "Fichiers",
                        NavTab::Files,
                        Mark::None,
                        cx,
                    ))
                    .child(self.rail_view(
                        "rail-lists",
                        "icons/rail/lists.svg",
                        "Listes de tâches",
                        NavTab::Lists,
                        Mark::None,
                        cx,
                    ))
                    .child(self.rail_item(
                        "rail-agents",
                        "icons/rail/agents.svg",
                        "Agents et outils",
                        false,
                        Mark::None,
                        |this, cx| this.open_workspace_page(cx),
                        cx,
                    )),
            )
            // Bottom: create, light/dark, and your avatar
            .child(
                div()
                    .flex_none()
                    .pt_2()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2p5()
                    .child(
                        div()
                            .id("rail-create-btn")
                            .size(px(34.0))
                            .rounded_full()
                            .bg(if self.create.open {
                                rgba(0xFFFFFFE6)
                            } else {
                                rgba(0xFFFFFF18)
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_create_menu(cx)))
                            .child(if self.create.open {
                                mono_icon("icons/close.svg", 16.0, rgb(0x1D1C1D))
                            } else {
                                mono_icon("icons/plus.svg", 18.0, t.rail_text)
                            }),
                    )
                    .child(
                        div()
                            .id("rail-focus-btn")
                            .size(px(34.0))
                            .rounded_full()
                            .bg(if self.focused() {
                                rgba(0xFFFFFFEE)
                            } else {
                                rgba(0xFFFFFF18)
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .tooltip({
                                let on = self.focused();
                                move |_, cx| {
                                    let tip = crate::focus_mode::FocusTip { on };
                                    gpui::AppContext::new(cx, |_| tip).into()
                                }
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_focus(cx)))
                            .child(mono_icon(
                                "icons/moon-stars.svg",
                                17.0,
                                if self.focused() {
                                    rgb(0x1D1C1D).into()
                                } else {
                                    t.rail_text
                                },
                            )),
                    )
                    .child(
                        user_avatar(&me.id, me.initials.clone(), me.avatar_color, 36.0, 8.0, 13.0)
                            .id("rail-user-avatar")
                            .relative()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_profile_menu(cx)))
                            .child(
                                div()
                                    .absolute()
                                    .right(px(-3.0))
                                    .bottom(px(-3.0))
                                    .size(px(if self.snoozed { 15.0 } else { 12.0 }))
                                    .rounded_full()
                                    .bg(t.presence_green)
                                    .border_2()
                                    .border_color(t.rail_bg)
                                    // Hollow once Slack says you are away.
                                    .when(self.profile.presence.is_some_and(|p| p.away), |d| {
                                        d.bg(t.rail_bg).border_color(t.rail_text_muted)
                                    })
                                    .when(self.snoozed, |d| {
                                        d.flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(10.0))
                                            .line_height(px(10.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(0xFFFFFF))
                                            .child(mono_icon("icons/z.svg", 9.0, rgb(0xFFFFFF)))
                                    }),
                            ),
                    ),
            )
    }

    fn rail_view(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        view: NavTab,
        mark: Mark,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.rail_item(
            id,
            icon,
            label,
            self.active_nav == view,
            mark,
            move |this, cx| this.open_view(view, cx),
            cx,
        )
    }

    /// A thin icon on a tile, its label wrapping underneath.
    #[allow(clippy::too_many_arguments)]
    fn rail_item(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        active: bool,
        mark: Mark,
        on_click: impl Fn(&mut SlackApp, &mut Context<SlackApp>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let color = if active { t.rail_text } else { t.rail_text_muted };

        div()
            .id(id)
            .flex_none()
            .w(px(68.0))
            .flex()
            .flex_col()
            .items_center()
            .gap_0p5()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                on_click(this, cx);
                cx.notify();
            }))
            .child(
                div()
                    .relative()
                    .size(px(36.0))
                    .rounded(px(8.0))
                    .when(active, |d| d.bg(t.rail_active_bg))
                    .when(!active, |d| d.hover(|s| s.bg(t.rail_hover_bg)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(mono_icon(icon, 20.0, color))
                    .when(mark == Mark::Dot, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(3.0))
                                .right(px(3.0))
                                .size(px(8.0))
                                .rounded_full()
                                .bg(t.rail_text),
                        )
                    })
                    .when_some(
                        match mark {
                            Mark::Count(n) => Some(n),
                            _ => None,
                        },
                        |d, n| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(px(0.0))
                                    .right(px(-8.0))
                                    .h(px(16.0))
                                    .px(px(5.0))
                                    .rounded_full()
                                    .bg(t.mention_red)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .child(n.to_string()),
                            )
                        },
                    ),
            )
            .child(
                div()
                    .w_full()
                    .px(px(2.0))
                    .text_center()
                    .text_size(px(11.0))
                    .line_height(px(13.0))
                    .font_weight(if active {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(color)
                    .child(label),
            )
    }

    pub fn render_workspace_popover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let active_id = self.active_workspace_id.as_str();

        div()
            .id("workspace-popover-backdrop")
            .occlude()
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
                    .left(px(74.0))
                    .top(px(46.0))
                    .w(px(280.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(10.0))
                    .shadow_lg()
                    .py_2()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px_3()
                            .pb_2()
                            .border_b_1()
                            .border_color(t.border_subtle)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_muted)
                            .child("WORKSPACES"),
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
                                    .child(avatar_badge(
                                        ws.short_name.clone(),
                                        ws.accent_hex,
                                        32.0,
                                        7.0,
                                        12.0,
                                    ))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(px(14.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(t.text_primary)
                                                    .child(ws.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(t.text_muted)
                                                    .child(format!(
                                                        "{} · {} channels",
                                                        ws.domain, count
                                                    )),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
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
}
