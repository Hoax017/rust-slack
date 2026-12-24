//! "Appels d'équipe": the workspace's past huddles, in the main stage.
use crate::app::SlackApp;
use crate::components::{icon_btn, mono_icon, user_avatar};
use crate::main_view::SLACKBOT_ID;
use chrono::{DateTime, Datelike, Days, Local, NaiveDate};
use fast_slack_core::{Action, CallEntry, ChannelKind};
use std::time::{Duration, Instant};
use gpui::{
    AnyElement, Context, Div, FontWeight, SharedString, Stateful, deferred, div, prelude::*, px,
    rgb,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DateFilter {
    #[default]
    All,
    Week,
    Month,
    Older,
}

impl DateFilter {
    const ALL: [(Self, &'static str); 4] = [
        (Self::All, "Toutes les dates"),
        (Self::Week, "7 derniers jours"),
        (Self::Month, "30 derniers jours"),
        (Self::Older, "Plus de 30 jours"),
    ];

    fn keeps(self, day: NaiveDate, today: NaiveDate) -> bool {
        let age = (today - day).num_days();
        match self {
            Self::All => true,
            Self::Week => age < 7,
            Self::Month => age < 30,
            Self::Older => age >= 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Menu {
    New,
    In,
    Date,
    With,
    /// (channel id, ts) of the call.
    Row(String, String),
}

/// What the last scan returned.
pub struct History {
    pub calls: Vec<CallEntry>,
    pub scanned: usize,
    pub total: usize,
    pub failed: usize,
    pub error: Option<String>,
    /// When it arrived.
    pub at: Instant,
}

#[derive(Default)]
pub struct CallsView {
    pub open: bool,
    pub loading: bool,
    pub history: Option<History>,
    missed_only: bool,
    in_channel: Option<String>,
    date: DateFilter,
    with: Option<String>,
    pub menu: Option<Menu>,
}

/// An invitation nobody answered for me: Slack says so, or it rang me (a
/// direct conversation), I did not start it and never joined.
fn is_missed(call: &CallEntry, direct: bool, me: &str) -> bool {
    !call.ongoing
        && !call.participants.iter().any(|p| p == me)
        && (call.was_missed
            // Only from fields Slack did send: absent ones prove nothing.
            || (direct
                && !call.created_by.is_empty()
                && call.created_by != me
                && !call.participants.is_empty()))
}

/// Heading of the group a day belongs to; weeks start on Monday.
fn period(day: NaiveDate, today: NaiveDate) -> &'static str {
    let monday = today - Days::new(today.weekday().num_days_from_monday().into());
    if day >= monday {
        "Cette semaine"
    } else if day >= monday - Days::new(7) {
        "La semaine dernière"
    } else if (day.year(), day.month()) == (today.year(), today.month()) {
        "Plus tôt ce mois-ci"
    } else {
        "Le mois dernier et avant"
    }
}

fn french_day(day: NaiveDate, today: NaiveDate) -> String {
    const DAYS: [&str; 7] = [
        "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
    ];
    const MONTHS: [&str; 12] = [
        "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre",
        "octobre", "novembre", "décembre",
    ];
    let number = match day.day() {
        1 => "1er".to_string(),
        n => n.to_string(),
    };
    let mut text = format!(
        "{}, {number} {}",
        DAYS[day.weekday().num_days_from_monday() as usize],
        MONTHS[day.month0() as usize]
    );
    if day.year() != today.year() {
        text += &format!(" {}", day.year());
    }
    text
}

/// "50 minutes", "1 h 05".
fn duration(seconds: i64) -> String {
    match (seconds + 30) / 60 {
        0 => "moins d'une minute".into(),
        1 => "1 minute".into(),
        m if m < 60 => format!("{m} minutes"),
        m => format!("{} h {:02}", m / 60, m % 60),
    }
}

fn local_day(unix: i64) -> NaiveDate {
    DateTime::from_timestamp(unix, 0)
        .unwrap_or_default()
        .with_timezone(&Local)
        .date_naive()
}

impl SlackApp {
    pub fn open_calls(&mut self, cx: &mut Context<Self>) {
        self.close_stages();
        self.leave_full_views();
        self.calls.open = true;
        self.calls.menu = None;
        // A scan is dozens of requests: not on every visit.
        let fresh = self.calls.history.as_ref().is_some_and(|h| {
            h.scanned > h.failed && h.at.elapsed() < Duration::from_secs(120)
        });
        if !fresh {
            self.load_calls(cx);
        }
        cx.notify();
    }

    fn load_calls(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let channel_ids = self.call_conversations();
        if self.calls.loading || channel_ids.is_empty() {
            return;
        }
        self.calls.loading = true;
        self.act(Action::Calls { channel_ids });
    }

    /// Conversations of the workspace: direct ones by last message, then
    /// channels, unread first.
    fn call_conversations(&self) -> Vec<String> {
        let mut list: Vec<_> = self
            .channels
            .iter()
            .filter(|c| c.workspace_id == self.active_workspace_id && !self.is_self_dm(&c.id))
            .collect();
        list.sort_by_key(|c| {
            let latest = self.dm_latest.get(&c.id).copied().unwrap_or(0.0);
            (
                c.kind != ChannelKind::Dm,
                std::cmp::Reverse(latest.to_bits()),
                c.unread_count == 0,
            )
        });
        list.into_iter().map(|c| c.id.clone()).collect()
    }

    fn conversation_label(&self, channel_id: &str) -> String {
        match self.channels.iter().find(|c| c.id == channel_id) {
            Some(c) if c.kind == ChannelKind::Dm => c.name.clone(),
            Some(c) => format!("#{}", c.name),
            None => channel_id.to_string(),
        }
    }

    fn person_name(&self, user_id: &str) -> String {
        self.users
            .get(user_id)
            .map_or_else(|| user_id.to_string(), |u| u.name.clone())
    }

    fn call_missed(&self, call: &CallEntry) -> bool {
        let direct = self
            .channels
            .iter()
            .any(|c| c.id == call.channel_id && c.kind == ChannelKind::Dm);
        is_missed(call, direct, &self.current_user_id)
    }

    fn filtered_calls(&self, today: NaiveDate) -> Vec<&CallEntry> {
        let view = &self.calls;
        view.history
            .iter()
            .flat_map(|h| &h.calls)
            .filter(|c| !view.missed_only || self.call_missed(c))
            .filter(|c| view.in_channel.as_ref().is_none_or(|id| *id == c.channel_id))
            .filter(|c| view.date.keeps(local_day(c.start), today))
            .filter(|c| view.with.as_ref().is_none_or(|u| c.participants.contains(u)))
            .collect()
    }

    /// Picks the conversation, then the usual huddle button: starting one that
    /// may ring people still asks for its second click there.
    fn start_call_in(&mut self, channel_id: String, cx: &mut Context<Self>) {
        self.calls.menu = None;
        self.select_channel(channel_id.clone(), cx);
        // On a huddle already joined, that button leaves it.
        if self
            .active_huddle
            .as_ref()
            .is_none_or(|h| h.channel_id != channel_id)
        {
            self.toggle_huddle_for_active_channel(cx);
        }
    }

    fn copy_call_link(&mut self, channel_id: &str, ts: &str, cx: &mut Context<Self>) {
        let domain = &self.active_workspace().domain;
        let host = if domain.contains('.') {
            domain.clone()
        } else {
            format!("{domain}.slack.com")
        };
        let link = format!("https://{host}/archives/{channel_id}/p{}", ts.replace('.', ""));
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
    }

    fn toggle_calls_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.calls.menu = (self.calls.menu.as_ref() != Some(&menu)).then_some(menu);
        cx.notify();
    }

    fn calls_chip(&self, id: &'static str, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
        let t = self.theme;
        div()
            .id(id)
            .h(px(28.0))
            .px_3()
            .rounded(px(14.0))
            .border_1()
            .border_color(if on { t.link_blue } else { t.border })
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .text_size(px(13.0))
            .text_color(if on { t.link_blue } else { t.text_secondary })
            .hover(|s| s.bg(t.surface_hover))
            .child(label.into())
    }

    /// A dropdown under its button, lined up with its right edge for those at
    /// the right of the window.
    fn calls_popup(&self, items: Vec<Stateful<Div>>, at_right: bool) -> impl IntoElement {
        let t = self.theme;
        deferred(
            div()
                .id("calls-popup")
                .occlude()
                .absolute()
                .top(px(34.0))
                .map(|d| if at_right { d.right_0() } else { d.left_0() })
                .w(px(240.0))
                .max_h(px(320.0))
                .overflow_y_scroll()
                .py_1()
                .rounded(px(8.0))
                .border_1()
                .border_color(t.border)
                .bg(t.surface_bg)
                .shadow_lg()
                .flex()
                .flex_col()
                .children(items),
        )
        // Above the backdrop that closes it.
        .with_priority(1)
    }

    fn calls_item(&self, id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
        let t = self.theme;
        div()
            .id(id.into())
            .flex_none()
            .px_3()
            .py_1p5()
            .cursor_pointer()
            .text_size(px(13.0))
            .text_color(t.text_primary)
            .hover(|s| s.bg(t.surface_hover))
            .child(label.into())
    }

    /// One filter: its button and, when open, its choices.
    fn calls_filter<T: Clone + PartialEq + 'static>(
        &self,
        menu: Menu,
        id: &'static str,
        name: &'static str,
        current: T,
        choices: Vec<(T, String)>,
        set: fn(&mut CallsView, T),
        cx: &mut Context<Self>,
    ) -> Div {
        // The first choice is "no filter".
        let on = choices.first().is_some_and(|c| c.0 != current);
        let label = match choices.iter().find(|c| c.0 == current) {
            Some((_, chosen)) if on => format!("{name} : {chosen}"),
            _ => name.to_string(),
        };
        let open = self.calls.menu.as_ref() == Some(&menu);
        let items = open.then(|| {
            choices
                .into_iter()
                .enumerate()
                .map(|(i, (value, label))| {
                    self.calls_item(format!("{id}-{i}"), label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            set(&mut this.calls, value.clone());
                            this.calls.menu = None;
                            cx.notify();
                        }))
                })
                .collect()
        });
        let button = self
            .calls_chip(id, label, on)
            .child(mono_icon("icons/chevron-down.svg", 11.0, self.theme.text_muted))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_calls_menu(menu.clone(), cx)));
        div()
            .relative()
            .child(button)
            .children(items.map(|items| self.calls_popup(items, false)))
    }

    fn calls_filters(&self, cx: &mut Context<Self>) -> Div {
        let calls = self.calls.history.iter().flat_map(|h| &h.calls);
        let mut channels: Vec<(Option<String>, String)> = Vec::new();
        let mut people: Vec<(Option<String>, String)> = Vec::new();
        for call in calls {
            let id = Some(call.channel_id.clone());
            if !channels.iter().any(|c| c.0 == id) {
                channels.push((id, self.conversation_label(&call.channel_id)));
            }
            for user in call.participants.iter().filter(|p| **p != self.current_user_id) {
                let id = Some(user.clone());
                if !people.iter().any(|p| p.0 == id) {
                    people.push((id, self.person_name(user)));
                }
            }
        }
        channels.sort_by_key(|c| c.1.to_lowercase());
        people.sort_by_key(|p| p.1.to_lowercase());
        channels.insert(0, (None, "Toutes les conversations".into()));
        people.insert(0, (None, "Tout le monde".into()));
        let dates = DateFilter::ALL.map(|(v, l)| (v, l.to_string())).to_vec();

        let mut row = div().flex().flex_wrap().items_center().gap_2();
        for (id, label, missed) in [("calls-all", "Tout", false), ("calls-missed", "Manqué", true)] {
            row = row.child(
                self.calls_chip(id, label, self.calls.missed_only == missed)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.calls.missed_only = missed;
                        this.calls.menu = None;
                        cx.notify();
                    })),
            );
        }
        row.child(div().w(px(1.0)).h(px(16.0)).bg(self.theme.border))
            .child(self.calls_filter(
                Menu::In,
                "calls-in",
                "Dans",
                self.calls.in_channel.clone(),
                channels,
                |v, c| v.in_channel = c,
                cx,
            ))
            .child(self.calls_filter(
                Menu::Date,
                "calls-date",
                "Date",
                self.calls.date,
                dates,
                |v, d| v.date = d,
                cx,
            ))
            .child(self.calls_filter(
                Menu::With,
                "calls-with",
                "Avec",
                self.calls.with.clone(),
                people,
                |v, u| v.with = u,
                cx,
            ))
    }

    fn call_row(
        &self,
        i: usize,
        first: bool,
        call: &CallEntry,
        today: NaiveDate,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.theme;
        let missed = self.call_missed(call);
        let mut detail = french_day(local_day(call.start), today);
        if call.ongoing {
            detail += " · En cours";
        } else if call.end > call.start {
            detail += &format!(" · {}", duration(call.end - call.start));
        }
        if missed {
            detail = format!("Invitation d'appel d'équipe manquée · {detail}");
        }
        let pink = rgb(0xE8788F);
        let tile = div()
            .flex_none()
            .size(px(36.0))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .justify_center()
            .bg(if missed { rgb(0x4A1420).into() } else { t.surface_hover })
            .child(mono_icon(
                "icons/headphones.svg",
                18.0,
                if missed { pink.into() } else { t.text_secondary },
            ));
        let shown = call.participants.len().min(4);
        let avatars = div()
            .flex_none()
            .flex()
            .items_center()
            .children(call.participants.iter().take(shown).enumerate().map(|(n, id)| {
                let (initials, color) = self
                    .users
                    .get(id)
                    .map_or(("?".into(), 0x616061), |u| (u.initials.clone(), u.avatar_color));
                div()
                    .when(n > 0, |d| d.ml(px(-6.0)))
                    .child(user_avatar(id, initials, color, 24.0, 6.0, 10.0))
            }))
            .when(call.participants.len() > shown, |d| {
                d.child(
                    div()
                        .ml_1()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(format!("+{}", call.participants.len() - shown)),
                )
            });
        let menu = Menu::Row(call.channel_id.clone(), call.ts.clone());
        let items = (self.calls.menu.as_ref() == Some(&menu)).then(|| {
            let (open_id, link_id, ts) =
                (call.channel_id.clone(), call.channel_id.clone(), call.ts.clone());
            vec![
                self.calls_item("call-open", "Ouvrir la conversation")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.calls.menu = None;
                        this.select_channel(open_id.clone(), cx);
                    })),
                self.calls_item("call-link", "Copier le lien")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.calls.menu = None;
                        this.copy_call_link(&link_id, &ts, cx);
                        cx.notify();
                    })),
            ]
        });
        let more = icon_btn(
            ("call-more", i),
            "icons/more-vert.svg",
            28.0,
            16.0,
            6.0,
            t.text_muted,
            t.surface_hover,
        )
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_calls_menu(menu.clone(), cx)));
        div()
            .px_3()
            .py_2p5()
            .flex()
            .items_center()
            .gap_3()
            .when(!first, |d| d.border_t_1().border_color(t.border_subtle))
            .child(tile)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(self.conversation_label(&call.channel_id)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(if missed { pink.into() } else { t.text_muted })
                            .child(detail),
                    ),
            )
            .child(avatars)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(more)
                    .children(items.map(|items| self.calls_popup(items, true))),
            )
    }

    pub fn render_calls(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let today = Local::now().date_naive();
        let note = |text: String| {
            div()
                .py_4()
                .text_size(px(13.0))
                .text_color(t.text_muted)
                .child(text)
        };

        let new_items = (self.calls.menu == Some(Menu::New)).then(|| {
            self.call_conversations()
                .into_iter()
                // Slackbot takes no calls.
                .filter(|id| {
                    !self.channels.iter().any(|c| {
                        c.id == *id
                            && c.member_ids.len() <= 2
                            && c.dm_peer_id(&self.current_user_id) == Some(SLACKBOT_ID)
                    })
                })
                .map(|id| {
                    self.calls_item(format!("call-new-{id}"), self.conversation_label(&id))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.start_call_in(id.clone(), cx)
                        }))
                })
                .collect()
        });
        let new_call = div()
            .relative()
            .child(
                div()
                    .id("calls-new")
                    .h(px(32.0))
                    .px_3()
                    .rounded(px(8.0))
                    .bg(t.send_green)
                    .hover(|s| s.bg(t.send_green_hover))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xFFFFFF))
                    .child("+ Nouvel appel d'équipe")
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_calls_menu(Menu::New, cx))),
            )
            .children(new_items.map(|items| self.calls_popup(items, true)));

        let mut body: Vec<Div> = Vec::new();
        match &self.calls.history {
            None if self.calls.loading => body.push(note("Chargement…".into())),
            None => body.push(note("Conversations pas encore chargées.".into())),
            Some(history) => {
                let calls = self.filtered_calls(today);
                if history.calls.is_empty() {
                    body.push(note(match &history.error {
                        Some(error) if history.failed == history.scanned => {
                            format!("Impossible de lire l'historique : {error}")
                        }
                        _ => "Aucun appel d'équipe trouvé.".into(),
                    }));
                } else if calls.is_empty() {
                    body.push(note("Aucun appel ne correspond aux filtres.".into()));
                }
                // Newest first: each period is one run.
                let groups =
                    calls.chunk_by(|a, b| period(local_day(a.start), today) == period(local_day(b.start), today));
                let mut index = 0;
                for group in groups {
                    let mut block = div()
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(t.border)
                        .flex()
                        .flex_col();
                    for (i, call) in group.iter().enumerate() {
                        let row = self.call_row(index + i, i == 0, call, today, cx);
                        block = block.child(row);
                    }
                    index += group.len();
                    body.push(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_secondary)
                                    .child(period(local_day(group[0].start), today)),
                            )
                            .child(block),
                    );
                }
                if history.scanned > 0 {
                    let mut text = format!(
                        "Historique partiel : {} conversations sur {}, 100 derniers messages de chacune.",
                        history.scanned, history.total
                    );
                    if history.failed > 0 {
                        text += &format!(" {} illisible(s).", history.failed);
                    }
                    body.push(note(text));
                }
            }
        }

        let refresh = self
            .calls_chip(
                "calls-refresh",
                if self.calls.loading { "Chargement…" } else { "Actualiser" },
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| this.load_calls(cx)));
        // A click anywhere else closes the open menu, and does nothing more.
        let backdrop = self.calls.menu.is_some().then(|| {
            deferred(
                div()
                    .id("calls-backdrop")
                    .occlude()
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.calls.menu = None;
                        cx.notify();
                    })),
            )
        });
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas_bg)
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px_5()
                    .pt_4()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child("Appels d'équipe"),
                            )
                            .child(div().flex().items_center().gap_2().child(refresh).child(new_call)),
                    )
                    .child(self.calls_filters(cx)),
            )
            .child(
                div()
                    .id("calls-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_5()
                    .pb_5()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .children(body),
            )
            .children(backdrop)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn periods_across_week_month_and_year() {
        let today = day(2026, 12, 24); // Thursday
        assert_eq!(period(day(2026, 12, 21), today), "Cette semaine");
        assert_eq!(period(day(2026, 12, 20), today), "La semaine dernière");
        assert_eq!(period(day(2026, 12, 14), today), "La semaine dernière");
        assert_eq!(period(day(2026, 12, 13), today), "Plus tôt ce mois-ci");
        assert_eq!(period(day(2026, 11, 30), today), "Le mois dernier et avant");
        // Last week may belong to last month, or last year.
        assert_eq!(period(day(2026, 12, 31), day(2027, 1, 5)), "La semaine dernière");
        assert_eq!(french_day(day(2026, 12, 16), today), "mercredi, 16 décembre");
        assert_eq!(french_day(day(2025, 1, 1), today), "mercredi, 1er janvier 2025");
        assert_eq!((duration(3000), duration(3900)), ("50 minutes".into(), "1 h 05".into()));
        assert!(DateFilter::Week.keeps(day(2026, 12, 18), today));
        assert!(!DateFilter::Week.keeps(day(2026, 12, 17), today));
        assert!(DateFilter::Older.keeps(day(2026, 11, 1), today));
    }

    #[test]
    fn missed_means_rang_and_never_joined() {
        let mut call = CallEntry {
            channel_id: "D1".into(),
            ts: "1.0".into(),
            start: 1,
            end: 2,
            ongoing: false,
            created_by: "U2".into(),
            participants: vec!["U2".into()],
            was_missed: false,
        };
        assert!(is_missed(&call, true, "ME"));
        // A channel huddle nobody asked me to.
        assert!(!is_missed(&call, false, "ME"));
        let unknown = CallEntry {
            created_by: String::new(),
            participants: Vec::new(),
            ..call.clone()
        };
        assert!(!is_missed(&unknown, true, "ME"));
        call.was_missed = true;
        assert!(is_missed(&call, false, "ME"));
        call.participants.push("ME".into());
        assert!(!is_missed(&call, true, "ME"));
    }
}
