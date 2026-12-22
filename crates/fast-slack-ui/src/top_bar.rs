use crate::app::SlackApp;
use crate::theme::SlackTheme;
use gpui::{Context, Focusable, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ws = self.active_workspace();
        let connected = self.connection_id.is_some();
        let me = self.current_user_profile();
        let avg_ms = self.avg_frame_ms();
        let fps = (1000.0 / avg_ms.max(1.0)).min(120.0);

        div()
            .h(px(40.0))
            .w_full()
            .flex_none()
            .bg(t.top_bar_bg)
            .flex()
            .items_center()
            .justify_between()
            .pl(px(78.0)) // macOS traffic lights clearance
            .pr_3()
            // Left: history back/forward
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("nav-back")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_sm()
                            .text_color(if self.nav_cursor > 0 {
                                t.rail_text
                            } else {
                                rgba(0xFFFFFF44).into()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| this.navigate_back(cx)))
                            .child("←"),
                    )
                    .child(
                        div()
                            .id("nav-fwd")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_sm()
                            .text_color(if self.nav_cursor + 1 < self.nav_history.len() {
                                t.rail_text
                            } else {
                                rgba(0xFFFFFF44).into()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| this.navigate_forward(cx)))
                            .child("→"),
                    ),
            )
            // Center: Slack global Search bar (Cmd+K)
            .child(
                div()
                    .id("global-search-bar")
                    .w(px(460.0))
                    .h(px(26.0))
                    .px_3()
                    .rounded_md()
                    .bg(rgba(0xFFFFFF22))
                    .border_1()
                    .border_color(rgba(0xFFFFFF18))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xFFFFFF30)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.quick_switcher_open = true;
                        let fh = this.switcher_input.read(cx).focus_handle(cx);
                        window.focus(&fh);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(rgba(0xFFFFFFD8))
                            .child("🔍")
                            .child(format!("Search {}", ws.name)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgba(0xFFFFFF99))
                            .child("⌘K"),
                    ),
            )
            // Right: Live Stream WSS indicator + Perf HUD toggle + Theme toggle + Profile pill
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(self.show_perf_hud, |d| {
                        d.child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(rgba(0x00000055))
                                .text_xs()
                                .text_color(rgb(0x4ADE80))
                                .child(format!("{:.1}ms · {:.0}fps", avg_ms, fps)),
                        )
                    })
                    .child(
                        div()
                            .id("toggle-perf-hud")
                            .px_2()
                            .py_0p5()
                            .rounded_md()
                            .bg(rgba(0xFFFFFF16))
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .text_color(t.rail_text)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_perf_hud = !this.show_perf_hud;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .size(px(7.0))
                                    .rounded_full()
                                    .bg(if connected {
                                        t.presence_green
                                    } else {
                                        t.presence_away
                                    }),
                            )
                            .child(if connected { "Stream WSS" } else { "Connecting…" }),
                    )
                    .child(
                        div()
                            .id("toggle-theme")
                            .px_2()
                            .py_0p5()
                            .rounded_md()
                            .bg(rgba(0xFFFFFF16))
                            .text_xs()
                            .text_color(t.rail_text)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.theme = if this.theme.is_dark {
                                    SlackTheme::aubergine_light()
                                } else {
                                    SlackTheme::aubergine_dark()
                                };
                                cx.notify();
                            }))
                            .child(if t.is_dark { "☀" } else { "☾" }),
                    )
                    .child(
                        div()
                            .id("top-profile-chip")
                            .px_2()
                            .py_0p5()
                            .rounded_md()
                            .bg(rgba(0xFFFFFF20))
                            .text_xs()
                            .text_color(t.rail_text)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.rail_hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.profile_menu_open = !this.profile_menu_open;
                                this.workspace_menu_open = false;
                                cx.notify();
                            }))
                            .child(format!("@{}", me.handle)),
                    ),
            )
    }
}
