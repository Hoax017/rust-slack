//! The "Activité" view: the list, beside the conversation it opens.
use crate::app::{RightPane, SlackApp};
use crate::components::{mono_icon, user_avatar};
use crate::markdown::{MdSpan, parse_inline_spans};
use crate::text_input::{SlackTextInput, TextInputEvent};
use chrono::{Datelike, Local, NaiveDate, TimeZone};
use fast_slack_core::{
    Action, ActivityFeed, ActivityItem, ActivityKind, ChannelKind, SlackChannel, reaction_emoji,
};
use gpui::{
    AnyElement, Context, Entity, FontWeight, HighlightStyle, SharedString, StyledText, Window, div,
    img, prelude::*, px,
};
use std::collections::HashSet;
use std::ops::Range;

const WIDTH: f32 = 420.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Dms,
    Mentions,
    Threads,
}

pub struct ActivityState {
    /// `None` until Slack answers.
    feed: Option<ActivityFeed>,
    tab: Tab,
    unread_only: bool,
    pub filter: Entity<SlackTextInput>,
    /// Rows opened here. Slack is not told: that call is undocumented.
    read: HashSet<String>,
    selected: Option<String>,
}

impl ActivityState {
    pub fn new(cx: &mut Context<SlackApp>) -> Self {
        let filter = cx.new(|cx| SlackTextInput::new("Rechercher dans l'activité", false, cx));
        cx.subscribe(&filter, |_, input, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Escape) {
                input.update(cx, |input, cx| input.clear(cx));
            }
            cx.notify();
        })
        .detach();
        Self {
            feed: None,
            tab: Tab::All,
            unread_only: false,
            filter,
            read: HashSet::new(),
            selected: None,
        }
    }

    pub fn set_feed(&mut self, feed: ActivityFeed) {
        self.feed = Some(feed);
    }
}

/// New activity on an opened row makes it unread again.
fn read_key(item: &ActivityItem) -> String {
    format!("{}@{}", item.key, item.time)
}

/// A direct message is also read once its conversation is: that is known
/// sooner than the next refresh of the list.
fn is_unread(item: &ActivityItem, channel: Option<&SlackChannel>, read: &HashSet<String>) -> bool {
    let read_elsewhere = item.kind == ActivityKind::Dm && channel.is_some_and(|c| c.unread_count == 0);
    item.unread && !read_elsewhere && !read.contains(&read_key(item))
}

/// The number on the rail: unread direct conversations plus the other unread
/// rows of Slack's feed, or without it the unread direct messages and mentions.
fn badge(feed: Option<&ActivityFeed>, read: &HashSet<String>, channels: &[SlackChannel]) -> u32 {
    match feed {
        Some(feed) if feed.from_feed => {
            let direct = channels
                .iter()
                .filter(|c| c.kind == ChannelKind::Dm && c.unread_count > 0)
                .count();
            let others = feed
                .items
                .iter()
                .filter(|i| i.kind != ActivityKind::Dm && is_unread(i, None, read))
                .count();
            (direct + others) as u32
        }
        _ => channels
            .iter()
            .map(|c| match c.kind {
                ChannelKind::Dm => c.unread_count,
                _ => c.mention_count,
            })
            .sum(),
    }
}

/// `direct`: the row comes from a direct conversation, group ones included.
fn shows(tab: Tab, item: &ActivityItem, direct: bool) -> bool {
    match tab {
        Tab::All => true,
        Tab::Dms => direct && item.reaction.is_none(),
        Tab::Mentions => item.kind == ActivityKind::Mention,
        Tab::Threads => item.kind == ActivityKind::Thread,
    }
}

fn matches(item: &ActivityItem, channel: &str, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || [item.author.as_str(), item.text.as_str(), channel]
            .iter()
            .any(|s| s.to_lowercase().contains(&query))
}

const DAYS: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const MONTHS: [&str; 12] = [
    "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre",
    "novembre", "décembre",
];

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

fn weekday(date: NaiveDate) -> &'static str {
    DAYS[date.weekday().num_days_from_monday() as usize]
}

fn day_month(date: NaiveDate) -> String {
    format!("{} {}", date.day(), MONTHS[date.month0() as usize])
}

/// "Lundi 21 décembre".
fn day_header(date: NaiveDate, today: NaiveDate) -> String {
    let mut out = format!("{} {}", capitalize(weekday(date)), day_month(date));
    if date.year() != today.year() {
        out.push_str(&format!(" {}", date.year()));
    }
    out
}

/// "Hier", "lundi"; `clock` for today.
fn relative_day(date: NaiveDate, today: NaiveDate, clock: &str) -> String {
    match (today - date).num_days() {
        ..=0 => clock.to_string(),
        1 => "Hier".into(),
        2..=6 => weekday(date).into(),
        _ => day_month(date),
    }
}

fn is_direct(item: &ActivityItem, channel: Option<&SlackChannel>) -> bool {
    channel.map_or(item.channel_id.starts_with('D'), |c| c.kind == ChannelKind::Dm)
}

/// The third line of a row.
fn context_line(item: &ActivityItem, channel: Option<&SlackChannel>) -> String {
    let direct = is_direct(item, channel);
    let name = channel.map_or_else(
        || "une conversation".to_string(),
        |c| if direct { c.name.clone() } else { format!("#{}", c.name) },
    );
    match (&item.thread_ts, direct) {
        (Some(_), true) => format!("Fil de discussion avec {name}"),
        (Some(_), false) => format!("Fil de discussion dans {name}"),
        (None, true) if item.is_app => "Application".into(),
        (None, true) => "Message direct".into(),
        (None, false) => name,
    }
}

/// A message on one line: its text, and where links, mentions and bold are.
fn one_line(text: &str) -> (String, Vec<(Range<usize>, MdSpan)>) {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (mut out, mut marks) = (String::new(), Vec::new());
    for span in parse_inline_spans(&flat) {
        let start = out.len();
        out.push_str(match &span {
            MdSpan::Text(s) | MdSpan::Code(s) | MdSpan::Bold(s) | MdSpan::Mention(s) => s,
            MdSpan::Link { label, .. } => label,
        });
        if !matches!(span, MdSpan::Text(_) | MdSpan::Code(_)) {
            marks.push((start..out.len(), span));
        }
    }
    (out, marks)
}

impl SlackApp {
    pub fn activity_badge(&self) -> u32 {
        badge(self.activity.feed.as_ref(), &self.activity.read, &self.channels)
    }

    pub fn render_activity(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts = vec![
            self.activity_list(cx).into_any_element(),
            self.render_message_stage(window, cx).into_any_element(),
        ];
        if self.right_pane != RightPane::None {
            parts.push(self.render_right_pane(cx).into_any_element());
        }
        parts
    }

    fn activity_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        div()
            .w(px(WIDTH))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(t.canvas_bg)
            .border_r_1()
            .border_color(t.border)
            .child(
                div()
                    .px_4()
                    .pt_3()
                    .pb_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child("Activité"),
                    )
                    .child(self.activity_toggle(cx)),
            )
            .child(self.activity_tabs(cx))
            .child(
                div()
                    .mx_3()
                    .my_2()
                    .px_2()
                    .py_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(t.composer_border)
                    .child(mono_icon("icons/search.svg", 14.0, t.text_muted))
                    .child(div().flex_1().min_w_0().child(self.activity.filter.clone())),
            )
            .child(self.activity_rows(cx))
    }

    fn activity_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        let on = self.activity.unread_only;
        let knob = div().size(px(12.0)).rounded_full().bg(gpui::rgb(0xFFFFFF));
        div()
            .id("activity-unread-only")
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .text_size(px(13.0))
            .text_color(t.text_secondary)
            .child("Messages non lus")
            .child(
                div()
                    .w(px(30.0))
                    .h(px(16.0))
                    .p(px(2.0))
                    .rounded_full()
                    .flex()
                    .when(on, |d| d.justify_end())
                    .bg(if on { t.send_green } else { t.text_muted })
                    .child(knob),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.activity.unread_only = !this.activity.unread_only;
                cx.notify();
            }))
    }

    fn activity_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        let any_unread = self
            .activity
            .feed
            .iter()
            .flat_map(|f| &f.items)
            .any(|i| {
                let channel = self.channels.iter().find(|c| c.id == i.channel_id);
                is_unread(i, channel, &self.activity.read)
            });
        let tabs = [
            (Tab::All, "Tous", "icons/bell.svg"),
            (Tab::Dms, "Messages directs", "icons/dms.svg"),
            (Tab::Mentions, "Mentions", "icons/at.svg"),
            (Tab::Threads, "Fils de discussion", "icons/reply.svg"),
        ];
        let items: Vec<_> = tabs
            .into_iter()
            .map(|(tab, label, icon)| {
                let active = self.activity.tab == tab;
                let color = if active { t.text_primary } else { t.text_muted };
                div()
                    .id(label)
                    .flex_none()
                    .whitespace_nowrap()
                    .py_1p5()
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(if active { t.text_primary } else { gpui::transparent_black() })
                    .text_size(px(13.0))
                    .text_color(color)
                    .when(active, |d| d.font_weight(FontWeight::BOLD))
                    .child(mono_icon(icon, 14.0, color))
                    .child(label)
                    .when(tab == Tab::All && any_unread, |d| {
                        d.child(div().size(px(6.0)).rounded_full().bg(t.mention_red))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.activity.tab = tab;
                        cx.notify();
                    }))
            })
            .collect();
        div()
            .px_3()
            .flex()
            .justify_between()
            .border_b_1()
            .border_color(t.border)
            .children(items)
    }

    fn activity_rows(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme;
        let note = |text: String| {
            div()
                .px_4()
                .py_2()
                .text_size(px(12.0))
                .text_color(t.text_muted)
                .child(text)
        };
        let list = div()
            .id("activity-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col();
        let Some(feed) = &self.activity.feed else {
            // Only the Slack backend reads it.
            return list.child(note(if self.connection_id.as_deref() == Some("polling") {
                "Chargement…".into()
            } else {
                "Activité disponible une fois connecté à Slack.".into()
            }));
        };
        let query = self.activity.filter.read(cx).value().to_string();
        let today = Local::now().date_naive();
        let mut day = None;
        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, item) in feed.items.iter().enumerate() {
            let channel = self.channels.iter().find(|c| c.id == item.channel_id);
            let unread = is_unread(item, channel, &self.activity.read);
            if !shows(self.activity.tab, item, is_direct(item, channel))
                || (self.activity.unread_only && !unread)
                || !matches(item, channel.map_or("", |c| c.name.as_str()), &query)
            {
                continue;
            }
            let Some(when) = Local.timestamp_opt(item.time as i64, 0).single() else {
                continue;
            };
            let date = when.date_naive();
            if day != Some(date) {
                day = Some(date);
                rows.push(
                    div()
                        .px_4()
                        .pt_3()
                        .pb_1()
                        .flex_none()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.text_secondary)
                        .child(day_header(date, today))
                        .into_any_element(),
                );
            }
            let relative = relative_day(date, today, &when.format("%H:%M").to_string());
            rows.push(self.activity_row(i, item, channel, unread, relative, cx).into_any_element());
        }
        let empty = rows.is_empty();
        list.children(feed.missing.clone().map(note))
            .children(rows)
            .when(empty, |d| d.child(note("Aucune activité à afficher.".into())))
    }

    fn activity_row(
        &self,
        index: usize,
        item: &ActivityItem,
        channel: Option<&SlackChannel>,
        unread: bool,
        relative: String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        let selected = self.activity.selected.as_deref() == Some(item.key.as_str());
        let (text, marks) = one_line(&item.text);
        let highlights = marks.into_iter().map(move |(range, span)| {
            let style = match span {
                MdSpan::Bold(_) => HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
                _ => HighlightStyle {
                    color: Some(t.link_blue),
                    ..Default::default()
                },
            };
            (range, style)
        });
        let message = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .child(StyledText::new(SharedString::from(text)).with_highlights(highlights));
        let custom = |name: &str| fast_slack_core::avatars::photo(&format!(":{name}:"));
        let second = div().flex().items_center().gap_1().min_w_0();
        let second = match &item.reaction {
            Some((name, _, _)) => second
                .child(div().flex_none().child("A réagi avec"))
                .child(match custom(name) {
                    Some(path) => img(path).size(px(16.0)).flex_none().into_any_element(),
                    None => div()
                        .flex_none()
                        .child(reaction_emoji(name).to_string())
                        .into_any_element(),
                })
                .child(div().flex_none().child("à :"))
                .child(message),
            None => second.child(message),
        };
        let chip = item.reaction.as_ref().map(|(name, count, mine)| {
            let chip = div()
                .h(px(22.0))
                .px_2()
                .flex()
                .items_center()
                .gap_1()
                .rounded_full()
                .border_1()
                .bg(if *mine { t.reaction_active_bg } else { t.reaction_bg })
                .border_color(if *mine { t.reaction_active_border } else { t.border_subtle })
                .text_size(px(12.0));
            let chip = match custom(name) {
                Some(path) => chip.child(img(path).size(px(14.0))),
                None => chip.child(reaction_emoji(name).to_string()),
            };
            div().flex().child(chip.child(count.to_string()))
        });
        let opened = item.clone();
        div()
            .id(("activity-row", index))
            .flex_none()
            .px_4()
            .py_2()
            .flex()
            .items_start()
            .gap_2p5()
            .cursor_pointer()
            .border_b_1()
            .border_color(t.border_subtle)
            .when(unread, |d| d.bg(t.mention_pill_bg))
            .when(selected, |d| d.bg(t.surface_hover))
            .hover(|s| s.bg(t.row_hover))
            .child(user_avatar(
                &item.user_id,
                item.initials.clone(),
                item.color,
                36.0,
                8.0,
                13.0,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .text_size(px(14.0))
                    .text_color(t.text_primary)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::BOLD)
                                    .child(item.author.clone()),
                            )
                            .when(item.is_app, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px_1()
                                        .rounded(px(3.0))
                                        .bg(t.surface_hover)
                                        .text_size(px(10.0))
                                        .text_color(t.text_muted)
                                        .child("APPLI"),
                                )
                            })
                            .child(div().flex_1())
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.0))
                                    .text_color(t.text_muted)
                                    .child(relative),
                            ),
                    )
                    .child(second)
                    .children(chip)
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(context_line(item, channel)),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.open_activity_item(&opened, cx)))
    }

    /// Shows the conversation, or thread, of a row beside the list.
    fn open_activity_item(&mut self, item: &ActivityItem, cx: &mut Context<Self>) {
        self.activity.read.insert(read_key(item));
        self.activity.selected = Some(item.key.clone());
        if self.channels.iter().any(|c| c.id == item.channel_id) {
            self.select_channel(item.channel_id.clone(), cx);
            match &item.thread_ts {
                Some(parent) => self.open_thread(parent.clone(), cx),
                None if matches!(self.right_pane, RightPane::Thread(_)) => {
                    self.right_pane = RightPane::None;
                }
                None => {}
            }
        } else if item.channel_id.starts_with('D') && item.reaction.is_none() {
            self.act(Action::OpenDm {
                user_id: item.user_id.clone(),
            });
        } else {
            // A conversation not listed here: in the browser.
            let domain = &self.active_workspace().domain;
            if domain.contains('.') {
                cx.open_url(&format!(
                    "https://{domain}/archives/{}/p{}",
                    item.channel_id,
                    item.ts.replace('.', "")
                ));
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: ActivityKind, unread: bool) -> ActivityItem {
        ActivityItem {
            key: format!("{kind:?}"),
            kind,
            unread,
            channel_id: "C1".into(),
            ts: "1.0".into(),
            thread_ts: None,
            time: 1.0,
            user_id: "U1".into(),
            author: "Ana".into(),
            initials: "AN".into(),
            color: 0,
            is_app: false,
            text: "Salut".into(),
            reaction: None,
        }
    }

    fn direct(unread_count: u32) -> SlackChannel {
        SlackChannel {
            id: "D1".into(),
            cid: "D1".into(),
            channel_type: "slack".into(),
            name: "Ana".into(),
            kind: ChannelKind::Dm,
            workspace_id: String::new(),
            topic: String::new(),
            starred: false,
            section: None,
            unread_count,
            mention_count: 0,
            member_ids: Vec::new(),
            messages: Vec::new(),
            threads: Default::default(),
            canvas: fast_slack_core::CanvasDoc {
                title: String::new(),
                blocks: Vec::new(),
            },
            active_huddle_users: Vec::new(),
        }
    }

    #[test]
    fn a_direct_message_read_elsewhere_is_no_longer_unread() {
        let row = item(ActivityKind::Dm, true);
        let read = HashSet::new();
        assert!(is_unread(&row, Some(&direct(1)), &read));
        assert!(!is_unread(&row, Some(&direct(0)), &read));
    }

    #[test]
    fn french_days() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let next_year = NaiveDate::from_ymd_opt(2027, 1, 2).unwrap();
        assert_eq!(day_header(day(21), day(24)), "Lundi 21 décembre");
        assert_eq!(day_header(day(21), next_year), "Lundi 21 décembre 2026");
        assert_eq!(relative_day(day(24), day(24), "14:05"), "14:05");
        assert_eq!(relative_day(day(23), day(24), ""), "Hier");
        assert_eq!(relative_day(day(21), day(24), ""), "lundi");
        assert_eq!(relative_day(day(10), day(24), ""), "10 décembre");
    }

    #[test]
    fn tabs_and_search_filter_rows() {
        let mention = item(ActivityKind::Mention, false);
        assert!(shows(Tab::All, &mention, false) && shows(Tab::Mentions, &mention, false));
        assert!(!shows(Tab::Dms, &mention, false) && !shows(Tab::Threads, &mention, false));
        assert!(shows(Tab::Dms, &mention, true));
        assert!(matches(&mention, "general", "GENER"));
        assert!(matches(&mention, "", "salu"));
        assert!(!matches(&mention, "general", "absent"));
    }

    #[test]
    fn badge_counts_unread_rows_not_opened_here() {
        let feed = ActivityFeed {
            items: vec![
                item(ActivityKind::Dm, true),
                item(ActivityKind::Mention, true),
                item(ActivityKind::Thread, false),
            ],
            from_feed: true,
            missing: None,
        };
        let mut read = HashSet::new();
        // Direct messages are counted from the conversations, here none.
        assert_eq!(badge(Some(&feed), &read, &[]), 1);
        assert_eq!(badge(Some(&feed), &read, &[direct(2)]), 2);
        read.insert(read_key(&feed.items[1]));
        assert_eq!(badge(Some(&feed), &read, &[]), 0);
        assert_eq!(badge(None, &read, &[]), 0);
    }

    #[test]
    fn a_message_fits_one_line_with_its_links_marked() {
        let (text, marks) = one_line("voir\n[la PR](https://a.b) merci");
        assert_eq!(text, "voir la PR merci");
        assert_eq!(&text[marks[0].0.clone()], "la PR");
    }

    #[test]
    fn context_names_the_place() {
        let mut row = item(ActivityKind::Mention, false);
        row.channel_id = "D1".into();
        assert_eq!(context_line(&row, None), "Message direct");
        row.is_app = true;
        assert_eq!(context_line(&row, None), "Application");
    }
}
