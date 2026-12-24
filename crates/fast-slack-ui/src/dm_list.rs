//! The "Messages directs" view of the rail: one row per direct conversation,
//! most recent first, in place of the sidebar.
use crate::app::SlackApp;
use crate::components::{icon_btn, mono_icon, user_avatar};
use crate::markdown::{MdSpan, parse_inline_spans};
use crate::text_input::{SlackTextInput, TextInputEvent};
use chrono::{DateTime, Datelike, Local, TimeZone};
use fast_slack_core::{BackendCommand, ChannelKind, DmPreview, SlackChannel, SlackMessage};
use gpui::{
    Context, Entity, FontWeight, HighlightStyle, SharedString, StyledText, UniformList, div, img,
    prelude::*, px, rgb, rgba, uniform_list,
};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

const ROW: f32 = 84.0;
const LINE: f32 = 18.0;
/// Readable on the dark side column of every theme.
const BLUE: u32 = 0x1D9BD1;

pub struct DmsState {
    pub search: Entity<SlackTextInput>,
    unread_only: bool,
    /// Last message of a conversation: (time asked for, what came back).
    pub previews: HashMap<String, (f64, Option<DmPreview>)>,
    /// People whose notifications are paused.
    pub(crate) paused: HashSet<String>,
    /// What the backend was last asked for.
    asked: (Vec<(String, f64)>, Vec<String>),
}

impl DmsState {
    pub fn new(cx: &mut Context<SlackApp>) -> Self {
        let search = cx.new(|cx| SlackTextInput::new("Trouver un message direct…", false, cx));
        cx.subscribe(&search, |this: &mut SlackApp, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Changed(_) => {}
                // The field empties itself: open what was on top.
                TextInputEvent::Submitted(query) => {
                    if let Some(id) = this.dm_rows(query).first().cloned() {
                        this.select_channel(id, cx);
                    }
                }
                TextInputEvent::Escape => {
                    this.dms.search.update(cx, |input, cx| input.clear(cx));
                }
            }
            cx.notify();
        })
        .detach();
        Self {
            search,
            unread_only: false,
            previews: HashMap::new(),
            paused: HashSet::new(),
            asked: Default::default(),
        }
    }

    pub fn set_paused(&mut self, states: Vec<(String, bool)>) {
        for (user, paused) in states {
            if paused {
                self.paused.insert(user);
            } else {
                self.paused.remove(&user);
            }
        }
    }
}

/// Time of a message: Slack's ids are times; an unsent one is the newest.
fn message_time(m: &SlackMessage) -> f64 {
    if m.pending {
        return f64::MAX;
    }
    m.id.parse().unwrap_or_else(|_| {
        DateTime::parse_from_rfc3339(&m.timestamp_iso).map_or(0.0, |t| t.timestamp() as f64)
    })
}

/// The newer of what the open conversation holds and what was fetched for the
/// row: the former goes stale once the conversation is closed.
fn newest(loaded: Option<&SlackMessage>, fetched: Option<&DmPreview>) -> Option<DmPreview> {
    match (loaded, fetched) {
        (Some(m), f) if f.is_none_or(|f| message_time(m) >= f.ts) => Some(DmPreview {
            user_id: m.user_id.clone(),
            author_name: m.author_name.clone(),
            text: m.text.clone(),
            ts: message_time(m),
        }),
        (_, f) => f.cloned(),
    }
}

/// Whether a row's last message must still be asked for.
fn missing(latest: f64, loaded: Option<f64>, fetched_for: Option<f64>) -> bool {
    // Half a second covers the rounding of a time.
    loaded.is_none_or(|t| t + 0.5 < latest) && fetched_for.is_none_or(|t| t < latest)
}

fn french_date(ts: f64, now: DateTime<Local>) -> String {
    const MONTHS: [&str; 12] = [
        "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre",
        "octobre", "novembre", "décembre",
    ];
    if ts <= 0.0 {
        return String::new();
    }
    // An unsent message is being written now.
    let at = if ts == f64::MAX {
        now
    } else {
        match Local.timestamp_opt(ts as i64, 0).single() {
            Some(at) => at,
            None => return String::new(),
        }
    };
    let (day, today) = (at.date_naive(), now.date_naive());
    if day == today {
        return at.format("%H:%M").to_string();
    }
    if today.pred_opt() == Some(day) {
        return "Hier".into();
    }
    let date = format!("{} {}", day.day(), MONTHS[day.month0() as usize]);
    if day.year() == today.year() {
        date
    } else {
        format!("{date} {}", day.year())
    }
}

/// The preview as one line of text, and the parts of it shown in blue.
fn preview_text(preview: &DmPreview, me: &str, group: bool) -> (String, Vec<Range<usize>>) {
    let plain = fast_slack_core::plain_text(&preview.text);
    // A message with nothing to show names nobody.
    if plain.trim().is_empty() {
        return (String::new(), Vec::new());
    }
    let mut out = if preview.user_id == me {
        "Vous : ".to_string()
    } else if group {
        let first = preview.author_name.split_whitespace().next().unwrap_or("");
        format!("{first} : ")
    } else {
        String::new()
    };
    let mut blue = Vec::new();
    let lines = plain.lines().filter(|l| !l.trim().is_empty());
    for (i, line) in lines.enumerate() {
        if i > 0 {
            out.push(' ');
        }
        for span in parse_inline_spans(line) {
            let from = out.len();
            match span {
                MdSpan::Text(s) | MdSpan::Bold(s) | MdSpan::Code(s) => out.push_str(&s),
                MdSpan::Mention(s) | MdSpan::Link { label: s, .. } => {
                    out.push_str(&s);
                    blue.push(from..out.len());
                }
            }
        }
    }
    (out, blue)
}

/// Cuts a text into words and downloaded custom emojis, each flagged when
/// blue. `None` when it holds no such emoji.
fn with_images(
    text: &str,
    blue: &[Range<usize>],
    image: impl Fn(&str) -> Option<std::path::PathBuf>,
) -> Option<Vec<(Result<std::path::PathBuf, String>, bool)>> {
    let mut out = Vec::new();
    let mut found = false;
    let mut at = 0;
    for word in text.split_inclusive(' ') {
        let is_blue = blue.iter().any(|r| r.contains(&at));
        at += word.len();
        let mut rest = word;
        while let Some((start, len, path)) = rest.match_indices(':').find_map(|(start, _)| {
            let len = rest[start + 1..].find(':')? + 2;
            Some((start, len, image(&rest[start..start + len])?))
        }) {
            if start > 0 {
                out.push((Err(rest[..start].to_string()), is_blue));
            }
            out.push((Ok(path), false));
            found = true;
            rest = &rest[start + len..];
        }
        // A long link must be able to break.
        for piece in rest.chars().collect::<Vec<_>>().chunks(24) {
            out.push((Err(piece.iter().collect()), is_blue));
        }
    }
    found.then_some(out)
}

impl SlackApp {
    /// Direct conversations of the list, most recent first. Without times
    /// from Slack they keep their alphabetical order.
    fn dm_rows(&self, query: &str) -> Vec<String> {
        let query = query.trim().to_lowercase();
        let mut rows: Vec<(&SlackChannel, f64)> = self
            .channels
            .iter()
            .filter(|c| c.kind == ChannelKind::Dm && c.workspace_id == self.active_workspace_id)
            .filter(|c| c.name.to_lowercase().contains(&query))
            // The open one stays, so that reading it does not remove it.
            .filter(|c| {
                !self.dms.unread_only || c.unread_count > 0 || c.id == self.active_channel_id
            })
            .map(|c| (c, self.dm_latest.get(&c.id).copied().unwrap_or(0.0)))
            .collect();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));
        rows.into_iter().map(|(c, _)| c.id.clone()).collect()
    }

    /// Stops the backend from working on rows that are no longer shown.
    pub fn dm_list_hidden(&mut self) {
        if self.dms.asked != Default::default() {
            self.dms.asked = Default::default();
            self.backend.send(BackendCommand::DmVisible {
                previews: Vec::new(),
                peers: Vec::new(),
            });
        }
    }

    /// Asks for what the rows on screen miss, when that changes.
    fn ask_for_rows(&mut self, ids: &[String]) {
        let mut previews = Vec::new();
        let mut peers = Vec::new();
        for ch in ids.iter().filter_map(|id| self.channels.iter().find(|c| c.id == *id)) {
            let latest = self.dm_latest.get(&ch.id).copied().unwrap_or(0.0);
            let loaded = ch.messages.last().map(message_time);
            let fetched_for = self.dms.previews.get(&ch.id).map(|p| p.0);
            if missing(latest, loaded, fetched_for) {
                previews.push((ch.id.clone(), latest));
            }
            if ch.member_ids.len() <= 2
                && let Some(peer) = ch.dm_peer_id(&self.current_user_id)
                && peer != self.current_user_id
            {
                peers.push(peer.to_string());
            }
        }
        if (&previews, &peers) != (&self.dms.asked.0, &self.dms.asked.1) {
            self.dms.asked = (previews.clone(), peers.clone());
            self.backend
                .send(BackendCommand::DmVisible { previews, peers });
        }
    }

    pub fn render_dm_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let rows = self.dm_rows(self.dms.search.read(cx).value());
        let unread_only = self.dms.unread_only;
        let empty = rows.is_empty();
        let count = rows.len();
        let list: UniformList = uniform_list(
            "dm-list",
            count,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                // The list also draws its first row alone, to measure it:
                // that is not what is on screen.
                let measuring = range == (0..1) && count > 1;
                let shown = &rows[range];
                if !measuring {
                    this.ask_for_rows(shown);
                }
                shown.iter().map(|id| this.dm_row(id, cx)).collect()
            }),
        );

        div()
            .w(px(370.0))
            .h_full()
            .flex_none()
            .bg(t.sidebar_bg)
            .border_r_1()
            .border_color(t.sidebar_border)
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(49.0))
                    .flex_none()
                    .px_4()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.sidebar_text_active)
                            .child("Messages directs"),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.dm_unread_toggle(unread_only, cx))
                            .child(
                                icon_btn(
                                    "dm-compose",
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
            .child(
                div()
                    .flex_none()
                    .mx_3()
                    .mb_2()
                    .h(px(32.0))
                    .px_2p5()
                    .rounded(px(6.0))
                    // The field writes in the colours of the main canvas.
                    .bg(t.canvas_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .gap_2()
                    .overflow_hidden()
                    .text_size(px(13.0))
                    .child(mono_icon("icons/search.svg", 13.0, t.text_muted))
                    .child(div().flex_1().min_w_0().child(self.dms.search.clone())),
            )
            .child(if empty {
                div()
                    .flex_1()
                    .p_4()
                    .text_size(px(13.0))
                    .text_color(t.sidebar_text_muted)
                    .child(if unread_only {
                        "Aucun message non lu"
                    } else {
                        "Aucun message direct"
                    })
                    .into_any_element()
            } else {
                list.flex_1().min_h_0().into_any_element()
            })
            .when_some(self.active_huddle.as_ref(), |d, huddle| {
                d.child(self.render_sidebar_huddle_bar(huddle, cx))
            })
    }

    fn dm_unread_toggle(&self, on: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        div()
            .id("dm-unread-toggle")
            .flex()
            .items_center()
            .gap_1p5()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.dms.unread_only = !this.dms.unread_only;
                cx.notify();
            }))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(t.sidebar_text)
                    .child("Messages non lus"),
            )
            .child(
                div()
                    .w(px(28.0))
                    .h(px(16.0))
                    .p(px(2.0))
                    .rounded_full()
                    .bg(if on { t.send_green } else { rgba(0xFFFFFF33).into() })
                    .flex()
                    .when(on, |d| d.justify_end())
                    .child(div().size(px(12.0)).rounded_full().bg(rgb(0xFFFFFF))),
            )
    }

    fn dm_row(&self, id: &str, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = self.theme;
        let Some(ch) = self.channels.iter().find(|c| c.id == id) else {
            return div().h(px(ROW)).into_any_element();
        };
        let active = ch.id == self.active_channel_id;
        let unread = ch.unread_count > 0 && !active;
        let group = ch.member_ids.len() > 2;
        let peer = ch
            .dm_peer_id(&self.current_user_id)
            .filter(|_| !group)
            .and_then(|id| self.users.get(id));
        let preview = newest(
            ch.messages.last(),
            self.dms.previews.get(&ch.id).and_then(|p| p.1.as_ref()),
        );
        let latest = self.dm_latest.get(&ch.id).copied().unwrap_or(0.0);
        let date = french_date(
            preview.as_ref().map_or(0.0, |p| p.ts).max(latest),
            Local::now(),
        );
        let body = preview.map(|p| preview_text(&p, &self.current_user_id, group));
        let weight = if unread {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        };
        let status = peer
            .map(|u| u.status_emoji.as_str())
            .filter(|e| !e.is_empty())
            .and_then(|e| {
                let slot = div().flex_none().text_size(px(13.0));
                if e.starts_with(':') {
                    let path = fast_slack_core::avatars::photo(e)?;
                    Some(slot.child(img(path).size(px(15.0))))
                } else {
                    Some(slot.child(e.to_string()))
                }
            });
        let mut name = ch.name.clone();
        if !group && peer.is_some_and(|u| u.id == self.current_user_id) {
            name.push_str(" (vous)");
        }
        let channel_id = ch.id.clone();

        div()
            .id(SharedString::from(format!("dm-row-{}", ch.id)))
            .w_full()
            .h(px(ROW))
            .px_2()
            .border_b_1()
            .border_color(t.sidebar_border)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_channel(channel_id.clone(), cx);
            }))
            .child(
                div()
                    .size_full()
                    .px_2()
                    .py_1p5()
                    .rounded(px(8.0))
                    // Always there, so that selecting a row moves nothing.
                    .border_2()
                    .border_color(if active {
                        t.sidebar_text_active
                    } else {
                        rgba(0x00000000).into()
                    })
                    .when(!active, |d| d.hover(|s| s.bg(t.sidebar_hover)))
                    .flex()
                    .gap_2p5()
                    .child(self.dm_avatar(ch))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(15.0))
                                            .font_weight(if unread {
                                                FontWeight::BOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(t.sidebar_text_active)
                                            .when(peer.is_some_and(|u| u.deactivated), |d| {
                                                d.line_through()
                                            })
                                            .child(name),
                                    )
                                    .children(status)
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(12.0))
                                            .text_color(t.sidebar_text_muted)
                                            .child(date),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap_1p5()
                                    .child(div().flex_1().min_w_0().children(body.map(
                                        |(text, blue)| {
                                            preview_lines(text, blue)
                                                .font_weight(weight)
                                                .text_color(if unread {
                                                    t.sidebar_text_active
                                                } else {
                                                    t.sidebar_text
                                                })
                                        },
                                    )))
                                    .when(ch.mention_count > 0 && !active, |d| {
                                        d.child(
                                            div()
                                                .flex_none()
                                                .h(px(18.0))
                                                .px(px(6.0))
                                                .rounded_full()
                                                .bg(t.mention_red)
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(0xFFFFFF))
                                                .child(ch.mention_count.to_string()),
                                        )
                                    }),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The other person with their presence, or two faces of a group.
    fn dm_avatar(&self, ch: &SlackChannel) -> gpui::Div {
        let t = self.theme;
        let face = |id: &str, size: f32, font: f32| {
            let user = self.users.get(id);
            user_avatar(
                id,
                user.map_or_else(|| "?".into(), |u| u.initials.clone()),
                user.map_or(0x1264A3, |u| u.avatar_color),
                size,
                6.0,
                font,
            )
        };
        if ch.member_ids.len() > 2 {
            let mut others: Vec<&String> = ch
                .member_ids
                .iter()
                .filter(|id| **id != self.current_user_id)
                .collect();
            // Members come in no particular order: keep the faces still.
            others.sort();
            return div()
                .flex_none()
                .relative()
                .size(px(36.0))
                .children(others.iter().take(2).enumerate().map(|(i, id)| {
                    let at = px(i as f32 * 10.0);
                    div().absolute().left(at).top(at).child(face(id, 26.0, 10.0))
                }));
        }
        let id = ch.dm_peer_id(&self.current_user_id).unwrap_or("");
        let me = id == self.current_user_id;
        let online = self.users.get(id).is_some_and(|u| u.online);
        let paused = if me {
            self.snoozed
        } else {
            self.dms.paused.contains(id)
        };
        let mark = div()
            .absolute()
            .right(px(-3.0))
            .bottom(px(-3.0))
            .size(px(12.0))
            .rounded_full()
            .bg(if online { t.presence_green } else { t.sidebar_bg })
            .border_2()
            .border_color(if online {
                t.sidebar_bg
            } else {
                t.sidebar_text_muted
            });
        div().flex_none().size(px(36.0)).child(
            face(id, 36.0, 13.0).relative().child(if paused {
                mark.flex()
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
                    .child(crate::components::mono_icon(
                        "icons/z.svg",
                        7.0,
                        if online {
                            gpui::Hsla::from(rgb(0xFFFFFF))
                        } else {
                            t.sidebar_text_active.into()
                        },
                    ))
            } else {
                mark
            }),
        )
    }

    /// Above the composer of a one-to-one conversation.
    pub fn dm_paused_band(&self) -> Option<gpui::Div> {
        let t = self.theme;
        let ch = self.active_channel()?;
        if ch.kind != ChannelKind::Dm || ch.member_ids.len() > 2 {
            return None;
        }
        let peer = ch
            .dm_peer_id(&self.current_user_id)
            .filter(|id| *id != self.current_user_id && self.dms.paused.contains(*id))?;
        let name = self.users.get(peer).map_or(ch.name.as_str(), |u| u.name.as_str());
        Some(
            div()
                .flex_none()
                .mx_5()
                .mb_1()
                .px_3()
                .py_1p5()
                .rounded(px(6.0))
                .bg(t.surface_bg)
                .text_size(px(13.0))
                .text_color(t.text_secondary)
                .child(format!("{name} a mis en pause les notifications")),
        )
    }
}

/// Two lines of a preview, links and mentions in blue, emojis as images.
fn preview_lines(text: String, blue: Vec<Range<usize>>) -> gpui::Div {
    let block = div()
        .w_full()
        .max_h(px(LINE * 2.0))
        .overflow_hidden()
        .text_size(px(13.0))
        .line_height(px(LINE));
    match with_images(&text, &blue, fast_slack_core::avatars::photo) {
        Some(parts) => block.flex().flex_wrap().children(parts.into_iter().map(
            |(part, is_blue)| match part {
                Ok(path) => img(path).size(px(16.0)).into_any_element(),
                Err(word) => div()
                    .when(is_blue, |d| d.text_color(rgb(BLUE)))
                    .child(word)
                    .into_any_element(),
            },
        )),
        None => {
            let style = HighlightStyle {
                color: Some(rgb(BLUE).into()),
                ..Default::default()
            };
            block.line_clamp(2).child(
                StyledText::new(text).with_highlights(blue.into_iter().map(|r| (r, style))),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(user: &str, text: &str, ts: f64) -> DmPreview {
        DmPreview {
            user_id: user.into(),
            author_name: "Ana Martin".into(),
            text: text.into(),
            ts,
        }
    }

    #[test]
    fn dates_are_french() {
        let at = |y, m, d, h| Local.with_ymd_and_hms(y, m, d, h, 5, 0).unwrap();
        let now = at(2026, 12, 24, 18);
        let date = |t: DateTime<Local>| french_date(t.timestamp() as f64, now);
        assert_eq!(date(at(2026, 12, 24, 9)), "09:05");
        assert_eq!(date(at(2026, 12, 23, 23)), "Hier");
        assert_eq!(date(at(2026, 12, 15, 10)), "15 décembre");
        assert_eq!(date(at(2025, 8, 1, 10)), "1 août 2025");
        assert_eq!(french_date(0.0, now), "");
        assert_eq!(french_date(f64::MAX, now), "18:05");
    }

    #[test]
    fn previews_say_who_and_colour_links() {
        let mine = preview("U1", "voir [ici](https://a.io)\n\n**vite**", 1.0);
        let (text, blue) = preview_text(&mine, "U1", false);
        assert_eq!(text, "Vous : voir ici vite");
        assert_eq!(&text[blue[0].clone()], "ici");
        let theirs = preview("U2", "salut @Me", 1.0);
        assert_eq!(preview_text(&theirs, "U1", false).0, "salut @Me");
        assert_eq!(preview_text(&theirs, "U1", true).0, "Ana : salut @Me");
        // Files are named, never shown as their encoded line.
        let file = fast_slack_core::FileAttachment {
            name: "a.pdf".into(),
            ..Default::default()
        };
        let sent = preview("U2", &file.to_line(), 1.0);
        assert_eq!(preview_text(&sent, "U1", false).0, "📎 a.pdf");
        assert_eq!(preview_text(&preview("U1", "", 1.0), "U1", false).0, "");
    }

    #[test]
    fn custom_emojis_become_images() {
        let image = |name: &str| (name == ":chat:").then(|| "chat.png".into());
        assert!(with_images("à 10:30 :inconnu:", &[], image).is_none());
        let parts = with_images("oui:chat: ok", &[], image).unwrap();
        let words: Vec<_> = parts.iter().map(|p| p.0.clone().ok()).collect();
        assert_eq!(words, [None, Some("chat.png".into()), None, None]);
    }

    #[test]
    fn only_rows_behind_their_last_message_are_fetched() {
        assert!(missing(0.0, None, None));
        assert!(!missing(0.0, None, Some(0.0)));
        assert!(!missing(10.0, Some(10.0), None));
        assert!(missing(12.0, Some(10.0), None));
        assert!(!missing(12.0, Some(10.0), Some(12.0)));
        assert!(missing(13.0, None, Some(12.0)));
    }

    #[test]
    fn the_newer_source_wins() {
        let fetched = preview("U2", "vieux", 5.0);
        assert_eq!(newest(None, Some(&fetched)).unwrap().text, "vieux");
        assert!(newest(None, None).is_none());
        let mut loaded = SlackMessage {
            id: "7.0".into(),
            channel_id: "D1".into(),
            user_id: "U1".into(),
            author_name: "Moi".into(),
            author_initials: "M".into(),
            author_color: 0,
            text: "neuf".into(),
            timestamp_iso: String::new(),
            display_time: String::new(),
            date_label: String::new(),
            parent_id: None,
            reply_count: 0,
            reactions: Vec::new(),
            pending: false,
            previews: Vec::new(),
            edited: false,
        };
        assert_eq!(newest(Some(&loaded), Some(&fetched)).unwrap().text, "neuf");
        // Left open before newer messages came: what was fetched is right.
        loaded.id = "3.0".into();
        assert_eq!(newest(Some(&loaded), Some(&fetched)).unwrap().text, "vieux");
        loaded.pending = true;
        assert_eq!(newest(Some(&loaded), Some(&fetched)).unwrap().text, "neuf");
    }
}
