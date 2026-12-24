//! The moon of the rail: Slack's focus mode. Notifications are paused (a
//! snooze on the account) and only mentions keep their weight in the sidebar.
use crate::app::SlackApp;
use fast_slack_core::own::{Dnd, OwnAction};
use fast_slack_core::Action;
use gpui::{Context, Stateful, div, prelude::*, px};

const DURATIONS: [(&str, u32); 4] = [
    ("Pendant 30 minutes", 30),
    ("Pendant 1 heure", 60),
    ("Pendant 2 heures", 120),
    ("Pendant une semaine", 7 * 24 * 60),
];

/// The moon's tooltip.
pub struct FocusTip {
    pub on: bool,
}

impl gpui::Render for FocusTip {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_2()
            .rounded(px(8.0))
            .bg(gpui::rgb(0x1A1D21))
            .text_color(gpui::rgb(0xFFFFFF))
            .text_size(px(12.0))
            .child(if self.on {
                "Quitter le mode concentration"
            } else {
                "Activer le mode concentration"
            })
            .when(!self.on, |d| {
                d.child("Interrompt les notifications (une semaine)")
                    .child("et réduit les badges et le gras.")
            })
    }
}

#[derive(Default)]
pub struct FocusMode {
    pub panel_open: bool,
    list_open: bool,
    /// Index in `DURATIONS` of what was picked here.
    picked: Option<usize>,
}

impl SlackApp {
    /// On when notifications were paused by hand, here or elsewhere.
    pub fn focused(&self) -> bool {
        matches!(self.profile.dnd(), Dnd::Snoozed(_))
    }

    pub fn toggle_focus(&mut self, cx: &mut Context<Self>) {
        let on = !self.focused();
        self.focus_mode.panel_open = on;
        self.focus_mode.list_open = false;
        self.focus_mode.picked = None;
        self.act(Action::Own(if on {
            OwnAction::Snooze(DURATIONS[3].1)
        } else {
            OwnAction::Resume
        }));
        cx.notify();
    }

    pub fn focus_panel(&self, cx: &mut Context<Self>) -> Option<Stateful<gpui::Div>> {
        if !self.focus_mode.panel_open {
            return None;
        }
        let t = self.theme;
        let picked = DURATIONS[self.focus_mode.picked.unwrap_or(3)].0;
        let list = self.focus_mode.list_open.then(|| {
            div()
                .py_1()
                .rounded(px(8.0))
                .border_1()
                .border_color(t.border)
                .flex()
                .flex_col()
                .children(DURATIONS.iter().enumerate().map(|(i, (label, minutes))| {
                    let minutes = *minutes;
                    div()
                        .id(("focus-duration", i))
                        .px_3()
                        .py_1()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.surface_hover))
                        .child(*label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.focus_mode.picked = Some(i);
                            this.focus_mode.list_open = false;
                            this.act(Action::Own(OwnAction::Snooze(minutes)));
                            cx.notify();
                        }))
                }))
        });
        let card = div()
            .id("focus-card")
            .absolute()
            .left(px(72.0))
            .bottom(px(64.0))
            .w(px(320.0))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .rounded(px(12.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .text_size(px(14.0))
            .text_color(t.text_primary)
            .on_click(|_, _, cx| cx.stop_propagation())
            .child("Vous êtes en mode Concentration")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().text_size(px(32.0)).child("🔭"))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child("Profitez de cette parenthèse de calme")
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(t.text_muted)
                                    .child("Notifications suspendues"),
                            ),
                    ),
            )
            .child("Durée")
            .child(
                div()
                    .id("focus-duration-field")
                    .px_3()
                    .py_2()
                    .flex()
                    .justify_between()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(t.border)
                    .cursor_pointer()
                    .child(picked)
                    .child("⌄")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.focus_mode.list_open = !this.focus_mode.list_open;
                        cx.notify();
                    })),
            )
            .children(list);
        Some(
            div()
                .id("focus-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.focus_mode.panel_open = false;
                    cx.notify();
                }))
                .child(card),
        )
    }
}
