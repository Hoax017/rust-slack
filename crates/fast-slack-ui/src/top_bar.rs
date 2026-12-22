use crate::app::SlackApp;
use crate::components::{icon_btn, mono_icon};
use gpui::{Context, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ws = self.active_workspace();
        let connected = self.connection_id.is_some();
        let avg_ms = self.avg_frame_ms();
        let fps = (1000.0 / avg_ms.max(1.0)).min(120.0);

        let can_back = self.nav_cursor > 0;
        let can_fwd = self.nav_cursor + 1 < self.nav_history.len();

        div()
            .h(px(40.0))
            .w_full()
            .flex_none()
            .bg(t.top_bar_bg)
            .flex()
            .items_center()
            .justify_between()
            .pl(px(74.0)) // macOS traffic lights clearance
            .pr_3()
            // Left: Sidebar toggle right after traffic lights + history cluster beside search bar
            .child(
                div()
                    .w(px(254.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pr_2()
                    .child(
                        icon_btn(
                            "toggle-sidebar-icon",
                            "icons/sidebar.svg",
                            26.0,
                            16.0,
                            6.0,
                            t.rail_text_muted,
                            t.rail_hover_bg,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_quick_switcher(window, cx);
                        })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                icon_btn(
                                    "nav-back",
                                    "icons/arrow-left.svg",
                                    26.0,
                                    16.0,
                                    6.0,
                                    if can_back {
                                        t.rail_text
                                    } else {
                                        rgba(0xFFFFFF44).into()
                                    },
                                    t.rail_hover_bg,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.navigate_back(cx))),
                            )
                            .child(
                                icon_btn(
                                    "nav-fwd",
                                    "icons/arrow-right.svg",
                                    26.0,
                                    16.0,
                                    6.0,
                                    if can_fwd {
                                        t.rail_text
                                    } else {
                                        rgba(0xFFFFFF44).into()
                                    },
                                    t.rail_hover_bg,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.navigate_forward(cx))),
                            )
                            .child(
                                icon_btn(
                                    "nav-history",
                                    "icons/clock.svg",
                                    26.0,
                                    16.0,
                                    6.0,
                                    t.rail_text_muted,
                                    t.rail_hover_bg,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_quick_switcher(window, cx);
                                })),
                            ),
                    ),
            )
            // Center: Slack Desktop 4.53 Search bar (magnifier on LEFT, matching slack_live.png!)
            .child(
                div()
                    .id("global-search-bar")
                    .flex_1()
                    .max_w(px(680.0))
                    .min_w(px(260.0))
                    .h(px(28.0))
                    .px_2p5()
                    .rounded(px(6.0))
                    .bg(rgba(0xFFFFFF2E))
                    .border_1()
                    .border_color(rgba(0xFFFFFF14))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xFFFFFF3B)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_quick_switcher(window, cx);
                    }))
                    .child(mono_icon("icons/search.svg", 14.0, rgba(0xFFFFFFCC)))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgba(0xFFFFFFE0))
                            .child(format!("Search {}", ws.name)),
                    ),
            )
            // Right: Subtle WSS status dot + Help `?` icon (exact Slack top-right placement)
            .child(
                div()
                    .w(px(254.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_1p5()
                    .when(self.show_perf_hud, |d| {
                        d.child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(rgba(0x00000055))
                                .text_size(px(11.0))
                                .text_color(rgb(0x4ADE80))
                                .child(format!("{:.1}ms · {:.0}fps", avg_ms, fps)),
                        )
                    })
                    .child(
                        div()
                            .id("wss-dot")
                            .size(px(26.0))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .child(
                                div()
                                    .size(px(8.0))
                                    .rounded_full()
                                    .bg(if connected {
                                        t.presence_green
                                    } else {
                                        t.presence_away
                                    }),
                            ),
                    )
                    .child(
                        icon_btn(
                            "toggle-perf-hud",
                            "icons/help.svg",
                            26.0,
                            17.0,
                            6.0,
                            t.rail_text_muted,
                            t.rail_hover_bg,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_perf_hud = !this.show_perf_hud;
                            cx.notify();
                        })),
                    ),
            )
    }
}
