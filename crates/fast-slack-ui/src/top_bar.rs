use crate::app::SlackApp;
use gpui::{Context, Focusable, div, prelude::*, px, rgb, rgba, svg};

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
            .pl(px(80.0)) // macOS traffic lights clearance
            .pr_3()
            // Left spacer + Slack IA4 history cluster positioned right beside the search bar
            .child(
                div()
                    .w(px(248.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_1()
                    .pr_2()
                    .child(
                        div()
                            .id("nav-back")
                            .size(px(26.0))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| this.navigate_back(cx)))
                            .child(
                                svg()
                                    .path("icons/arrow-left.svg")
                                    .size(px(16.0))
                                    .text_color(if can_back {
                                        t.rail_text
                                    } else {
                                        rgba(0xFFFFFF44).into()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id("nav-fwd")
                            .size(px(26.0))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| this.navigate_forward(cx)))
                            .child(
                                svg()
                                    .path("icons/arrow-right.svg")
                                    .size(px(16.0))
                                    .text_color(if can_fwd {
                                        t.rail_text
                                    } else {
                                        rgba(0xFFFFFF44).into()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id("nav-history")
                            .size(px(26.0))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.quick_switcher_open = true;
                                let fh = this.switcher_input.read(cx).focus_handle(cx);
                                window.focus(&fh);
                                cx.notify();
                            }))
                            .child(
                                svg()
                                    .path("icons/clock.svg")
                                    .size(px(16.0))
                                    .text_color(t.rail_text_muted),
                            ),
                    ),
            )
            // Center: Slack IA4 responsive Search bar (text left, monochrome magnifier right)
            .child(
                div()
                    .id("global-search-bar")
                    .flex_1()
                    .max_w(px(680.0))
                    .min_w(px(260.0))
                    .h(px(28.0))
                    .px_3()
                    .rounded(px(6.0))
                    .bg(rgba(0xFFFFFF29))
                    .border_1()
                    .border_color(rgba(0xFFFFFF14))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xFFFFFF36)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.quick_switcher_open = true;
                        let fh = this.switcher_input.read(cx).focus_handle(cx);
                        window.focus(&fh);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgba(0xFFFFFFDC))
                            .child(format!("Search {}", ws.name)),
                    )
                    .child(
                        svg()
                            .path("icons/search.svg")
                            .size(px(15.0))
                            .text_color(rgba(0xFFFFFFCC)),
                    ),
            )
            // Right: Clean subtle cluster (live WSS dot, theme toggle, Help/? perf HUD toggle)
            .child(
                div()
                    .w(px(248.0))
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
                    // Subtle live WSS indicator dot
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
                    // Theme toggle SVG
                    .child(
                        div()
                            .id("toggle-theme")
                            .size(px(26.0))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_theme(cx);
                            }))
                            .child(
                                svg()
                                    .path(if t.is_dark {
                                        "icons/sun.svg"
                                    } else {
                                        "icons/moon.svg"
                                    })
                                    .size(px(16.0))
                                    .text_color(t.rail_text_muted),
                            ),
                    )
                    // Help / Perf HUD toggle SVG (exact Slack `?` button position)
                    .child(
                        div()
                            .id("toggle-perf-hud")
                            .size(px(26.0))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_perf_hud = !this.show_perf_hud;
                                cx.notify();
                            }))
                            .child(
                                svg()
                                    .path("icons/help.svg")
                                    .size(px(17.0))
                                    .text_color(t.rail_text_muted),
                            ),
                    ),
            )
    }
}
