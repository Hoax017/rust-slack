//! "Heure personnalisée": pick the day and the time a message leaves.
use crate::app::SlackApp;
use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, TimeZone, Timelike};
use gpui::{Context, SharedString, Stateful, div, prelude::*, px, rgb, rgba};

const GREEN: u32 = 0x007A5A;
/// How far ahead a day can be picked.
const DAYS: u64 = 90;

pub struct ScheduleModal {
    date: NaiveDate,
    time: NaiveTime,
    list: Option<List>,
    /// The scheduled message being moved; else the composer's text.
    reschedule: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum List {
    Date,
    Time,
}

fn date_label(date: NaiveDate, today: NaiveDate) -> String {
    const WEEK: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
    const MONTHS: [&str; 12] = [
        "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre",
        "octobre", "novembre", "décembre",
    ];
    match (date - today).num_days() {
        0 => "Aujourd'hui".into(),
        1 => "Demain".into(),
        _ => format!(
            "{} {} {}",
            WEEK[date.weekday().num_days_from_monday() as usize],
            date.day(),
            MONTHS[date.month0() as usize]
        ),
    }
}

fn time_label(time: NaiveTime) -> String {
    match time.minute() {
        0 => format!("{} h", time.hour()),
        m => format!("{} h {m:02}", time.hour()),
    }
}

/// The quarter hours of a day that are still to come.
fn times_of(date: NaiveDate, now: DateTime<Local>) -> Vec<NaiveTime> {
    (0..96)
        .filter_map(|q| NaiveTime::from_hms_opt(q / 4, q % 4 * 15, 0))
        .filter(|time| timestamp(date, *time).is_some_and(|at| at > now.timestamp()))
        .collect()
}

fn timestamp(date: NaiveDate, time: NaiveTime) -> Option<i64> {
    Local
        .from_local_datetime(&date.and_time(time))
        .earliest()
        .map(|d| d.timestamp())
}

/// "Europe/Paris", read from where the system points its clock.
fn time_zone() -> String {
    std::fs::read_link("/etc/localtime")
        .ok()
        .and_then(|p| p.to_str()?.split_once("zoneinfo/").map(|(_, z)| z.replace('_', " ")))
        .unwrap_or_else(|| Local::now().format("UTC%:z").to_string())
}

impl SlackApp {
    pub fn open_schedule_modal(&mut self, reschedule: Option<String>, cx: &mut Context<Self>) {
        self.schedule_menu_open = false;
        self.outbox.menu = None;
        let now = Local::now();
        let nine = NaiveTime::from_hms_opt(9, 0, 0).unwrap_or_default();
        let mut date = now.date_naive();
        if now.time() >= nine {
            date = date.checked_add_days(Days::new(1)).unwrap_or(date);
        }
        self.schedule_modal = Some(ScheduleModal {
            date,
            time: nine,
            list: None,
            reschedule,
        });
        cx.notify();
    }

    fn confirm_schedule(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = self.schedule_modal.as_ref() else {
            return;
        };
        let Some(post_at) =
            timestamp(modal.date, modal.time).filter(|at| *at > Local::now().timestamp())
        else {
            return;
        };
        match self.schedule_modal.take().and_then(|m| m.reschedule) {
            Some(id) => self.reschedule(&id, post_at, cx),
            None => self.schedule_message(post_at, cx),
        }
        cx.notify();
    }

    pub fn schedule_overlay(&self, cx: &mut Context<Self>) -> Option<Stateful<gpui::Div>> {
        let modal = self.schedule_modal.as_ref()?;
        let t = self.theme;
        let now = Local::now();
        let today = now.date_naive();
        let past = timestamp(modal.date, modal.time).is_none_or(|at| at <= now.timestamp());

        let field = |list: List, label: String, width: f32| {
            div()
                .id(("schedule-field", list as usize))
                .w(px(width))
                .px_3()
                .py_2()
                .flex()
                .justify_between()
                .rounded(px(8.0))
                .border_1()
                .border_color(if modal.list == Some(list) { t.link_blue } else { t.border })
                .cursor_pointer()
                .child(label)
                .child("⌄")
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(m) = this.schedule_modal.as_mut() {
                        m.list = (m.list != Some(list)).then_some(list);
                    }
                    cx.notify();
                }))
        };
        let row = |id: SharedString, label: String, chosen: bool| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .text_color(if chosen { t.link_blue } else { t.text_primary })
                .child(if chosen { format!("✓ {label}") } else { label })
        };
        let dropdown = modal.list.map(|list| {
            let rows: Vec<_> = match list {
                List::Date => (0..DAYS)
                    .filter_map(|n| today.checked_add_days(Days::new(n)))
                    .map(|date| {
                        row(format!("day-{date}").into(), date_label(date, today), date == modal.date)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(m) = this.schedule_modal.as_mut() {
                                    m.date = date;
                                    m.list = None;
                                }
                                cx.notify();
                            }))
                    })
                    .collect(),
                List::Time => times_of(modal.date, now)
                    .into_iter()
                    .map(|time| {
                        row(format!("time-{time}").into(), time_label(time), time == modal.time)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(m) = this.schedule_modal.as_mut() {
                                    m.time = time;
                                    m.list = None;
                                }
                                cx.notify();
                            }))
                    })
                    .collect(),
            };
            div()
                .id("schedule-list")
                .max_h(px(220.0))
                .overflow_y_scroll()
                .py_1()
                .rounded(px(8.0))
                .border_1()
                .border_color(t.border)
                .flex()
                .flex_col()
                .children(rows)
        });
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_4()
                .py_2()
                .rounded(px(8.0))
                .border_1()
                .border_color(t.border)
                .cursor_pointer()
                .child(label)
        };
        let close = |this: &mut Self, cx: &mut Context<Self>| {
            this.schedule_modal = None;
            cx.notify();
        };
        let card = div()
            .id("schedule-card")
            .w(px(460.0))
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .rounded(px(12.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .text_color(t.text_primary)
            .text_size(px(14.0))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(div().text_size(px(18.0)).child("Programmer un message"))
                    .child(
                        div()
                            .id("schedule-close")
                            .cursor_pointer()
                            .child("✕")
                            .on_click(cx.listener(move |this, _, _, cx| close(this, cx))),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .child(format!("Fuseau horaire : {}", time_zone())),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(field(List::Date, date_label(modal.date, today), 250.0))
                    .child(field(List::Time, time_label(modal.time), 150.0)),
            )
            .children(dropdown)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_3()
                    .child(
                        button("schedule-cancel", "Annuler")
                            .on_click(cx.listener(move |this, _, _, cx| close(this, cx))),
                    )
                    .child(
                        button("schedule-ok", "Programmer un message")
                            .bg(rgb(GREEN))
                            .text_color(rgb(0xFFFFFF))
                            .when(past, |d| d.opacity(0.4))
                            .on_click(cx.listener(|this, _, _, cx| this.confirm_schedule(cx))),
                    ),
            );
        Some(
            div()
                .id("schedule-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(0x00000099))
                .on_click(cx.listener(move |this, _, _, cx| close(this, cx)))
                .child(card),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_only_future_times() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        assert_eq!(date_label(today, today), "Aujourd'hui");
        let later = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        assert_eq!(date_label(later, today), "lundi 28 décembre");
        assert_eq!(time_label(NaiveTime::from_hms_opt(9, 15, 0).unwrap()), "9 h 15");
        let now = Local.with_ymd_and_hms(2026, 12, 24, 23, 20, 0).unwrap();
        let left: Vec<String> = times_of(today, now).into_iter().map(time_label).collect();
        assert_eq!(left, ["23 h 30", "23 h 45"]);
    }
}
