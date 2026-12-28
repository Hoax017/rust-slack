use crate::app::SlackApp;
use fast_slack_core::BackendCommand;
use std::time::Duration;
use crate::components::{icon_btn, mono_icon, v_divider};
use gpui::{Context, Focusable, FontWeight, Window, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    /// Keeps what the composer holds as its conversation's draft, and tells
    /// Slack once typing pauses.
    pub fn note_draft(&mut self, cx: &mut Context<Self>) {
        // The composer then holds a message already sent.
        if self.editing.is_some() || self.composer_channel.is_empty() {
            return;
        }
        let text = self.composer_input.read(cx).value().to_string();
        let channel_id = self.composer_channel.clone();
        if self.unsent.get(&channel_id).map_or("", String::as_str) == text {
            return;
        }
        self.unsent.insert(channel_id.clone(), text.clone());
        // Sent or erased: quitting right after must not bring it back.
        if text.is_empty() {
            return self.save_draft(&channel_id);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            this.update(cx, |this, _| {
                if this.unsent.get(&channel_id) == Some(&text) {
                    this.save_draft(&channel_id);
                }
            })
            .ok();
        })
        .detach();
    }

    fn save_draft(&mut self, channel_id: &str) {
        let Some(text) = self.unsent.get(channel_id) else {
            return;
        };
        if self.saved_drafts.get(channel_id).map_or("", String::as_str) != text {
            let (channel_id, text) = (channel_id.to_string(), text.clone());
            self.saved_drafts.insert(channel_id.clone(), text.clone());
            self.backend.send(BackendCommand::SaveDraft { channel_id, text });
        }
    }

    /// Gives the composer the text of the conversation now open.
    pub fn open_draft(&mut self, cx: &mut Context<Self>) {
        if self.composer_channel == self.active_channel_id {
            return;
        }
        let left = std::mem::replace(&mut self.composer_channel, self.active_channel_id.clone());
        self.save_draft(&left);
        // Going back or forward must not carry an edit to another conversation.
        self.editing = None;
        self.restore_draft(cx);
    }

    pub fn restore_draft(&mut self, cx: &mut Context<Self>) {
        let channel_id = &self.composer_channel;
        let text = self.unsent.get(channel_id).cloned();
        self.composer_input
            .update(cx, |input, cx| input.set_value(text.as_deref().unwrap_or(""), cx));
        if text.is_none() {
            self.fill_from_draft(cx);
        }
        self.ask_draft_previews(cx);
    }

    /// Takes up a draft left in Slack, before this launch or elsewhere.
    pub fn fill_from_draft(&mut self, cx: &mut Context<Self>) {
        let channel_id = self.composer_channel.clone();
        if self.editing.is_some()
            || self.unsent.contains_key(&channel_id)
            || !self.composer_input.read(cx).value().is_empty()
        {
            return;
        }
        let draft = self.outbox.drafts.iter().find(|d| {
            d.channel_id.as_ref() == Some(&channel_id) && d.thread_ts.is_none() && d.scheduled.is_none()
        });
        let Some(text) = draft.and_then(|d| d.editable.clone()) else {
            return;
        };
        self.unsent.insert(channel_id.clone(), text.clone());
        self.saved_drafts.insert(channel_id, text.clone());
        self.composer_input.update(cx, |input, cx| input.set_value(&text, cx));
        self.ask_draft_previews(cx);
    }

    /// A draft changed from the list: the list is right, not the composer.
    /// `text` is what it holds now, empty once sent or deleted.
    pub fn draft_changed(&mut self, id: &str, text: &str, cx: &mut Context<Self>) {
        let plain = |d: &&fast_slack_core::OutboxDraft| {
            d.id == id && d.thread_ts.is_none() && d.scheduled.is_none()
        };
        let Some(channel_id) = self.outbox.drafts.iter().find(plain).and_then(|d| d.channel_id.clone())
        else {
            return;
        };
        self.unsent.insert(channel_id.clone(), text.to_string());
        self.saved_drafts.insert(channel_id.clone(), text.to_string());
        if channel_id == self.composer_channel && self.editing.is_none() {
            self.composer_input.update(cx, |input, cx| input.set_value(text, cx));
        }
    }

    /// Slack-exact Message Composer Card (formatting toolbar, input, monochrome icon bar,
    /// split green Send button, and typing hint).
    pub fn render_composer(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let composer_non_empty = !self.composer_input.read(cx).value().trim().is_empty()
            || self.voice_draft.is_some()
            || !self.pending_here().is_empty();
        let composer_focused = self
            .composer_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let send_fg = if composer_non_empty {
            rgb(0xFFFFFF).into()
        } else {
            t.text_muted
        };

        let mentions = self.mention_matches(cx);
        let commands = self.command_matches(cx);

        div()
            .flex()
            .flex_col()
            .when(!mentions.is_empty(), |d| d.child(self.mention_list(mentions, cx)))
            .when(!commands.is_empty(), |d| {
                d.child(self.command_list(commands, cx))
            })
            .children(self.scheduled_band(cx))
            .when(self.schedule_menu_open, |d| d.child(self.schedule_menu(cx)))
            .when_some(self.schedule_note.clone(), |d, note| {
                d.child(
                    div()
                        .mx_5()
                        .mb_1()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(note),
                )
            })
            .when(self.recording.is_some(), |d| d.child(self.recording_bar(cx)))
            .when_some(self.voice_draft.as_ref(), |d, draft| {
                d.child(self.draft_card(draft, cx))
            })
            .children(self.pending_tray(cx))
            .when(self.editing.is_some(), |d| {
                d.child(
                    div()
                        .mx_5()
                        .mb_1()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child("Modification du message : Entrée enregistre, Échap annule"),
                )
            })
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
                    // Grouped Formatting Toolbar (h=34px, subtle 1px vertical hairlines)
                    .child(
                        div()
                            .h(px(34.0))
                            .px_2()
                            .flex()
                            .items_center()
                            .gap_0p5()
                            .when(self.format_bar_hidden, |d| d.hidden())
                            .child(self.fmt_text_btn("fmt-b", "B", "*", "*", true, cx))
                            .child(self.fmt_text_btn("fmt-i", "I", "_", "_", false, cx))
                            .child(self.fmt_text_btn("fmt-s", "S", "~", "~", false, cx))
                            .child(v_divider(t.border_subtle).mx_1())
                            .child(self.fmt_svg_btn(
                                "fmt-link",
                                "icons/link.svg",
                                "[",
                                "](https://)",
                                cx,
                            ))
                            .child(self.fmt_svg_btn("fmt-list", "icons/list.svg", "\n• ", "", cx))
                            .child(v_divider(t.border_subtle).mx_1())
                            .child(self.fmt_svg_btn("fmt-code", "icons/code.svg", "`", "`", cx)),
                    )
                    // Input field (min_h 40px, 15px Slack body size)
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .w_full()
                            .min_w_0()
                            .min_h(px(40.0))
                            .flex()
                            .items_center()
                            .child(self.composer_input.clone()),
                    )
                    .children(self.draft_cards(cx))
                    // Bottom Monochrome Icon Toolbar + Slack Split Send Button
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
                                    .child(
                                        icon_btn(
                                            "comp-plus",
                                            "icons/plus.svg",
                                            26.0,
                                            14.0,
                                            13.0,
                                            t.text_secondary,
                                            t.surface_hover,
                                        )
                                        .bg(rgba(0xFFFFFF12))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.attach_file(cx);
                                        })),
                                    )
                                    .child(
                                        div()
                                            .id("comp-aa")
                                            .h(px(26.0))
                                            .px_1p5()
                                            .rounded(px(4.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(t.text_secondary)
                                            .border_b_1()
                                            .border_color(t.text_muted)
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.format_bar_hidden = !this.format_bar_hidden;
                                                cx.notify();
                                            }))
                                            .hover(|s| s.bg(t.surface_hover))
                                            .child("Aa"),
                                    )
                                    .child(
                                        icon_btn(
                                            "comp-smile",
                                            "icons/smile.svg",
                                            28.0,
                                            15.0,
                                            4.0,
                                            t.text_secondary,
                                            t.surface_hover,
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_emoji_picker(None, window, cx);
                                        })),
                                    )
                                    .child(self.composer_icon_btn(
                                        "comp-at",
                                        "icons/at.svg",
                                        "@",
                                        cx,
                                    ))
                                    .child(v_divider(t.border_subtle).mx_0p5())
                                    .child(
                                        icon_btn(
                                            "comp-video",
                                            "icons/video.svg",
                                            28.0,
                                            15.0,
                                            4.0,
                                            t.text_secondary,
                                            t.surface_hover,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.record_clip(cx);
                                        })),
                                    )
                                    .child(
                                        icon_btn(
                                            "comp-mic",
                                            if self.recording.is_some() {
                                                "icons/check.svg"
                                            } else {
                                                "icons/mic.svg"
                                            },
                                            28.0,
                                            15.0,
                                            4.0,
                                            if self.recording.is_some() {
                                                rgb(0x1D9BD1).into()
                                            } else {
                                                t.text_secondary
                                            },
                                            t.surface_hover,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_voice_message(cx);
                                        })),
                                    )
                                    .child(v_divider(t.border_subtle).mx_0p5())
                                    .child(self.composer_icon_btn(
                                        "comp-slash",
                                        "icons/slash.svg",
                                        "/",
                                        cx,
                                    )),
                            )
                            // Slack Split Send Button: transparent when empty, #007A5A green when active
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
                                        this.send_voice_draft(cx);
                                        let txt =
                                            this.composer_input.read(cx).value().trim().to_string();
                                        if !txt.is_empty() || !this.pending_here().is_empty() {
                                            this.composer_input.update(cx, |i, cx| i.clear(cx));
                                            this.submit_composer(txt, cx);
                                        }
                                    }))
                                    .child(
                                        div()
                                            .w(px(32.0))
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(mono_icon("icons/send.svg", 15.0, send_fg)),
                                    )
                                    .child(v_divider(if composer_non_empty {
                                        rgba(0xFFFFFF33)
                                    } else {
                                        rgba(0xFFFFFF14)
                                    }))
                                    .child(
                                        div()
                                            .id("composer-schedule-btn")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                // Not the send button around it.
                                                cx.stop_propagation();
                                                this.schedule_menu_open = !this.schedule_menu_open;
                                                cx.notify();
                                            }))
                                            .w(px(22.0))
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(mono_icon(
                                                "icons/chevron-down.svg",
                                                12.0,
                                                send_fg,
                                            )),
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

    /// People matching the `@word` being typed at the end of the message.
    fn mention_matches(&self, cx: &Context<Self>) -> Vec<(String, String)> {
        let Some(query) = mention_query(self.composer_input.read(cx).value()) else {
            return Vec::new();
        };
        let query = query.to_lowercase();
        let mut found: Vec<(String, String)> = self
            .users
            .values()
            .filter(|u| !u.deactivated)
            .filter(|u| {
                u.name.to_lowercase().contains(&query) || u.handle.to_lowercase().contains(&query)
            })
            .map(|u| (u.name.clone(), u.handle.clone()))
            .collect();
        found.sort();
        found.truncate(8);
        found
    }

    fn mention_list(
        &self,
        people: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .mx_5()
            .mb_1()
            .py_1()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .flex()
            .flex_col()
            .children(people.into_iter().enumerate().map(|(i, (name, handle))| {
                let picked = name.clone();
                div()
                    .id(("mention", i))
                    .px_3()
                    .py_1()
                    .flex()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.surface_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.composer_input.update(cx, |input, cx| {
                            if let Some(query) = mention_query(input.value()) {
                                let tail = query.len();
                                input.replace_tail(tail, &format!("{picked} "), cx);
                            }
                        });
                        let focus = this.composer_input.read(cx).focus_handle(cx);
                        window.focus(&focus);
                    }))
                    .child(div().text_size(px(14.0)).text_color(t.text_primary).child(name))
                    .child(div().text_size(px(13.0)).text_color(t.text_muted).child(handle))
            }))
    }

    fn schedule_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let empty = self.composer_input.read(cx).value().trim().is_empty();
        let now = chrono::Local::now();
        let menu = div()
            .w(px(280.0))
            .py_1()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .flex()
            .flex_col()
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .child(if empty {
                        "Écris d'abord ton message pour le programmer"
                    } else {
                        "Programmer un message"
                    }),
            )
            .children(
                schedule_times(now)
                    .into_iter()
                    .enumerate()
                    .filter(|_| !empty)
                    .map(|(i, (label, at))| {
                        div()
                            .id(("schedule", i))
                            .px_3()
                            .py_1()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .text_size(px(14.0))
                            .text_color(t.text_primary)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.schedule_message(at, cx);
                            }))
                            .child(label)
                    }),
            )
            .when(!empty, |d| {
                d.child(div().my_1().h(px(1.0)).bg(t.border)).child(
                    div()
                        .id("schedule-custom")
                        .px_3()
                        .py_1()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.surface_hover))
                        .text_size(px(14.0))
                        .text_color(t.text_primary)
                        .on_click(cx.listener(|this, _, _, cx| this.open_schedule_modal(None, cx)))
                        .child("Heure personnalisée"),
                )
            })
;
        div().mx_5().mb_1().flex().justify_end().child(menu)
    }

    /// Commands starting with what is typed, while only the name is typed.
    fn command_matches(&self, cx: &Context<Self>) -> Vec<(String, String)> {
        let typed = self.composer_input.read(cx).value();
        if !typed.starts_with('/') || typed.contains(char::is_whitespace) {
            return Vec::new();
        }
        self.slash_commands
            .iter()
            .filter(|(name, _)| name.starts_with(typed))
            .cloned()
            .collect()
    }

    /// What Enter should write instead of sending, while suggestions are open.
    pub fn completion_for(&self, text: &str) -> Option<String> {
        if text.starts_with('/') && !text.contains(char::is_whitespace) {
            if self.slash_commands.iter().any(|(name, _)| name == text) {
                return None;
            }
            let (name, _) = self
                .slash_commands
                .iter()
                .find(|(name, _)| name.starts_with(text))?;
            return Some(format!("{name} "));
        }
        let query = mention_query(text).filter(|q| !q.is_empty())?;
        let lower = query.to_lowercase();
        let mut names: Vec<&str> = self
            .users
            .values()
            .filter(|u| !u.deactivated)
            .filter(|u| {
                u.name.to_lowercase().contains(&lower) || u.handle.to_lowercase().contains(&lower)
            })
            .map(|u| u.name.as_str())
            .collect();
        names.sort_unstable();
        if names.iter().any(|n| n.to_lowercase() == lower) {
            return None;
        }
        let name = names.first()?;
        Some(format!("{}{name} ", &text[..text.len() - query.len()]))
    }

    fn command_list(
        &self,
        commands: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id("command-list")
            .mx_5()
            .mb_1()
            .py_1()
            .max_h(px(240.0))
            .overflow_y_scroll()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .flex()
            .flex_col()
            .children(commands.into_iter().enumerate().map(|(i, (name, desc))| {
                let picked = name.clone();
                div()
                    .id(("command", i))
                    .flex_none()
                    .px_3()
                    .py_1()
                    .flex()
                    .gap_2()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.surface_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.composer_input.update(cx, |input, cx| {
                            let typed = input.value().len();
                            input.replace_tail(typed, &format!("{picked} "), cx);
                        });
                        let focus = this.composer_input.read(cx).focus_handle(cx);
                        window.focus(&focus);
                    }))
                    .child(div().text_size(px(14.0)).text_color(t.text_primary).child(name))
                    .child(div().text_size(px(13.0)).text_color(t.text_muted).child(desc))
            }))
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
                FontWeight::BOLD
            } else {
                FontWeight::MEDIUM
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
        icon_btn(
            id,
            icon_path,
            26.0,
            14.0,
            4.0,
            t.text_secondary,
            t.surface_hover,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            this.composer_input.update(cx, |inp, cx| {
                inp.wrap_selection(prefix, suffix, cx);
            });
            let fh = this.composer_input.read(cx).focus_handle(cx);
            window.focus(&fh);
        }))
    }

    fn composer_icon_btn(
        &self,
        id: &'static str,
        icon_path: &'static str,
        insert_text: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        icon_btn(
            id,
            icon_path,
            28.0,
            15.0,
            4.0,
            t.text_secondary,
            t.surface_hover,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            if !insert_text.is_empty() {
                this.composer_input.update(cx, |inp, cx| {
                    inp.insert_str(insert_text, cx);
                });
                let fh = this.composer_input.read(cx).focus_handle(cx);
                window.focus(&fh);
            }
        }))
    }
}

/// The choices offered to schedule a message, as (label, Unix time).
pub(crate) fn schedule_times(now: chrono::DateTime<chrono::Local>) -> Vec<(&'static str, i64)> {
    use chrono::{Datelike, Days};
    let nine = |days: u64| {
        now.date_naive()
            .checked_add_days(Days::new(days))
            .and_then(|d| d.and_hms_opt(9, 0, 0))
            .and_then(|d| d.and_local_timezone(chrono::Local).earliest())
            .map(|d| d.timestamp())
    };
    let to_monday = 7 - u64::from(now.weekday().num_days_from_monday());
    [
        ("Aujourd'hui à 9 h 00", nine(0).filter(|at| *at > now.timestamp())),
        ("Demain à 9 h 00", nine(1)),
        // On a Sunday, Monday is already "Demain".
        ("Lundi à 9 h 00", nine(to_monday).filter(|_| to_monday > 1)),
    ]
    .into_iter()
    .filter_map(|(label, at)| Some((label, at?)))
    .collect()
}

/// The word after a trailing `@` that starts a word, if any.
fn mention_query(text: &str) -> Option<&str> {
    let at = text.rfind('@')?;
    let query = &text[at + 1..];
    let starts_word = text[..at].chars().last().is_none_or(char::is_whitespace);
    (starts_word && !query.contains(char::is_whitespace)).then_some(query)
}

#[cfg(test)]
mod tests {
    use super::mention_query;

    #[test]
    fn mention_query_is_the_word_after_a_trailing_at() {
        assert_eq!(mention_query("salut @an"), Some("an"));
        assert_eq!(mention_query("@"), Some(""));
        assert_eq!(mention_query("a@b"), None);
        assert_eq!(mention_query("@Ana ok"), None);
    }
}
