use crate::app::{RightPane, SlackApp};
use fast_slack_core::BackendCommand;
use gpui::{Context, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_right_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let title = match &self.right_pane {
            RightPane::Thread(_) => "Thread",
            RightPane::Canvas => "Canvas",
            RightPane::Huddle => "Huddle",
            RightPane::None => "",
        };

        div()
            .w(px(360.0))
            .h_full()
            .flex_none()
            .bg(t.canvas_bg)
            .border_l_1()
            .border_color(t.border_subtle)
            .flex()
            .flex_col()
            // Right pane header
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
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child(title),
                            )
                            .when_some(self.active_channel(), |d, c| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_muted)
                                        .child(format!("#{}", c.name)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("right-pane-close")
                            .size(px(26.0))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .text_color(t.text_secondary)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.right_pane = RightPane::None;
                                cx.notify();
                            }))
                            .child("✕"),
                    ),
            )
            // Contextual body
            .child(match &self.right_pane {
                RightPane::Thread(parent_id) => {
                    self.render_thread_pane(parent_id, cx).into_any_element()
                }
                RightPane::Canvas => self.render_canvas_pane(cx).into_any_element(),
                RightPane::Huddle => self.render_huddle_stage_pane(cx).into_any_element(),
                RightPane::None => div().into_any_element(),
            })
    }

    fn render_thread_pane(&self, parent_id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ch = self.active_channel();
        let parent_msg = ch.and_then(|c| c.messages.iter().find(|m| m.id == parent_id));
        let replies = ch
            .and_then(|c| c.threads.get(parent_id))
            .cloned()
            .unwrap_or_default();

        let mut reply_rows = Vec::with_capacity(replies.len());
        for r in &replies {
            reply_rows.push(self.render_message_row(r, false, cx).into_any_element());
        }

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .id("thread-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .py_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when_some(parent_msg, |d, p| {
                        d.child(self.render_message_row(p, false, cx))
                            .child(
                                div()
                                    .px_5()
                                    .py_1()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(t.text_muted)
                                            .child(format!("{} replies", replies.len())),
                                    )
                                    .child(div().flex_1().h(px(1.0)).bg(t.border_subtle)),
                            )
                    })
                    .children(reply_rows),
            )
            // Thread reply composer
            .child(
                div()
                    .m_3()
                    .p_2p5()
                    .rounded_lg()
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(self.thread_input.clone())
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .child(
                                div()
                                    .id("thread-send-btn")
                                    .px_2p5()
                                    .py_1()
                                    .rounded_md()
                                    .bg(t.send_green)
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let txt =
                                            this.thread_input.read(cx).value().trim().to_string();
                                        if !txt.is_empty() {
                                            this.thread_input.update(cx, |i, cx| i.clear(cx));
                                            this.send_thread_reply(txt, cx);
                                        }
                                    }))
                                    .child("Reply ➤"),
                            ),
                    ),
            )
    }

    fn render_canvas_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let canvas = self.active_channel().map(|c| c.canvas.clone());

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .id("canvas-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .when_some(canvas, |d, doc| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child(doc.title.clone()),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(t.reaction_active_bg)
                                        .text_xs()
                                        .text_color(t.link_blue)
                                        .child("Live Sync"),
                                ),
                        )
                        .children(doc.blocks.into_iter().enumerate().map(|(ix, blk)| {
                            match blk.kind.as_str() {
                                "heading" => div()
                                    .pt_2()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child(blk.text)
                                    .into_any_element(),
                                "code" => div()
                                    .p_2p5()
                                    .rounded_md()
                                    .bg(t.code_bg)
                                    .border_1()
                                    .border_color(t.border_subtle)
                                    .text_xs()
                                    .text_color(rgb(0x93C5FD))
                                    .child(blk.text)
                                    .into_any_element(),
                                "checkbox" => {
                                    let checked = blk.checked;
                                    div()
                                        .id(("canvas-chk", ix))
                                        .p_2()
                                        .rounded_md()
                                        .bg(t.surface_bg)
                                        .border_1()
                                        .border_color(t.border_subtle)
                                        .flex()
                                        .items_start()
                                        .gap_2()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t.surface_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_canvas_checkbox(ix, cx);
                                        }))
                                        .child(
                                            div()
                                                .size(px(16.0))
                                                .flex_none()
                                                .mt(px(1.0))
                                                .rounded_sm()
                                                .bg(if checked {
                                                    t.presence_green
                                                } else {
                                                    t.canvas_bg
                                                })
                                                .border_1()
                                                .border_color(if checked {
                                                    t.presence_green
                                                } else {
                                                    t.border
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .text_color(rgb(0xFFFFFF))
                                                .child(if checked { "✓" } else { "" }),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(if checked {
                                                    t.text_muted
                                                } else {
                                                    t.text_primary
                                                })
                                                .child(blk.text),
                                        )
                                        .into_any_element()
                                }
                                _ => div()
                                    .text_sm()
                                    .text_color(t.text_secondary)
                                    .child(blk.text)
                                    .into_any_element(),
                            }
                        }))
                    }),
            )
            // Add checklist item input (syncs live via Stream Chat channel.updated)
            .child(
                div()
                    .m_3()
                    .p_2p5()
                    .rounded_lg()
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(self.canvas_input.clone()))
                    .child(
                        div()
                            .id("canvas-add-btn")
                            .px_2p5()
                            .py_1()
                            .rounded_md()
                            .bg(t.link_blue)
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(0xFFFFFF))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                let txt = this.canvas_input.read(cx).value().trim().to_string();
                                if !txt.is_empty() {
                                    this.canvas_input.update(cx, |i, cx| i.clear(cx));
                                    this.append_canvas_checkbox(txt, cx);
                                }
                            }))
                            .child("+ Add"),
                    ),
            )
    }

    fn render_huddle_stage_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let huddle = self.active_huddle.clone();

        div()
            .flex_1()
            .min_h_0()
            .p_4()
            .flex()
            .flex_col()
            .justify_between()
            .child(match huddle.clone() {
                None => div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(div().text_xl().child("🎧"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(t.text_secondary)
                            .child("Connecting to Stream Video SFU…"),
                    )
                    .into_any_element(),
                Some(h) => div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .p_3()
                            .rounded_lg()
                            .bg(t.huddle_card_bg)
                            .border_1()
                            .border_color(t.huddle_card_border)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .child("Live Native Rust SFU Huddle"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x86EFAC))
                                    .child(format!("Call: {} · Opus 48kHz WebRTC", h.call_cid)),
                            ),
                    )
                    // Participant tiles with live green speaking rings!
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_3()
                            .children(h.participants.iter().map(|p| {
                                let prof = self
                                    .users
                                    .get(&p.user_id)
                                    .cloned()
                                    .unwrap_or_else(|| {
                                        fast_slack_core::UserProfile::fallback(&p.user_id)
                                    });
                                let speaking = p.audio_level > 0.01 && !p.muted;
                                div()
                                    .w(px(152.0))
                                    .p_3()
                                    .rounded_xl()
                                    .bg(t.surface_bg)
                                    .border_2()
                                    .border_color(if speaking {
                                        t.presence_green
                                    } else {
                                        t.border_subtle
                                    })
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .size(px(54.0))
                                            .rounded_full()
                                            .bg(rgb(prof.avatar_color))
                                            .border_2()
                                            .border_color(if speaking {
                                                rgb(0x4ADE80)
                                            } else {
                                                rgb(0x2B2D31)
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_base()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(rgb(0xFFFFFF))
                                            .child(prof.initials),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(t.text_primary)
                                            .child(if p.is_local {
                                                format!("{} (You)", prof.name)
                                            } else {
                                                prof.name
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(if p.muted {
                                                t.mention_red
                                            } else if speaking {
                                                t.presence_green
                                            } else {
                                                t.text_muted
                                            })
                                            .child(if p.muted {
                                                "🔇 Muted".to_string()
                                            } else if speaking {
                                                format!("🔊 {:.0}%", (p.audio_level * 400.0).min(100.0))
                                            } else {
                                                "🎙 Listening".to_string()
                                            }),
                                    )
                            })),
                    )
                    .into_any_element(),
            })
            // Bottom Huddle Stage Controls
            .when_some(huddle, |d, h| {
                d.child(
                    div()
                        .pt_3()
                        .border_t_1()
                        .border_color(t.border_subtle)
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("stage-mic-btn")
                                .flex_1()
                                .py_2()
                                .rounded_lg()
                                .bg(if h.mic_muted {
                                    rgba(0xCD255344)
                                } else {
                                    t.surface_bg.into()
                                })
                                .border_1()
                                .border_color(t.border)
                                .text_xs()
                                .text_center()
                                .text_color(t.text_primary)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, _| {
                                    this.backend.send(BackendCommand::ToggleHuddleMic);
                                }))
                                .child(if h.mic_muted { "🔇 Unmute" } else { "🎙 Mute" }),
                        )
                        .child(
                            div()
                                .id("stage-deaf-btn")
                                .flex_1()
                                .py_2()
                                .rounded_lg()
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.border)
                                .text_xs()
                                .text_center()
                                .text_color(t.text_primary)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, _| {
                                    this.backend.send(BackendCommand::ToggleHuddleDeafen);
                                }))
                                .child(if h.deafened { "🔕 Undeafen" } else { "🔊 Deafen" }),
                        )
                        .child(
                            div()
                                .id("stage-leave-btn")
                                .flex_1()
                                .py_2()
                                .rounded_lg()
                                .bg(t.mention_red)
                                .text_xs()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .text_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, _| {
                                    this.backend.send(BackendCommand::LeaveHuddle);
                                }))
                                .child("Leave"),
                        ),
                )
            })
    }
}
