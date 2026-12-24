//! The menu of a day separator: "Accéder à…".
use crate::app::SlackApp;
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

const MONTHS: [&str; 12] = [
    "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre",
    "octobre", "novembre", "décembre",
];

/// Which separator is open, and the month its calendar shows.
#[derive(Default)]
pub struct DateMenu {
    pub open: Option<String>,
    month: Option<NaiveDate>,
}

/// The first instant of a day, as a Slack timestamp.
fn start_of(day: NaiveDate) -> Option<String> {
    let midnight = day.and_hms_opt(0, 0, 0)?;
    let at = Local.from_local_datetime(&midnight).earliest()?;
    Some(format!("{}.000000", at.timestamp()))
}

fn next_month(first: NaiveDate, step: i32) -> Option<NaiveDate> {
    let months = first.year() * 12 + first.month0() as i32 + step;
    NaiveDate::from_ymd_opt(months.div_euclid(12), months.rem_euclid(12) as u32 + 1, 1)
}

impl SlackApp {
    fn go_to_day(&mut self, day: Option<NaiveDate>, cx: &mut Context<Self>) {
        self.date_menu = DateMenu::default();
        let channel_id = self.active_channel_id.clone();
        match day {
            None => self.select_channel(channel_id, cx),
            Some(day) => {
                if let Some(ts) = start_of(day) {
                    self.jump_to(channel_id, ts, None, cx);
                }
            }
        }
        cx.notify();
    }

    pub fn date_menu_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let today = Local::now().date_naive();
        let row = |id: (&'static str, usize), label: String| {
            div()
                .id(id)
                .px_4()
                .py_1()
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .child(label)
        };
        let panel = div()
            .id("date-menu")
            .occlude()
            .w(px(280.0))
            .py_2()
            .flex()
            .flex_col()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .text_size(px(14.0))
            .font_weight(FontWeight::NORMAL)
            .text_color(t.text_primary)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.date_menu = DateMenu::default();
                cx.notify();
            }));
        let Some(month) = self.date_menu.month else {
            let shortcuts = [
                ("La semaine dernière", today - Duration::days(7)),
                ("Le mois dernier", today - Duration::days(30)),
                // Before Slack existed: the start of any conversation.
                ("Le tout début", NaiveDate::from_ymd_opt(2009, 1, 1).unwrap_or(today)),
            ];
            return panel
                .child(
                    div()
                        .px_4()
                        .pb_1()
                        .text_color(t.text_muted)
                        .child("Accéder à…"),
                )
                .child(
                    row(("date-latest", 0), "Les plus récents".into())
                        .on_click(cx.listener(|this, _, _, cx| this.go_to_day(None, cx))),
                )
                .children(shortcuts.into_iter().enumerate().map(|(i, (label, day))| {
                    row(("date-shortcut", i), label.into()).on_click(
                        cx.listener(move |this, _, _, cx| this.go_to_day(Some(day), cx)),
                    )
                }))
                .child(div().my_1().h(px(1.0)).bg(t.border))
                .child(
                    row(("date-pick", 0), "Accéder à une date spécifique".into()).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.date_menu.month = today.with_day(1);
                            cx.notify();
                        }),
                    ),
                )
                .into_any_element();
        };
        let step = |id: &'static str, label: &'static str, by: i32| {
            div()
                .id(id)
                .px_2()
                .cursor_pointer()
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.date_menu.month = next_month(month, by);
                    cx.notify();
                }))
        };
        let blanks = month.weekday().num_days_from_monday() as usize;
        let days = next_month(month, 1).map_or(31, |n| (n - month).num_days() as usize);
        let cells = (0..blanks + days).map(|i| {
            let day = (i >= blanks)
                .then(|| month + Duration::days((i - blanks) as i64))
                .filter(|d| *d <= today);
            let cell = div()
                .id(("date-day", i))
                .w(px(36.0))
                .h(px(28.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0));
            match day {
                Some(day) => cell
                    .cursor_pointer()
                    .hover(|s| s.bg(t.surface_hover))
                    .child(day.day().to_string())
                    .on_click(cx.listener(move |this, _, _, cx| this.go_to_day(Some(day), cx))),
                None => cell.text_color(t.text_muted).when(i >= blanks, |d| {
                    d.child((i - blanks + 1).to_string())
                }),
            }
        });
        panel
            .child(
                div()
                    .px_3()
                    .pb_2()
                    .flex()
                    .justify_between()
                    .child(step("date-prev", "‹", -1))
                    .child(format!("{} {}", MONTHS[month.month0() as usize], month.year()))
                    .child(step("date-next", "›", 1)),
            )
            .child(div().px_3().flex().flex_wrap().children(cells))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_wrap_over_years() {
        let january = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        assert_eq!(next_month(january, -1), NaiveDate::from_ymd_opt(2025, 12, 1));
        assert_eq!(next_month(january, 12), NaiveDate::from_ymd_opt(2027, 1, 1));
    }
}
